//! Server: one tick of the world, and a player's health and hunger after its physics step.
use engine::notice::{Notice, Tone};
use super::*;
use engine::radiation;
use engine::rules::Rule;

/// The most bytes of charts a player's message may hold (`ToServer::Charts`): every body's seen mask is some 150 kB.
const CHARTS_MAX: usize = 1 << 20;

/// Meteoroid striking within near m of its foreseen cell digs that cell's crater (ADR 0343), even if changed since.
const NEAR_FORESEEN: f64 = 4.0;

/// A giant's belts are told of from this dose in the open on, mSv a day (`radiation::belts`): twice the plain sky's.
const BELT_TOLD: f64 = 300.0;

/// Cells a tick's felt-ray march may look at: whole rays, so a `RAYS` set ends within `AIR_EVERY` ticks (`RAY_CELLS`).
pub(crate) const FELT_PROBES: u64 = engine::world::RAY_CELLS * engine::world::RAYS.div_ceil(engine::net::AIR_EVERY as usize) as u64;

/// Live air temperature at a player's place for felt temperature, on a body with live air (else None).
pub(crate) fn felt_live(world: &World, skies: skies::Skies, pos: DVec3) -> Option<f64> {
    let k = world.frame_at(pos);
    let b = world.bodies.get(k)?;
    let rel = pos - b.centre;
    skies.of(k).filter(|_| rel.length() > 0.0).map(|w| w.here(rel.normalize(), b.over_sea(pos).unwrap_or(0.0)).temp as f64)
}

/// The morning fog at unit direction `d` of the home (`engine::mist`): its live air there, the night's cooling left in it, and
/// how wet a place it is.
fn morning_fog(world: &World, w: &engine::weather::Weather, d: DVec3) -> f32 {
    let cooled = engine::mist::cooled(&world.sky, world.time, d);
    if cooled <= 0.0 {
        return 0.0;
    }
    let (b, h) = (&world.bodies[0], w.here(d, 0.0));
    let (face, i, j) = b.locate(d);
    let wet = engine::clutter::climate(b, face as u8, i as i32, j as i32).map_or(0.5, |c| c[1]);
    engine::mist::fog(w.humidity(d), wet, cooled, h.cover, h.rain, h.wind[0].hypot(h.wind[1]))
}

/// Where to go in a solar storm, aboard a ship or on the ground.
/// A solar storm that is `on`, `secs` more, or comes in that time: where to hide from it, aboard a `ship` or on the ground.
fn solar(on: bool, ship: bool, secs: u32) -> Notice {
    let todo = if ship { "Hide between full tanks or two walls" } else { "Get 2 m under rock" };
    Notice::new(Tone::Bad, "storm", if on { format!("Solar storm: {secs} s left") } else { format!("Solar storm in {secs} s") }, todo)
}

impl Server {
    /// The sleep is over: everybody on a bed gets up beside it, as with the jump key (one walled in stays lying, and one who asked for more hours
    /// meanwhile).
    fn get_up(&mut self) {
        for c in self.clients.iter_mut().filter(|c| !self.sleep_vote.iter().any(|v| v.2 && v.0 == c.player.id)) {
            let Some(s) = c.seat.filter(|s| BLOCKS.get(self.world.block(self.world.block_at(s.0))).is_some_and(|d| d.lie)) else { continue };
            if phys::sit(&self.world, &mut c.phys, s, &Input { down: true, ..Default::default() }) {
                c.seat = None;
                c.player.pos = c.phys.pos.to_array();
            }
        }
    }

    /// Player i's radiation dose rate now, mSv a second (`radiation::rate`; 0 while creative, spectator or dead).
    pub fn dose_rate(&self, i: usize) -> f64 {
        self.clients.get(i).map_or(0.0, |c| c.rad_rate)
    }

    pub fn tick(&mut self) {
        engine::zone!("tick");
        let _laps = engine::prof::laps(); // the Tracy profiler's zones at `lap.mark`s (ADR 0469)
        let mut lap = Lap::new();
        if self.live_data {
            self.watch_defs();
        }
        // A sleep's warp lands on its hour, then returns (`warp` ticks a tick; `/time set` or a load wakes it).
        self.count_sleep();
        if let Some((end, h, back)) = self.sleeping {
            let left = end.saturating_sub(self.tick0.wrapping_add(self.tick));
            // (bugs/2026-11-30_18-47-46) nobody left on a bed: woken, the warp ends early
            let lying = self.clients.iter().any(|c| c.seat.is_some_and(|s| BLOCKS.get(self.world.block(self.world.block_at(s.0))).is_some_and(|d| d.lie)));
            if !lying {
                (self.sleeping, self.warp) = (None, back);
                self.say("woke up".to_string());
            } else if left == 0 {
                (self.sleeping, self.warp) = (None, back);
                self.say(format!("slept {h} hours"));
                self.get_up();
            } else {
                self.warp = self.warp.min(left);
            }
        }
        // the sky's clock: the world's age, which a save carries on (ADR 0022)
        self.tick0 = self.tick0.wrapping_add(self.warp - 1);
        self.world.time = self.tick0.wrapping_add(self.tick) as f64 / TICK_HZ;
        let mut landed = Vec::new();
        if let Some(w) = &mut self.weather {
            if self.air_ready {
                w.landing = engine::weather::Land::Ready;
            }
            // Air steps; snow owed the air settled (ADR 0189), stored water traded with coarse land (ADR 0236 stage 3).
            w.tick_world(self.tick, &mut self.world);
            landed = std::mem::take(&mut w.landed);
            self.send_sky();
        }
        self.follow_sea();
        self.weigh();
        let landed_of = self.skies_tick();
        self.show_airs();
        lap.mark("weather");
        self.bodies_in();
        if self.tick == 0 {
            let start = Ev::Start { bodies: self.bodies(), seed: self.seed, dt: self.dt };
            self.log(start);
            if let Some(save) = self.loaded.take() {
                let b = save.to_bytes();
                let tails = b.len() > postcard::to_allocvec(&save).expect("a save serialises").len();
                self.log(Ev::Loaded(save));
                if tails {
                    self.log(Ev::Tails(b));
                }
            } else {
                self.log(Ev::Gen(self.world.bodies[0].gen));
            }
            if let Some(b) = self.herds_loaded.take() {
                self.log(Ev::Herds(b));
            }
            if let Some(b) = self.atmos_loaded.take() {
                self.log(Ev::Atmos(b));
            }
            // shortcut: a save's pieces' table (`<save>.cuts`, ADR 0420) is not recorded, so a recording begun on a
            // save holding pieces replays them as whole cells; log it as the air is when such replays are needed
            // (only a world with a body loaded on approach: one with all in replays with all in, `load_all`)
            if self.world.lazy.iter().any(Option::is_some) {
                self.log(Ev::Lazy);
            }
            if self.air_ready {
                self.log(Ev::AirReady);
                self.log(Ev::AirsReady);
            }
            self.log(Ev::Sim { cap: self.water_cap as u64, reach: self.sim_reach });
            // (only a server that gives no one admin by default: a recording without it is all admins)
            if !self.admin_all {
                self.log_roles();
            }
        }
        // (after the head: a loaded save's job due at once lands at tick 0)
        for tick in landed {
            self.log(Ev::Air { tick });
        }
        for body in landed_of {
            self.log(Ev::AirOf { tick: self.tick, body });
        }
        // the player list changed this tick (a join, a name, a leave): it is sent only then
        lap.mark("bodies_in");
        let mut roster = false;
        while let Ok(link) = self.accept.try_recv() {
            roster = true;
            let id = self.next_id;
            self.next_id += 1;
            self.log(Ev::Join { tick: self.tick, id });
            if let Some((blocks, items)) = engine::live::reloaded() {
                link.send(ToClient::Defs { blocks, items });
            }
            link.send(ToClient::Welcome { version: engine::net::PROTOCOL, id, seed: self.seed, bodies: self.bodies(), blocks: BLOCKS.hash, items: ITEMS.hash, gen: self.world.bodies[0].gen });
            link.send(ToClient::Rules(self.rules));
            link.send(ToClient::Kinds(self.herds.kinds.iter().map(|k| k.name.clone()).collect()));
            // the scars on the land (ADR 0351), before the edits made on it
            let scars: Vec<(u16, engine::world::Scar)> = (0..self.world.bodies.len()).flat_map(|i| self.world.bodies[i].scars().into_iter().map(move |s| (i as u16, s))).collect();
            if !scars.is_empty() {
                link.send(ToClient::Scars(scars));
            }
            if let Some(m) = self.alarms_now() {
                link.send(m);
            }
            self.masses_now().into_iter().for_each(|m| link.send(m));
            for (i, b) in self.world.bodies.iter().enumerate().filter(|(_, b)| b.tide() != 0) {
                link.send(ToClient::Tide { body: i as u16, steps: b.tide() });
            }
            if !self.findings.is_empty() {
                link.send(ToClient::Findings(self.findings.clone()));
            }
            let melts = self.melts();
            if !melts.is_empty() {
                link.send(ToClient::Melts(melts));
            }
            if self.world.quiet.values().any(|q| !q.is_empty()) {
                link.send(ToClient::QuietVents(self.world.quiet.clone().into_iter().collect()));
            }
            // the pieces' entries before the edits that name them (ADR 0420)
            let cuts: Vec<(u16, engine::cut::Cut)> = self.world.cuts.all().filter(|c| c.1.shape.count() > 0).collect();
            // (in parts well under the wire's 16 MB a message: an entry is up to about 650 bytes)
            for part in cuts.chunks(engine::cut::WIRE_PART) {
                link.send(ToClient::Cuts(part.to_vec()));
            }
            let all: Vec<(Block, u16)> = self
                .world
                .edits
                .iter()
                .flat_map(|(k, cells)| cells.iter().map(move |(pos, m)| (Block { body: k.body, face: k.face, pos: *pos }, *m)))
                .collect();
            for part in all.chunks(EDITS_PART) {
                link.send(ToClient::Edits(part.to_vec()));
            }
            if !self.sky.is_empty() {
                link.send(ToClient::Sky { t: self.world.time, all: self.sky.clone(), changed: Vec::new() });
            }
            if !self.world.rigid.list.is_empty() {
                link.send(ToClient::Rigid { full: self.world.rigid.list.clone(), poses: Vec::new(), gone: Vec::new(), loose: self.world.rigid.loose() });
            }
            // (and what the holders show, family 3 of ADR 0419: told as piles under their own cells)
            let piles: Vec<(Block, Vec<Slot>)> = self.piles.iter().map(|(k, p)| (unkey(*k), p.slots.clone())).chain(self.all_shown()).collect();
            for part in piles.chunks(EDITS_PART) {
                link.send(ToClient::Piles(part.to_vec()));
            }
            let taken: Vec<(Block, u32)> = self.taken.iter().map(|(k, y)| (unkey(*k), *y)).collect();
            for part in taken.chunks(EDITS_PART) {
                link.send(ToClient::Taken(part.to_vec()));
            }
            let fires = self.fires();
            if !fires.is_empty() {
                link.send(ToClient::Fires(fires));
            }
            if !self.pots.is_empty() {
                link.send(ToClient::Pots(self.pots.iter().map(|k| (unkey(*k), true)).collect()));
            }
            let turning = self.turning();
            if !turning.is_empty() {
                link.send(ToClient::Turning(turning));
            }
            if !self.carts_sent.is_empty() {
                link.send(ToClient::Carts { seen: self.carts_sent.clone(), gone: Vec::new() });
            }
            if let Some(robots) = self.bots.told(self.tick) {
                link.send(robots);
            }
            for part in self.lights.all().chunks(EDITS_PART) {
                link.send(ToClient::Signs(part.to_vec()));
            }
            if !self.heats.is_empty() {
                link.send(ToClient::Heats(self.heats.iter().map(|(k, h)| (unkey(*k), *h)).collect()));
            }
            if let Some(held) = self.held_told() {
                link.send(held);
            }
            if let Some(dials) = self.dials_told() {
                link.send(dials);
            }
            if !self.pipes.told.is_empty() {
                link.send(ToClient::Pipes(self.pipes.told.iter().map(|(k, s)| (unkey(*k), s.0, s.1, s.2, s.3, s.4, s.5)).collect()));
            }
            let boilers = self.boilers_told();
            if !boilers.is_empty() {
                link.send(ToClient::Boilers(boilers));
            }
            link.send(ToClient::Totals(self.totals()));
            let layers: Vec<(Col, Option<engine::snow::Seen>)> = self.world.snow.seen.iter().map(|(c, s)| (*c, Some(*s))).collect();
            for part in layers.chunks(EDITS_PART) {
                link.send(ToClient::Layers(part.to_vec()));
            }
            let spawn = self.spawn();
            self.clients.push(Client {
                link,
                player: Player { id, name: String::new(), pos: spawn.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand: 0, wear: [0; 5], off: 0 },
                phys: phys::Player::at(spawn, self.first_look(spawn)),
                input: None,
                queue: VecDeque::new(),
                acked: 0,
                falls_told: false,
                credit: 0,
                creative: false,
                spectator: false,
                marked: None,
                entered: DVec3::ZERO,
                watch: None,
                drone: None,
                avatar: None,
                remote: None,
                look: None,
                look_span: None,
                told_cable: None,
                told_gauge: None,
                told_needs: None,
                told_inside: None,
                shown: Default::default(),
                screen: None,
                factory: None,
                factory_told: 0,
                launches: None,
                launches_told: 0,
                launches_due: false,
                signal: None,
                far_sky: None,
                far_told: None,
                slots: items::ape(),
                water: 0,
                tiles: FxMap::default(),
                far: FxMap::default(),
                waves: FxMap::default(),
                done: Vec::new(),
                inv_dirty: true,
                vitals: Vitals::default(),
                breath: vitals::Breath::default(),
                air: vitals::AirClock::default(),
                core: vitals::Core::default(),
                felt: None,
                rays: Default::default(),
                sublimed: 0.0,
                dose: Default::default(),
                shade: [0.0; 2],
                sky: [0.0; 2],
                in_hull: false,
                rad_rate: 0.0,
                glow: 0.0,
                crust: None,
                vent: None,
                volcanoes: Vec::new(),
                acid: (0, 0),
                gale: 0,
                valley: None,
                sent_rad: None,
                belt: 0.0,
                in_belt: false,
                burn: 0,
                marks: save::Marks::default(),
                sent_marks: (None, None),
                was: DVec3::ZERO,
                kept: 0.0,
                sent: None,
                laid: Vec::new(),
                body_dig: None,
                boosts: None,
                uses: 0,
                hold: edit::Hold::default(),
                animals: FxMap::default(),
                hand: 0,
                sent_hand: (AIR, [0; 5], 0),
                jetted: false,
                hook: None,
                hooks: Default::default(),
                hooked: None,
                seat: None,
                sent_seat: None,
                strung: None,
                rides: false,
                berth: None,
                gazes: None,
                aboard: None,
                aired: false,
                pressed: false,
                unwell: Default::default(),
                leaps: 0,
                deep: None,
                helm_used: 0,
                fire_said: 0,
                mirror: None,
                site_told: None,
                site_asked: 0,
                scan: None,
                scanned: Vec::new(),
                busy_to: 0,
                trod: None,
                stash_to: 0,
                bin: None,
                bin_told: Some(None),
                beam: None,
                beams_sent: (Vec::new(), 0),
                dev_hot_sent: false,
                prospected: None,
                hit_at: None,
                journal: engine::journal::JOURNAL.fresh(),
                told: None,
                bench: None,
                furnace: None,
                sent_furnace: None,
                chest: None,
                sent_chest: None,
                sent_lids: Vec::new(),
                sent_doing: Default::default(),
                cutter: None,
                heard: self.tick,
                maps: Vec::new(),
                fluid: engine::fluids::WATER,
                swing: 0,
                gesture: 0,
                pinged: None,
                shared: None,
                last: Input::default(),
            });
        }
        lap.mark("joins");
        let mut changed: Vec<(Block, u16)> = Vec::new();
        // cells generation's again (a snow block over a plant gone, ADR 0189): sent as `Unedit` after the edits
        let mut unset: Vec<Block> = Vec::new();
        let mut deaths = Vec::new();
        // ghosts taken over this tick (the Hello arm): not read again, dropped (closing their links) after the loop
        let mut ghosts: Vec<u32> = Vec::new();
        let mut i = 0;
        while i < self.clients.len() {
            if ghosts.contains(&self.clients[i].player.id) {
                i += 1;
                continue;
            }
            let (mut open, mut told) = (true, false);
            // the recorder logs what is handled, at the tick it is handled, so a replay meets the same cap
            for _ in 0..MSGS_PER_TICK {
                let r = self.clients[i].link.try_recv();
                if !self.clients[i].falls_told && matches!(r, Recv::Msg(ToServer::Move { .. } | ToServer::Input(_) | ToServer::Steps { .. })) {
                    self.clients[i].falls_told = true;
                    self.tell_sky(i);
                }
                let (tick, id) = (self.tick, self.clients[i].player.id);
                match &r {
                    Recv::Msg(m) => {
                        self.log(Ev::Msg { tick, id, m: m.clone() });
                        self.clients[i].heard = tick;
                    }
                    Recv::Closed => self.log(Ev::Leave { tick, id }),
                    Recv::Empty => {}
                }
                // the sprint bit's messages (ADR 0118) as the steps and inputs they carry
                let r = match r {
                    Recv::Msg(m) => Recv::Msg(m.unpacked()),
                    r => r,
                };
                // nothing is changed on a body whose ground is not in yet (step 6b, `lazy.rs`)
                if let Recv::Msg(m) = &r {
                    if self.refused_on_a_stub(i, m, &mut told) {
                        continue;
                    }
                }
                match r {
                    // a client names itself once: a second Hello would take another name's saved state
                    Recv::Msg(ToServer::Hello { .. }) if !self.clients[i].player.name.is_empty() => {}
                    // a client of another wire version is told why and let go (ADR [number at merge, 2026-12-03])
                    Recv::Msg(ToServer::Hello { version, .. }) if version != engine::net::PROTOCOL => {
                        self.clients[i].link.send(ToClient::Chat(engine::net::other_version(engine::net::PROTOCOL, version).unwrap_or_default()));
                        open = false;
                        break;
                    }
                    Recv::Msg(ToServer::Hello { name, .. }) => {
                        let base: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
                        // Its own ghost (quiet connection) leaves now; judged in ticks, so replays agree.
                        let ghost = |c: &Client| !base.is_empty() && c.player.name == base && tick - c.heard >= GHOST_TICKS;
                        // it is kept in `absent` (and restored below) and emptied now, but stays in the list until
                        // the loop is done, so no other client is read twice or skipped this tick
                        if let Some(j) = self.clients.iter().position(ghost) {
                            self.tell_dig(j, None);
                            self.uncraft(j);
                            self.drop_avatar(j, None);
                            let kept = saved_in(&self.clients[j], &self.world);
                            self.free_seat(j);
                            let g = &mut self.clients[j];
                            self.absent.insert(g.player.name.clone(), kept);
                            self.taken_in.insert(g.player.name.clone(), taken_in(g));
                            let line = format!("{} left", std::mem::take(&mut g.player.name));
                            g.slots.iter_mut().for_each(|s| *s = None);
                            g.water = 0;
                            ghosts.push(g.player.id);
                            self.say(line);
                        }
                        // a name already online gets a suffix, so two of one name are two saved players
                        let online = |n: &str| self.clients.iter().any(|c| c.player.name == n);
                        let mut name = base.clone();
                        for k in 2.. {
                            if name.is_empty() || !online(&name) {
                                break;
                            }
                            name = format!("{base}-{k}");
                        }
                        let c = &mut self.clients[i];
                        c.player.name = name;
                        roster = true;
                        // a player the save remembers carries on where it left, with what it held
                        let mut before = Vec::new();
                        if let Some(sv) = self.absent.remove(&c.player.name) {
                            // what it got before its name (a /give, a pick-up) is laid where it comes back
                            before = c.slots.iter_mut().filter_map(Option::take).collect();
                            let p = DVec3::from_array(sv.pos);
                            // someone built there since it left: onto the open ground of that column, as the spawn
                            // (`Server::spawn`); a free place is the same point to the bit
                            // (a world whose ground is not in yet says nothing of that: it is held there till then, `put_body`)
                            let b = self.world.frame_at(p);
                            let known = b >= self.world.bodies.len() || self.world.loaded(b);
                            let p = if known && phys::blocked(&self.world, p) { phys::open_ground(&self.world, p).unwrap_or(p) } else { p };
                            c.phys = phys::Player::at(p, phys::tangent(DVec3::from_array(sv.fwd.map(f64::from)), phys::up(&self.world, p), DVec3::X));
                            (c.player.pos, c.player.fwd, c.creative, c.inv_dirty, c.water, c.vitals, c.slots, c.marks) = (p.to_array(), sv.fwd, sv.creative, true, sv.water, sv.vitals, sv.slots, sv.marks);
                            c.journal = engine::journal::JOURNAL.load(&sv.journal);
                            (c.breath, c.core, c.dose) = self.taken_in.remove(&c.player.name).unwrap_or_default();
                            self.board_again(i);
                            self.ride_again(i);
                            self.came_back(i);
                        } else if self.world.bodies[0].lava_top().is_some() {
                            // (a new one on a molten planet begins where the dead wake)
                            let p = self.wake_point(&mut changed);
                            self.clients[i].phys = phys::Player::at(p, DVec3::X);
                            self.clients[i].player.pos = p.to_array();
                        }
                        let feet = self.clients[i].phys.pos;
                        self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), before, (0, 0));
                        // a grid a save kept full (it was saved while the screen was open) goes into the pack
                        self.uncraft(i);
                        // its look (ADR 0212): the one it wore, while it is listed, else its first
                        let name = &self.clients[i].player.name;
                        if !name.is_empty() && !self.looks.is_empty() && !self.worn.get(name).is_some_and(|l| self.looks.contains(l)) {
                            let first = self.looks[engine::net::look_of(self.seed, name, self.looks.len())].clone();
                            self.worn.insert(name.clone(), first);
                        }
                        self.looks_due = true;
                        // what it charted before (bugs/2026-11-30_20-01-19)
                        if let Some(b) = self.charts.get(&self.clients[i].player.name) {
                            self.clients[i].link.send(ToClient::Charts(b.clone()));
                        }
                        self.send_designs(i);
                        // the pole lines strung ([draft])
                        self.clients[i].link.send(ToClient::Spans(self.span_list()));
                        self.tell_satellites(Some(i));
                        self.clients[i].link.send(ToClient::Places(self.places_sent.clone()));
                        self.tell_tethers(i);
                        self.tell_cranes(i);
                        // no admin plays survival (lane C, roles)
                        self.demote(i);
                        let line = format!("{} joined", self.clients[i].player.name);
                        self.say(line);
                    }
                    // (who works through a player drone rides nothing and is put nowhere; its flight is `avatar::steer`'s)
                    Recv::Msg(ToServer::Move { .. } | ToServer::Cart { .. } | ToServer::Rover(_) | ToServer::Touch { .. } | ToServer::Beam(_) | ToServer::Eat | ToServer::Meal | ToServer::Gesture(_) | ToServer::Creative(_)) if self.clients[i].avatar.is_some() => {}
                    // a dead player stays where it fell (ADR 0040)
                    Recv::Msg(ToServer::Move { .. }) if self.clients[i].vitals.dead.is_some() => {}
                    Recv::Msg(ToServer::Move { pos, fwd, pitch }) => {
                        // (1e12 m: a thousand times the way to the farthest body; the squares of far more are no numbers)
                        if pos.iter().all(|c| c.abs() <= 1e12) && fwd.iter().all(|c| c.is_finite()) && pitch.is_finite() {
                            self.put(i, DVec3::from_array(pos), DVec3::from_array(fwd.map(f64::from)));
                            self.clients[i].player.pitch = pitch;
                        }
                    }
                    Recv::Msg(ToServer::Input(inp)) => {
                        if phys::sane(&inp) {
                            self.clients[i].input = Some(inp);
                        }
                    }
                    Recv::Msg(ToServer::Steps { first, inputs }) => {
                        let c = &mut self.clients[i];
                        c.input = None;
                        let mut refused = 0;
                        for (k, inp) in inputs.into_iter().enumerate() {
                            // in order and new only; a client more than a second ahead loses the rest
                            let seq = first.wrapping_add(k as u32);
                            if seq > c.queue.back().map_or(c.acked, |q| q.0) && c.queue.len() < QUEUE_MAX && phys::sane(&inp) {
                                c.queue.push_back((seq, inp));
                            } else if c.queue.len() >= QUEUE_MAX {
                                refused += 1;
                            }
                        }
                        if refused > 0 && self.tick.is_multiple_of(TICK_HZ as u64) {
                            // (a line a second at most: it comes while the tick is behind)
                            eprintln!("[technoape-server] {}'s steps refused: {QUEUE_MAX} waiting", c.player.name);
                        }
                    }
                    // a spectator acts on nothing (ADR 0202): what is answered is refused, the rest ignored
                    Recv::Msg(ToServer::Edit { seq, .. } | ToServer::Items { seq, .. } | ToServer::Take { seq, .. } | ToServer::Bucket { seq, .. }) if self.clients[i].spectator => {
                        self.clients[i].done.push((seq, false));
                        self.clients[i].inv_dirty = true;
                        self.clients[i].bin_told = None;
                    }
                    // (creative too: it would change the mode it leaves to. Kept: Move, for F10 and a teleport; Hand, the
                    // hotbar slot only)
                    Recv::Msg(ToServer::Dig(_) | ToServer::Strike(_) | ToServer::Seek(..) | ToServer::Craft { .. } | ToServer::Cut { .. } | ToServer::Use(_) | ToServer::Choose { .. } | ToServer::Eat | ToServer::Meal | ToServer::Hit(_) | ToServer::Talk(_) | ToServer::Stash(_) | ToServer::Rows { .. } | ToServer::Cart { .. } | ToServer::Creative(_)) if self.clients[i].spectator => {}
                    Recv::Msg(ToServer::Edit { seq, shape, material, put }) => {
                        // Steps taken before this edit go first, so the edit falls between the same steps as predicted
                        // (ADR 0015, 0019). Ahead of the credit (below 0, to EDIT_FLOOR) steps are held back; a client
                        // in step stays far above; a flood stops at EDIT_FLOOR + CREDIT_MAX a tick, its edits ahead of
                        // the rest.
                        let (c, warp) = (&mut self.clients[i], self.warp);
                        if c.input.is_none() && !c.queue.is_empty() {
                            let dead = c.vitals.dead.is_some();
                            while c.credit > -EDIT_FLOOR && queued_step(c, &mut self.world, &self.gas, self.rules, warp, dead, &mut deaths) {
                                c.credit -= 1;
                            }
                            c.player.pos = c.phys.pos.to_array();
                            c.player.fwd = c.phys.fwd.as_vec3().to_array();
                        }
                        let before = changed.len();
                        let ok = self.edit(i, &shape, material, put, &mut changed);
                        // (one that put nothing down, where something stands, has no other half)
                        if ok && material != AIR && changed.len() > before {
                            self.mirrored(i, &shape, material, &mut changed);
                        }
                        self.clients[i].done.push((seq, ok));
                        self.clients[i].swing = self.clients[i].swing.wrapping_add(ok as u8);
                        // the dig is done: its hold ends, and the others' cracks with it
                        if ok && self.clients[i].hold.shape() == Some(shape) {
                            self.clients[i].hold.done();
                            self.tell_dig(i, None);
                        }
                    }
                    Recv::Msg(ToServer::Items { seq, from, to, n }) => {
                        let ok = self.items(i, from, to, n);
                        // the slots go back either way: they put right a prediction the server refused
                        self.clients[i].done.push((seq, ok));
                        self.clients[i].inv_dirty = true;
                        // (and the open chest's or furnace's)
                        if !ok {
                            (self.clients[i].sent_chest, self.clients[i].sent_furnace, self.clients[i].bin_told) = (None, None, None);
                        }
                    }
                    Recv::Msg(ToServer::Take { seq, at }) => {
                        let ok = self.take(i, at);
                        self.clients[i].done.push((seq, ok));
                        self.clients[i].swing = self.clients[i].swing.wrapping_add(ok as u8);
                    }
                    Recv::Msg(ToServer::Bucket { seq, at, fill }) => {
                        let ok = self.bucket(i, at, fill);
                        self.clients[i].done.push((seq, ok));
                        self.clients[i].swing = self.clients[i].swing.wrapping_add(ok as u8);
                    }
                    // (creative only for an admin: lane C's roles; refused, its inventory is sent again to say so)
                    Recv::Msg(ToServer::Creative(on)) => {
                        let admin = self.admin(i);
                        let c = &mut self.clients[i];
                        (c.creative, c.inv_dirty) = (on && admin, true);
                    }
                    Recv::Msg(ToServer::Chat(text)) => self.chat(i, &text, &mut changed),
                    Recv::Msg(ToServer::Respawn) if self.clients[i].vitals.dead.is_some() => {
                        // it wakes at its sleeping place while it is one and the ape fits on it, else at the spawn
                        // (cooled at once while a melt keeps it hot: `wake_point`), and forgets it
                        let claimed = self.clients[i].marks.home;
                        // (on a world whose ground is not in yet it cannot be looked at: kept for the next time)
                        let away = claimed.filter(|b| !self.world.loaded(b.body as usize) && !self.loads.failed.contains(&(b.body as usize)));
                        let home = claimed.filter(|b| away.is_none() && vitals::sleeping_place(&self.world, *b));
                        // (a bed whose room lost its air would only kill it again and again: it stays home, for when it is mended)
                        let (deadly, kept) = home.map_or((false, false), |b| self.bed_air(b));
                        let (airless, home) = if deadly && !kept { (home, None) } else { (None, home) };
                        {
                            let p = match home { Some(b) => vitals::wake_at(&self.world, b), None => self.wake_point(&mut changed) };
                            // what it carried stays where it died, marked until the pile is empty (ADR 0047, 0074,
                            // needs.md); creative loses nothing because it cannot die
                            let (feet, vel) = (self.clients[i].phys.pos, self.clients[i].phys.vel);
                            // (nothing of it where the world's rules let it keep its things)
                            let keep = self.rules.has(Rule::Keep);
                            let left: Vec<Stack> = self.clients[i].slots.iter_mut().filter(|_| !keep).filter_map(Option::take).collect();
                            // (Carrying nothing, the last death's mark stays.) Let go as loose stacks at its middle
                            // with its motion (ADR 0341): a heap where it fell, an orbit in one; each carries its mark.
                            let mark = super::piles::mark_of(&self.clients[i].player.name);
                            // only the last death is marked: an earlier death's stacks lose their mark
                            if !left.is_empty() {
                                for b in self.world.rigid.list.iter_mut() {
                                    if let Some(l) = b.loose.as_mut().filter(|l| l.mark == mark) {
                                        l.mark = 0;
                                    }
                                }
                            }
                            let ids = self.let_go(feet + phys::up(&self.world, feet) * 0.8, vel, left, (0, 0), mark);
                            let laid = self.cells_of(&ids);
                            if let Some(&at) = laid.first() {
                                self.events.push(Event::Laid { at, by: self.clients[i].player.id });
                            }
                            if !laid.is_empty() {
                                self.clients[i].marks.death = laid;
                            }
                            self.clients[i].inv_dirty = true;
                            let why = match (away, home) {
                                _ if airless.is_some() => {
                                    let on = airless.map_or("", |b| self.world.bodies[b.body as usize].name.as_str());
                                    Some(("You woke at the start", format!("There is no air to breathe at your bed on {on}. It stays your home.")))
                                }
                                (_, Some(_)) if deadly && items::suit_worn(&self.clients[i].slots).is_none() => {
                                    let what = if keep { "go out" } else { "fetch your things" };
                                    Some(("You have no suit on", format!("There is no air to breathe outside. Put on another suit before you {what}.")))
                                }
                                (Some(b), _) => Some(("You woke at the start", format!("Your bed on {} was still loading. It stays your home.", self.world.bodies[b.body as usize].name))),
                                (_, None) if claimed.is_some() => Some(("You could not wake at your bed", "It is gone, blocked or unlit. Use a bed to set a new home.".into())),
                                _ => None,
                            };
                            if let Some((title, todo)) = why {
                                self.clients[i].tell(Notice::new(Tone::Info, "home", title, todo));
                            }
                            self.clients[i].marks.home = home.or(away).or(airless);
                            self.put(i, p, DVec3::X);
                            self.clients[i].vitals = Vitals::default();
                            self.clients[i].breath = vitals::Breath::default();
                            self.clients[i].air = vitals::AirClock::default();
                            self.clients[i].core = vitals::Core::default();
                            // (a set begun where it died is not the spawn's)
                            self.clients[i].rays = Default::default();
                            self.clients[i].dose = Default::default();
                            if keep {
                                self.uncraft(i);
                            }
                        }
                    }
                    Recv::Msg(ToServer::Respawn) => {}
                    Recv::Msg(ToServer::Dig(at)) => self.dig(i, at),
                    Recv::Msg(ToServer::Hand(k)) => self.clients[i].hand = k.min(items::HOTBAR as u8 - 1),
                    // a hoe or a crop's item in hand tills or plants (simple farming, ADR 0285)
                    Recv::Msg(ToServer::Strike(at)) if self.farms(i) => self.farm(i, at, &mut changed),
                    Recv::Msg(ToServer::Strike(at)) if self.put_cart(i, at) || self.put_rover(i, at) => {}
                    Recv::Msg(ToServer::Strike(at)) => self.strike(i, at),
                    Recv::Msg(ToServer::Seek(at, ore)) => self.seek(i, at, &ore),
                    Recv::Msg(ToServer::Cart { id, take }) => self.use_cart(i, id, take),
                    Recv::Msg(ToServer::Eat) => self.eat(i),
                    Recv::Msg(ToServer::Meal) => self.meal(i),
                    Recv::Msg(ToServer::Hit(id)) => self.hit(i, id),
                    Recv::Msg(ToServer::Talk(id)) => self.talk(i, id),
                    Recv::Msg(ToServer::Tally) => self.tell_tally(i),
                    Recv::Msg(ToServer::Boost(k, had)) => self.boost(i, k, had),
                    Recv::Msg(ToServer::Stores(item)) => self.tell_stores(i, item),
                    Recv::Msg(ToServer::Stash(locked)) => self.stash(i, locked),
                    Recv::Msg(ToServer::Rows { back }) => self.turn_rows(i, back),
                    Recv::Msg(ToServer::Body { seq, id, at, material }) => {
                        let ok = self.body_edit(i, id, glam::IVec3::from_array(at), material);
                        if ok {
                            self.tallied(i, |t| if material == AIR { t.dug += 1 } else { t.placed += 1 });
                        }
                        self.clients[i].done.push((seq, ok));
                        self.clients[i].swing = self.clients[i].swing.wrapping_add(ok as u8);
                        self.clients[i].inv_dirty = true;
                    }
                    // (a named player's only, and no bigger than every body's masks: what a client sends is kept)
                    Recv::Msg(ToServer::Charts(b)) if b.len() <= CHARTS_MAX && !self.clients[i].player.name.is_empty() => {
                        self.charts.insert(self.clients[i].player.name.clone(), b);
                    }
                    Recv::Msg(ToServer::Charts(_)) => {}
                    Recv::Msg(ToServer::Beam(b)) => self.aim_beam(i, b),
                    Recv::Msg(ToServer::Hook { from, at }) => {
                        let at = at.filter(|b| self.exists(*b));
                        let c = &mut self.clients[i];
                        let at = at.filter(|_| items::grapple_at(&c.slots, c.hand as usize));
                        // (no more wait than steps can)
                        if c.hooks.len() >= QUEUE_MAX {
                            c.hooks.pop_front();
                        }
                        c.hooks.push_back((from, at));
                    }
                    Recv::Msg(ToServer::Watch(at)) => self.clients[i].watch = at.filter(|p| p.iter().all(|c| c.is_finite())).map(DVec3::from_array),
                    Recv::Msg(ToServer::Drone(o)) => self.drone_order(i, o),
                    Recv::Msg(ToServer::Rover(o)) => self.rover_order(i, o),
                    Recv::Msg(ToServer::Craft { recipe, n }) => self.craft(i, &recipe, n),
                    Recv::Msg(ToServer::Use(at)) => self.use_block(i, at, &mut changed),
                    Recv::Msg(ToServer::Sight(held)) => self.sight(i, held),
                    Recv::Msg(ToServer::Touch { id, at }) => self.touch(i, id, glam::IVec3::from_array(at)),
                    Recv::Msg(ToServer::Bound(to)) => self.bound(i, to),
                    Recv::Msg(ToServer::Land { body, dir, go }) => self.land_at(i, body, dir, go),
                    Recv::Msg(ToServer::Ways) => self.ways(i),
                    Recv::Msg(ToServer::Gesture(g)) => self.clients[i].gesture = g & engine::net::gesture::ALL,
                    Recv::Msg(ToServer::Ping(at)) => self.ping(i, at),
                    Recv::Msg(ToServer::Share(spot)) => self.share(i, spot),
                    Recv::Msg(ToServer::SharePlan(item)) => self.share_plan(i, item),
                    Recv::Msg(ToServer::Mirror(m)) => self.clients[i].mirror = m.filter(|m| self.exists(m.at)),
                    Recv::Msg(ToServer::Match) => self.match_speed(i),
                    Recv::Msg(ToServer::Steer(h)) => self.steer(i, h),
                    Recv::Msg(ToServer::Wrench(at)) => self.wrench(i, at, &mut changed),
                    Recv::Msg(ToServer::Survey(at)) => self.save_finding(i, at),
                    Recv::Msg(ToServer::Appear(l)) => self.take_look(i, l),
                    Recv::Msg(ToServer::Rule(rule, on)) => self.set_rule(i, rule, on),
                    Recv::Msg(ToServer::Name(at, text)) => self.name_chest(i, at, &text),
                    Recv::Msg(ToServer::Sign(at, text)) => self.sign_page(i, at, &text),
                    Recv::Msg(ToServer::Mined(at, mined)) => self.mark_mined(i, at, mined),
                    Recv::Msg(ToServer::Close) => self.uncraft(i),
                    Recv::Msg(ToServer::Launches { open, at }) => self.see_launches(i, open, at.filter(|b| self.exists(*b))),
                    Recv::Msg(ToServer::Signal(at, ask)) => self.set_signal(i, at, ask),
                    Recv::Msg(ToServer::Plan(o)) => self.blueprint(i, o, &mut changed),
                    Recv::Msg(ToServer::Gantry(at, set)) => self.set_gantry(i, at, set),
                    Recv::Msg(ToServer::Hush(body, item)) => self.hush(body, item),
                    Recv::Msg(ToServer::Factory { open, body, item }) => self.see_factory(i, open, body, item),
                    Recv::Msg(ToServer::FarSky(b)) => (self.clients[i].far_sky, self.clients[i].far_told) = (b.map(usize::from).filter(|b| (1..self.world.bodies.len()).contains(b)), None),
                    Recv::Msg(ToServer::Cut { shape }) => self.cut(i, shape),
                    Recv::Msg(ToServer::Design { name, shape }) => self.design(i, name, shape),
                    Recv::Msg(ToServer::Overlays(bits)) => self.choose_overlays(i, bits),
                    Recv::Msg(ToServer::Look(at)) => self.look_at_cable(i, at),
                    Recv::Msg(ToServer::LookSpan(a, b)) => self.look_at_span(i, a, b),
                    Recv::Msg(ToServer::UseSpan(a, b)) => self.use_span(i, a, b),
                    Recv::Msg(ToServer::Choose { at, cast }) => self.choose(i, at, cast),
                    Recv::Msg(ToServer::Sprints { .. } | ToServer::Sprint(..)) => unreachable!("unpacked above"),
                    // each map once a connection: asked again while (or after) it goes, the ask is ignored
                    Recv::Msg(ToServer::Map(h)) if h == engine::world::UNMADE || self.clients[i].maps.contains(&h) => {}
                    Recv::Msg(ToServer::Map(h)) => {
                        if (0..self.world.bodies.len()).any(|b| !self.world.loaded(b) && self.world.map_hash(b) == Some(h)) {
                            // a body not in yet: sent once it is (`lazy.rs`); marked asked, so asks again are ignored
                            self.clients[i].maps.push(h);
                            self.loads.maps.push((self.clients[i].player.id, h));
                        } else {
                            self.send_map(i, h);
                        }
                    }
                    Recv::Empty => break,
                    Recv::Closed => {
                        open = false;
                        break;
                    }
                }
            }
            if open {
                i += 1;
            } else {
                roster = true;
                self.leave(i);
            }
        }
        lap.mark("messages");
        self.clients.retain(|c| !ghosts.contains(&c.player.id));
        self.benches();
        lap.mark("benches");
        self.warm_tiles();
        lap.mark("warm_tiles");
        self.debt += self.dt;
        let steps = ((self.debt + 1e-9) / phys::DT) as u32;
        self.debt -= steps as f64 * phys::DT;
        STEP_LAPS.set((0.0, 0.0));
        self.note_bumps();
        for c in &mut self.clients {
            // a dead player's input moves nothing (ADR 0040)
            let dead = c.vitals.dead.is_some();
            let walk = move |inp: Input| if dead { vitals::still(inp) } else { inp };
            if let (Some(inp), true) = (c.input, c.spectator) {
                // a spectator flies through everything and takes nothing (ADR 0202)
                for _ in 0..steps {
                    phys::ghost(&self.world, &mut c.phys, &inp, phys::DT);
                }
                (c.player.pos, c.player.fwd, c.player.pitch) = (c.phys.pos.to_array(), c.phys.fwd.as_vec3().to_array(), inp.pitch);
            } else if let Some(inp) = c.input.map(walk) {
                for _ in 0..steps {
                    // (a player that died in an earlier step of this tick moves no more in it)
                    let inp = if c.vitals.dead.is_some() { vitals::still(inp) } else { inp };
                    // a sprint takes hunger over the floor, at the hunger of this step (ADR 0118)
                    let inp = vitals::gate(inp, c.vitals.hunger, c.creative);
                    // (flight is creative's, ADR 0023, or a suit's drive's)
                    let inp = drive(c, &self.world, inp);
                    let inp = jet(c, &self.world, inp);
                    let before = c.phys;
                    let t0 = std::time::Instant::now();
                    let sprinted = if sat(c, &self.world, &inp) { false } else { phys::step(&self.world, &mut c.phys, &inp, phys::DT) };
                    c.last = inp;
                    let t1 = std::time::Instant::now();
                    live(c, &mut self.world, &self.gas, self.rules, &before, &inp, sprinted, &mut deaths);
                    bumped(c, &self.world);
                    STEP_LAPS.set((STEP_LAPS.get().0 + (t1 - t0).as_secs_f32() * 1000.0, STEP_LAPS.get().1 + t1.elapsed().as_secs_f32() * 1000.0));
                }
                c.player.pos = c.phys.pos.to_array();
                c.player.fwd = c.phys.fwd.as_vec3().to_array();
                c.player.pitch = inp.pitch;
            } else {
                // Each step once, at most as fast as real time; a late batch catches up within CREDIT_MAX
                // (bugs/2026-12-06_15-04-53: one step more a tick until it has).
                c.credit = (c.credit + steps as i32 + (c.queue.len() > QUEUE_LATE) as i32).min(CREDIT_MAX);
                while c.credit > 0 && queued_step(c, &mut self.world, &self.gas, self.rules, self.warp, dead, &mut deaths) {
                    c.credit -= 1;
                }
                c.player.pos = c.phys.pos.to_array();
                c.player.fwd = c.phys.fwd.as_vec3().to_array();
            }
            // (the seat first: the client replays the steps after this You seated or not as it is told)
            if c.sent_seat != c.seat {
                c.sent_seat = c.seat;
                c.link.send(ToClient::Seat(c.seat.map(|(s, t)| (s.to_array(), t.to_array()))));
            }
            c.link.send(ToClient::You { step: c.acked, me: c.phys, time: self.world.time, warp: self.warp as f64, hunger: c.vitals.hunger, push: c.phys.push, beside: c.phys.beside });
        }
        // a death is an event (`Died`), and so is the pile its respawn lays (`Laid`, the Respawn arm)
        // shortcut: neither has an effect or a sound yet; one each when the developer asks for them
        lap.mark("steps");
        // (the walking players' physics and `live` apart, out of `steps`)
        let (st_phys, st_live) = STEP_LAPS.get();
        if let Some(p) = lap.parts.last_mut() {
            p.1 -= st_phys + st_live;
        }
        lap.parts.extend([("st_phys", st_phys), ("st_live", st_live)]);
        self.steam_gear();
        lap.mark("steam_gear");
        for line in deaths {
            self.died(&line);
            self.say(line);
        }
        // the fires: what caught, burnt out or was put out, as this tick's edits (fire that spreads, ADR 0286)
        lap.mark("deaths");
        // lightning ([draft]) before the fires, which burn on from what it set alight
        self.lightning(&mut changed);
        self.burn(&mut changed);
        lap.mark("b_burn");
        self.bursts(&mut changed);
        self.drills(&mut changed);
        self.mining(&mut changed);
        self.harvesting(&mut changed);
        self.digging(&mut changed);
        self.close_holes(&mut changed);
        self.melt_up(&mut changed);
        self.auto_switches(&mut changed);
        self.melt_ice();
        self.instruments(&mut changed);
        lap.mark("drills");
        // the dev tools' beams (ADR draft-dev-tools): the laser's and the heat gun's edits are the tick's
        self.dev_tools(&mut changed);
        self.send_beams();
        lap.mark("dev_tools");
        // Meteoroids fly a tick by gravity (ADR 0343), striking the first cell on their path: edits are the tick's,
        // ejecta its bodies. Within `NEAR_FORESEEN` of the foreseen cell its worker's dig is used (ADR 0338), else dug
        // now; later ones fly off.
        self.sky_falls();
        self.showers();
        self.acid_rain();
        self.hurricanes();
        let dt = 1.0 / TICK_HZ;
        let mut struck = Vec::new();
        let world = &self.world;
        let tick = self.tick;
        self.meteors.retain_mut(|(at, m, due)| match m.step(world, dt) {
            Some((b, prev)) => {
                let near = world.block_centre(b).distance(world.block_centre(*at)) <= NEAR_FORESEEN;
                struck.push((b, prev, *m, near.then_some((*at, *due))));
                false
            }
            None => tick < *due + 60 * TICK_HZ as u64,
        });
        for (hit, prev, m, foreseen) in struck {
            // (somebody landed or built where a shower's comes down while it flew: it goes by)
            let aimed = foreseen.map_or(hit, |f| f.0);
            if self.find_spared(aimed) {
                self.finds.broke = true;
                continue;
            }
            if self.spared(aimed) {
                continue;
            }
            self.meteor_contact(hit, prev, m, foreseen, None, &mut changed);
            // a fall that came by itself: told to who saw it, where (`tell_fall`)
            let at = foreseen.map_or(hit, |f| f.0);
            // (a shower's was told as it came)
            // (a find has its own card)
            if at.body == 0 && self.quiet_at(at) && !self.is_find(at) {
                self.tell_fall(at, m.p - m.v * engine::meteorites::STREAK_S);
            }
        }
        // a dig whose meteoroid struck elsewhere or never will is dropped (its thread finishes unheeded)
        let left: Vec<(Block, u64)> = self.meteors.iter().map(|m| (m.0, m.2)).collect();
        self.digs.retain(|d| left.contains(&d.0));
        lap.mark("b_meteors");
        // Craters forming add this tick's edits (ADR 0338), after the falls. shortcut: wall loose blocks are not woken
        // (neighbours took 0.45 s a tick of 60,000), until a fall is checked once a column is done. A melt pours from
        // the tick after its crater is open.
        self.run_melts();
        self.run_vents();
        self.run_floods(&mut changed);
        self.run_finds(&mut changed);
        self.thin_crust(&mut changed);
        self.pour_scars();
        lap.mark("b_pour");
        let mut forming = Vec::new();
        self.form(&mut forming);
        lap.mark("b_form");
        // Rigid bodies (ADR 0226) move; debris at rest returns to the grid as this tick's edits, so falls below wake
        // over it. Ejecta too fast for the solver fly by gravity (ADR 0350), unstepped.
        self.fly_ejecta(&mut changed);
        // the balloons fly by their own lift, and are not stepped by the solver either ([draft])
        self.balloons(&mut changed);
        // nor the spaceships ([draft])
        self.sites();
        self.scan_ahead();
        self.cargo_runs(&mut changed);
        self.ships(&mut changed);
        self.cool_airships();
        // the rovers, after the ships some of them are in (ADR 0627)
        self.rovers();
        // nor the yards in orbit, which stand still (ADR 0616)
        self.yards();
        self.cranes();
        // the windmills turn their bodies about their bearings, and are not stepped by the solver either ([draft])
        self.mills(&mut changed);
        // the rockets fly by their own rule too, and the satellites work ([draft])
        self.space(&mut changed);
        // the flying robots' arrivals and errands ([draft])
        self.blueprints(&mut changed);
        self.robots(&mut changed);
        self.gravimeters();
        lap.mark("burn_meteors");
        let mut rigid = std::mem::take(&mut self.world.rigid);
        let (flying, balloons, mills, ships) = (&self.flying, &self.balloons, &self.mills, &self.ships);
        let stowed: HashSet<u32> = self.stowed.iter().map(|t| t.stack).collect();
        let aloft: Vec<_> = rigid.list.extract_if(.., |b| flying.iter().any(|f| f.0 == b.id) || balloons.iter().any(|f| f.body == b.id) || mills.iter().any(|m| m.body == b.id) || self.is_rocket(b.id) || ships.iter().any(|s| s.body == b.id) || self.is_yard(b.id) || stowed.contains(&b.id)).collect();
        for (b, _) in &changed {
            rigid.wake_near(&self.world, *b);
        }
        let was: Vec<u32> = rigid.list.iter().filter(|b| !b.asleep).map(|b| b.id).collect();
        // each player by each awake body near it, in the body's cells, as the tick began (`carry`)
        let near: Vec<(usize, u32, DVec3, DVec3)> = self
            .clients
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.spectator)
            .flat_map(|(i, c)| {
                let p = c.phys.pos;
                rigid.list.iter().filter(move |b| !b.asleep && b.shape.as_ref().is_some_and(|s| (b.pos - p).length() < s.radius + phys::HEIGHT + 1.0)).map(move |b| (i, b.id, b.to_local(p), b.rot.inverse() * c.phys.fwd))
            })
            .collect();
        lap.mark("r_wake");
        rigid.tick(&self.world);
        lap.mark("r_step");
        self.carry(&rigid, &near);
        // lava bombs cool as they fly, and one at rest still hot splashes (`bombs_step`), before debris settles
        self.bombs = self.bombs_step(&mut rigid);
        rigid.list.extend(aloft);
        self.sunk(&mut rigid);
        // a body that moved this tick: awake as it began, woken in it by a strike, or asleep on a deck under way
        let moving: Vec<u32> = rigid.list.iter().filter(|b| !b.asleep || was.contains(&b.id) || rigid.carried.contains(&b.id)).map(|b| b.id).collect();
        lap.mark("r_bombs");
        rigid.settle(&mut self.world, &mut changed);
        self.world.rigid = rigid;
        self.pieces_land(&mut changed);
        self.lifts(&mut changed);
        // (the Indigenti's street)
        self.mend_street(&mut changed);
        // the crops grow (simple farming, ADR 0285)
        lap.mark("rigid");
        self.grow(&mut changed);
        lap.mark("g_crops");
        // leaves no wood holds fall a few seconds on (leaf decay), before the falls: what hung from one drops
        self.note_leaves(&changed);
        lap.mark("g_note_leaves");
        self.drop_leaves(&mut changed);
        lap.mark("g_drop_leaves");
        // loose blocks wake where this tick's edits changed the world, then fall and slide (ADR 0079), through
        // a player too: `live` takes the breath of one buried to the eyes
        for (b, _) in &changed {
            self.falls.wake(&self.world, *b);
        }
        let mine = changed.len();
        lap.mark("g_wake");
        if self.falls.awake() > 0 {
            self.falls.step(&mut self.world, self.tick, &mut changed);
            self.rock_hits(&changed[mine..]);
        }
        // each move is two edits, the cell left then the cell come to (`Falls::step`). shortcut: a move across a
        // face's edge is the cell's dig and place, as the client drew it before the list; a fall when noticed
        for p in changed[mine..].as_chunks::<2>().0 {
            let ((from, _), (to, block)) = (p[0], p[1]);
            self.events.extend(if (from.body, from.face) == (to.body, to.face) {
                vec![Event::Fall { from, to, block }]
            } else {
                vec![Event::Edit { at: from, was: block, now: AIR, by: None }, Event::Edit { at: to, was: AIR, now: block, by: None }]
            });
        }
        // A torch a falling block took the cell of is knocked off first (ADR 0117), dropping where the block fell from;
        // a door's other half goes too (ADR 0215).
        for (from, cell, m) in std::mem::take(&mut self.falls.knocked) {
            if let Some(o) = engine::edit::partner(&self.world, cell, m) {
                let was = self.world.block(o);
                self.world.set_block(o, AIR);
                changed.push((o, AIR));
                self.events.push(Event::Edit { at: o, was, now: AIR, by: None });
            }
            self.knock_off(from, m);
        }
        // a hanging block (a torch, ADR 0117) that this tick's edits left with no floor or wall drops as itself
        for b in engine::fall::unheld(&self.world, &changed) {
            let m = self.world.block(b);
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
            self.events.push(Event::Edit { at: b, was: m, now: AIR, by: None });
            self.knock_off(b, m);
        }
        let formed = changed.len()..changed.len() + forming.len();
        // (as they are now: a block laid over nothing may have fallen since, and the last told of a cell stands)
        changed.extend(forming.into_iter().map(|(b, _)| (b, self.world.block(b))));
        lap.mark("falls");
        self.boilers(&mut changed);
        self.fabs(&mut changed);
        lap.mark("boilers");
        self.rails(&mut changed);
        lap.mark("rails");
        self.note_crops(&changed);
        // the machines put down, then the networks a second on: a lamp lit or put out is an edit of this tick
        self.note_power(&changed);
        self.alarms.changed(&changed);
        self.note_acid(&changed);
        self.note_placed();
        self.power(&mut changed);
        self.cooling();
        self.habitats();
        self.dry_rooms();
        self.drivers();
        self.tell_cables();
        self.tell_screens();
        self.factory();
        self.alarms();
        self.lights();
        self.launches();
        lap.mark("power");
        self.note_pipes(&changed);
        self.note_instruments(&changed);
        self.note_dials(&changed);
        self.read_dials(&mut changed);
        self.note_shafts(&changed);
        self.fit_funnels(&mut changed);
        self.note_chutes(&changed);
        self.note_space(&changed);
        self.note_ships(&changed);
        self.places_step();
        self.note_loaders(&changed);
        self.note_drones(&changed);
        self.note_rovers(&changed);
        self.note_avatars(&changed);
        self.drones();
        self.note_robots(&changed);
        self.avatars();
        self.call_back();
        self.note_elevators(&changed);
        self.overlays();
        lap.mark("note_machines");
        // the animals (ADR 0083): woken by the players on Terra, stepped as far as the players were
        let players = self.herd_players();
        let t = self.herds.clock;
        // a player's dig or place startles the animals near it (ADR 0269): one noise a cell, the first 8 a tick
        let mut noises: Vec<glam::DVec3> = Vec::new();
        for e in &self.events {
            if let Event::Edit { at, by: Some(_), .. } = e {
                let c = self.world.block_centre(*at);
                if at.body == 0 && noises.len() < 8 && !noises.iter().any(|n| (*n - c).length() < 2.0) {
                    noises.push(c);
                }
            }
        }
        for c in noises {
            self.herds.startle(&self.world, c, t);
        }
        // a spectator keeps the herds near it awake, but none of them sees it (ADR 0202)
        for c in self.clients.iter().filter(|c| c.spectator && self.world.frame_at(c.phys.pos) == 0) {
            self.herds.wake(&self.world, c.phys.pos, t);
        }
        // and the herds at a dev telescope's watch point (bugs/2026-11-29_15-30-09), so the herd seen there is live
        for w in self.clients.iter().filter_map(|c| c.watching()).filter(|w| self.world.frame_at(*w) == 0) {
            self.herds.wake(&self.world, w, t);
        }
        // a charging biter's bites (ADR 0211): `players` is `herd_players`'s order; only the living in survival, and none
        // whose game still loads (`falls_told`)
        let who: Vec<usize> = (0..self.clients.len()).filter(|&i| !self.clients[i].spectator && self.world.frame_at(self.clients[i].phys.pos) == 0).collect();
        let prey: Vec<bool> = who.iter().map(|&i| self.clients[i].falls_told && !self.clients[i].creative && self.clients[i].avatar.is_none() && self.clients[i].vitals.dead.is_none()).collect();
        let bites = self.herds.tick_with(&self.world, &players, &prey, t, steps as f64 * phys::DT);
        self.herds.shoved(&self.world, steps as f64 * phys::DT);
        for (k, kind, from) in bites {
            let (what, n) = (self.herds.kinds[kind as usize].name.clone(), self.herds.kinds[kind as usize].bite);
            let c = &mut self.clients[who[k]];
            if c.creative {
                continue;
            }
            // (not out of a seat or a bed)
            if c.seat.is_none() {
                phys::knock(&self.world, &mut c.phys, from, engine::herds::KNOCK);
            }
            let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
            if c.vitals.hurt(items::armoured(&c.slots, n, &mut c.kept), || format!("{name} was killed by a {what}")) {
                let line = c.vitals.dead.clone().unwrap_or_default();
                self.died(&line);
                self.say(line);
            }
        }
        self.people();
        self.send_animals(t);
        // the gas near the ground, and the air over lava it warms (ADR 0257)
        lap.mark("herds");
        self.gas_tick();
        lap.mark("gas");
        // what burnt this tick out of the body's whole air, and once a second its air at rest (ADR 0333)
        self.atmos_tick();
        // Stored lava warms the air and rock round it; frozen through, it is basalt (lava basics, draft), via edits.
        lap.mark("atmos");
        // a twentieth of the liquids' heat a tick (`cool_fluids_turn`), each node still stepped once a second by the
        // second's time (a scar's lava pool stepped whole once a second was a 40-75 ms hitch); the rest once a second
        {
            // a player's cells stay liquid this second, so freezing never buries one
            // shortcut: the cells over the feet's column only (a 0.6 m body can lean into the next one) and no
            // animals, until a body standing at a freezing edge is seen caught
            let world = &self.world;
            let taken: Vec<Block> = self.clients.iter().filter(|c| !c.spectator)
                .flat_map(|c| [0.2, 1.0, phys::HEIGHT - 0.1].map(|h| world.block_at(c.phys.pos + phys::up(world, c.phys.pos) * h)))
                .collect();
            // (asked of every live column: a set, not 150 compares each)
            let taken: engine::world::FxMap<Block, ()> = taken.into_iter().map(|b| (b, ())).collect();
            // the air water's phases go by: the live air grid's on the planet; the heat step runs by the world's clock
            // (a time warp of n runs n seconds of it a second)
            let force = self.force;
            let (world, weather) = (&mut self.world, &self.weather);
            let b0 = world.bodies[0].clone();
            let live = |c: engine::liquid::Col, z: f64| {
                let w = weather.as_ref().filter(|_| c.body() == 0)?;
                let d = b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
                Some(w.here(d, b0.layer_r(z) - b0.sea.map_or(b0.radius, |s| b0.layer_r(s))).temp as f64)
            };
            // and its humidity, what ice sublimates into (ADR 0249)
            let humid = |c: engine::liquid::Col, _z: f64| {
                let w = weather.as_ref().filter(|_| c.body() == 0)?;
                Some(w.humidity(b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5)) as f64)
            };
            for (b, was, m) in world.cool_fluids_turn(self.warp as f64, (self.tick % TICK_HZ as u64) as u32, TICK_HZ as u32, |b| taken.contains_key(&b), Some(&live), Some(&humid)) {
                changed.push((b, m));
                self.events.push(Event::Edit { at: b, was, now: m, by: None });
            }
            lap.mark("s_cool");
            // (a twentieth of the live columns a tick, `snow::turn`, each stepped once a second by the second's time: the
            // whole square of 50 players in one tick was a 36 ms hitch; whether it is due is asked at the second's start)
            let turn = (self.tick % TICK_HZ as u64) as u32;
            {
                // snow in eighths on the columns round the players (ADR 0189) by the same air and clock: the live
                // air's snowfall where it is under freezing at the column's height, from the air column's account; eight
                // eighths a block of snow through the edits; the ice and rock short of a block shown with it
                let feet: Vec<DVec3> = self.clients.iter().flat_map(|c| c.stands()).collect();
                // Where it cannot snow the second is passed over: nothing held, lent, owed or forced. Round each Terra
                // player, no snow lying and air over freezing by 2 C to spare (read at the square's corners and middle
                // 40 m over ground or feet, whichever higher; air cools 0.1 C a metre). Live columns are then made as
                // when a player walks into the cold, with the cell's lying snow (the review).
                world.snow.due = if turn > 0 { world.snow.due } else { self.snow_always || force.is_some() || !world.snow.bare() || weather.as_ref().is_some_and(|w| {
                    let reach = engine::snow::LIVE as f64 + 1.0;
                    feet.iter().filter(|p| world.frame_at(**p) == 0).any(|p| {
                        let (_, f, g) = world.grid_at(*p);
                        let (feet_r, sea_r) = ((*p - b0.centre).length(), b0.sea.map_or(b0.radius, |s| b0.layer_r(s)));
                        [(0.0, 0.0), (-reach, -reach), (reach, -reach), (-reach, reach), (reach, reach)].iter().any(|&(a, b)| {
                            let d = b0.dir(f, g.x + a, g.y + b);
                            w.lying(w.column(d)) > 0.0 || w.here(d, feet_r.max(b0.height(d)) - sea_r + 40.0).temp < 2.0
                        })
                    })
                }) };
                let snow_due = world.snow.due;
                lap.mark("s_snow_due");
                let near = if snow_due { engine::snow::near_turn(world, &feet, turn, TICK_HZ as u32) } else { Default::default() };
                lap.mark("s_near");
                let wet: std::collections::BTreeSet<Col> = near.iter().copied().filter(|&c| world.water.open_water(c)).collect();
                // a layer's floor cell a block of snow may be set in: empty air no player stands in (a plant, a torch or a
                // pair of feet keeps it at seven eighths)
                let room: std::collections::BTreeMap<(Col, i32), bool> = near
                    .iter()
                    .filter_map(|&c| {
                        let z = world.snow.cols.get(&c)?.floor;
                        let b = Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), z) };
                        (z != engine::snow::NOWHERE && world.block(b) == AIR && !taken.contains_key(&b)).then_some(((c, z), world.edit(b).is_none()))
                    })
                    .collect();
                let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
                let here = |c: Col, z: i32| {
                    let w = weather.as_ref().filter(|_| c.body() == 0 && !wet.contains(&c))?;
                    let d = b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
                    // none lies on ground that still glows
                    if b0.melt_stage(d).is_some_and(|s| s < 2) {
                        return None;
                    }
                    let cell = w.column(d);
                    // a forced weather (`/weather`, for filming) lays and melts the snow near the players too; the grid
                    // and the water's heat stay the air's own
                    let h = force.map_or(w.here(d, b0.layer_r(z as f64) - sea), |f| f.here(w.here(d, b0.layer_r(z as f64) - sea), w.view().theta[cell]));
                    let fall = if h.temp < 0.0 { h.rain.max(0.0) as f64 / 3600.0 * engine::snow::PER_MM } else { 0.0 };
                    Some(engine::snow::Here { cell: cell as u32, formula: w.lying(cell) as f64 * engine::snow::PER_MM, fall, has: w.has(cell), room: room.contains_key(&(c, z)), fresh: room.get(&(c, z)).copied().unwrap_or(false) })
                };
                let snow_air = |c: Col, z: f64| {
                    let t = live(c, z)?;
                    let (Some(ft), Some(w)) = (force.and_then(|f| f.temp), weather.as_ref()) else { return Some(t) };
                    let cell = w.column(b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5));
                    Some(t - w.view().theta[cell] as f64 + ft as f64)
                };
                lap.mark("s_room");
                for (b, was, m) in if snow_due { world.step_snow(self.warp as f64, &near, Some(&snow_air), &here, (turn, TICK_HZ as u32)) } else { Vec::new() } {
                    match m {
                        Some(m) => {
                            changed.push((b, m));
                            self.events.push(Event::Edit { at: b, was, now: m, by: None });
                        }
                        None => unset.push(b),
                    }
                }
                if turn == 0 {
                    world.show_frozen();
                }
                lap.mark("s_snow");
                // A column is sent when it passes an eighth: a snowfall sends a few a second, never the view (a column
                // may go twice a second: its step, and `show_frozen` at turn 0; none lost).
                let layers = world.snow.changes();
                if !layers.is_empty() {
                    for c in &self.clients {
                        c.link.send(ToClient::Layers(layers.clone()));
                    }
                }
                lap.mark("s_layers");
            }
            if self.tick.is_multiple_of(TICK_HZ as u64) {
                // lava meeting water boiled it off there (liquids.md step 4): its steam, by the events' path to the clients
                // and its steam into the near gas (ADR 0332), at its boil
                for (at, kind, units) in self.world.take_boils() {
                    self.events.push(Event::Boil { at, kind });
                    let rows = engine::fluids::FLUIDS.now();
                    let f = rows.get(kind);
                    let t = f.boil.as_ref().map_or(100.0, |b| b.at as f64) + 273.15;
                    self.gas_due.push((at, engine::gas::H2O, units as f64 / engine::liquid::U as f64 * f.density as f64, t));
                }
                // the volcanoes' chambers fill and erupt by the same clock (draft eruptions): their lava is poured in
                // the water's columns, which the step below runs and sends; the warning and the eruption are chat lines
                // and each second a conduit is open its `Event::Erupt` at the crater's lake: the clients' ash, glow and rumble
                let stages = self.world.erupt(self.warp as f64);
                self.tell_volcanoes(&stages);
                let b = &self.world.bodies[0];
                for (k, c) in b.craters().iter().enumerate() {
                    if let (Some(l), Some((_, true))) = (c.lake, self.world.water.chambers.get(k)) {
                        self.events.push(Event::Erupt { at: Block { body: 0, face: c.face, pos: glam::IVec3::new(c.at.0.floor() as i32, c.at.1.floor() as i32, l) } });
                    }
                }
                // Throws lava bombs (`World::bombs`): bodies flying by planet gravity, only while the home is loaded.
                let open: Vec<usize> = self.world.water.chambers.iter().enumerate().filter(|(_, c)| c.1 && self.world.loaded(0)).map(|(k, _)| k).collect();
                for k in open {
                    // (the world's clock, the same after a save: the session's tick starts at 0 again)
                    let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.tick0.wrapping_add(self.tick);
                    for t in self.world.bombs(k, seed).into_iter().take(crate::commands::MAX_BOMBS.saturating_sub(self.bombs)) {
                        self.throw_body(&t);
                        self.bombs += 1;
                    }
                }
            }
        }
        lap.mark("s_erupt");
        // Water finds the new gaps of every column an edit changed, then flows: as many steps as physics took, fewer
        // over WATER_BUDGET. Rock a crater lays on a dry column opens no gap (most of its blanket is passed, ADR 0338);
        // rock laid in the sea's water must be, or water reads in it.
        let ground = self.world.ground();
        let wet = |k: usize, (b, m): &(Block, u16)| {
            use engine::liquid::Ground;
            let c = World::col(*b);
            !formed.contains(&k) || !BLOCKS.solid(*m) || self.world.water.is_stored(c) || {
                let (lo, hi) = ground.generated(c);
                lo < hi || !ground.generated_other(c).is_empty()
            }
        };
        let mut cols: Vec<Block> = changed.iter().enumerate().filter(|(k, e)| wet(*k, e)).map(|(_, (b, _))| Block { pos: glam::IVec3::new(b.pos.x, b.pos.y, 0), ..*b }).collect();
        drop(ground);
        cols.sort_unstable_by_key(|b| (b.body, b.face, b.pos.x, b.pos.y));
        cols.dedup();
        for b in cols {
            self.world.regap(b);
        }
        // the near gas: a cell built into gives its air back, the faces beside an edit shut or open (bug hunt S10)
        let places: Vec<_> = changed.iter().map(|(b, _)| (World::col(*b), b.pos.z)).collect();
        self.gas.edited_all(&self.world.ground(), &places);
        lap.mark("c_regap");
        // an ice block placed, or one an edit beside it laid open, is followed from now on (water's phases)
        // (not round a crater's edits: shortcut, ice its blast laid open is not followed)
        for (k, (b, _)) in changed.iter().enumerate() {
            if !formed.contains(&k) {
                self.world.watch_ice_near(*b);
            }
        }
        lap.mark("c_ice");
        // a live column's snow finds its floor again after an edit; a packed block of snow taken away soaks in
        let snow = BLOCKS.id("snow");
        for &(b, m) in &changed {
            self.world.snow.touch(World::col(b));
            // a block of snow over a plant dug: the snow goes, the plant is back (the cell generation's again)
            if m != snow && self.world.snow.unpacked(World::col(b), b.pos.z) == Some(true) && m == AIR {
                self.world.put_edit(b, None);
                self.world.regap(b);
                unset.push(b);
            }
        }
        for &b in &unset {
            self.world.snow.touch(World::col(b));
            self.resettle(Block { pos: b.pos + glam::IVec3::Z, ..b });
        }
        lap.mark("c_snow");
        // piles over a dug cell fall, a pile in a placed one rises (ADR 0074); then every player picks up
        for (b, m) in &changed {
            self.resettle(Block { pos: b.pos + glam::IVec3::Z * !BLOCKS.solid(*m) as i32, ..*b });
        }
        // the furnaces burn and work; one dug lays what it held (ADR 0141)
        lap.mark("changed");
        // the shafts turn (the first machines): each crusher's drive for its furnace step
        self.pumps();
        lap.mark("pumps");
        // the pipes' water, stepped as often as the water's (ADR 0418)
        self.pipes(steps);
        lap.mark("pipes");
        self.shafts();
        lap.mark("shafts");
        self.works_aboard();
        self.furnaces();
        lap.mark("furnaces");
        self.carts();
        lap.mark("carts");
        // the chests: one broken lays what it held; an open window told what changed (lane C)
        self.chests();
        self.sweep_labels();
        // the chutes pass items down between chests and furnaces
        self.chutes();
        self.bucket_elevators();
        self.conveyors();
        self.fuel_loaders();
        self.show_silos();
        self.elevators();
        self.rockets_in();
        lap.mark("chests_chutes");
        // a sleeping body whose water came or went wakes to float or fall (ADR 0341)
        if self.tick.is_multiple_of(TICK_HZ as u64) {
            let mut rigid = std::mem::take(&mut self.world.rigid);
            rigid.wake_wet(&self.world);
            rigid.wake_blown(&self.world);
            self.world.rigid = rigid;
        }
        self.pick_up();
        // lakes that spill over a drop near a player are stored, so their falls run (ADR 0236 stage 1)
        if self.tick0.wrapping_add(self.tick).is_multiple_of(2 * TICK_HZ as u64) && !self.still_water {
            let at: Vec<DVec3> = self.clients.iter().flat_map(|c| c.stands()).collect();
            self.world.store_falls(&at);
        }
        lap.mark("pick_up_store_falls");
        if !self.still_water {
            self.world.work_falls(engine::world::FALL_WORK);
        }
        lap.mark("work_falls");
        let can = (WATER_BUDGET / self.world.water.awake().max(1)) as u32;
        // (a still view's water lies as it was: `still_water`)
        let wsteps = if self.still_water { 0 } else if can == 0 && self.tick.is_multiple_of(4) { 1 } else { steps.min(can) };
        self.water_skipped += if self.still_water { 0 } else { (steps - wsteps) as u64 };
        let at: Vec<DVec3> = self.clients.iter().flat_map(|c| c.stands()).collect();
        for _ in 0..wsteps {
            if self.water_cap == usize::MAX && self.sim_reach == f64::INFINITY {
                self.world.step_water();
            } else {
                self.world.step_water_near(&at, self.sim_reach, self.water_cap);
            }
        }
        // what happened, before the edits that show it
        lap.mark("water");
        self.plan_losses();
        self.tell_robots();
        self.count_tallies();
        self.tell_away();
        let events = std::mem::take(&mut self.events);
        self.send_events(&events);
        lap.mark("send_events");
        // the falls' moves in messages of their own, so no move's two edits are split between two
        for part in changed[..mine].chunks(EDITS_PART).chain(changed[mine..].chunks(EDITS_PART)) {
            for c in &self.clients {
                c.link.send(ToClient::Edits(part.to_vec()));
            }
        }
        for part in unset.chunks(EDITS_PART) {
            for c in &self.clients {
                c.link.send(ToClient::Unedit(part.to_vec()));
            }
        }
        lap.mark("send_edits");
        self.send_rigid(&moving);
        lap.mark("send_rigid");
        self.land_pours();
        let cols: Vec<Col> = self.world.water.take_changes().into_iter().map(|w| w.0).collect();
        // a flame the water reached (a torch, ADR 0117) pops off as itself, in a message of its own
        // shortcut: every placed model is looked at when any water moved, and once a second; by the changed
        // columns if torches are many
        if !cols.is_empty() || self.tick.is_multiple_of(TICK_HZ as u64) {
            let wet: Vec<(Block, u16)> = self.world.models.iter().filter(|(b, id)| BLOCKS.get(**id).is_some_and(|d| d.flame) && self.world.water_surface(self.world.block_centre(**b)).is_some()).map(|(b, id)| (*b, *id)).collect();
            for &(b, m) in &wet {
                self.world.set_block(b, AIR);
                self.knock_off(b, m);
            }
            if !wet.is_empty() {
                self.send_events(&wet.iter().map(|&(at, was)| Event::Edit { at, was, now: AIR, by: None }).collect::<Vec<_>>());
                let gone: Vec<(Block, u16)> = wet.iter().map(|w| (w.0, AIR)).collect();
                for c in &self.clients {
                    c.link.send(ToClient::Edits(gone.clone()));
                }
            }
        }
        self.water_changed(&cols);
        self.send_water();
        lap.mark("send_water");
        self.build_far();
        lap.mark("build_far");
        // a still view holds its sea too: the rest state's spin-up lands after as many ticks as a load took
        if !self.still_water {
            self.land_waves();
            if self.tick.is_multiple_of(WAVE_TICKS) {
                self.step_waves();
            }
        }
        if self.tick.is_multiple_of(TICK_HZ as u64 / 4) {
            for c in self.clients.iter_mut().filter(|c| c.creative || c.spectator) {
                sightsee(c, &self.world);
            }
        }
        if !self.still_water {
            self.waves_round();
        }
        lap.mark("waves");
        if self.tick.is_multiple_of(FAR_TICKS) {
            self.send_far();
        }
        lap.mark("send_far");
        if !self.taken_changed.is_empty() {
            let taken = std::mem::take(&mut self.taken_changed);
            for c in &self.clients {
                c.link.send(ToClient::Taken(taken.clone()));
            }
        }
        if !self.piles_changed.is_empty() {
            let mut cells = std::mem::take(&mut self.piles_changed);
            cells.sort_unstable_by_key(|b| key(*b));
            cells.dedup();
            let piles: Vec<(Block, Vec<Slot>)> = cells.into_iter().map(|b| (b, self.piles.get(&key(b)).map(|p| p.slots.clone()).or_else(|| self.shown(b).filter(|s| s.iter().any(Option::is_some))).unwrap_or_default())).collect();
            for c in &self.clients {
                c.link.send(ToClient::Piles(piles.clone()));
            }
        }
        lap.mark("send_piles");
        // Solar storms (`radiation::storm`): a phase change is told to each player whose sky lets one through.
        let storm = radiation::storm(self.seed, self.world.time);
        let (phase, told) = match storm {
            radiation::Storm::Calm => (0, None),
            radiation::Storm::Warn(s) => (1, Some((false, s.ceil() as u32))),
            radiation::Storm::On(s) => (2, Some((true, s.ceil() as u32))),
        };
        // (a server started or loaded in a phase does not say it: it was said when it began)
        let changed = self.storm_phase.is_some_and(|was| was != phase);
        self.storm_phase = Some(phase);
        // Dust storms (`duststorm`): the same, told to each player on their body
        let dust: Vec<Option<Notice>> = (0..self.world.bodies.len())
            .map(|b| {
                use engine::duststorm::Storm;
                let now = match engine::duststorm::at(&self.world, b, self.world.time) {
                    Storm::Calm => 0,
                    Storm::Warn(s) => 1 + (s.ceil() as u32).max(1),
                    Storm::On { .. } => 1,
                };
                let was = self.dust_phase.insert(b, now.min(2))?;
                let name = &self.world.bodies[b].name;
                (was != now.min(2)).then(|| match now {
                    0 => Notice::new(Tone::Good, "dust", format!("{name}'s dust storm is over"), ""),
                    1 => Notice::new(Tone::Care, "dust", "The dust storm is here", "Machines without a roof stand still, and so do solar panels"),
                    s => Notice::new(Tone::Care, "dust", format!("Dust storm in {} s", s - 1), "Get under a roof. Machines need one too, or they jam"),
                })
            })
            .collect();
        for c in &self.clients {
            if let Some(line) = dust.get(self.world.near(c.phys.pos)).and_then(Option::as_ref) {
                c.tell(line.clone());
            }
        }
        let hour = engine::sky::DAY / 24.0;
        let (mut t_rad, mut t_march, mut t_felt_of) = (0f32, 0f32, 0f32);
        // (the reactors at work, [draft]: a fire that needs no air)
        let reactors: Vec<Block> = self.furnaces.iter().filter(|(k, f)| f.burning() && engine::recipes::RECIPES.furnace(self.world.block(unkey(**k))).is_some_and(|d| !d.breathes(&engine::recipes::RECIPES))).map(|(k, _)| unkey(*k)).collect();
        self.share_pages();
        for (i, c) in self.clients.iter_mut().enumerate() {
            // radiation (`radiation`): the shares through the blocks over the eye and through the body's air and field
            // once a second, the players spread over it; the rate every tick (a storm bites at once)
            if c.spectator || c.creative || c.avatar.is_some() || c.vitals.dead.is_some() {
                c.rad_rate = 0.0;
                // the HUD told once that no dose comes now (bug hunt S13), not left on the last survival numbers
                let shown = ((c.dose.msv * 10.0).round() as u32, 0, None);
                if c.sent_rad.is_some_and(|s| s != shown) {
                    c.sent_rad = Some(shown);
                    c.link.send(ToClient::Radiation { dose: c.dose.msv as f32, rate: 0.0, storm: None });
                }
            } else {
                if (self.tick + i as u64).is_multiple_of(TICK_HZ as u64) {
                    let _t = Tally(std::time::Instant::now(), &mut t_rad);
                    let up = phys::up(&self.world, c.phys.pos);
                    let eye = c.phys.pos + up * phys::EYE;
                    let at = self.world.block_at(eye);
                    let col = World::col(at);
                    let mut g = self.world.ground();
                    g.air = Some(engine::world::Air { sky: &self.world.sky, t: self.world.time, temp: None, humid: None });
                    // the air's column over the eye, g/cm2: its pressure at rest over the pull (a room's own air is no shield)
                    let air = engine::liquid::Ground::air(&g, col, at.pos.z as f64 + 0.5).1 / engine::liquid::Ground::g(&g, col.body()).max(1e-3) / 10.0;
                    c.shade = radiation::shade(&self.world, eye, up);
                    c.glow = reactors.iter().map(|b| radiation::reactor(&self.world, eye, *b)).sum();
                    let was = c.sky[1] > 0.01;
                    let on = self.world.near(eye);
                    c.sky = radiation::sky(air, self.world.field(on));
                    // (a storm bites harder on a world near the sun)
                    c.sky[1] *= radiation::near_sun(&self.world, on);
                    c.belt = radiation::belts(&self.world, eye);
                    // (in a ship in flight what it weighs shields, and out between bodies nothing else does: `dangers`)
                    let hull = crate::dangers::aboard(&self.ships, &self.world, eye);
                    c.in_hull = hull.is_some();
                    if let Some((left, out)) = hull {
                        c.shade = if out { left } else { [c.shade[0] * left[0], c.shade[1] * left[1]] };
                        c.sky = if out { [1.0, engine::dangers::DANGERS.storm.space] } else { c.sky };
                    }
                    // (come out to where the storm bites, it is told anew)
                    if let Some((on, secs)) = told.filter(|_| !was && c.sky[1] > 0.01 && !changed) {
                        c.tell(solar(on, c.in_hull, secs));
                    }
                }
                let worn = items::suit_worn(&c.slots).map_or(0.0, |(_, s)| s.shield);
                c.rad_rate = radiation::rate([c.shade[0] * c.sky[0], c.shade[1] * c.sky[1]], phase == 2, c.belt, worn);
                // (told once on the way in, by what the open would give; again only after leaving them)
                let open = c.belt * c.sky[1] * engine::sky::DAY;
                if open > BELT_TOLD && !c.in_belt {
                    c.tell(Notice::new(Tone::Bad, "belts", "Deadly radiation here", "Dig 2 m under rock or ice, or wear a belt suit"));
                }
                c.in_belt = open > if c.in_belt { 0.5 * BELT_TOLD } else { BELT_TOLD };
                if c.aired && !c.in_hull {
                    c.rad_rate = 0.0;
                }
                c.rad_rate += c.glow;
                let storm = told.filter(|_| c.sky[1] > 0.01);
                if changed && c.sky[1] > 0.01 {
                    c.tell(match told {
                        Some((on, secs)) => solar(on, c.in_hull, secs),
                        None => Notice::new(Tone::Good, "storm", "The solar storm is over", ""),
                    });
                }
                let shown = ((c.dose.msv * 10.0).round() as u32, (c.rad_rate * hour * 10.0).round() as u32, storm);
                // about once a second while it changes (the players spread over it), at once on a change of phase
                let due = changed || (self.tick + i as u64).is_multiple_of(TICK_HZ as u64) || c.sent_rad.is_none();
                if due && c.sent_rad != Some(shown) {
                    c.sent_rad = Some(shown);
                    c.link.send(ToClient::Radiation { dose: c.dose.msv as f32, rate: (c.rad_rate * hour) as f32, storm });
                }
            }
            // the felt temperature at the body's middle (ADR 0296, 0471): a set of rays begun every AIR_EVERY ticks, the players
            // spread over them, and marched a few a tick from where the eye is then, as the client does (a whole set
            // in one tick was a spike), worked out when its last ray is in, with the live air's temperature there on
            // Terra (a spectator's body is not out there: it comes back at 37; the dead and creative need none)
            if c.spectator {
                (c.core, c.felt, c.rays) = (vitals::Core::default(), None, Default::default());
            } else if !c.creative && c.avatar.is_none() && c.vitals.dead.is_none() && (c.rays.done > 0 || (self.tick + i as u64).is_multiple_of(engine::net::AIR_EVERY)) {
                let t0 = std::time::Instant::now();
                let eye = c.phys.pos + phys::up(&self.world, c.phys.pos) * engine::world::FELT_AT;
                self.world.march(eye, &mut c.rays, FELT_PROBES);
                let t1 = std::time::Instant::now();
                if c.rays.done >= engine::world::RAYS {
                    c.felt = Some(self.world.felt_of(eye, felt_live(&self.world, skies::Skies { home: self.weather.as_ref(), others: &self.airs }, c.phys.pos), &c.rays).temp);
                    c.rays = Default::default();
                }
                (t_march, t_felt_of) = (t_march + (t1 - t0).as_secs_f32() * 1000.0, t_felt_of + t1.elapsed().as_secs_f32() * 1000.0);
            }
            if !c.spectator && !c.creative && c.vitals.dead.is_none() && (self.tick + i as u64).is_multiple_of(engine::net::AIR_EVERY) {
                let eye = c.phys.pos + phys::up(&self.world, c.phys.pos) * phys::EYE;
                // Ice carried in the sun of an airless body (Luna's water) goes to vapour: a block on a stack's face
                // sublimates at the energy balance (`phases::carried_sublimation`), booked out of the items.
                let ice = BLOCKS.id("ice");
                if items::count(&c.slots, ice) > 0 && self.world.bodies.get(self.world.frame_at(c.phys.pos)).is_some_and(|b| !b.air) {
                    use engine::liquid::Ground;
                    let suns = self.world.suns();
                    let at = self.world.block_at(eye);
                    let col = World::col(at);
                    let mut g = self.world.ground();
                    (g.suns, g.air) = (&suns, Some(engine::world::Air { sky: &self.world.sky, t: self.world.time, temp: None, humid: None }));
                    let sun = g.sun(col, at.pos.z);
                    if sun > 0.0 {
                        let ph = engine::liquid::phases::Phases::water();
                        c.sublimed += engine::liquid::phases::carried_sublimation(&ph, sun, g.air(col, at.pos.z as f64 + 0.5).0) * (engine::net::AIR_EVERY as f64 / TICK_HZ);
                        let u = engine::liquid::U as f64;
                        while c.sublimed >= u && items::take(&mut c.slots, ice, 1) {
                            c.sublimed -= u;
                            c.inv_dirty = true;
                            *self.item_made.entry(ice).or_default() -= 1;
                            *self.matter_out.entry("sublimed").or_default() += engine::recipes::mass(ice);
                        }
                    }
                }
            }
            for (seq, ok) in c.done.drain(..) {
                c.link.send(ToClient::Done { seq, ok });
            }
            if c.bin_told != Some(c.bin) {
                c.bin_told = Some(c.bin);
                c.link.send(ToClient::Bin(c.bin));
            }
            if std::mem::take(&mut c.inv_dirty) {
                c.link.send(ToClient::Inventory { creative: c.creative, slots: c.slots.clone(), water: c.water });
                // the journal's ticks (ADR 0405): an entry about a thing a survival ape holds is done (a creative
                // ape's slots are a builder's; what it still holds back in survival counts, as a /give does)
                if !c.creative && !c.spectator {
                    for s in c.slots.iter().flatten() {
                        engine::journal::JOURNAL.had(&mut c.journal, s.item);
                    }
                    engine::journal::share(&mut self.pages, &c.journal);
                }
            }
            // and one that sends an ape somewhere, once it is there (once a second)
            if self.tick.is_multiple_of(TICK_HZ as u64) && !c.creative && !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none() {
                if let Some(p) = engine::journal::places(&self.world, c.phys.pos) {
                    engine::journal::JOURNAL.been(&mut c.journal, p);
                    engine::journal::share(&mut self.pages, &c.journal);
                }
            }
            if self.weather.is_some() && self.tick.is_multiple_of(engine::net::AIR_EVERY) {
                // (a camera drone's pilot sees the weather where the drone is)
                let p = c.drone.map_or(c.phys.pos, |d| d.pos);
                let at = self.world.frame_at(p);
                let rel = self.world.bodies.get(at).map_or(DVec3::ZERO, |b| p - b.centre);
                let live = skies::Skies { home: self.weather.as_ref(), others: &self.airs }.of(at).filter(|_| rel.length() > 0.0);
                if let Some(w) = live {
                    let b = &self.world.bodies[at];
                    let d = rel.normalize();
                    let fog = if at == 0 { morning_fog(&self.world, w, d) } else { 0.0 };
                    let h = engine::weather::Here { fog, ..w.here(d, b.over_sea(p).unwrap_or(0.0)) };
                    c.link.send(ToClient::Air(Some(self.force.filter(|_| at == 0).map_or(h, |f| f.here(h, w.view().theta[w.column(d)])))));
                } else {
                    // a body without live air: no wind there, not the planet's last
                    c.link.send(ToClient::Air(None));
                }
            }
            let shown = (c.vitals.shown(), c.breath.shown(), c.vitals.dead.is_some(), c.core.shown());
            if c.sent != Some(shown) {
                c.sent = Some(shown);
                c.link.send(ToClient::Vitals { health: shown.0 .0, hunger: shown.0 .1, breath: shown.1, dead: c.vitals.dead.clone(), core: shown.3 });
            }
            // the death mark goes with its stacks (needs.md, ADR 0341): once a second the cells its death's loose
            // stacks are in (and any old pile it was on), gone when they are all taken
            if self.tick.is_multiple_of(TICK_HZ as u64) && !c.marks.death.is_empty() {
                let m = super::piles::mark_of(&c.player.name);
                c.marks.death.retain(|d| self.piles.contains_key(&key(*d)));
                c.marks.extend_death(self.world.rigid.list.iter().filter(|b| b.loose.is_some_and(|l| l.mark == m)).map(|b| self.world.block_at(b.pos)));
            }
            let now = (c.marks.death.first().copied(), c.marks.home);
            if c.sent_marks != now {
                c.sent_marks = now;
                c.link.send(ToClient::Marks { death: now.0, home: now.1 });
            }
            // seated or standing (ADR 0216): its client steps as `phys::sit` while it sits
            if c.sent_seat != c.seat {
                c.sent_seat = c.seat;
                c.link.send(ToClient::Seat(c.seat.map(|(s, t)| (s.to_array(), t.to_array()))));
            }
            // Its upgrades, once it has its name (`boosts`)
            if !c.player.name.is_empty() && c.boosts.is_none() {
                let b = self.boosts.get(&c.player.name).copied().unwrap_or_default();
                c.boosts = Some(b);
                c.link.send(ToClient::Boosts(b));
            }
            // Journal done entries (ADR 0405) once it has its name: all first, then each as done, even none, so a
            // save's ticks read apart from news ([draft] age-over pop-up); then nothing done, nothing sent.
            if !c.player.name.is_empty() && (c.told.is_none() || c.told.as_ref() != Some(&self.pages)) {
                let was = c.told.replace(self.pages.clone());
                let changed = engine::journal::JOURNAL.entries.iter().zip(&self.pages).enumerate().filter(|(k, (_, s))| was.as_ref().map_or(**s != engine::journal::State::Unknown, |w| w[*k] != **s));
                let changed: Vec<_> = changed.map(|(_, (e, s))| (e.name.clone(), *s)).collect();
                if !changed.is_empty() || was.is_none() {
                    c.link.send(ToClient::Journal(changed));
                }
            }
        }
        // Clients count the list; each one's position comes in its `You` every tick, the others' once a second for the
        // globe map (ADR 0077). With what each holds (ADR 0117: a held torch lights the world, sent at once) and wears
        // (ADR 0300, sent at once).
        let holds = |c: &Client| (c.slots.get(c.hand as usize).copied().flatten().map_or(AIR, |s| s.item), items::seen_worn(&c.slots), c.slots.get(items::OFFHAND).copied().flatten().map_or(0, |s| s.item));
        if roster || self.tick.is_multiple_of(TICK_HZ as u64) || self.clients.iter().any(|c| c.sent_hand != holds(c)) {
            for c in &mut self.clients {
                c.sent_hand = holds(c);
            }
            let players: Vec<(bool, Player)> = self.clients.iter().map(|c| (c.spectator, self.sleeper(c).unwrap_or_else(|| Player { hand: c.sent_hand.0, wear: c.sent_hand.1, off: c.sent_hand.2, ..c.player.clone() }))).collect();
            for c in &self.clients {
                // a spectator is sent to itself only (ADR 0202)
                c.link.send(ToClient::Players(players.iter().filter(|(ghost, p)| !ghost || p.id == c.player.id).map(|p| p.1.clone()).collect()));
            }
        }
        // every connected player's look (ADR 0212), when one joined or changed; a spectator's to itself only
        if std::mem::take(&mut self.looks_due) && !self.looks.is_empty() {
            let worn: Vec<(bool, u32, &String)> = self.clients.iter().filter_map(|c| Some((c.spectator, c.player.id, self.worn.get(&c.player.name)?))).collect();
            for c in &self.clients {
                c.link.send(ToClient::Looks(worn.iter().filter(|(ghost, id, _)| !ghost || *id == c.player.id).map(|(_, id, l)| (*id, (*l).clone())).collect()));
            }
        }
        lap.mark("clients_rad_felt");
        // (radiation's once a second, the felt rays' march and the felt temperature apart, out of it)
        if let Some(p) = lap.parts.last_mut() {
            p.1 -= t_rad + t_march + t_felt_of;
        }
        lap.parts.extend([("c_rad", t_rad), ("c_march", t_march), ("c_felt_of", t_felt_of)]);
        self.send_near();
        lap.mark("send_near");
        self.tick += 1;
        if let Some((path, every)) = &self.autosave {
            // (Not while the air job is out on a server that does not wait: the first tick it is back, by saves.)
            self.save_owed |= self.tick.is_multiple_of(*every);
            if self.save_owed && !(self.air_ready && self.weather.as_ref().is_some_and(|w| w.busy())) {
                self.save_owed = false;
                // the snapshot is taken here, between ticks; serialising and writing are a thread's
                // (the last save's thread joined first: a failed one makes this one write every region)
                let path = path.clone();
                self.join_save();
                let (s, herds) = (self.snapshot_regions(&path), self.beside());
                self.saving = Some(std::thread::spawn(move || {
                    let r = Server::write_cuts(&herds, &path).and_then(|_| s.write(&path)).and_then(|_| Server::write_herds(&herds, &path));
                    if let Err(e) = &r {
                        eprintln!("[technoape-server] save failed: {e}");
                    }
                    r.is_ok()
                }));
            }
        }
        lap.mark("autosave");
        if self.rec.is_some() {
            if self.tick.is_multiple_of(CHECK_EVERY) {
                let ev = Ev::Check { tick: self.tick, hash: self.hash() };
                self.log(ev);
            }
            // every tick reaches the file, so a crash (panic = abort) loses at most the tick it happened in
            if let Err(e) = self.rec.as_mut().unwrap().flush() {
                eprintln!("[technoape-server] recording stopped: {e}");
                self.rec = None;
            }
        }
        lap.mark("record");
        self.lap_done(lap);
    }

    /// Every `NEAR_EVERY` ticks each client gets nearby players within `SEE` (ADR 0212), no spectators.
    pub(super) fn send_near(&self) {
        if !self.tick.is_multiple_of(engine::net::NEAR_EVERY) {
            return;
        }
        let world = &self.world;
        let movers: Vec<(DVec3, engine::net::Mover)> = self
            .clients
            .iter()
            .filter(|c| !c.spectator)
            .map(|c| {
                use engine::net::{gesture, Mover};
                // (one who works through a player drone is seen where their body stands)
                if let Some(b) = self.sleeper(c) {
                    let p = DVec3::from_array(b.pos);
                    return (p, Mover { gesture: 0, id: b.id, pos: b.pos, fwd: b.fwd, pitch: 0.0, state: Mover::GROUND, swing: 0, hurt: 0 });
                }
                let p = &c.phys;
                let up = phys::up(world, p.pos);
                let bit = |on: bool, b: u8| if on { b } else { 0 };
                let wet = world.fluid_surface(p.pos + up * (engine::phys::HEIGHT * 0.5)).is_some();
                let state = bit(p.on_ground, Mover::GROUND)
                    | bit(c.last.fly > 0.0, Mover::FLYING)
                    | bit(wet, Mover::SWIMMING)
                    | bit(c.last.sprint, Mover::SPRINT)
                    | bit(c.hold.shape().is_some(), Mover::DIGGING)
                    | bit(p.on_ground && !wet && phys::crouches(&c.last, 0.0), Mover::CROUCH);
                // (one that walks, jumps, swims, falls or has a seat does not sit on the ground, whatever its client says; the dead do nothing)
                let still = p.on_ground && !wet && c.seat.is_none() && c.last.mv == [0.0; 2] && !c.last.jump && !c.last.down && c.last.fly == 0.0;
                let gesture = if c.vitals.dead.is_some() { 0 } else { c.gesture & if still { gesture::ALL } else { !gesture::SIT } };
                (p.pos, Mover { gesture, id: c.player.id, pos: p.pos.to_array(), fwd: p.fwd.as_vec3().to_array(), pitch: c.player.pitch, state, swing: c.swing, hurt: engine::net::hurt_share(engine::vitals::MAX - c.vitals.health.min(engine::vitals::MAX), engine::vitals::MAX) })
            })
            .collect();
        for c in &self.clients {
            let near: Vec<engine::net::Mover> = movers.iter().filter(|(p, m)| m.id != c.player.id && c.near(*p, engine::net::SEE)).map(|m| m.1).collect();
            if !near.is_empty() {
                c.link.send(ToClient::Near(near));
            }
        }
    }

    /// The players the herds wake and flee from (ADR 0083): feet and motion of those on Terra, a spectator not one.
    pub(super) fn herd_players(&self) -> Vec<(DVec3, DVec3)> {
        // (no wild herds in the Indigenti's city)
        if self.in_city() {
            return Vec::new();
        }
        self.clients.iter().filter(|c| !c.spectator && self.world.frame_at(c.phys.pos) == 0).map(|c| (c.phys.pos, c.phys.vel)).collect()
    }

    /// Each client gets, in parts of at most `EDITS_PART`, the events it can perceive (ADR 0149): every `Edit`, `Fall`,
    /// `Erupt`, `Meteor` or `Impact` within `events::ERUPT_SEEN`, the rest within `events::PERCEIVE` of it, and its
    /// own. A cave-in 300 m off plays before the list.
    pub(super) fn send_events(&self, events: &[Event]) {
        if events.is_empty() {
            return;
        }
        for c in &self.clients {
            let near = |p: DVec3| c.near(p, engine::events::PERCEIVE);
            let sees = |e: &Event| match e {
                Event::Edit { .. } | Event::Fall { .. } => true,
                // a meteorite's fireball and its impact are seen as far (bugs/2026-11-29_15-27-54)
                Event::Erupt { at } | Event::Meteor { at, .. } | Event::Meteoroid { at, .. } | Event::Impact { at, .. } | Event::Strike { at, .. } | Event::Crash { at, .. } | Event::Shot { at, .. } => c.near(self.world.block_centre(*at), engine::events::ERUPT_SEEN),
                Event::Aboard { ship, .. } => self.world.rigid.get(*ship).is_some_and(|b| c.near(b.pos, engine::events::ERUPT_SEEN)),
                _ if e.by() == Some(c.player.id) => true,
                _ => match e.cell() {
                    Some(b) => near(self.world.block_centre(b)),
                    None => e.by().and_then(|id| self.clients.iter().find(|o| o.player.id == id)).is_some_and(|o| near(o.phys.pos)),
                },
            };
            let v: Vec<Event> = events.iter().filter(|e| sees(e)).cloned().collect();
            for part in v.chunks(EDITS_PART) {
                c.link.send(ToClient::Events(part.to_vec()));
            }
        }
    }

    /// Client `i` leaves (link closed, or ghost taken over): its dig and grid end; a named player is kept in `absent`,
    /// an unnamed one's things laid where it stood. Bodies' news to every client (ADR 0226): those made since last tick
    /// whole, poses of those awake as the tick began (one asleep sends where it stopped), ids of those gone.
    fn send_rigid(&mut self, moving: &[u32]) {
        let cells: Vec<(u32, [i32; 3], u16)> = self.world.rigid.take_cells().into_iter().map(|(id, c, m)| (id, c.to_array(), m)).collect();
        if !cells.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Cells(cells.clone()));
            }
        }
        let (born, gone) = self.world.rigid.take_news();
        let full: Vec<engine::rigid::Rigid> = born.iter().filter_map(|id| self.world.rigid.get(*id).cloned()).collect();
        let poses: Vec<(u32, [f64; 3], [f64; 4])> = moving
            .iter()
            .filter(|id| !born.contains(id))
            .filter_map(|id| self.world.rigid.get(*id))
            .map(|b| (b.id, b.pos.to_array(), b.rot.to_array()))
            .collect();
        if full.is_empty() && poses.is_empty() && gone.is_empty() {
            return;
        }
        let loose = full.iter().filter_map(|b| Some((b.id, b.loose?))).collect();
        let m = ToClient::Rigid { full, poses, gone, loose };
        for c in &self.clients {
            c.link.send(m.clone());
        }
    }

    /// Once a second: what sank out of sight in a gas planet's air is gone, and whoever's last things were in it is told.
    fn sunk(&mut self, rigid: &mut engine::rigid::Bodies) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let w = &self.world;
        let gone: Vec<(u32, engine::rigid::Loose, u16)> = rigid
            .list
            .iter()
            .filter_map(|b| Some((b, b.loose?, w.deep_at(b.pos)?)))
            // (half way to its floor on a small giant)
            .filter(|(_, _, a)| a.over < -engine::deep::LOST_M.min(0.5 * (w.bodies[a.body].radius - w.gas_floor(a.body))))
            .map(|(b, l, a)| (b.id, l, a.body as u16))
            .collect();
        let mut told: Vec<u64> = Vec::new();
        for (id, engine::rigid::Loose { stack, mark, .. }, body) in gone {
            rigid.remove(id);
            *self.item_made.entry(stack.item).or_default() -= stack.n as i64;
            *self.matter_out.entry("sank").or_default() += engine::recipes::mass(stack.item) * stack.n as f64;
            if mark != 0 && !told.contains(&mark) {
                told.push(mark);
                if let Some(c) = self.clients.iter().find(|c| super::piles::mark_of(&c.player.name) == mark) {
                    c.tell(Notice::new(Tone::Bad, "sank", "What you carried is gone", format!("It sank into {}", self.world.bodies[body as usize].name)));
                }
            }
        }
    }

    /// A moving body carries the players standing on it and pushes those it moves into (bugs/2026-11-26_14-51-04:
    /// players step first, so they'd slide off): each moves by the body's motion at its feet, `near` (client, body,
    /// feet, look before its step), unless ground blocks it. shortcut: one body's motion moves a player a tick, the
    /// first in the list; its speed is not the body's.
    pub(super) fn carry(&mut self, rigid: &engine::rigid::Bodies, near: &[(usize, u32, DVec3, DVec3)]) {
        let mut moved = Vec::new();
        for &(i, id, feet, look) in near {
            let Some(b) = rigid.get(id).filter(|_| !moved.contains(&i)) else { continue };
            let c = &mut self.clients[i];
            // a thing thrown at a player gives a small push on, no more (bugs/2026-12-23_13-59-54)
            if b.loose.is_some() {
                let u = phys::up(&self.world, c.phys.pos);
                let v = b.v.reject_from(u);
                if c.phys.push == DVec3::ZERO && v.length() > NUDGE_FROM && v.dot(c.phys.pos - b.pos) > 0.0 && phys::box_in(b, c.phys.pos, u) {
                    c.phys.push = v.normalize() * NUDGE;
                }
                continue;
            }
            let Some((to, fwd)) = phys::carried(&self.world, b, c.phys.pos, feet, look, c.phys.fwd) else { continue };
            // (carried is not walked: `tally`)
            if let Some(t) = &mut c.trod {
                t.1 += to - c.phys.pos;
            }
            (c.phys.pos, c.phys.fwd) = (to, fwd);
            c.player.pos = to.to_array();
            moved.push(i);
        }
    }

    fn leave(&mut self, i: usize) {
        self.tell_dig(i, None);
        self.uncraft(i);
        self.drop_avatar(i, None);
        let c = self.clients.swap_remove(i);
        if c.player.name.is_empty() {
            // no name, no save to keep its things in: they stay where it stood
            let feet = c.phys.pos;
            self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), c.slots.into_iter().flatten().collect(), (0, 0));
        } else {
            self.went_away(&c.player.name);
            self.absent.insert(c.player.name.clone(), saved_in(&c, &self.world));
            self.taken_in.insert(c.player.name.clone(), taken_in(&c));
            self.say(format!("{} left", c.player.name));
        }
    }
}

/// A loose stack faster than this along the ground, m/s, pushes the player it meets on at `NUDGE` m/s: some 8 cm in all.
const NUDGE_FROM: f64 = 2.0;
const NUDGE: f64 = 0.4;

thread_local! {
    /// The walking players' `phys` steps and `live`, ms, this tick (`steps`'s two parts in the laps).
    static STEP_LAPS: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
}

/// Adds the time from its start to its drop to a lap's part, ms.
struct Tally<'a>(std::time::Instant, &'a mut f32);
impl Drop for Tally<'_> {
    fn drop(&mut self) {
        *self.1 += self.0.elapsed().as_secs_f32() * 1000.0;
    }
}

/// After one physics step of client `c` from `before` with `inp` (ADR 0040): its impact if hard on something solid, and
/// hunger's step (creative: neither). A death's line goes to `deaths`. Takes `c`'s next queued step, if any (`dead` as
/// the tick's steps began).
fn queued_step(c: &mut Client, world: &mut World, gas: &engine::gas::Gas, rules: engine::rules::Rules, warp: u64, dead: bool, deaths: &mut Vec<String>) -> bool {
    let Some((seq, mut inp)) = c.queue.pop_front() else { return false };
    // At the client's time if near this clock (it predicted then), else this one; held ticks catch up late.
    let near = CATCH_UP.as_secs_f64() * warp as f64;
    if (inp.t - world.time).abs() > near {
        inp.t = 0.0;
    }
    if c.spectator {
        phys::ghost_at(world, &mut c.phys, &inp, phys::DT);
        (c.acked, c.player.pitch) = (seq, inp.pitch);
        return true;
    }
    while let Some(&(_, at)) = c.hooks.front().filter(|h| h.0 <= seq) {
        c.hook = at;
        c.hooks.pop_front();
    }
    let inp = Input { hook: c.hook.filter(|_| items::steam_worn(&c.slots).is_some_and(|s| s.1 > 0.0)), ..inp };
    let inp = drive(c, world, inp);
    let inp = if dead { vitals::still(inp) } else { inp };
    let inp = vitals::gate(inp, c.vitals.hunger, c.creative);
    let inp = jet(c, world, inp);
    let before = c.phys;
    let t0 = std::time::Instant::now();
    let sprinted = if sat(c, world, &inp) { false } else { phys::step_at(world, &mut c.phys, &inp, phys::DT) };
    c.last = inp;
    let t1 = std::time::Instant::now();
    live(c, world, gas, rules, &before, &inp, sprinted, deaths);
    bumped(c, world);
    STEP_LAPS.set((STEP_LAPS.get().0 + (t1 - t0).as_secs_f32() * 1000.0, STEP_LAPS.get().1 + t1.elapsed().as_secs_f32() * 1000.0));
    (c.acked, c.player.pitch) = (seq, inp.pitch);
    true
}

/// Client c out of whom it walked into, after its step (`bump`): one on its feet, not in a seat, dead or flown as a drone. (After `live`, to which a place
/// other than the step's own is a wall struck.)
fn bumped(c: &mut Client, world: &World) {
    if c.seat.is_none() && c.avatar.is_none() && c.vitals.dead.is_none() {
        engine::bump::shove(world, &mut c.phys, engine::bump::Who::Player(c.player.id), (engine::bump::APE, phys::HEIGHT), phys::DT);
    }
}

/// What a player sinking in a gas planet's air is told, once each (`was`: the planet, and what it was told there last): the cloud, the layer under the clouds or
/// the bed it comes to, and that its suit is near the pressure it `holds`.
fn deeper(was: &mut Option<(usize, Option<usize>, bool)>, world: &World, air: &engine::deep::Here, holds: Option<f64>) -> Vec<String> {
    let Some(deep) = world.rows.get(air.body).and_then(|r| r.deep.as_ref()) else { return Vec::new() };
    let (_, last, creaked) = was.filter(|w| w.0 == air.body).unwrap_or_default();
    let decks = deep.deck.len();
    // (its places from the top down: the decks, the layers once they are half there, the bed)
    let bed = deep.bed.as_ref().filter(|_| air.over + world.bodies[air.body].radius < world.gas_floor(air.body) + 30.0);
    let place = if bed.is_some() { Some(decks + deep.layer.len()) } else { deep.layer_at(-air.over).filter(|l| l.1 > 0.5).map(|l| decks + l.0).or(deep.deck_at(-air.over)) };
    let strained = holds.is_some_and(|h| air.pa > 0.7 * h);
    *was = Some((air.body, place.or(last), strained));
    let there = place.filter(|_| place != last).map(|k| {
        let here = format!("{}, {:.0} C", bars(air.pa), air.t);
        let told = |name: &str, tells: &str| {
            let mut rest = name.chars();
            let first: String = rest.next().map(char::to_uppercase).into_iter().flatten().collect();
            format!("{first}{}: {here}. {tells}", rest.as_str())
        };
        match (deep.deck.get(k), deep.layer.get(k.wrapping_sub(decks)), &deep.bed) {
            (Some(d), ..) => format!("Clouds of {}: {here}", d.name),
            (_, Some(l), _) => told(&l.name, &l.tells),
            (.., Some(b)) => told(&b.name, &b.tells),
            _ => here,
        }
    });
    there.into_iter().chain((strained && !creaked).then(|| "Your suit creaks: it does not hold much more".into())).collect()
}

/// A pressure in Pa for the player: "3 bar", "40 thousand bar", "2.0 million bar".
fn bars(pa: f64) -> String {
    match (pa / 1e5).max(1.0) {
        b if b >= 1e6 => format!("{:.1} million bar", b / 1e6),
        b if b >= 1e4 => format!("{:.0} thousand bar", b / 1e3),
        b => format!("{b:.0} bar"),
    }
}

/// The same for one nothing hurts, in creative or a spectator, a few times a second.
fn sightsee(c: &mut Client, world: &World) {
    match world.deep_at(c.phys.pos) {
        Some(air) => deeper(&mut c.deep, world, &air, None).into_iter().for_each(|line| {
            c.tell(Notice::told(Tone::Info, "deep", &line));
        }),
        None => c.deep = None,
    }
}

/// The step's input with the flight `c` may make: any in creative, else what a suit's drive gives, its helium-3 burnt
/// (`items::flown`).
fn drive(c: &mut Client, world: &World, inp: Input) -> Input {
    if c.avatar.is_some() {
        return engine::avatar::steer(inp);
    }
    if c.creative || inp.fly <= 0.0 {
        return inp;
    }
    let inp = items::flown(world, &c.phys, &c.slots, inp);
    if inp.fly > 0.0 && c.seat.is_none() && c.vitals.dead.is_none() {
        c.inv_dirty |= items::burn(&mut c.slots, phys::DT);
    }
    inp
}

/// The step's input with the jetpack `c` wears (ADR 0402), the step's steam taken out of it when it or the grapple gun's hook will
/// pull: creative uses none.
fn jet(c: &mut Client, world: &World, inp: Input) -> Input {
    if c.avatar.is_some() {
        return inp;
    }
    let inp = Input { jet: items::jets(&c.slots), wings: items::wings(&c.slots), haste: c.own().haste(), ..inp };
    if c.seat.is_some() {
        return inp;
    }
    if phys::hooked(world, &c.phys, &inp).is_some() {
        c.hooked = inp.hook;
    }
    let jets = phys::jetting(world, &c.phys, &inp).is_some();
    c.jetted |= jets;
    if jets || phys::reeled(world, &c.phys, &inp) {
        if let Some((s, _)) = items::steam_worn(&c.slots).filter(|_| !c.creative) {
            c.inv_dirty |= items::use_steam(&mut c.slots, phys::DT / s.seconds);
        }
    }
    inp
}

/// A seated client's step (ADR 0216): true when it sat this step (`phys::sit`), which then stands on jump or down.
/// Moved off its seat (teleport, respawn) or chair gone, it stands at once.
fn sat(c: &mut Client, world: &World, inp: &Input) -> bool {
    let Some(s) = c.seat else { return false };
    // (a lift's floor holds its rider as a chair does, [draft])
    let chair = BLOCKS.get(world.block(world.block_at(s.0))).is_some_and(|d| d.seat) || phys::is_lift(world.block(world.block_at(s.0)));
    if !(chair || c.rides) || c.phys.pos.distance(s.0) > 0.5 || c.vitals.dead.is_some() {
        c.seat = None;
        return false;
    }
    if phys::sit(world, &mut c.phys, s, inp) {
        c.seat = None;
    }
    true
}

fn live(c: &mut Client, world: &mut World, gas: &engine::gas::Gas, rules: engine::rules::Rules, before: &phys::Player, inp: &Input, sprinted: bool, deaths: &mut Vec<String>) {
    // (held over a body whose ground is not in yet, its speed kept: standing still there is no hit)
    let held = phys::held_by_a_body(world, before.pos, before.vel.length() * phys::DT);
    // (nor is being drawn against a wall by the grapple gun; a fall faster than it pulls still is)
    let held = held || c.was.length() <= phys::HOOK_PULL + 1.0 && phys::hooked(world, before, inp).is_some();
    let (now, hit) = if held { (c.phys.vel, 0.0) } else { vitals::impact(c.was, before, &c.phys, phys::DT) };
    c.was = now;
    // (a player drone needs no air, food or warmth, and is held to its robots' reach)
    if let Some(a) = &c.avatar {
        engine::avatar::hold(world, &a.posts, before.pos, &mut c.phys);
    }
    if c.creative || c.avatar.is_some() {
        (c.breath, c.core, c.felt, c.rays, c.air, c.dose) = (vitals::Breath::default(), vitals::Core::default(), None, Default::default(), vitals::AirClock::default(), Default::default());
        return;
    }
    let name = if c.player.name.is_empty() { "?" } else { c.player.name.as_str() };
    let up = phys::up(world, c.phys.pos);
    // what the head cannot breathe in (draft breath): sand to the eyes, water over them, or no air above
    let eye = c.phys.pos + up * phys::EYE;
    let under = if BLOCKS.solid(world.block(world.block_at(eye))) {
        Some(vitals::Choke::Buried)
    } else if world.water_surface(eye).is_some() {
        Some(vitals::Choke::Water)
    } else if world.over_air(eye) > engine::world::AIR_TOP_M && world.deep_at(eye).is_none() {
        Some(vitals::Choke::Space)
    } else {
        None
    };
    // Air at the eye (ADR 0334): too thin, too dense, too little or much oxygen, too much CO2, nitrogen or smoke, each
    // its own harm, adding up; gases only while breathing. The near gas's cell there if it holds one, else the body's
    // air at rest; under a liquid, its weight over the eye too (ADR 0335). Read once a second.
    if c.air.age.is_multiple_of(TICK_HZ as u32) {
        let at = world.block_at(eye);
        let (col, z) = (World::col(at), at.pos.z as f64 + 0.5);
        let mut g = world.ground();
        g.air = Some(engine::world::Air { sky: &world.sky, t: world.time, temp: None, humid: None });
        let rest = || (engine::liquid::Ground::air(&g, col, z).1, engine::liquid::Ground::gases(&g, col.body()).map_or([0.0; 4], |g| g.mix), 0.0);
        let (mut pa, mut mix, smoke) = gas.breath_at(col, at.pos.z).unwrap_or_else(rest);
        // a deep shelter on a blazing planet kept the air from before it: the open air's change taken off its cell
        if world.sheltered(at) {
            if let (Some(was), Some(now)) = (world.rows[at.body as usize].gases, engine::liquid::Ground::gases(&g, col.body())) {
                mix = std::array::from_fn(|k| (mix[k] + was.mix[k] - now.mix[k]).clamp(0.0, mix[k].max(was.mix[k])));
            }
        }
        if let Some((top, kind)) = world.fluid_surface(eye) {
            let depth = (top - (eye - world.bodies[at.body as usize].centre).length()).max(0.0);
            pa += engine::fluids::FLUIDS.now().get(kind).density as f64 * engine::liquid::Ground::g(&g, col.body()) * depth;
        }
        // (the sea under a moon's ice presses as a far deeper one, `depths`)
        if let Some(depth) = engine::depths::at(world, eye) {
            pa += engine::depths::pa(depth);
            // (a suit near its end says so, once a dive)
            let holds = items::suit_worn(&c.slots).filter(|_| !c.aired).map(|s| engine::depths::holds(s.1.holds));
            let near = holds.is_some_and(|h| depth > 0.8 * h);
            if near && !c.pressed {
                c.tell(Notice::new(Tone::Bad, "suit", "Your suit creaks", format!("It holds {:.0} m of this water. Go no deeper", holds.unwrap_or(0.0))));
            }
            c.pressed = near || c.pressed && holds.is_some_and(|h| depth > 0.6 * h);
        } else {
            c.pressed = false;
        }
        // (the near gas's own heat where it holds a cell, else the air's at rest: under a liquid neither scalds)
        let probe = gas.probe(col, at.pos.z);
        let t = probe.as_ref().map_or_else(|| engine::liquid::Ground::air(&g, col, z).0, |p| p.t - 273.15);
        let molar: f64 = (0..4).map(|k| mix[k] * engine::gas::SPECIES[k].molar).sum();
        let dry = world.fluid_surface(eye).is_none();
        c.air.hot = if dry { vitals::scald(t, pa * molar / (8.314 * (t + 273.15).max(1.0))) } else { None };
        c.air.seen = (pa, mix, smoke);
        // (a gas planet's air is all its own, deep.rs)
        if let Some(air) = world.deep_at(eye) {
            c.air.hot = vitals::scald(air.t, air.rho);
            c.air.seen = (air.pa, [0.0; 4], 0.0);
            let bare = !c.aired && c.aboard.is_none();
            let holds = items::suit_worn(&c.slots).filter(|_| bare).map(|s| s.1.holds);
            for line in deeper(&mut c.deep, world, &air, holds) {
                c.tell(Notice::told(Tone::Care, "deep", &line));
            }
        } else {
            c.deep = None;
        }
    }
    c.air.age += 1;
    let (pa, mix, smoke) = c.air.seen;
    let mut harms = vitals::harms(pa, mix, smoke, under.is_none());
    harms.extend(c.air.hot.map(|l| (vitals::Harm::Scald, l)));
    // in a room a habitat air unit keeps ([draft]) the air is Terra's; sand or water over the eyes still chokes
    let room = !world.rooms.is_empty() && world.rooms.contains(&world.block_at(eye));
    let under = under.filter(|u| !(room && matches!(u, vitals::Choke::Space)));
    if room {
        harms.clear();
    }
    // a suit worn (Luna's suit): where the head cannot breathe or the air harms, it is breathed from the suit's tank,
    // which shields from the air only while it has some; its heater holds the body warm while the battery lasts
    // (`vitals::suit_step`). The bars are told when a percent of either goes.
    let (mut under, mut felt) = (under, c.felt);
    // (in a space station, a capsule or a space elevator's cabin there is good air at 20 C, [draft]: `station`)
    let aired = c.aired || c.aboard.is_some();
    if aired {
        (under, harms, felt) = (None, Vec::new(), Some(20.0));
    }
    // (asked before the suit takes the harm away: no fire burns out there, whoever is in one)
    let fireless = harms.iter().any(|h| matches!(h.0, vitals::Harm::Vacuum | vitals::Harm::NoO2));
    // (what is left of its air and its battery, each while it lives from it)
    let own = c.own();
    let mut left = (None, None);
    if let Some((k, s)) = items::suit_worn(&c.slots).filter(|_| c.vitals.dead.is_none() && !aired) {
        let st = c.slots[k].unwrap();
        // (out under the sky in a dust storm its filters clog, unless it is made for one)
        let at = world.block_at(eye).body as usize;
        let out = c.shade[1] > 0.2;
        let clog = engine::duststorm::row(world, at).filter(|_| out).map_or(1.0, |r| 1.0 + (r.clogs - 1.0) * engine::duststorm::thick(world, at, world.time));
        let (p, breathes, f) = vitals::suit_step(&s, st.payload, under.is_some() || !harms.is_empty(), c.felt, clog, phys::DT);
        let pct = |p: u64| {
            let (a, b) = items::suit_left(&s, p);
            ((a / s.air_s * 100.0).ceil() as u32, (b / s.battery_j * 100.0).ceil() as u32)
        };
        c.inv_dirty |= pct(p) != pct(st.payload);
        c.slots[k] = Some(items::Stack { payload: p, ..st });
        let (air, charge) = items::suit_left(&s, p);
        let chokes = under.is_some() || !harms.is_empty();
        left.0 = chokes.then_some(air / s.air_s);
        left.1 = c.felt.filter(|f| s.drive.is_none() && s.battery_j > 0.0 && vitals::suit_power_draw(&s, *f) > 0.0).map(|_| charge / s.battery_j);
        if breathes {
            under = None;
            vitals::suit_keeps(&s, p, pa, &mut harms);
        }
        felt = f;
    }
    if c.vitals.smother_slowly(&mut c.breath, under, own.breath(), name) {
        deaths.extend(c.vitals.dead.clone());
    }
    if let Some((title, todo)) = c.air.worse(&harms).filter(|_| c.vitals.dead.is_none()).map(|(h, l)| h.says(l, pa)) {
        c.tell(Notice::new(Tone::Bad, "air", title, todo));
    }
    if c.vitals.breathe_air(&mut c.air, &harms, name) {
        deaths.extend(c.vitals.dead.clone());
    }
    // the core body temperature, pulled by the felt one (ADR 0296), or the suit's heater's
    if c.vitals.expose(&mut c.core, felt, items::warmth(&c.slots), name) {
        deaths.extend(c.vitals.dead.clone());
    }
    // the radiation dose at the rate the tick worked out (`radiation`)
    if c.vitals.irradiate(&mut c.dose, c.rad_rate, name) {
        deaths.extend(c.vitals.dead.clone());
    }
    // feet in a layer-0 cell open down to the liquid metal sea burn (draft the metal sea), and feet in lava (a
    // volcano's, generated or stored, or poured) by the same rule
    let feet = world.block_at(c.phys.pos);
    let metal = feet.pos.z == 0 && world.bodies[feet.body as usize].core.is_some() && !BLOCKS.solid(world.block(feet));
    // And, more slowly, feet in or on a burning cell (spreading fire, ADR 0286): it keeps its block (in `World::fires`,
    // as a furnace is); a closed furnace does not burn feet, a lit open fire does (bugs/2026-11-30_19-47-34).
    let alight = [feet, world.block_at(c.phys.pos - up * 0.3)]
        .iter()
        .any(|b| world.block(*b) == engine::fire::id() || (world.fires.contains(b) && engine::recipes::RECIPES.furnace(world.block(*b)).is_none_or(|f| f.open)));
    // (and on ground that still glows from a strike that melted it, `world::Melt`)
    let glows = BLOCKS.get(world.block(world.block_at(c.phys.pos - up * 0.3))).is_some_and(|d| d.radiates > 0.0);
    let hot = if metal { Some("the liquid metal") } else if world.lava_at(c.phys.pos) { Some("lava") } else if alight { Some("fire") } else { glows.then_some("molten ground") };
    if let Some(what) = hot {
        c.burn += 1;
        if c.burn >= if matches!(what, "fire" | "molten ground") { vitals::FIRE_BURN } else { vitals::BURN } {
            c.burn = 0;
            if c.vitals.hurt(1, || format!("{name} burned in {what}")) {
                deaths.extend(c.vitals.dead.clone());
            }
        }
    } else {
        c.burn = 0;
    }
    if vitals::impact_past(hit, own.safe_fall()) > 0 && !rules.has(Rule::Soft) {
        // landing in water costs nothing (asked only for a hit that would hurt)
        if world.water_surface(c.phys.pos + up * 0.05).is_none() {
            let into = before.vel.dot(up) / before.vel.length().max(1e-9);
            let what = if into < -0.7 { "the ground" } else if into > 0.7 { "a ceiling" } else { "a wall" };
            if c.vitals.hurt(vitals::impact_past(hit, own.safe_fall()), || format!("{name} hit {what} at {hit:.0} m/s")) {
                deaths.extend(c.vitals.dead.clone());
            }
        }
    }
    if rules.has(Rule::Fed) {
        c.vitals.hunger = vitals::MAX as f64;
    }
    // (a sprint's drain only for a step that sprinted: not into a wall, not in the water; ADR 0118)
    let rate = if rules.has(Rule::Fed) { 0.0 } else { vitals::rate(inp, sprinted) * own.hunger() };
    if c.vitals.drain_healing(rate, own.healing(), || format!("{name} starved")) {
        deaths.extend(c.vitals.dead.clone());
    }
    // (once a second: what its bars and signs show, in words, before it dies of it)
    if c.air.age % TICK_HZ as u32 == 1 && c.vitals.dead.is_none() {
        let now = vitals::State { hunger: c.vitals.hunger, core: c.core.c, air: left.0, battery: left.1, msv: c.dose.msv, fireless };
        c.unwell.told(&now).into_iter().for_each(|n| c.tell(n));
    }
}
