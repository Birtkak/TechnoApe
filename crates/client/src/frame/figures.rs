//! The effects, the ape, the others, the animals and the pieces drawn this frame.
use super::*;

impl App {
    /// The rivers' falls near the eye (`falls::Falls`).
    pub(super) fn near_falls(&mut self, at: DVec3) {
        let eye = (self.world.frame_at(at) == 0).then(|| at - self.world.bodies[0].centre);
        let now = self.start.elapsed().as_secs_f32();
        self.falls.step(&self.world, eye, &mut self.water, &mut self.streamer, now);
    }

    /// The water's mesh to the GPU where it changed.
    pub(super) fn load_water(&mut self) {
        let gpu = self.gpu.as_ref().unwrap();
        self.water.load_lava(&self.world, self.start.elapsed().as_secs_f32());
        let n = self.water.all.len().min(MAX_WQUADS);
        if std::mem::take(&mut self.water.changed) {
            // shortcut: past the cap the list is cut in map order, a far tile can go; when floods outgrow it
            if n < self.water.all.len() && !std::mem::replace(&mut self.water.cut_told, true) {
                eprintln!("[technoape] water: {} quads, the buffer holds {MAX_WQUADS}: the rest are not drawn", self.water.all.len());
            }
            gpu.queue.write_buffer(&gpu.wquads, 0, bytemuck::cast_slice(&self.water.all[..n]));
            self.wquad_opaque = self.water.all[..n].iter().any(|q| q.info >> 10 != 0);
        }
        for r in self.water.dirty.drain(..) {
            let r = r.start.min(n)..r.end.min(n);
            if !r.is_empty() {
                self.wquad_opaque |= self.water.all[r.clone()].iter().any(|q| q.info >> 10 != 0);
                gpu.queue.write_buffer(&gpu.wquads, (r.start * std::mem::size_of::<water::WQuad>()) as u64, bytemuck::cast_slice(&self.water.all[r]));
            }
        }
        self.wquad_n = n as u32;
    }

    /// The whirlwinds of hot dry ground round the camera (ADR 0633; engine `whirl`): by day on the
    /// home where the place and its air are fit, and on a world of dust storms (Mars) between its storms.
    fn whirlwinds(&mut self, p: &Pose, dt: f32) {
        let i = self.world.frame_at(p.pos);
        let Some(b) = self.world.bodies.get(i) else { return self.fall.whirls(&mut self.fx, &self.world, 0, p.pos, &[], dt) };
        let at = (p.pos - b.centre).normalize_or(DVec3::Y);
        let t = self.world.time;
        let to_sun = (self.world.from_inertial(i, self.world.sky.sun(t)) - b.centre).normalize();
        let sun = at.dot(to_sun) as f32;
        let seed = self.world.bodies[0].baked_seed().unwrap_or(0) ^ i as u64;
        let all = self.args.get("whirls", 0) == 1;
        let mars = engine::duststorm::row(&self.world, i).is_some();
        let list = if b.over_top(p.pos) > 300.0 || self.home() == Menu::Title || !(all || sun > 0.3) {
            Vec::new()
        } else if all {
            engine::whirl::round(b, seed, at, t, |_, _, _| 1.0)
        } else if mars {
            let calm = 1.0 - engine::duststorm::thick(&self.world, i, t) as f32;
            engine::whirl::round(b, seed, at, t, |_, _, _| calm * ((sun - 0.3) / 0.2).min(1.0))
        } else if i == 0 {
            // (by the air over its own foot, which every player is sent alike, not by the air round this one)
            engine::whirl::round(b, seed, at, t, |f, x, y| {
                let d = b.dir(f as usize, x as f64 + 0.5, y as f64 + 0.5);
                let (Some([heat, wet]), Some(c)) = (engine::clutter::climate(b, f, x, y), crate::globe::sky_at(&self.sky.cur, d)) else { return 0.0 };
                let (cover, rain, wind, _, temp) = engine::weather::decode(c);
                let over_sea = (b.height(d) - b.sea.map_or(b.radius, |s| b.layer_r(s))).max(0.0) as f32;
                let temp = temp - engine::bake::air::Params::default().cool(over_sea);
                engine::whirl::fit(d.dot(to_sun) as f32, temp, heat, wet, cover, rain, wind[0].hypot(wind[1]))
            })
        } else {
            Vec::new()
        };
        self.fall.whirls(&mut self.fx, &self.world, i, p.pos, &list, dt);
    }

    /// The effects (ADR 0031): the water's spray, every particle moved on, the pool to the GPU.
    pub(super) fn draw_fx(&mut self, tick: Tick, p: &Pose, of_slot: &[u16; crate::gpu::MAX_BODIES]) {
        let Tick { dt, measuring, .. } = tick;
        self.fx_n = 0;
        self.shade_n = 0;
        self.plan_n = 0;
        self.gas_fx_n = 0;
        if self.fx.on {
            self.fx.follow(self.settings.at(S::Particles));
            self.water.spray(&self.world, &of_slot, dt as f32, &mut self.fx);
            // the weather (ADR 0076): the wind on light particles, rain or snow round the camera on the planet
            if let Some(a) = self.air.filter(|_| self.world.frame_at(p.pos) == 0) {
                self.fx.wind_on = 0;
                self.fx.wind = crate::weather::wind_at((p.pos - self.world.bodies[0].centre).normalize(), a.wind).as_vec3();
                self.fall.drops(&mut self.fx, &self.world, p.pos, &a, self.settings.at(S::Rain), dt as f32);
            } else {
                let gale = engine::hurricane::wind(&self.world, p.pos);
                (self.fx.wind, self.fx.wind_on) = (gale.as_vec3(), self.world.frame_at(p.pos) as u16);
                let hard = engine::methane::rain(&self.world, p.pos);
                if hard > 0.0 {
                    self.fall.methane(&mut self.fx, &self.world, p.pos, hard, gale, self.settings.at(S::Rain), dt as f32);
                }
                let acid = engine::acidrain::hard(&self.world, self.world.frame_at(p.pos), self.world.time);
                if acid > 0.0 {
                    self.fall.acid(&mut self.fx, &self.world, p.pos, acid, self.settings.at(S::Rain), dt as f32);
                }
            }
            self.whirlwinds(p, dt as f32);
            self.burning.step(&mut self.fx, &self.world, p.pos, self.start.elapsed().as_secs_f64());
            self.fx.step(&self.world, (dt as f32).min(0.1));
            self.cracks(self.start.elapsed().as_secs_f64());
            self.lay_rigid();
            // (last: its contact shadows are the buffer's last quads, `shade_n` below)
            // (what lies on the conveyors, moved as the server moves it)
            let mut belts = std::mem::take(&mut self.world.belts);
            // (in two halves on a slow frame: on a fast belt a step may be no longer than a `GAP`)
            let dt = (dt as f32).min(0.1);
            let n = (dt / 0.05).ceil();
            (0..n as u32).for_each(|_| drop(belts.step(&self.world, dt / n)));
            self.world.belts = belts;
            self.lay_piles();
            let now = self.start.elapsed().as_secs_f64();
            self.fx.lay_first(self.glides.iter().map(|(g, _)| g.gpu(now, self.world.bodies[g.to.body as usize].mantle)));
            let gpu = self.gpu.as_ref().unwrap();
            // the gas after all of it, sorted from the eye in each body's frame, by the body's slot
            let (world, cf) = (&self.world, self.world.frame_at(p.pos));
            // (kept from one billow to the next: they are mostly one body's; one without a slot is not drawn)
            let mut last = (u32::MAX, Vec3::ZERO);
            let eye_in = |s: u32| {
                if let Some(&bi) = of_slot.get(s as usize).filter(|_| last.0 != s) {
                    let (r, off) = world.place(cf, bi as usize);
                    last = (s, (r * (p.pos - world.nominal(cf)) + off - world.bodies[bi as usize].centre).as_vec3());
                }
                last.1
            };
            let gas = self.fx.gas_last(eye_in, MAX_FX);
            let d = self.fx.drawn();
            let k = d.len().min(MAX_FX);
            if k > 0 {
                gpu.queue.write_buffer(&gpu.fx_buf, 0, bytemuck::cast_slice(&d[..k]));
            }
            self.fx_n = (k - gas) as u32;
            self.gas_fx_n = gas as u32;
            // the contact shadows lie last (piles::lay); those the cap cut off are not drawn
            self.shade_n = self.fx.shades.saturating_sub(d.len() - k) as u32;
            self.plan_n = self.fx.ghosts.saturating_sub((d.len() - k).saturating_sub(self.fx.shades)) as u32;
            if measuring {
                self.samples.fx_live += k as u64;
            }
        }
    }

    /// The models (ADR 0047): this frame's pieces; the bodies whose bounce light goes along with them.
    pub(super) fn draw_models(&mut self, tick: Tick, eye: &Pose, p: &Pose, up: DVec3, cf: usize, cams: &[(DVec3, glam::DMat3)], proxies: &[crate::proxy::Proxy]) -> Vec<crate::gi::Mover> {
        let Tick { dt, measuring, .. } = tick;
        self.film_craft(p, dt);
        self.models.rovers = self.rovers_shown(p.pos, dt);
        self.models.swimmers = std::mem::take(&mut self.ocean.show);
        let gpu = self.gpu.as_ref().unwrap();
        // The models (ADR 0047): the watcher's newest, then this frame's pieces (timed under "table"); a spectator has
        // no hand (ADR 0202); a grapple gun whose hook is out is drawn without it.
        let out = self.hook.is_some();
        let hand = self.hand_shown_now().then(|| self.inv.get(self.slot).copied().flatten().map(|s| if out { crate::models::FIRED.into() } else { crate::models::stack_name(s) }));
        let off_name = self.inv.get(engine::items::OFFHAND).copied().flatten().map(crate::models::stack_name);
        // the held cubes (2026-12-06): a block with no model of its own in the hand or the offhand is drawn as its
        // painting's cube, built for this frame's hand alone (models.rs `want_held`)
        let hand_block = hand.as_ref().and_then(|s| s.as_deref()).filter(|n| crate::models::block_in_hand(n));
        let off_block = off_name.as_deref().filter(|n| crate::models::block_in_hand(n));
        // (and in the hands of the players' figures near: this one's own from outside and in the inventory, and the others')
        let own = (self.third() || self.menu == Some(Menu::Inventory)).then(|| self.inv.get(self.slot).copied().flatten().map(|s| crate::models::stack_name(s).into_owned())).flatten();
        let others = self.globe.others.iter().filter(|o| self.run == "play" && o.id != self.globe.id);
        let theirs = crate::models::blocks_in_hands(others.map(|o| (DVec3::from_array(o.pos).distance(p.pos), [o.hand, o.off])));
        self.models.want_held(hand_block.into_iter().chain(off_block).chain(own.as_deref().filter(|n| crate::models::block_in_hand(n))).chain(theirs.iter().map(String::as_str)));
        // the pieces in the cells (ADR 0420): each one's model, built when it is first seen
        // shortcut: every model cell walked a frame; the near ones kept apart when a world holds many machines
        // (and those in the pack, for the hand and the slots' pictures, and those lying in piles)
        let packed = self.inv.iter().flatten().chain(self.piles.values().flatten().flatten()).map(|s| s.item);
        let mut cuts: Vec<(u16, engine::cut::Cut)> = self.world.models.values().copied().chain(packed).filter(|id| engine::cut::is(*id)).filter_map(|id| Some((id, *self.world.cuts.get(id)?))).collect();
        cuts.sort_by_key(|c| c.0);
        cuts.dedup_by_key(|c| c.0);
        self.models.want_cuts(cuts);
        self.models.take(&gpu.device, &gpu.queue, &gpu.mquads);
        // the swing: its action's own curve (data/hand.toml `[place]` and the rest)
        let swing_t = self.start.elapsed().as_secs_f64();
        let (swing, kind) = (engine::hand::HAND.curve_at(self.swing.0, swing_t - self.swing.1), self.swing.0);
        // the look's lag on the hand: how fast it turns, eased to nothing (data/hand.toml's sway, 2026-12-06)
        {
            let dt_s = dt.clamp(1.0 / 1000.0, 0.1);
            let right = p.fwd.cross(up).normalize();
            // (the speed by the frame's own seconds: after a hitch a short look change is a slow turn, not a fast one)
            let v = self.hand_look.map_or(DVec3::ZERO, |prev| (p.fwd - prev) / dt.max(1.0 / 1000.0));
            let sway = engine::hand::HAND.now().sway;
            let want = [-v.dot(right) * sway, -v.dot(up) * sway];
            for (o, w) in self.hand_off.iter_mut().zip(want) {
                *o += (w - *o) * (1.0 - (-dt_s * 16.0).exp());
                *o = o.clamp(-0.06, 0.06);
            }
            self.hand_look = Some(p.fwd);
            // the water of a bucket in hand follows the hand and the steps, as far as the setting lets the hand move
            let share = self.settings.get(crate::settings::S::HeadBob) / 100.0;
            let (phase, pace) = self.body.gait();
            let want = [self.hand_off[0] * 5.0 + 0.1 * pace.min(1.5) * phase.sin(), self.hand_off[1] * 5.0];
            self.models.slosh.step(want.map(|w| (w * share) as f32), dt_s as f32);
        }
        let now = Instant::now();
        let herd: Vec<crate::models::Beast> = self
            .animals
            .iter()
            .filter_map(|(id, (a, _, _))| {
                let (model, _, scale) = self.kinds.get(a.kind as usize)?.as_ref()?;
                let since = self.animal_hits.get(id).map_or(f32::MAX, |h| now.duration_since(*h).as_secs_f32());
                let pos = self.animal_at(*id, now)?;
                // (asked only while it may be hurt anew)
                let blow = if since < 0.5 { self.blow_on(*id, pos, *scale, now) } else { None };
                Some(crate::models::Beast { blow, id: *id, model: model.clone(), act: a.act, pos, fwd: DVec3::from_array(a.fwd.map(f64::from)), scale: *scale, hurt: a.hurt, since, look: 0.0 })
            })
            .collect();
        // calm animals near watch this player (ADR 0269): each neck eased after them, not a spectator nor the dead
        let mut herd = herd;
        let watched = !self.spectator && self.dead.is_none() && self.run == "play" && self.world.frame_at(self.me.pos) == 0;
        let dt_w = (self.start.elapsed().as_secs_f64() - self.watch_t).clamp(0.0, 0.1);
        self.watch_t = self.start.elapsed().as_secs_f64();
        let drawn: std::collections::HashSet<u32> = herd.iter().map(|b| b.id).collect();
        self.watch.retain(|id, _| drawn.contains(id));
        for b in &mut herd {
            let up = engine::phys::up(&self.world, b.pos);
            let (y, z) = self.watch.entry(b.id).or_insert((0.0, b.fwd));
            *z = crate::watch::turn_to(*z, b.fwd, up, dt_w);
            b.fwd = *z;
            let want = if watched { crate::watch::target(b.act, self.me.pos - b.pos, up, b.fwd) } else { 0.0 };
            // with nobody to watch, a standing one looks about now and then (ADR 0270)
            // (played runs only: a filmed or measured one keeps its animals' heads ahead, the review of 0270)
            let want = if want == 0.0 && b.act == 0 && self.run == "play" { crate::watch::glance(b.id, self.watch_t) } else { want };
            *y = crate::watch::ease(*y, want, dt_w);
            b.look = if y.abs() < 1e-3 { 0.0 } else { *y };
        }
        // Players' figures (ADR 0209): own in third person, from the camera (not on the title, or camera in head: ADR
        // 0208); the roster's others within 128 m, eased, in their name's look.
        let looks = &self.models.looks;
        let seed = self.seed;
        // Look: the server's per-player look (ADR 0212) if this client has its model; else the name's look.
        let worn = &self.worn;
        let look = |id: u32, name: &str| {
            crate::looks::worn_look(looks, worn.get(&id), seed, name)
        };
        let me = self.globe.id;
        let my_name = self.globe.others.iter().find(|o| o.id == me).map_or_else(|| self.args.s("name", "player"), |o| o.name.clone());
        let mine = engine::items::seen_worn(&self.inv);
        self.models.look = look(me, &my_name);
        let clock = self.start.elapsed().as_secs_f64();
        let item = |id: u16| (id != 0).then(|| engine::items::ITEMS.name(id).to_string());
        // (a hand that eats from the pack puts no tool to the mouth)
        let food = |id: u16| id == 0 || engine::items::ITEMS.get(id).is_some_and(|d| d.feeds > 0);
        let mut figures = Vec::new();
        if self.third() && self.home() != Menu::Title && p.pos.distance(eye.pos) > 0.6 && self.dead.is_none() {
            use engine::net::{gesture, Mover};
            let feet = eye.pos - eye.up * self.eye_h();
            let speed = (self.me.vel - eye.up * self.me.vel.dot(eye.up)).length();
            let wet = self.world.fluid_surface(feet + eye.up * (phys::HEIGHT * 0.5)).is_some();
            let state = if self.flying { Mover::FLYING } else { 0 } | if !self.flying && (self.me.on_ground || crate::looks::held_up(&self.world, feet)) { Mover::GROUND } else { 0 } | if wet { Mover::SWIMMING } else { 0 };
            let (clip, t, lean) = crate::looks::clip_at(speed, state, self.strode, clock);
            let held = self.inv.get(self.slot).copied().flatten();
            let fed = food(held.map_or(0, |s| s.item));
            let eats = clock - self.meal_at < gesture::EAT_S || fed && clock - self.ate_at < gesture::EAT_S;
            let held = held.filter(|_| fed || !eats).map(|s| crate::models::stack_name(s).into_owned());
            let pitch = eye.fwd.dot(eye.up).clamp(-1.0, 1.0).asin() as f32;
            // lain on a bed: on its back along it (the developer, 2026-11-28)
            let berth = self.rests_aboard(feet);
            let chair = berth.is_some_and(|b| b.is_none()) || crate::looks::sat(&self.world, feet);
            let ((feet, fwd), clip, lean, pitch) = match berth.flatten().or_else(|| crate::looks::lain(&self.world, feet)) {
                Some(l) => (l, crate::looks::LIE, crate::looks::LIE_LEAN, 0.0),
                None => ((feet, eye.fwd), clip, lean, pitch),
            };
            let sits = crate::models::Sits::of(chair, self.gestures.on);
            // (this player's own hurt: its health, and its flinch from when it last fell, ADR 0229)
            let max = engine::vitals::MAX;
            let (hurt, since) = (engine::net::hurt_share(max - self.vitals.0.min(max), max), self.flash[0].0.elapsed().as_secs_f32());
            figures.push(crate::models::Figure { id: me, look: self.models.look.clone(), body: cf, at: feet - p.pos, fwd, up: eye.up, clip, t, pass: self.models.hand, pitch, swing: if out { crate::grapple::ARM_OUT } else { swing }, lean, item: held.map(|n| if out { crate::models::FIRED.into() } else { n }), off: off_name.clone().map(|n| n.into_owned()), pack: None, hurt, since, crouch: (self.crouch_eye / phys::CROUCH_EYE) as f32 * crate::models::CROUCH_LEAN, look_side: 0.0, arm: self.gestures.on & !gesture::SIT | if eats { gesture::EAT } else { 0 }, sits, rides: None });
        }
        // (in play only: a benchmark run's fifty players stay shadows, its numbers as they were)
        let play = self.run == "play";
        let hooks = &self.hooks;
        let within = self.watched_id(); // (watch=: the view is in its head)
        // (who is on wings, by id: `looks::soars`)
        let mut soaring: Vec<u32> = Vec::new();
        for o in self.globe.others.iter().filter(|o| play && o.id != me && Some(o.id) != within) {
            // (a dead one lies as its body, ADR 0231)
            let aboard = self.seen.get(&o.id).and_then(|s| self.seen_aboard(s, now));
            let Some(s) = self.seen.get_mut(&o.id).filter(|s| s.hurt < 255) else { continue };
            let (feet, fwd, speed) = s.at(now);
            // (aboard this player's ship: as far as it walked in there, where the ship is drawn)
            let (feet, speed, up) = aboard.unwrap_or_else(|| (feet, speed, self.world.up_at(feet)));
            s.strode += speed * dt;
            let s = *s;
            let body = self.world.frame_at(feet);
            // (between two bodies, in the frame of none: from the camera itself)
            let cam = match cams.get(body) {
                Some(c) => c.0,
                None if cf == body => p.pos,
                None => continue,
            };
            if feet.distance(cam) > 128.0 {
                continue;
            }
            use engine::net::{gesture, Mover};
            let aloft = s.state & (Mover::GROUND | Mover::FLYING | Mover::SWIMMING) == 0;
            let state = s.state | if aloft && crate::looks::held_up(&self.world, feet) { Mover::GROUND } else { 0 };
            let (clip, t, lean) = crate::looks::clip_at(speed, state, s.strode, clock + o.id as f64 * 0.37);
            if crate::looks::soars(s.along(self.world.up_at(feet)), state) && aboard.is_none() && hooks.get(&o.id).is_none_or(|h| clock - h.2 >= crate::grapple::TOLD_S) && phys::wing_air(&self.world, feet).is_some() {
                soaring.push(o.id);
            }
            let berth = self.rests_aboard(feet);
            let chair = berth.is_some_and(|b| b.is_none()) || crate::looks::sat(&self.world, feet);
            let ((feet, fwd), clip, lean, pitch) = match berth.flatten().or_else(|| crate::looks::lain(&self.world, feet)) {
                Some(l) => (l, crate::looks::LIE, crate::looks::LIE_LEAN, 0.0),
                None => ((feet, fwd), clip, lean, s.pitch),
            };
            let sits = crate::models::Sits::of(chair, s.gesture);
            figures.push(crate::models::Figure {
                id: o.id,
                look: look(o.id, &o.name),
                body,
                at: feet - cam,
                fwd,
                up,
                clip,
                t,
                pass: crate::proxy::holder(&proxies, o.id) as u32,
                pitch,
                swing: if hooks.get(&o.id).is_some_and(|h| clock - h.2 < crate::grapple::TOLD_S) { crate::grapple::ARM_OUT } else { s.swing_at(now, clock) },
                lean,
                item: item(o.hand).filter(|_| s.gesture & gesture::EAT == 0 || food(o.hand)),
                off: item(o.off),
                pack: None,
                hurt: s.hurt,
                since: s.hit.map_or(f32::MAX, |h| now.duration_since(h).as_secs_f32()),
                crouch: if s.state & engine::net::Mover::CROUCH != 0 { crate::models::CROUCH_LEAN } else { 0.0 },
                look_side: 0.0,
                arm: s.gesture & !gesture::SIT,
                sits,
                rides: None,
            });
        }
        // each body comes round to where its player looks, its head there before it (one lain down lies as it lies)
        // (whose head the view is in has no figure drawn: its shadow comes round as its body would)
        let head = within.unwrap_or(me);
        self.turned.retain(|id, _| *id == head || figures.iter().any(|f| f.id == *id));
        if !figures.iter().any(|f| f.id == head) {
            let z = crate::watch::follow(crate::watch::facing(&self.turned, head, cf, eye.fwd), eye.fwd, eye.up, dt_w);
            self.turned.insert(head, (cf, z));
        }
        for f in figures.iter().filter(|f| f.lean == crate::looks::LIE_LEAN) {
            self.turned.insert(f.id, (f.body, f.fwd));
        }
        for f in figures.iter_mut().filter(|f| f.lean != crate::looks::LIE_LEAN) {
            let was = crate::watch::facing(&self.turned, f.id, f.body, f.fwd);
            let z = crate::watch::follow(was, f.fwd, f.up, dt_w);
            self.turned.insert(f.id, (f.body, z));
            f.look_side = crate::watch::angle(z, f.fwd, f.up) as f32;
            f.fwd = z;
        }
        // who sits in a rover (ADR 0627) sits in its seat as that is drawn, its head alone turned; a driver's hands are on the wheel
        for f in figures.iter_mut() {
            let Some((seat, way, up, drives)) = self.rover_sits(f.id) else { continue };
            let Some(cam) = cams.get(f.body) else { continue };
            let look = f.fwd * f.look_side.cos() as f64 + f.fwd.cross(f.up) * f.look_side.sin() as f64;
            f.at = seat - if f.id == me { p.pos } else { cam.0 };
            (f.look_side, f.fwd, f.up, f.rides, f.sits) = ((crate::watch::angle(way, look, up) as f32).clamp(-1.3, 1.3), way, up, Some(drives), None);
            (f.clip, f.t, f.lean, f.crouch) = (crate::looks::IDLE, clock, 0.0, 0.0);
            if drives {
                (f.item, f.off, f.swing, f.arm) = (None, None, 0.0, 0);
            }
        }
        // dressed (ADR 0300): this player in its own clothes slots, the others as the roster says
        let look = self.models.look.clone();
        self.models.look = self.models.dressed(&look, mine);
        for f in figures.iter_mut() {
            let wear = if f.id == me { Some(mine) } else { self.globe.others.iter().find(|o| o.id == f.id).map(|o| o.wear) };
            if let Some(w) = wear {
                let on = crate::looks::winged(w) && f.lean == 0.0 && f.sits.is_none() && f.rides.is_none() && if f.id == me { self.soarers.own.is_some() } else { soaring.contains(&f.id) };
                let down = self.soarers.lies(f.id, on, f.id == me, dt_w);
                if down > 0.0 && (f.lean == 0.0) {
                    (f.lean, f.pitch) = crate::looks::soar_pose(down, f.pitch, clock + f.id as f64 * 0.37);
                    f.clip = crate::looks::IDLE;
                }
                // (not lain on a bed: the pack would lie in the mattress)
                f.pack = crate::models::pack_seen(w).filter(|_| f.lean != crate::looks::LIE_LEAN);
                f.look = self.models.dressed(&f.look, w);
            }
        }
        self.soarers.keep(|id| figures.iter().any(|f| f.id == id));
        self.models.figures = figures;
        self.models.ropes = self.ropes(&eye);
        // (the cabin this player rides stands under its own feet)
        self.models.tethers.me = self.seat.is_some().then_some((self.globe.id, eye.pos - eye.up * self.eye_h()));
        self.models.carts = self.carts_shown();
        self.models.drones = self.drones_shown();
        let lain = lying(&mut self.corpses, &self.world, &mut self.fx, &self.models.corpse_mids, now);
        self.models.corpses = lain;
        // the tool in hand's wear, its head worn back (2026-11-28)
        self.models.held_wear = self.inv.get(self.slot).copied().flatten().and_then(crate::play::wear).map_or(0.0, |left| 1.0 - left);
        // (the wind as the plants take it: the air's here, none in another frame or a shot)
        // the lift ridden drawn under the rider's feet ([draft]): their height over its floor, 0.1 m up its cell
        let feet: Vec<DVec3> = self.seat.map(|(s, _)| s).into_iter().chain(self.models.figures.iter().filter(|f| f.body == cf).map(|f| p.pos + f.at)).collect();
        self.models.lifted = lifted(&self.world, &feet);
        self.models.hidden = self.mount.map(|m| m.at);
        self.models.wind = self.air.filter(|_| cf == 0 && self.shot.is_none()).map_or([0.0; 2], |a| a.wind);
        let open: Vec<_> = self.chest.iter().map(|c| c.0).chain(self.lids.iter().copied()).collect();
        self.models.lids(&self.world, &open, self.start.elapsed().as_secs_f64());
        self.models.frame(&self.world, &cams, cf, (p.pos, p.fwd, up), self.view.as_ref().map_or(self.start.elapsed().as_secs_f64(), |v| v.t), hand.as_ref().map(|n| {
            crate::models::Hand {
                item: n.as_deref(),
                swing,
                kind,
                mouth: crate::play::mouth(swing_t, self.ate_at),
                off: off_name.as_deref(),
                gait: self.body.gait(),
                t: swing_t,
                sway: [self.hand_off[0] as f32, self.hand_off[1] as f32],
                bob: (self.settings.get(crate::settings::S::HeadBob) / 100.0) as f32,
            }
        }), &herd, &mut self.fx, &mut self.audio);
        self.models.upload(&gpu.queue, &gpu.mpieces);
        // the bodies whose bounce light's history goes along with them (gi.rs `Mover`)
        let figures = self.models.figures.iter().filter(|f| f.body == cf).map(|f| crate::gi::Mover { key: (true, f.id), feet: f.at + p.pos, up: f.up, fwd: f.fwd, radius: 0.45, height: phys::HEIGHT as f32 + 0.1 });
        let beasts = herd.iter().filter(|_| cf == 0).filter_map(|b| {
            let [lo, hi] = self.models.list.iter().find(|l| l.0.name == b.model)?.0.bounds;
            Some(crate::gi::Mover { key: (false, b.id), feet: b.pos, up: b.pos.normalize(), fwd: b.fwd, radius: (hi.x - lo.x).max(hi.z - lo.z) * 0.5 * b.scale, height: (hi.y - lo.y) * b.scale })
        });
        let movers: Vec<crate::gi::Mover> = figures.chain(beasts).collect();
        if measuring {
            self.samples.model_quads += self.models.draws.iter().map(|d| d.quads as u64 * d.count as u64).sum::<u64>();
        }
        movers
    }

    /// Players' bodies in the traced scene (ADR 0119): this one's, the near roster, `bodies=n` more; `proxy=0` none.
    pub(super) fn proxies(&self, eye: &Pose, p: &Pose, up: DVec3, near_cams: &[DVec3]) -> Vec<crate::proxy::Proxy> {
        if self.args.get("proxy", 1u32) == 0 {
            Vec::new()
        } else {
            // Where the camera is drawn (eased between physics steps), not the last raw place, else the shadow trails a
            // step behind in fast flight (review of ADR 0119); the dead cast none (ADR 0231).
            let me = (self.run == "play" && self.home() != Menu::Title && self.dead.is_none() && self.watched_id().is_none() && self.drone.is_none() && self.avatar.is_none()).then(|| {
                let feet = eye.pos - eye.up * self.eye_h();
                (self.globe.id, feet, crate::watch::facing(&self.turned, self.globe.id, self.world.frame_at(feet), eye.fwd))
            });
            let extra: usize = self.args.get("bodies", 0usize);
            let side = up.any_orthonormal_vector();
            let fake = (0..extra).map(|k| {
                let a = k as f64 * 2.399963;
                let r = 3.0 + (k % 8) as f64;
                let d = (side * a.cos() + up.cross(side) * a.sin()) * r;
                engine::net::Player { id: u32::MAX - k as u32, name: String::new(), pos: (p.pos - up * phys::EYE + d).to_array(), fwd: (-d).normalize().as_vec3().to_array(), pitch: 0.0, hand: 0, wear: [0; 5], off: 0 }
            });
            // (the others where their figures are drawn, eased between the rosters, ADR 0209)
            let at = Instant::now();
            let (me_id, dead) = (self.globe.id, self.dead.is_some());
            let alive = |o: &&engine::net::Player| !(o.id == me_id && dead) && self.seen.get(&o.id).is_none_or(|s| s.hurt < 255);
            let eased = self.globe.others.iter().filter(alive).cloned().map(|mut o| {
                if let Some((feet, fwd)) = self.seen.get(&o.id).map(|s| (self.seen_feet(s, at), s.at(at).1)) {
                    let fwd = crate::watch::facing(&self.turned, o.id, self.world.frame_at(feet), fwd);
                    (o.pos, o.fwd) = (feet.to_array(), fwd.as_vec3().to_array());
                }
                o
            });
            let others: Vec<engine::net::Player> = eased.chain(fake).collect();
            crate::proxy::near(&self.world, me, &others, &near_cams, &|id| {
                // (the player's own figure is not drawn from its own eyes: how far down those are says it)
                match me.filter(|m| m.0 == id && !self.third()) {
                    Some((_, feet, _)) if crate::looks::sat(&self.world, feet) => crate::models::seated(1.0),
                    Some(_) => crate::models::seated((self.gestures.low / (phys::EYE - phys::SEAT_EYE)) as f32),
                    None => self.models.stature(id),
                }
            })
        }
    }
}
