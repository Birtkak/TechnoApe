//! Where the player or the run stands and looks this frame.
use super::*;

impl App {
    /// The player moved by the mouse and the keys, or a run's own path: where the eye is, before the camera behind it.
    pub(super) fn eye(&mut self, tick: Tick, keep: bool, path: Path) -> Pose {
        let Tick { dt, t, .. } = tick;
        self.posed_at = Instant::now();
        let Path { q, warm, speed, alt } = path;
        // (a camera drone flown takes the mouse and the keys, [draft]: `drone`)
        // (and so does the camera of photo mode)
        let flown = self.drone.is_some() || self.photo.is_some();
        let rises = if self.crosses() { dt } else { -dt };
        self.risen = (self.risen + rises / crate::play::RISE_S).clamp(0.0, 1.0);
        let (mx, my) = if self.run == "play" {
            let mouse = std::mem::take(&mut self.mouse);
            let mouse = self.gesture_look(mouse);
            let mouse = self.photo_look(mouse);
            self.drone_look(mouse)
        } else {
            (0.0, 0.0)
        };
        // (the star telescope looked through is gone, or left behind)
        if self.run == "play" && self.mount_gone() {
            self.mount_leave();
        }
        self.dock_look(mx != 0.0 || my != 0.0, dt);
        let a = &self.args;
        let p = if self.run == "play" {
            // the player: mouse turns the look, keys make the input, the shared physics moves the box here in
            // the same fixed steps as on the server, whose position wins when the two drift apart
            // C held: 3x zoom over ~0.1 s, to the telescope's set zoom; mouse slows to match. A menu takes the release
            // (bugs' review); a star telescope in use holds the look with no button (`telescope`).
            self.looking = (self.looking && self.telescope_in_hand() || self.mount.is_some()) && self.menu.is_none();
            let want = if self.looking { self.glass } else if self.zoomed { ZOOM } else { 1.0 };
            self.zoom += (want - self.zoom) * (1.0 - (-dt / 0.04).exp());
            // zoomed, the mouse turns as much slower, times the settings' own factor for it (C's at the most)
            let zs = 1.0 + (self.settings.get(S::ZoomSens) - 1.0) * ((self.zoom - 1.0) / (ZOOM - 1.0)).min(1.0);
            // (and the telescope's zoom: the view pans around the point at its speed)
            let sens = 0.0025 * self.settings.get(S::Sensitivity) * zs / (self.zoom * self.scope.map_or(1.0, |s| s.zoom));
            let my = if self.settings.on(S::InvertY) { -my } else { my };
            // the look is the player's own and turns in the steps, so no frame change makes it mean another way
            // (a telescope aboard moves off the world ahead, `App::mount_look`)
            let (mx, my) = match self.mount.as_mut().filter(|m| m.aboard.is_some() && self.voyage.is_some()) {
                Some(m) => {
                    m.off = [m.off[0] - mx * sens, m.off[1] - my * sens].map(|o| o.clamp(-1.5, 1.5));
                    (0.0, 0.0)
                }
                None => (mx, my),
            };
            self.turn -= mx * sens;
            // flight is creative's, a spectator's always (ADR 0202) and a suit's drive's while its helium-3 lasts, which the ground under the
            // feet ends; the server holds to that too
            self.flying = self.spectator || self.avatar.is_some() || self.flying && (self.creative || !self.me.on_ground && engine::items::drives(&self.inv).is_some());
            if !self.spectator && self.seat.is_none() && phys::free(&self.world, &self.me, self.flying) {
                // out here the mouse pitches the body itself, the head's tilt folded into it, and Q/E roll it
                self.tilt += std::mem::take(&mut self.pitch) - my * sens;
                let q = |a: Act| (!flown && self.settings.held(&self.keys, a)) as i32 as f64;
                self.roll += (q(Act::RollRight) - q(Act::RollLeft)) * ROLL * dt;
            } else {
                // (lain on a bed, the look goes no further down than a little under the level)
                self.pitch = (self.pitch - my * sens).clamp(if self.lies().is_some() { -0.35 } else { -1.55 }, 1.55);
            }
            // (a ship flown by hand rolls while they are held: the server turns it, `attitude`)
            let rolls = (self.steers() && self.flies() && !flown) as i32 as f32 * (self.settings.held(&self.keys, Act::RollRight) as i32 - self.settings.held(&self.keys, Act::RollLeft) as i32) as f32;
            let k = |a: Act| self.settings.held(&self.keys, a) as i32 as f32;
            let auto = a.get("autowalk", 0) == 1;
            let keys = crate::strides::Keys { forward: k(Act::Forward) > 0.0, back: k(Act::Back) > 0.0, jump: k(Act::Jump) > 0.0, crouch: k(Act::Down) > 0.0 };
            // (a seat, a helm, a drone's or a telescope's eye: what the walk keys move there is not to go on by itself)
            let free = self.dead.is_none() && self.avatar.is_none() && self.seat.is_none() && self.helm.is_none() && self.rover_in().is_none() && self.mount.is_none() && !flown && self.lies().is_none();
            let on = self.strides.walk(keys, free);
            let foot = free && !self.flying && self.world.water_surface(self.me.pos + phys::up(&self.world, self.me.pos) * 0.9).is_none();
            let low = self.strides.crouch(self.settings.at(S::CrouchMode) == 1, keys, foot);
            let mut inp = Input {
                mv: [if auto || on || self.act_walk { 1.0 } else { k(Act::Forward) - k(Act::Back) }, k(Act::Right) - k(Act::Left)],
                // (auto jump, the settings: a ledge one block high in the way of the walk is jumped)
                jump: auto || self.act_jump || self.settings.held(&self.keys, Act::Jump) || (self.settings.on(S::AutoJump) && !self.flying && phys::ledge_ahead(&self.world, &self.me)),
                pitch: self.pitch as f32,
                fly: if self.flying { self.fly_speed as f32 } else { 0.0 },
                // (walking, a crouch on land, ADR 0307; in the water it swims down, ADR 0118)
                // (at a helm the crouch key gets up, `get_out`, and sprint's sinks)
                // (`crouch=1` holds it the whole run, to film the crouch off-screen)
                down: if self.flies() { self.settings.sinks(&self.keys, true) } else { low } || a.get("crouch", 0) == 1,
                t: self.world.time,
                // held; each step's prediction refuses it below the floor as the server will (ADR 0118)
                // (a press in flight is let go, not kept for the landing)
                sprint: crate::play::sprinting(self.settings.at(S::SprintMode) == 1, self.settings.held(&self.keys, Act::Sprint), &mut self.sprint_latch, !self.flying && (auto || on || k(Act::Forward) > k(Act::Back))) | self.strides.runs() && !self.flying,
                ..Default::default()
            };
            // (nobody runs at a helm: there the key sinks the ship)
            inp.sprint &= self.helm.is_none();
            // (a copilot who reaches for the pilot's keys stays seated: the crouch key alone gets up)
            inp.jump &= !self.is_mate();
            // (a player drone hovers, at one of its two speeds)
            if self.avatar.is_some() {
                inp.fly = if self.settings.held(&self.keys, Act::Sprint) { engine::avatar::FAST } else { engine::avatar::SPEED } as f32;
            }
            // (looking through a star telescope the feet stay put)
            if self.mount.is_some() {
                (inp.mv, inp.jump) = ([0.0; 2], false);
            }
            // (nor do they move while a camera drone is flown)
            if flown {
                (inp.mv, inp.jump, inp.down, inp.sprint) = ([0.0; 2], false, false, false);
            }
            // a crouch lowers the eye, eased over about a tenth of a second
            let low = if inp.down && !self.flying && self.me.on_ground { phys::CROUCH_EYE } else { 0.0 };
            self.crouch_eye += (low - self.crouch_eye) * (dt * 12.0).min(1.0);
            // a sprint widens the view while the last step sprinted (not a refused or blocked one)
            self.sprint_fov = crate::play::sprint_fov(self.sprint_fov, self.sprinted && !self.flying, dt);
            // nothing moves before the server says where this player starts
            self.debt = if self.spawned { self.debt + dt.min(0.1) } else { 0.0 };
            self.note_bumps();
            while self.debt >= phys::DT {
                self.prev = self.me.pos;
                inp.turn = std::mem::take(&mut self.turn) as f32;
                (inp.tilt, inp.roll) = (std::mem::take(&mut self.tilt) as f32, std::mem::take(&mut self.roll) as f32 + rolls);
                if self.dead.is_some() {
                    // the server steps a dead player so (ADR 0040): the prediction keeps with it
                    inp = engine::vitals::still(inp);
                }
                // a suit's flight held and its helium-3 burnt as the server does (`tick::drive`).
                // shortcut: the steps not answered yet are not taken off the server's word again, a tenth of a second at the very last
                if !self.creative && !self.spectator && self.avatar.is_none() && inp.fly > 0.0 {
                    let held = engine::items::flown(&self.world, &self.me, &self.inv, inp);
                    if held.fly > 0.0 && self.seat.is_none() {
                        engine::items::burn(&mut self.inv, phys::DT);
                    }
                    (inp.fly, inp.jump) = (held.fly, held.jump);
                }
                // the jetpack's steam counted as the server counts it (`tick::jet`)
                inp.jet = engine::items::jets(&self.inv);
                inp.wings = engine::items::wings(&self.inv);
                inp.haste = self.own().haste();
                inp.hook = self.hook_held(&inp);
                if self.avatar.is_some() {
                    inp = engine::avatar::steer(inp);
                }
                let jets = !self.spectator && self.seat.is_none() && phys::jetting(&self.world, &self.me, &inp).is_some();
                // (wings spread, and whether the arms work them)
                let soars = !self.spectator && self.seat.is_none() && phys::soaring(&self.world, &self.me, &inp).is_some();
                self.soarers.own = soars.then_some(inp.mv[0] > 0.0);
                let burns = (jets || phys::reeled(&self.world, &self.me, &inp)) && !self.creative;
                if burns {
                    engine::items::jetted_since(&mut self.inv, 1);
                }
                let f0 = self.world.frame_at(self.me.pos);
                let in_air = !self.me.on_ground;
                let drains = self.drains();
                let rode = self.rides().is_some();
                self.sprinted = crate::play::predict(&mut self.world, &mut self.me, &mut self.hunger, (self.creative, self.spectator), drains, &inp, &mut self.seat);
                if let Some(a) = &self.avatar {
                    engine::avatar::hold(&self.world, &a.posts, self.prev, &mut self.me);
                }
                if rode && self.seat.is_none() {
                    self.got_out = Some(self.next_step);
                }
                // Metres fallen since the ground was left (a flight or swim is no fall); nothing is added in the step
                // that changes the frame the place is told in (`prev` is still in the old one).
                let sunk = if self.world.frame_at(self.me.pos) == f0 { -(self.me.pos - self.prev).dot(phys::up(&self.world, self.me.pos)) } else { 0.0 };
                // (a step of more than 3 m is a teleport; the water is asked only in the air)
                self.fell = if self.me.on_ground {
                    self.fell
                } else if soars && sunk <= 3.0 {
                    // (on wings what counts is how fast it sinks, not how far it came down: the drop that gives that speed)
                    let sinks = (sunk / phys::DT).max(0.0);
                    sinks * sinks / (2.0 * phys::G)
                } else if self.flying || jets || inp.hook.is_some() || sunk > 3.0 || self.world.water_surface(self.me.pos).is_some() {
                    0.0
                } else {
                    self.fell + sunk.max(0.0)
                };
                // feet into water fast enough splash; the water is asked only then
                if self.loaded_at.is_some() && !self.flying && sunk <= 3.0 {
                    if let Some((gain, pitch)) = audio::splash(sunk / phys::DT) {
                        let wet = |at: DVec3| self.world.water_surface(at + phys::up(&self.world, at) * 0.05).is_some();
                        if wet(self.me.pos) && !wet(self.prev) {
                            self.audio.play("splash", Some(self.me.pos), gain, pitch, true);
                        }
                    }
                }
                if self.loaded_at.is_some() && self.me.on_ground && !self.flying {
                    // a footstep every STEP_M walked and one on landing, in the sound of the block underfoot;
                    // a fall of two blocks or more thumps as well, louder and lower the further it was
                    let land = in_air && self.fell > 0.3;
                    let thump = if in_air { audio::thump(self.fell) } else { None };
                    self.fell = 0.0;
                    // (in a walk's metres: a faster stride is a longer one)
                    let went = (self.me.pos - self.prev).length();
                    self.walked += went / crate::ambience::stretch(went / phys::DT);
                    self.strode += (self.me.pos - self.prev).length();
                    if land || self.walked >= STEP_M {
                        self.walked = 0.0;
                        let feet = self.me.pos;
                        let under = self.world.block(self.world.block_at(feet - phys::up(&self.world, feet) * 0.25));
                        if let Some(d) = BLOCKS.get(under).filter(|d| d.solid) {
                            let wet = |h: f64| self.world.water_surface(feet + phys::up(&self.world, feet) * h).is_some();
                            // on snow it crunches, and louder the faster (ADR 0268)
                            let c = self.world.block_at(feet + phys::up(&self.world, feet) * 0.1);
                            let snowy = self.world.snow.sunk(World::col(c), c.pos.z) > 0.0;
                            let step = if audio::wading(wet) { "water" } else if snowy { "snow" } else { d.sound.as_str() };
                            let speed = (self.me.pos - self.prev).length() / phys::DT;
                            let gain = if land { 1.3 } else { crate::ambience::step_gain(speed) };
                            // (a small landing on the heels of a step is silent; a thump never)
                            let t = self.start.elapsed().as_secs_f64();
                            if thump.is_some() || t - self.stepped > crate::ambience::STEP_GAP_S {
                                self.audio.play(&format!("step.{step}"), Some(feet), gain, 1.0, true);
                                self.stepped = t;
                            }
                            // a lantern in a hand rattles every other step (ADR 0447)
                            let lantern = [self.slot, engine::items::OFFHAND].into_iter().any(|k| self.slot_block(k).and_then(|m| BLOCKS.get(m)).is_some_and(|d| d.name.contains("lantern")));
                            if !land && self.ambience.rattle(lantern) {
                                self.audio.play("lantern.rattle", Some(feet + phys::up(&self.world, feet)), 0.8, 1.0, true);
                            }
                            self.ground_step(feet, under, &d.sound, step == "water", land);
                            if let Some((gain, pitch)) = thump {
                                self.audio.play("land", Some(feet), gain, pitch, true);
                                // bits of the ground thrown up round the feet, more from higher (bug report
                                // 2026-11-11_12-57-17: "a bit louder thump and particles")
                                let c = self.world.block_at(feet + phys::up(&self.world, feet) * 0.1);
                                for _ in 0..(1.0 + gain * 3.0) as u32 {
                                    self.fx.play(crate::fx::id("chip"), &crate::fx::At::cell(&self.world, c, under));
                                }
                            }
                        }
                    }
                }
                let f1 = self.world.frame_at(self.me.pos);
                if f0 != f1 {
                    // a step into another frame: the drawn path and what is left of a correction go along, or the
                    // camera is drawn between two places in two frames for a frame
                    let (r, off) = self.world.place(f0, f1);
                    self.prev = r * (self.prev - self.world.nominal(f0)) + off;
                    self.smooth = r * self.smooth;
                    self.path.clear();
                }
                self.steps.push_back((self.next_step, inp));
                if burns {
                    self.jetted.push(self.next_step);
                }
                self.next_step += 1;
                if self.loaded_at.is_some() && keep {
                    // the third difference of the fixed-step path: jerk in m/s^3
                    self.path.push(self.me.pos);
                    if self.path.len() > 4 {
                        self.path.remove(0);
                    }
                    if let [a, b, c, d] = self.path[..] {
                        self.jerks.push((t, (d - c * 3.0 + b * 3.0 - a).length() / phys::DT.powi(3)));
                    }
                }
                self.debt -= phys::DT;
            }
            self.input = inp;
            self.gesture_step(dt, &inp);
            self.doze(dt);
            // The look turns each frame; position drawn between the last two physics steps, plus leftover correction.
            self.smooth *= (-dt / CORRECT_S).exp();
            self.ride();
            self.rover_ride(dt);
            let pos = self.prev.lerp(self.me.pos, self.debt / phys::DT) + self.smooth;
            // Body as last stepped, with the next step's turn, tilt, roll shown now; head pitch over its horizon.
            let up = self.me.body_up(phys::up(&self.world, pos));
            // a star telescope's clock drive (`telescope::drive`): the look turns with the sky
            let on = self.world.frame_at(pos);
            if let Some(m) = self.mount.as_mut().filter(|_| on != engine::world::INERTIAL) {
                let now = self.world.pose(on, self.world.time).rot;
                let h = DQuat::from_axis_angle(up, self.turn) * phys::tangent(self.me.fwd, up, self.me.fwd);
                let look = DQuat::from_axis_angle(h.cross(up).normalize(), self.pitch) * h;
                // (another body's frame has a turn of its own)
                let was = m.sky.replace((on, now)).filter(|s| s.0 == on).map_or(now, |s| s.1);
                let (yaw, pitch) = crate::telescope::drive(was, now, look, up);
                self.turn += yaw;
                self.pitch = pitch.clamp(-1.55, 1.55);
            }
            let scope = self.mount_look(pos + up * self.eye_h());
            if let Some((look, _)) = scope {
                let (f, d) = (phys::tangent(self.me.fwd, up, self.me.fwd), phys::tangent(look, up, self.me.fwd));
                (self.turn, self.pitch) = (f.cross(d).dot(up).atan2(f.dot(d)), look.dot(up).clamp(-1.0, 1.0).asin());
            }
            let fwd = DQuat::from_axis_angle(up, self.turn) * phys::tangent(self.me.fwd, up, self.me.fwd);
            let tilt = DQuat::from_axis_angle(fwd.cross(up).normalize(), self.tilt);
            let (up, fwd) = (tilt * up, tilt * fwd);
            let up = DQuat::from_axis_angle(fwd, self.roll) * up;
            let look = DQuat::from_axis_angle(fwd.cross(up), self.pitch) * fwd;
            // aboard a ship under way ([draft]) the view goes with it as it is drawn, a tick behind and eased: the cabin stands still round it
            // (so does who floats beside one)
            let deck = [self.aboard, self.beside].into_iter().flatten().filter(|_| self.rover_in().is_none()).filter(|a| a.1.elapsed().as_secs_f64() < 0.3).max_by_key(|a| a.1).and_then(|a| Some((self.rigid.get(&a.0)?, self.world.rigid.get(a.0)?)));
            let (pos, up, look) = match deck {
                Some((s, b)) => {
                    let (at, rot) = s.pose(self.posed_at);
                    let turn = rot * b.rot.inverse();
                    // (the pilot's view tips with the hull as it is drawn; flown by hand it goes round with it too)
                    let q = if self.steers() { turn } else { DQuat::from_rotation_arc(b.rot * DVec3::Z, rot * DVec3::Z) };
                    match self.helm {
                        // (the pilot: right where the seat is drawn, high enough to look over the console and the sill)
                        Some(h) => (at + rot * (DVec3::from_array(h.seat) + DVec3::Z * 0.35 - b.shape.as_ref().map_or(DVec3::ZERO, |s| s.com)), q * up, q * look),
                        None => (at + turn * (pos - b.pos), turn * up, turn * look),
                    }
                }
                None => (pos, up, look),
            };
            let pos = pos + up * self.eye_h();
            let (look, up) = scope.unwrap_or((look, up));
            let own = self.pov(Pose { pos, fwd: look, up });
            self.photo_fly(dt, &own);
            self.drone_fly(dt).unwrap_or(own)
        } else if let Some(v) = &self.view {
            v.pose(&self.world)
        } else {
            pose(&self.run, t, &self.world, speed, alt, warm, q, a)
        };
        if self.run == "play" && self.loaded_at.is_some() {
            self.build(&p, t);
        } else if self.run == "play" {
            self.loading_screen();
        } else if !self.models.stand_spans.is_empty() && self.ghost_n == 0 {
            // (strung=1 off-screen, [draft]: the line the stand looks at outlined, as play outlines the one aimed at)
            if let Some(((a, b), _)) = self.world.lines.ray(p.pos, p.fwd, self.own().reach()) {
                let verts = hud::line_ghost(&self.world, a, b, crate::settings::outline_colour(&self.settings));
                let gpu = self.gpu.as_ref().unwrap();
                gpu.queue.write_buffer(&gpu.ghost_buf, 0, bytemuck::cast_slice(&verts));
                self.ghost_n = verts.len() as u32;
            }
        }
        p
    }
}
