//! The server's messages, taken each frame.
use super::*;

impl App {
    /// Everything the server sent since the last frame, and this client's own move sent back; false when the game ended or
    /// started again with it.
    pub(super) fn take_messages(&mut self, tick: Tick, p: &Pose) -> bool {
        let Tick { now, t, measuring, .. } = tick;
        // Server deltas: edits land in the world and remesh here. Its word on this player: answers in a row replay
        // once, from the last; other messages first take the waiting one, keeping order against seats and edits.
        let mut you: Option<(u32, phys::Player, f64)> = None;
        // the liquids' tiles the messages changed, meshed once after them (`water.update`): meshed a message at a
        // time, a flowing lava pool's 20 a second outran the frame and held it in this loop for minutes (ADR 0351)
        let mut wet_tiles: Vec<engine::liquid::Col> = Vec::new();
        loop {
            let got = self.link.try_recv();
            // a cell or block id the world lacks would index past its tables and abort the game
            if let Recv::Msg(m) = &got {
                if !engine::net::fits(&self.world, m) {
                    eprintln!("[technoape] dropped a server message naming a cell or block this world lacks");
                    continue;
                }
            }
            if !matches!(got, Recv::Msg(ToClient::You { .. })) {
                if let Some((step, me, hunger)) = you.take() {
                    self.reconcile(step, me, hunger, t);
                }
            }
            match got {
                Recv::Msg(ToClient::Edits(v)) => {
                    // Cell deltas per the tick's events (ADR 0149, `fx::server_edits`): a dig or place plays its effect
                    // and up to three sounds a message; a loose block's move (ADR 0079) breaks nothing, its block
                    // glides in (ADR 0101; ADR 0106), one hiss per slump.
                    let a = fx::server_edits(&mut self.fx, &mut self.pred, &mut self.world, &mut self.pending, &v, self.loaded_at.is_some());
                    if self.fx.on && engine::fall::SLOPES_AND_SLIDES {
                        for &(from, to, m) in &a.glides {
                            self.glide(from, to, m);
                        }
                    }
                    // (after the glides: a gliding cell is meshed as air meanwhile)
                    for &b in &a.shown {
                        self.streamer.touch_block(&self.world, b);
                    }
                    // the map works out every edited column again, wherever it is (the server sends every edit)
                    for &(b, _) in &v {
                        self.globe.touch(b);
                        self.overlays.edited(b);
                    }
                    for &(b, was, m) in &a.heard {
                        self.heard(b, was, m, false);
                    }
                    self.edits_applied += v.len() as u64;
                    if measuring {
                        self.samples.edits += v.len() as u64;
                    }
                    // a slump is one rolling hiss: a take at most every SLUMP_S while blocks keep moving, louder
                    // the more move at once, never one a block
                    let now = self.start.elapsed().as_secs_f64();
                    if let Some(b) = a.slid_at.filter(|_| now >= self.slump_quiet && self.loaded_at.is_some()) {
                        self.audio.play("slump", Some(self.world.block_centre(b)), (0.4 + 0.1 * a.slid as f32).min(1.0), 1.0, false);
                        self.slump_quiet = now + crate::app::SLUMP_S;
                    }
                }
                Recv::Msg(ToClient::Done { seq, ok }) => {
                    self.items_pending.retain(|s| *s != seq);
                    self.bucket_done(seq, ok);
                    // a take refused may be tried again (ADR 0144); one taken lies there no more
                    if !ok && self.taking.is_some_and(|k| k.1 == seq) {
                        self.taking = None;
                    }
                    for b in self.pred.done(&mut self.world, seq) {
                        self.streamer.touch_block(&self.world, b);
                        self.globe.touch(b);
                    }
                }
                Recv::Msg(ToClient::Players(ps)) => {
                    // each one's figure sets off from where it is to where this roster puts it (ADR 0209)
                    let now = Instant::now();
                    let seen = ps.iter().map(|p| {
                        let (was, at) = (self.seen.get(&p.id).copied(), DVec3::from_array(p.pos));
                        let s = crate::looks::Seen::roster(was, (at, DVec3::from_array(p.fwd.map(f64::from))), now);
                        // (out of a `Near`'s sight: aboard by this word alone, or who got off there would be drawn in the ship for ever)
                        let deck = if s.live.is_some() { s.deck } else { crate::voyage::deck_of(&self.world.rigid, was.and_then(|w| w.deck), at) };
                        (p.id, crate::looks::Seen { deck, ..s })
                    });
                    self.seen = seen.collect();
                    (self.players, self.globe.others) = (ps.len(), ps);
                }
                // those near, ten times a second, with what they do (ADR 0212)
                Recv::Msg(ToClient::Near(v)) => {
                    let now = Instant::now();
                    for m in &v {
                        let s = crate::looks::Seen::near(self.seen.get(&m.id).copied(), m, now);
                        // another hurt (ADR 0229): its cry where it stands (this player's own is `vitals_in`'s)
                        if s.hit == Some(now) && m.id != self.globe.id && self.world.frame_at(self.me.pos) == 0 {
                            self.audio.play("hurt", Some(DVec3::from_array(m.pos)), 1.0, 1.0, false);
                        }
                        // (aboard a ship under way it is drawn where it is in there: ship and all go hundreds of metres a second between two worlds)
                        let deck = crate::voyage::deck_of(&self.world.rigid, self.seen.get(&m.id).and_then(|s| s.deck), DVec3::from_array(m.pos));
                        self.seen.insert(m.id, crate::looks::Seen { deck, ..s });
                        // (the map, the compass and the names go by the roster's, a second old at worst)
                        if let Some(o) = self.globe.others.iter_mut().find(|o| o.id == m.id) {
                            o.pos = m.pos;
                        }
                    }
                }
                Recv::Msg(ToClient::Looks(v)) => self.worn = v.into_iter().collect(),
                Recv::Msg(ToClient::Kinds(k)) => {
                    // shortcut: the creatures file is read here, once on join (small); the server's index wins
                    let rows = engine::creatures::rows(&std::fs::read_to_string("data/creatures.toml").unwrap_or_default()).unwrap_or_default();
                    self.kind_info = k.iter().map(|n| (n.clone(), rows.iter().find(|c| &c.name == n).map_or(0, |c| c.health))).collect();
                    self.swimmers = (0..).zip(&k).filter(|(_, n)| rows.iter().any(|c| &c.name == *n && c.swims)).map(|(i, _)| i).collect();
                    self.kinds = k.iter().map(|n| rows.iter().find(|c| &c.name == n).map(|c| (c.model.clone(), c.voice.clone(), c.scale))).collect();
                }
                Recv::Msg(ToClient::Animals { seen, gone }) => {
                    for id in gone {
                        self.animals.remove(&id);
                        self.animal_hits.remove(&id);
                    }
                    let now = Instant::now();
                    for a in seen {
                        let was = self.animals.get(&a.id).map(|(o, _, _)| *o);
                        let says = was.map_or(crate::cries::Says::Nothing, |o| crate::cries::says((o.call, o.hurt), (a.call, a.hurt)));
                        // a new call plays its voice where it stands
                        if says == crate::cries::Says::Call {
                            if let Some(Some((_, voice, _))) = self.kinds.get(a.kind as usize).filter(|_| self.world.frame_at(self.me.pos) == 0) {
                                // a hunter's call as it charges is its growl (ADR 0447)
                                let growl = self.kind_info.get(a.kind as usize).map_or(String::new(), |k| format!("{}.growl", k.0));
                                let row = crate::ambience::call_row(voice, &growl, a.act, |r| self.audio.has(r));
                                if !row.is_empty() {
                                    self.audio.play(row, Some(DVec3::from_array(a.pos)), 1.0, 1.0, false);
                                }
                            }
                        }
                        // hurt more (ADR 0229): it flinches and cries out where it stands
                        if says == crate::cries::Says::Struck {
                            self.animal_hits.insert(a.id, now);
                            self.animal_struck(a.kind, DVec3::from_array(a.pos), false);
                        }
                        let from = self.animal_at(a.id, now).unwrap_or(DVec3::from_array(a.pos));
                        self.animals.insert(a.id, (a, from, now));
                    }
                }
                // another player's dig (ADR 0034): its cracks run on from this
                Recv::Msg(ToClient::Digging { id, at }) => {
                    let now = self.start.elapsed().as_secs_f64();
                    self.digs.retain(|d| d.0 != id);
                    if let Some((s, done, rate)) = at {
                        self.digs.push((id, s, done, rate, now, now - HIT_S));
                    }
                }
                Recv::Msg(ToClient::You { step, me, time, warp, hunger, push, beside }) if self.run == "play" => {
                    // the first, or a jump (/time set): straight there
                    if self.clock.is_none_or(|(_, w, _)| (time - self.world.time).abs() > 2.0 * w.max(warp) + 1.0) {
                        self.world.time = time;
                    }
                    self.clock = Some((time, warp, Instant::now()));
                    you = Some((step, engine::phys::Player { push, beside, ..me }, hunger));
                }
                Recv::Msg(ToClient::You { .. }) => {}
                // spectator mode on or off (ADR 0202): it flies from now on; out of it, flying is creative's again
                Recv::Msg(mut m @ ToClient::Rigid { .. }) => {
                    // (the loose stacks given to their bodies first, ADR 0341)
                    if let ToClient::Rigid { full, loose, .. } = &mut m {
                        engine::rigid::with_loose(full, loose);
                    }
                    // the physics' copy too: the player stands on them and aims at them as the server has them
                    if let ToClient::Rigid { full, poses, gone, .. } = &m {
                        self.carry_news(full, poses, gone);
                        self.carry_friends(poses);
                    }
                    // (as of the moment this frame's eye was worked out at, aboard a ship by its pose then: some ms later the hull is tens of
                    // metres on, at a crossing's speed)
                    crate::rigid::take(&self.world, &mut self.rigid, m, self.posed_at);
                    self.track_told();
                }
                Recv::Msg(ToClient::Seat(s)) => {
                    let s = s.map(|(a, b)| (DVec3::from_array(a), DVec3::from_array(b)));
                    let was = self.seat.is_some();
                    (self.seat, self.seat_told) = (s.filter(|_| self.got_out.is_none()), s);
                    // just lain down on a bed: the look turned along it, head to feet, and up at the sky, and the sleep
                    // panel open (only once the server has laid the ape down; it closes when the ape gets up; a ship's bed has its own word: `berthed`)
                    if let (false, Some(d), Some((at, _)), None) = (was, self.lies(), s, self.berth) {
                        let up = phys::up(&self.world, at);
                        let f = phys::tangent(self.me.fwd, up, self.me.fwd);
                        self.turn += f.cross(d).dot(up).atan2(f.dot(d));
                        self.pitch = 0.9;
                        if self.menu.is_none() {
                            self.set_menu(Some(Menu::Sleep));
                        }
                    }
                    if s.is_none() && self.menu == Some(Menu::Sleep) {
                        self.set_menu(None);
                    }
                }
                Recv::Msg(ToClient::Helm(h)) => {
                    if h.is_none() && self.helm.is_some() {
                        self.liftoff.left_helm();
                        self.ways.list.clear();
                        // (out of the seat the view is what it was)
                        if let Some(p) = self.before_helm.take() {
                            self.person = p;
                        }
                    }
                    // the whole ship is in view from its seat (bugs/2026-12-23_20-16-32); F5 still turns it
                    if h.is_some() && self.helm.is_none() {
                        self.before_helm = Some(std::mem::replace(&mut self.person, 1));
                    }
                    self.helm = h;
                    self.track_due = h.is_some();
                }
                Recv::Msg(ToClient::Ways(v)) => self.ways.list = v,
                Recv::Msg(ToClient::Site(t)) => self.site_told(t),
                Recv::Msg(ToClient::Airship { body, burn, turned }) => {
                    let r = self.airships.entry(body).or_default();
                    (r.burn, r.turned) = (burn.min(8) as f32 / 8.0, turned);
                }
                Recv::Msg(ToClient::Burns(v)) => self.burns.extend(v.into_iter().map(|(id, b)| (id, b.min(8) as f32 / 8.0))),
                Recv::Msg(ToClient::LiftOff(t)) => self.told_liftoff(t),
                Recv::Msg(ToClient::Danger(d)) => self.endangered(d),
                Recv::Msg(ToClient::Spectator(on)) => {
                    (self.spectator, self.flying, self.hammer) = (on, on || self.flying && self.creative, self.hammer && !on);
                    // (a watched player's hands stood in the slots, `pov`: none of the real ones is picked up)
                    self.inv_told = false;
                }
                Recv::Msg(ToClient::Inventory { creative, mut slots, water }) => {
                    (self.creative, self.bucket_water) = (creative, water);
                    self.hammer &= creative;
                    // (the pins count by what the server says: a stack out of a furnace is in `inv` before its answer)
                    if slots.len() == engine::items::SLOTS {
                        self.pins_told(&slots);
                        if !creative {
                            self.book.holds(slots.iter().flatten().map(|s| s.item));
                        }
                    }
                    // the slots once every move sent is answered: until then the prediction stands
                    if self.items_pending.is_empty() && slots.len() == engine::items::SLOTS {
                        let first = self.steps.front().map_or(u32::MAX, |s| s.0);
                        self.jetted.retain(|s| *s >= first);
                        engine::items::jetted_since(&mut slots, self.jetted.len());
                        // what came in off the ground is heard, in three sizes (bugs/2026-12-12_09-25-39); not what a
                        // window's moves and crafts bring, nor the first slots told
                        let told = std::mem::replace(&mut self.inv_told, true);
                        let window = std::mem::take(&mut self.window_moved);
                        let came = if window || self.menu.is_some() || self.creative || !told { Default::default() } else { crate::inventory::gains(&self.inv, &slots) };
                        // (another body's pack, or creative's: what stood there is of the one before)
                        if !told || self.creative {
                            self.pickups = Default::default();
                        }
                        if !came.is_empty() {
                            self.pickups.told(&came, &slots, Instant::now());
                            self.audio.play(crate::inventory::pickup_sound(came.values().sum()), None, 1.0, 1.0, true);
                        }
                        // (a slot used up in the world is filled from the pack; what a window moves stays as put)
                        let refill = if told && !window && self.menu.is_none() && !self.creative && self.avatar.is_none() && self.settings.on(crate::settings::S::Refill) { crate::inventory::refills(&self.inv, &slots) } else { Vec::new() };
                        // (not of a stack a window moves: a worn one put where a new one lay)
                        let worn = if told && !window && !self.creative { crate::inventory::wearing(&self.inv, &slots) } else { None };
                        worn.into_iter().for_each(|n| self.notice(n));
                        self.inv = slots;
                        for (from, to, n) in refill {
                            self.send_items((engine::items::Holder::Ape, from as u16), (engine::items::Holder::Ape, to as u16), n);
                        }
                    }
                }
                // what happened this tick (ADR 0149): the cells of the edits that follow, and this
                // player's own tool wearing out (ADR 0110): its snap and a few chips
                Recv::Msg(ToClient::Events(v)) => {
                    self.pending.take(&v);
                    for item in fx::worn(&v, self.globe.id) {
                        let feet = self.me.pos;
                        let ahead = self.world.block_at(feet + phys::up(&self.world, feet) * 1.2 + self.me.fwd * 0.6);
                        self.audio.play("tool.break", None, 1.0, 1.0, false);
                        self.fx.play(fx::id("knap"), &fx::At::cell(&self.world, ahead, engine::items::ITEMS.look(item)));
                    }
                    // Water a reaction boiled off (liquids.md step 4): a lasting steam row to the next boil.
                    for e in &v {
                        self.died(e);
                        if let engine::events::Event::Ate { item, by } = e {
                            self.ate(*item, *by);
                        }
                        if let engine::events::Event::Jet { by } = e {
                            self.jet_steam(*by);
                        }
                        if let engine::events::Event::Hook { at, by } = e {
                            self.hook_seen(*by, *at);
                        }
                        if let engine::events::Event::Burst { at } = e {
                            for z in 0..2 {
                                self.fx.play(fx::id("boiler burst"), &fx::At::cell(&self.world, Block { pos: at.pos + glam::IVec3::Z * z, ..*at }, 0));
                            }
                            self.audio.play("boiler.burst", Some(self.world.block_centre(*at)), 1.0, 1.0, false);
                        }
                        // a cable over its limit (ADR 0440): its smoke and a sizzle for the second until the next, sparks and a
                        // snap as it melts (ADR 0441)
                        if let engine::events::Event::Cable { at, melted } = e {
                            let a = fx::At::cell(&self.world, *at, 0);
                            self.fx.start_for("smoke", &a, 1.0);
                            let p = Some(self.world.block_centre(*at));
                            if *melted {
                                self.fx.play(fx::id("sparks"), &a);
                                self.audio.play("cable.melt", p, 1.0, 1.0, false);
                            } else {
                                self.audio.play("cable.sizzle", p, 1.0, 1.0, false);
                            }
                        }
                        // a mass driver's shot ([draft]): the pack off the rail with sparks and a bang, or dropping into its catcher
                        if let engine::events::Event::Shot { at, dir } = e {
                            let a = fx::At::cell(&self.world, *at, 0);
                            let p = Some(self.world.block_centre(*at));
                            let v = Vec3::from(*dir);
                            self.fx.play(fx::id("sparks"), &a);
                            if v != Vec3::ZERO {
                                self.throws.push(crate::pods::Throw::out(*at, v.as_dvec3()));
                                self.audio.play_untold("cable.melt", p, 1.0, 0.7, false);
                                self.audio.play("driver.shot", p, 0.6, 1.8, false);
                            } else {
                                self.throws.push(crate::pods::Throw::into(*at));
                            }
                        }
                        // and one a ship overhead caught
                        if let engine::events::Event::Aboard { ship, at } = e {
                            self.throws.push(crate::pods::Throw::aboard(*ship, *at));
                        }
                        // lightning ([draft]): its bolt from the clouds, a flash over the land and thunder as late as it is far
                        if let engine::events::Event::Strike { at, from } = e {
                            let ground = self.world.block_centre(*at);
                            let far = ground.distance(self.me.pos);
                            self.fall.strike(self.world.time, far);
                            self.bolt(*at, ground, ground + DVec3::from_array(from.map(f64::from)), far);
                        }
                        if let engine::events::Event::Boil { at, .. } = e {
                            self.fx.start_for("steam", &fx::At::cell(&self.world, *at, 0), 1.5);
                        }
                        // A volcano erupting (bugs/2026-11-25_20-16-52): ash plume, lava fountain, crater glow, and a
                        // rumble fainter farther off (sent within `events::ERUPT_SEEN`; rumble to `ERUPT_HEARD`). A
                        // meteorite coming in (ADR 0343): flash, flung rock, dust, boom.
                        if let engine::events::Event::Meteoroid { at, from, v, secs, size } = e {
                            let d = |a: &[f32; 3]| DVec3::from_array(a.map(|x| x as f64));
                            let ticks = (*secs as f64 * engine::net::TICK_HZ).round() as usize;
                            let path = engine::impact::flight(&self.world, self.world.block_centre(*at) + d(from), d(v), *size as f64, 1.0 / engine::net::TICK_HZ, ticks);
                            let rings = crate::strikes::rings(&self.world, *at, &path, *size as f64);
                            self.meteors.push((Instant::now(), *at, path, *secs as f64, None, *size as f64, rings));
                        }
                        if let engine::events::Event::Impact { at, radius, joules } = e {
                            let far = self.world.block_centre(*at).distance(self.me.pos);
                            // One rule per strike (ADR 0340): fireball and cloud sized by energy (`impact::fireball_m`,
                            // `cloud_m`), rows drawn for a 100 m fireball and 2 km cloud, at most 5 and 1.2 times that.
                            let j = *joules as f64;
                            let (kf, kc) = ((engine::impact::fireball_m(j) / 100.0).min(5.0) as f32, (engine::impact::cloud_m(j) / 2000.0).min(1.2) as f32);
                            let here = fx::At::cell(&self.world, *at, 0).flung();
                            // the rock under the strike (what glows there now is the melt it left)
                            let g = engine::impact::ground_under(&self.world, *at);
                            let m = self.world.block(Block { pos: g.pos - IVec3::Z * 6, ..g });
                            let m = if BLOCKS.get(m).is_some_and(|d| d.solid && d.radiates == 0.0) { m } else { BLOCKS.id("basalt") };
                            self.fx.throw_blocks(&fx::At { block: m, ..here }, *radius);
                            self.fx.start_scaled("impact fireball", &here, 1.0, kf);
                            self.fall.burst(*at, kf);
                            self.fx.start_scaled("impact cloud", &here, 8.0, kc);
                            // (told within ERUPT_SEEN since bugs/2026-11-29_15-27-54; heard, as an eruption, within ERUPT_HEARD)
                            if far <= engine::events::ERUPT_HEARD {
                                self.audio.play("eruption", None, (1.6 - far / 1500.0).clamp(0.2, 1.5) as f32, 0.7, false);
                                self.audio.play_untold("thunder", None, (1.4 - far / 1500.0).clamp(0.2, 1.3) as f32, 0.8, false);
                            }
                        }
                        // a ship that struck the ground and broke (ADR 0640): its dust and splinters by its speed, its propellant's fireball by what
                        // is left of it, its bang, and a shake for who is near
                        if let engine::events::Event::Crash { at, speed, fuel } = e {
                            let far = self.world.block_centre(*at).distance(self.me.pos);
                            let here = fx::At::cell(&self.world, *at, 0).flung();
                            let (dust, fire) = crate::liftoff::crash_size(*speed, *fuel);
                            self.fx.throw_blocks(&here, 2.0 + speed / 25.0);
                            self.fx.start_scaled("impact dust", &here, 1.0, dust);
                            if fire > 0.0 {
                                self.fx.start_scaled("impact fireball", &here, 0.6, fire);
                                self.fall.burst(*at, fire);
                            }
                            let loud = crate::liftoff::crash_loud(*speed, far);
                            self.audio.play("ship.crash", Some(self.world.block_centre(*at)), 0.5 + 0.5 * (*speed / 60.0).min(1.0), 1.0, false);
                            self.audio.play_untold("thunder", None, loud, 0.6, false);
                            self.liftoff.crashed(loud, Instant::now());
                        }
                        if let engine::events::Event::Erupt { at } = e {
                            let far = self.world.block_centre(*at).distance(self.me.pos);
                            if far <= engine::events::ERUPT_SEEN {
                                self.fx.start_for("eruption", &fx::At::cell(&self.world, *at, 0), 1.2);
                            }
                            if far <= engine::events::ERUPT_HEARD {
                                self.audio.play("eruption", None, (1.4 - far / 2000.0).clamp(0.15, 1.2) as f32, 1.0, false);
                            }
                        }
                    }
                }
                Recv::Msg(ToClient::Taken(v)) => {
                    for (b, y) in v {
                        self.streamer.take(&self.world, b, y);
                        // its take is answered: the cell is marked taken now
                        if self.taking.is_some_and(|k| k.0 == b) {
                            self.taking = None;
                        }
                    }
                }
                Recv::Msg(ToClient::Piles(v)) => {
                    for (b, s) in v {
                        if s.is_empty() {
                            self.piles.remove(&b);
                        } else {
                            self.piles.insert(b, s);
                        }
                    }
                }
                Recv::Msg(ToClient::Vitals { health, hunger, breath, dead, core }) => {
                    self.breath = breath;
                    self.core_in(core);
                    self.vitals_in(health, hunger, dead)
                },
                Recv::Msg(ToClient::Water(v)) => {
                    for (t, cols) in &v {
                        let was = self.world.water.wet(*t);
                        self.world.water.set_tile(*t, cols);
                        self.water.whole(*t);
                        if was != self.world.water.wet(*t) {
                            // the chunks' sea leaves this tile out, or covers it again
                            self.streamer.touch_tile(&self.world, *t);
                        }
                        wet_tiles.push(*t);
                    }
                }
                Recv::Msg(ToClient::FarWater(v)) => {
                    for (t, cells) in &v {
                        if self.water.set_far(&mut self.world, *t, cells) {
                            self.streamer.touch_tile(&self.world, *t);
                        }
                        wet_tiles.push(*t);
                    }
                }
                Recv::Msg(ToClient::Waves { body, m, cells }) => self.sea.take(body as usize, m as usize, &cells),
                Recv::Msg(ToClient::Air(h)) => self.air = h,
                Recv::Msg(ToClient::Sky { t, all, changed }) => self.sky.take(t, all, changed),
                Recv::Msg(ToClient::FarSky { body, t, air }) => self.far_sky.take(body, t, air),
                Recv::Msg(ToClient::Lids(v)) => self.lids = v,
                Recv::Msg(ToClient::QuietVents(v)) => self.world.quiet = v.into_iter().collect(),
                // a prospecting strike's answer (ADR 0138): a card with the way there (`notices`), and the knock rings higher the nearer the nearest
                Recv::Msg(ToClient::Prospect { ore, reach, finds }) => {
                    let off = finds.first().map(|f| f.way.map_or(0.0, |w| w.1 as f32).hypot(f.down as f32) / reach.max(1) as f32);
                    self.audio.play("knap", Some(self.struck_at), 1.0, off.map_or(0.85, |d| 1.5 - 0.4 * d.min(1.0)), false);
                    self.prospected(&ore, reach, &finds);
                }
                // Furnace window and fires (ADR 0141): the model's `working` state plays while burning.
                Recv::Msg(ToClient::Furnace { at, f }) => {
                    if self.furnace.as_ref().is_some_and(|o| o.0 == at) {
                        self.furnace = Some((at, f.whole()));
                    }
                }
                // the world's pieces (ADR 0420): every entry at the join, a new one as it is first cut or turned
                Recv::Msg(ToClient::Cuts(v)) => v.into_iter().for_each(|(id, c)| self.world.cuts.put(id, c)),
                Recv::Msg(ToClient::Designs(v)) => self.designs = v,
                // the pole lines strung by hand ([draft]): their pieces worked out once here, drawn every frame
                Recv::Msg(ToClient::Spans(v)) => {
                    // (solid and aimed at as the server's are, [draft])
                    let all = [v, self.models.stand_spans.clone()].concat();
                    self.models.lines = pole_lines(&self.world, &all);
                    self.world.set_spans(all);
                }
                Recv::Msg(ToClient::Doing { at, line, name }) => self.doing = Some((at, line, name)),
                Recv::Msg(ToClient::Chest { at, slots }) => {
                    if self.chest.as_ref().is_some_and(|o| o.0 == at) {
                        self.chest = Some((at, slots));
                    }
                }
                // a prospecting drill used (ADR 0475): its page, over the game or over itself
                Recv::Msg(ToClient::Drill { at, line, found, saved }) => {
                    self.drill = Some((at, line, found, saved));
                    if self.menu.is_none() {
                        self.set_menu(Some(Menu::Drill));
                    }
                }
                // an automatic switch's page, and what the switches hold ([draft], `signals`)
                Recv::Msg(ToClient::Signal(t)) => self.signal_told(t),
                Recv::Msg(ToClient::Held(news)) => for (b, held) in news {
                    if held { self.signals.held.insert(b) } else { self.signals.held.remove(&b) };
                },
                // a screen used ([draft]): its panel opens; once a second after, its reading while it is open
                Recv::Msg(ToClient::Screen { at, open, reading }) => {
                    // (mission control is on the map: its readings here are not asked for)
                    if open && self.menu.is_none() && BLOCKS.get(self.world.block(at)).is_some_and(|d| d.name.starts_with("mission control")) {
                        self.link.send(ToServer::Close);
                        self.launches_open(at);
                    } else if open && self.menu.is_none() {
                        self.screen = Some((at, reading));
                        self.set_menu(Some(Menu::Screen));
                    } else if self.menu == Some(Menu::Screen) && self.screen.as_ref().is_some_and(|s| s.0 == at) {
                        self.screen = Some((at, reading));
                    } else if open && self.menu != Some(Menu::Inventory) {
                        // (another menu came first: the panel is not shown, so its readings stop; the inventory's own
                        // closing sends the Close, which a Close now would send early, putting its grid away)
                        self.link.send(ToServer::Close);
                    }
                }
                Recv::Msg(ToClient::Satellites(v)) => self.globe.sats = v,
                Recv::Msg(ToClient::Launches(o)) => self.launches_told(o),
                Recv::Msg(ToClient::Places(v)) => self.globe.places = v,
                // single blocks of a big build set (ADR 0616, a yard in orbit): in the physics' copy, then as drawn
                Recv::Msg(ToClient::Cells(v)) => {
                    crate::rigid::set(&mut self.world, &mut self.rigid, &v, self.posed_at);
                    self.slips.set(&self.world, &v, Instant::now());
                }
                // the ship a yard's cranes build (ADR 0626)
                Recv::Msg(ToClient::Slipway { body, lo, dims, cells }) => self.slips.told(body, lo, dims, cells),
                Recv::Msg(ToClient::Voyage { to, eta, pace, pods, way, gone }) => (self.voyage, self.crossed) = (Some((to, eta, Instant::now(), pace, pods)), (way, gone)),
                Recv::Msg(ToClient::Berth(b)) => self.berthed(b),
                // a yard's store (ADR 0616): its chest's window, which stands in no cell here
                Recv::Msg(ToClient::Opened { at, by, aboard }) => {
                    if self.menu.is_none() {
                        if aboard.is_some_and(|a| BLOCKS.get(a.1).is_some_and(|d| d.window.as_deref() == Some("workbench"))) {
                            self.bench = Some(at);
                        } else if aboard.is_some_and(|a| engine::recipes::RECIPES.furnace(a.1).is_some()) {
                            self.furnace = Some((at, Default::default()));
                        } else {
                            self.doing = None;
                            self.chest = Some((at, vec![None; engine::items::CHEST_SLOTS]));
                        }
                        (self.store, self.store_aboard) = (Some(by.into()), aboard);
                        self.lifted = None;
                        self.set_menu(Some(crate::menu::Menu::Inventory));
                    }
                }
                Recv::Msg(ToClient::Stores(t)) => self.stores_told(t),
                // (one made is heard; the first word since the join is no news)
                Recv::Msg(ToClient::Boosts(b)) => {
                    if self.book.boosts.replace(b).is_some_and(|had| b.count().0 > had.count().0) {
                        self.audio.play("ui.done", None, 1.0, 1.0, false);
                    }
                }
                Recv::Msg(ToClient::Rules(r)) => self.rules = r,
                Recv::Msg(ToClient::Tally(t)) => self.tally = Some(t),
                Recv::Msg(ToClient::Factory(o)) => self.factory.told = Some(o),
                Recv::Msg(ToClient::Signs(v)) => {
                    v.iter().for_each(|(b, s)| self.models.set_at_work(*b, *s == Some(engine::factory::Sign::Works)));
                    self.glints.told(v);
                }
                Recv::Msg(ToClient::Alarms(v)) => self.alarms.list = v,
                Recv::Msg(ToClient::Ping { id, name, at }) => self.pinged(id, name, at),
                Recv::Msg(ToClient::Shared { by, spot }) => self.shared(by, spot),
                Recv::Msg(ToClient::SharedPlan { by, item }) => self.print_shared(by, item),
                Recv::Msg(ToClient::Find(f)) => {
                    self.find = f;
                    self.marks.retain(|m| m.colour != crate::nav::FIND_K);
                    // (told anew every ten seconds: the minutes on it need no clock of their own)
                    self.marks.extend(f.map(|f| crate::nav::find_mark(&self.world, &f)));
                }
                Recv::Msg(ToClient::Tethers(v)) => {
                    self.world.set_frames(&v);
                    self.models.tethers.told(v, std::time::Instant::now());
                }
                Recv::Msg(ToClient::Aways(v)) => self.models.tethers.away(v, std::time::Instant::now()),
                Recv::Msg(ToClient::Findings(v)) => self.globe.found(v),
                // what this player charted before, kept by the server (bugs/2026-11-30_20-01-19)
                Recv::Msg(ToClient::Charts(b)) => self.globe.merge(&b),
                Recv::Msg(ToClient::Marks { death, home }) => {
                    let find = self.marks.iter().position(|m| m.colour == crate::nav::FIND_K).map(|k| self.marks.remove(k));
                    self.marks = crate::nav::game_marks(&self.world, death);
                    self.marks.extend(find);
                    let home = home.map(|b| (b.body as usize, self.world.block_centre(b) - self.world.bodies[b.body as usize].centre));
                    if crate::nav::home_moved(&mut self.waypoints, &mut self.home, home) {
                        self.save_waypoints();
                    }
                }
                // the entries this ape has done (the ticks, ADR 0405); every entry is readable whatever this says
                Recv::Msg(ToClient::Journal(v)) => {
                    // an entry done in play shows on the goal's card with a sound (ADR 0410); a save's ticks come
                    // as the server's first message since the join (sent even empty) and are no news (`news`; one that ends an age
                    // shows the age-over pop-up)
                    let new = self.book.news(&v);
                    if let Some(k) = self.book.latest(&new) {
                        self.book.fresh = Some((k, Instant::now()));
                        self.audio.play("ui.done", None, 1.0, 1.0, false);
                    }
                }
                // (the air over lava the near gas warmed, ADR 0257)
                Recv::Msg(ToClient::WarmAir(v)) => {
                    self.world.warm_air = v.into_iter().collect();
                    self.gas_dirty |= self.overlays.shows(engine::overlay::Layer::Heat);
                }
                Recv::Msg(ToClient::Overlay(t)) => self.overlays.told(t),
                Recv::Msg(ToClient::Rooms(v)) => self.world.rooms = v.into_iter().collect(),
                Recv::Msg(ToClient::DevHot(v)) => self.world.dev_hot = v.into_iter().collect(),
                // shafts and what they drive set turning or standing (the first machines): drawn working while they turn
                Recv::Msg(ToClient::Carts { seen, gone }) => self.told_carts(seen, gone),
                Recv::Msg(ToClient::Drone(t)) => self.told_drone(t),
                Recv::Msg(ToClient::Drones(v)) => self.told_drones(v),
                Recv::Msg(ToClient::Avatar(t)) => self.told_avatar(t),
                Recv::Msg(ToClient::Rovers { seen, gone }) => self.told_rovers(seen, gone),
                // the flying robots ([draft])
                Recv::Msg(ToClient::Robots { seen, gone, plans }) => {
                    plans.iter().for_each(|(b, m)| self.globe.laid(*b, *m));
                    self.robots.told(&self.world, seen, gone, plans);
                }
                Recv::Msg(ToClient::Turning(v)) => {
                    for (b, pace) in v {
                        if pace > 0 {
                            self.world.turning.insert(b, pace);
                        } else {
                            self.world.turning.remove(&b);
                        }
                        self.models.set_machine(b, self.world.fires.contains(&b), pace > 0);
                    }
                }
                // what lies on the conveyors ([draft]), put as the server has it; `lay_piles` moves it on
                Recv::Msg(ToClient::Belts { all, changed }) => {
                    if let Some(all) = all {
                        self.world.belts = engine::belt::Belts::of(all);
                    }
                    changed.into_iter().for_each(|(b, lane, c)| self.world.belts.told(b, lane as usize, c));
                }
                // the near gas's cells for the 3D gas overlay (ADR 0337)
                Recv::Msg(ToClient::Gas(v)) => (self.gas_cells, self.gas_dirty) = (v, true),
                // a dial's alarm (ADR 0614)
                Recv::Msg(ToClient::Alarm(p)) => {
                    self.audio.play("dial.alarm", Some(DVec3::from_array(p)), 1.0, 1.0, false);
                }
                // the dials' numbers (ADR 0615)
                Recv::Msg(ToClient::Dials { ships, walls }) => {
                    let told = &mut self.world.told_dials;
                    for (b, r) in ships {
                        match r { Some(r) => told.ships.insert(b, r), None => told.ships.remove(&b) };
                    }
                    for (b, v) in walls {
                        match v { Some(v) => told.walls.insert(b, v), None => told.walls.remove(&b) };
                    }
                }
                // the pipes' water (ADR 0418): what the look-at panel reads for a pipe
                Recv::Msg(ToClient::Pipes(v)) => {
                    let valve = engine::blocks::BLOCKS.id("safety valve");
                    let near = |b: Block| engine::pipes::FACES.map(|d| Block { pos: b.pos + d, ..b });
                    let mut valves = Vec::new();
                    for (b, fill, bar, steam, temp, flow, kind) in v {
                        // a cooling tower steams while its water is warm ([draft]: the server cools it by boiling some off)
                        if BLOCKS.get(self.world.block(b)).and_then(|d| BLOCKS.get(d.upright())).is_some_and(|d| d.name == "cooling tower") {
                            self.models.set_state(b, (fill > 0 && temp >= 30).then_some("working"));
                        }
                        if (fill, bar, steam) == (0, 0, 0) {
                            self.world.told_pipes.remove(&b);
                        } else {
                            self.world.told_pipes.insert(b, (fill, bar, steam, temp, flow, kind));
                        }
                        valves.extend(near(b).into_iter().filter(|n| self.world.block(*n) == valve));
                    }
                    // a safety valve on a line blows off while a pipe beside it is told over its pressure: the server told the
                    // pressure it let steam out at (ADR 0445)
                    for n in valves {
                        // (a pipe or tank only: a boiler's inlet is never vented)
                        let blows = near(n).iter().any(|p| engine::pipes::is_cell(self.world.block(*p)) && self.world.told_pipes.get(p).is_some_and(|t| t.2 as i64 > engine::pipes::VALVE_BAR));
                        self.models.set_state(n, blows.then_some("working"));
                    }
                }
                // the steel boilers' water and demand (ADR 0430): what holds one back, in its window and the look-at panel
                Recv::Msg(ToClient::Boilers(v)) => {
                    for (b, water, used) in v {
                        if (water, used) == (100, 100) {
                            self.world.told_boilers.remove(&b);
                        } else {
                            self.world.told_boilers.insert(b, (water, used));
                        }
                    }
                }
                // the looked-at cable's reading (ADR 0443): kept only for the cell looked at now (a late one for a cell
                // left is dropped); the look-at panel shows it while the look is on that cell
                // the looked-at machine's reading ([draft]), kept as a cable's is
                Recv::Msg(ToClient::Gauge { at, gauge }) => {
                    if self.sensed.cable == Some(at) {
                        self.world.told_gauge = Some((at, gauge));
                    }
                }
                Recv::Msg(ToClient::Cable { at, flow, limit, loss, heat, leak }) => {
                    if self.sensed.cable == Some(at) {
                        self.world.told_cable = Some((at, flow, limit, loss, heat, leak));
                    }
                }
                // furnaces' heat (ADR 0276): their light glows by it
                Recv::Msg(ToClient::Heats(v)) => {
                    for (b, h) in v {
                        self.models.set_heat(b, h as f32);
                        if h > 0 {
                            self.world.told_heat.insert(b, h);
                        } else {
                            self.world.told_heat.remove(&b);
                        }
                        // a steel boiler near its valve's pressure blows off, or whistles with no valve (ADR 0402)
                        // (the cell is kept with it: once the boiler is gone its pattern no longer says where it was)
                        let valve = engine::boiler::valve_cell(&self.world, b).filter(|_| h as f32 >= engine::boiler::VALVE && self.world.edit(b).is_some_and(engine::boiler::formed));
                        if let Some(over) = valve {
                            // (its valve put in another place: the old one is quiet)
                            if let Some(old) = self.blowing.insert(b, over).filter(|o| !self.blowing.values().any(|v| v == o)) {
                                self.models.set_state(old, None);
                            }
                            self.models.set_state(over, Some("working"));
                        } else if let Some(over) = self.blowing.remove(&b) {
                            // (a valve in a wall two boilers share blows while either does, ADR 0477)
                            if !self.blowing.values().any(|v| *v == over) {
                                self.models.set_state(over, None);
                            }
                        }
                    }
                }
                // each body's whole air and liquids (ADR 0333): the map's panels
                Recv::Msg(ToClient::Totals(t)) => {
                    // each body's air at rest as its whole air makes it now, as the server's world has it (ADR 0333)
                    let of = |b: usize| t.iter().find(|x| x.body as usize == b).and_then(|x| x.air).map(|a| a.gases());
                    self.world.gases = (0..self.world.bodies.len()).map(of).collect();
                    self.globe.totals = t;
                }
                // the other players' dev tool beams (ADR 0361; `fits` checked them), drawn by `dev_frame`
                Recv::Msg(ToClient::Radiation { dose, rate, storm }) => self.rad = (dose, rate, storm, Instant::now()),
                Recv::Msg(ToClient::Beams(v)) => (self.dev.others, self.dev.others_at) = (v, self.start.elapsed().as_secs_f64()),
                // ground melted by a strike, or cooled a stage: every chunk over it meshed again
                Recv::Msg(ToClient::Melts(v)) => {
                    for (b, m) in v {
                        if (b as usize) < self.world.bodies.len() {
                            // only the ring its front ran over since the last told, else all of it (by this list: a
                            // singleplayer server has changed the body itself, which is this one, already)
                            let was = self.melted.iter().find(|o| o.0 == b && o.1.dir == m.dir && o.1.born == m.born).map(|o| o.1);
                            let from = was.filter(|o| o.stage == m.stage).map_or(0.0, |o| o.reach);
                            self.melted.retain(|o| Some(o.1) != was);
                            self.melted.push((b, m));
                            self.world.set_melt(b as usize, m);
                            if b == 0 {
                                self.falls.ground_changed();
                            }
                            // (those gone under a younger one: vents lay them for as long as the world runs)
                            let left = self.world.bodies[b as usize].melts();
                            self.melted.retain(|o| o.0 != b || o.1.born == m.born || left.iter().any(|l| l.dir == o.1.dir && l.born == o.1.born));
                            // (a planet that cooled a step: only where its ground turns)
                            let r = self.world.bodies[b as usize].radius;
                            match was.filter(|o| o.reach == m.reach && o.stage < m.stage && m.is_whole(r) && !m.done(r)) {
                                Some(o) => self.streamer.touch_cooled(&self.world, b, &m, o.stage),
                                None => self.streamer.touch_ring(&self.world, b, m.dir, from, m.reach + 64.0),
                            }
                            let body = &self.world.bodies[b as usize];
                            self.globe.set_scars(b as usize, body.scars(), body.melts(), body.radius);
                        }
                    }
                }
                // scars on the land (ADR 0351): its heights made again, every chunk over it meshed again
                Recv::Msg(ToClient::Scars(v)) => {
                    for (b, s) in v {
                        if (b as usize) < self.world.bodies.len() {
                            self.world.add_scar(b as usize, s);
                            if b == 0 {
                                self.falls.ground_changed();
                            }
                            self.streamer.touch_region(&self.world, b, s.dir, 3.0 * s.radius + 64.0);
                            let body = &self.world.bodies[b as usize];
                            self.globe.set_scars(b as usize, body.scars(), body.melts(), body.radius);
                        }
                    }
                }
                // the sea at another level: drawn at it at once, and the chunks of the layer it left and the one it is in meshed again
                Recv::Msg(ToClient::Tide { body, steps }) => {
                    if let Some(rest) = self.world.bodies.get(body as usize).and_then(|b| b.sea) {
                        // (the server's own body stands there, or further, already)
                        if self.own_server {
                            self.world.water.forget_generated(body);
                        } else {
                            self.world.set_tide(body as usize, steps);
                        }
                        let was = self.tides.insert(body, steps).unwrap_or(0);
                        let level = |k: i32| rest + k as f64 / engine::world::tide::STEPS_A_LAYER as f64;
                        self.streamer.touch_sea(body, level(was), level(steps));
                        self.resea = self.world.water.tiles_of(body);
                        if body == 0 && level(was).floor() != level(steps).floor() {
                            self.falls.ground_changed();
                        }
                    }
                }
                // a body lighter or heavier by what was dug: it pulls so
                // what this player copied, in hand now
                Recv::Msg(ToClient::Plan(p)) => self.print_copied(p),
                Recv::Msg(ToClient::Mass { body, kg }) => {
                    if let Some(b) = self.world.bodies.get(body as usize) {
                        b.set_gone(kg);
                    }
                }
                // furnaces holding a crucible (ADR 0325): drawn standing in the fire
                Recv::Msg(ToClient::Pots(v)) => {
                    for (b, on) in v {
                        self.models.set_pot(b, on);
                    }
                }
                Recv::Msg(ToClient::Fires(v)) => {
                    let mut whoosh = false;
                    for (b, on) in v {
                        self.models.set_machine(b, on, self.world.turning.contains_key(&b));
                        // (what the felt temperature's rays see burn, ADR 0251)
                        if on {
                            // a fireplace or furnace kindled catches with a whoosh, once a message (ADR 0447)
                            if self.world.fires.insert(b) && !whoosh && engine::recipes::RECIPES.furnace(self.world.block(b)).is_some() {
                                whoosh = self.audio.play("torch.light", Some(self.world.block_centre(b)), 0.8, 1.0, false);
                            }
                        } else {
                            self.world.fires.remove(&b);
                        }
                        // (a burning cell of fire that spreads keeps its block and glows as the fire does)
                        crate::fx::glow(&mut self.world, b, on);
                    }
                }
                // snow, ice and rock in eighths (ADR 0189): the slabs are laid again once, not each frame
                Recv::Msg(ToClient::Layers(v)) => {
                    self.world.snow.apply(&v);
                    self.slabs_at = None;
                }
                // a snow block over a plant gone: the cell is generation's again, its plant drawn
                Recv::Msg(ToClient::Unedit(v)) => {
                    for b in v {
                        self.world.put_edit(b, None);
                        self.streamer.touch_block(&self.world, b);
                        self.globe.touch(b);
                        self.overlays.edited(b);
                    }
                }
                Recv::Msg(ToClient::Welcome { .. } | ToClient::Map { .. }) => {}
                // (what was derived from the old rows follows `live::rev`, below, whoever applied them)
                Recv::Msg(ToClient::Defs { blocks, items }) => {
                    if let Err(e) = engine::live::apply(&blocks, &items) {
                        eprintln!("[technoape] data: the server's rows refused, the rows before stay: {e}");
                    }
                }
                Recv::Msg(ToClient::Needs { at, why }) => {
                    if self.sensed.cable == Some(at) {
                        self.world.told_needs = why.map(|(w, item)| (at, w, item));
                    }
                }
                Recv::Msg(ToClient::Inside { at, inside }) => {
                    if self.sensed.cable == Some(at) {
                        self.world.told_inside = Some((at, inside));
                        // (on the panel at once)
                        self.sensed.at = None;
                    }
                }
                Recv::Msg(ToClient::Notice(n)) => {
                    let n = self.hungry(n);
                    self.notice(n);
                }
                Recv::Msg(ToClient::Chat(text)) => {
                    for line in text.lines() {
                        // (with stderr kept in F1's ring, `chat_line` puts it there already)
                        if !crate::console::captured() {
                            eprintln!("[chat] {line}");
                        }
                        self.chat_line(line.to_string());
                    }
                }
                Recv::Empty => break,
                Recv::Closed => {
                    if self.reconnect.is_some() {
                        break;
                    }
                    eprintln!("[technoape] the server closed the connection");
                    // a remote server's (connect=) is tried again under "Connection lost"; singleplayer's ends the run
                    // (a rejoined run the server closed again before it was let in keeps the tries already used,
                    // `rejoin=`, so a port that answers and hangs up is not tried forever)
                    if let Some(addr) = self.args.0.get("connect").filter(|_| self.run == "play") {
                        let used = if self.spawned { 0 } else { self.args.get("rejoin", 0usize) };
                        self.reconnect = Some((crate::reconnect::Reconnect::new(crate::menu::server_addr(addr), used), now));
                        self.rejoin_used = used;
                        self.set_menu(Some(Menu::Lost));
                        break;
                    }
                    self.finish();
                    return false;
                }
            }
        }
        // (a harbour's tiles spread over the frames: some 0.1 ms each)
        wet_tiles.extend(self.resea.split_off(self.resea.len().saturating_sub(8)));
        wet_tiles.sort_unstable();
        wet_tiles.dedup();
        self.water.update(&self.world, &wet_tiles, self.start.elapsed().as_secs_f32());
        // the server answered a try: joined again as the same player, the way the title's Multiplayer joins
        if let Some((r, at)) = &mut self.reconnect {
            if r.tick((now - *at).as_secs_f64()) == crate::reconnect::Step::Rejoin {
                let addr = r.addr.clone();
                eprintln!("[technoape] {addr} answers again: joining");
                // the same name the first join gave (`Hello`), and what the joins so far count for: the tries that only waited for it cost none
                let (name, used) = (self.args.s("name", "player"), self.rejoin_used + crate::reconnect::REJOIN);
                // (and as before without files of its own, if it had none)
                let bare = (self.args.s("save", "") == "0").then(|| "save=0".to_string());
                self.start_again([format!("connect={addr}"), format!("name={name}"), format!("rejoin={used}")].into_iter().chain(bare).collect());
                return false;
            }
        }
        if (now - self.last_move).as_secs_f64() >= 1.0 / TICK_HZ {
            if self.run == "play" {
                self.send_steps();
            } else {
                // the benchmark runs fly: the camera position is sent as the player's position
                self.link.send(ToServer::Move { pos: p.pos.to_array(), fwd: p.fwd.as_vec3().to_array(), pitch: 0.0 });
            }
            self.last_move = now;
        }
        true
    }
}
