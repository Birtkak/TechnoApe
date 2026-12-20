//! One frame: input, the server's messages, streaming, the passes in order and their timing (ADR 0025 L: moved out of main.rs).
use super::*;

pub(crate) fn frustum_planes(m: Mat4) -> [Vec4; 6] {
    let r = [m.row(0), m.row(1), m.row(2), m.row(3)];
    // reversed-z infinite: near plane is z <= w, no far plane (use a dummy always-true plane)
    let mut p = [r[3] + r[0], r[3] - r[0], r[3] + r[1], r[3] - r[1], r[3] - r[2], Vec4::new(0.0, 0.0, 0.0, 1.0)];
    for q in p.iter_mut() {
        let l = q.truncate().length();
        if l > 0.0 {
            *q /= l;
        }
    }
    p
}

/// How far the plants reach at each Vegetation setting, m (ADR 0091): each has its own reach, 55 to 100 % of this,
/// and shrinks into the ground over the last fifth of it, so they thin and none pops.
const PLANTS_FAR: [f32; 3] = [48.0, 80.0, 112.0];
// shader.wgsl `trace` skips a near plant's reach hash on the bound a shrub keeps only to 120 m (ADR 0104)
const _: () = assert!(PLANTS_FAR[2] <= 120.0);

/// Land nearer than this, m, has its depth drawn before its light, so the light runs once a pixel. Past it the quads
/// are small and come near to far, so little is lit twice, and drawing them twice cost more than it saved.
const PREPASS_M: f32 = 100.0;
/// Looking down steeper than this (the sine) all the land has it: a forest's crowns and the ground under them are about as
/// far then, near to far does not sort them, and most of what is under was lit first.
const PREPASS_DOWN: f64 = 0.4;

/// Chunk-table entry `ci`'s `n` quads from quad `first`, as indexed draws over `quad_index` (ADR 0103: four corners
/// a quad, so the vertex shader runs four times a quad, not six), split at `QUAD_INDEX` quads; `key` sorts them.
fn quad_draws(out: &mut Vec<(f32, DrawIndexed)>, key: f32, first: u32, n: u32, ci: u32) {
    for at in (0..n).step_by(QUAD_INDEX as usize) {
        let k = (n - at).min(QUAD_INDEX);
        out.push((key, DrawIndexed { index_count: k * 6, instance_count: 1, first_index: 0, base_vertex: ((first + at) * 4) as i32, first_instance: ci }));
    }
}

/// `quad_draws` for a chunk's opaque quads, grouped by the six ways they face (`counts`), without the groups that
/// `sees` says look away from the camera: the GPU would drop each of those quads after its vertices. A group of few
/// quads between two drawn ones is drawn along, cheaper than one more draw.
fn facing_draws(out: &mut Vec<(f32, DrawIndexed)>, key: f32, first: u32, counts: &[u32; 6], sees: impl Fn(usize) -> bool, ci: u32) {
    const GAP: u32 = 64;
    let (mut at, mut run) = (first, first..first);
    for (dir, &n) in counts.iter().enumerate() {
        if n > 0 && sees(dir) {
            if run.is_empty() || at - run.end > GAP {
                quad_draws(out, key, run.start, run.len() as u32, ci);
                run.start = at;
            }
            run.end = at + n;
        }
        at += n;
    }
    quad_draws(out, key, run.start, run.len() as u32, ci);
}

impl App {
    /// Step 6b: the bodies loaded on approach. Those done go in; each in `want` (`Streamer::seen`) starts loading
    /// on a thread of its own; one in that the streamer has let go (under `OUT_PX`, the camera not in its frame)
    /// goes out, its map and tables freed once no mesh job holds them.
    fn bodies_in(&mut self, want: &[usize]) {
        let mut done = Vec::new();
        self.body_loads.0.retain(|(b, rx)| match rx.try_recv() {
            Ok(r) => {
                done.push((*b, r));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                done.push((*b, Err("its loader stopped".into())));
                false
            }
        });
        for (b, r) in done {
            match r {
                Ok(body) => self.world.put(b, body),
                Err(e) => {
                    eprintln!("[technoape] {}: {e}", self.world.bodies[b].name);
                    self.body_loads.1.push(b);
                }
            }
        }
        for &b in want {
            let (loads, failed) = &mut self.body_loads;
            if failed.contains(&b) || loads.iter().any(|l| l.0 == b) {
                continue;
            }
            let Some(load) = self.world.loader(b) else { continue };
            let (tx, rx) = std::sync::mpsc::channel();
            let name = self.world.bodies[b].name.clone();
            std::thread::Builder::new()
                .name(format!("load {name}"))
                .spawn(move || {
                    let t = Instant::now();
                    let r = load();
                    eprintln!("[technoape] {name} loaded in {:.2} s", t.elapsed().as_secs_f64());
                    let _ = tx.send(r);
                })
                .expect("a thread to load a body on");
            loads.push((b, rx));
            // (arrived before its ground: a line says why the ground is not drawn yet, some tenths of a second)
            if self.world.frame_at(self.cam.0) == b {
                let line = format!("loading {}'s ground", self.world.bodies[b].name);
                self.note(line);
            }
        }
        let cf = self.world.frame_at(self.cam.0);
        for b in 0..self.world.bodies.len() {
            if self.world.lazy[b].is_some() && self.world.loaded(b) && !self.streamer.on[b] && cf != b && !want.contains(&b) {
                self.world.unload(b);
            }
        }
    }
    /// The Vegetation setting (ADR 0091), or a run's vegetation=few|normal|many: 0, 1 or 2.
    pub(crate) fn vegetation(&self) -> usize {
        self.args.0.get("vegetation").and_then(|v| ["few", "normal", "many"].iter().position(|n| n == v)).unwrap_or(self.settings.at(S::Vegetation)).min(2)
    }
    pub(crate) fn frame(&mut self) {
        // the Tracy profiler (ADR 0469, `--features tracy`): a frame starts here, its stretches are the `lap!`s
        engine::prof::frame_mark();
        engine::zone!("frame");
        // a new world's bake or a server's map done: the game starts again with it
        self.poll_loading();
        if self.done {
            return;
        }
        // the render scale (ADR 0272), anti-aliasing and sharpness (ADR 0277): the scene's targets made again on a change
        let pct = crate::upscale::percent(&self.args, &self.settings);
        let post = crate::upscale::post(&self.args, &self.settings);
        if self.gpu.is_some() && crate::upscale::differs((pct, post), (crate::gpu::SCALE.load(Ordering::Relaxed), crate::upscale::POST.load(Ordering::Relaxed))) {
            crate::gpu::SCALE.store(pct, Ordering::Relaxed);
            crate::upscale::POST.store(post, Ordering::Relaxed);
            self.scene_targets();
        }
        while let Some(line) = self.clips.as_ref().and_then(|c| c.said.try_recv().ok()) {
            self.note(line);
        }
        if !self.meteors.is_empty() {
            self.meteor_trails();
        }
        self.fire_front();
        // the Studio's view (ADR 0049): its commands first
        if self.run == "view" {
            self.view_take();
            if self.done {
                return;
            }
        }
        let a = &self.args;
        // length= scales a run (the benchmark uses 0.5); quick=1 is 0.25, for iterating, never a final number
        let q: f64 = a.get("length", if a.get("quick", 0) == 1 { 0.25 } else { 1.0 });
        let warm: f64 = a.get("warmup", (10.0 * q).max(3.0));
        let speed: f64 = a.get("speed", 60.0);
        let alt: f64 = a.get("alt", 20.0);
        let upload_mb: f64 = a.get("upload_mb", if self.loaded_at.is_some() { 4.0 } else { 16.0 });
        // film= (bench.rs `Film`): a frame a tick of the film, so the frame thread waits for the next tick here
        let film_fps: f64 = a.get("film_fps", 30.0);
        let filming = a.0.contains_key("film") && self.loaded_at.is_some();
        if let Some(l) = self.loaded_at.filter(|_| filming) {
            let wait = (self.film_tick + 1) as f64 / film_fps - l.elapsed().as_secs_f64();
            if wait > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(wait));
            }
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64();
        let between = self.frame_end.map_or(0.0, |e| (now - e).as_secs_f64());
        self.last_frame = now;
        let t = self.loaded_at.map(|l| (now - l).as_secs_f64()).unwrap_or(0.0);
        // (and the run's time is the tick's own, not when its frame came: the camera's moves are even)
        let t = if filming {
            self.film_tick = (t * film_fps) as u64;
            self.film_tick as f64 / film_fps
        } else {
            t
        };
        let film_now = filming && t >= a.get("film_from", if self.run == "play" { 0.0 } else { warm });
        let keep = keeps_frames(&self.run, a);
        let measuring = self.loaded_at.is_some() && t >= warm && keep;
        // the tick and job numbers count from the measuring on, and play keeps none
        if !measuring || self.run == "play" {
            self.streamer.job_times.clear();
            if let Some(v) = &self.tick_log {
                let mut v = v.lock().unwrap();
                if self.run == "play" {
                    // F3's graph: the last ten seconds of ticks
                    self.ticks.extend(v.drain(..).map(|ms| (now, ms)));
                    let over = self.ticks.len().saturating_sub(10 * TICK_HZ as usize);
                    self.ticks.drain(..over);
                }
                v.clear();
            }
        }
        let len = if self.run == "play" || self.run == "view" { a.get("seconds", f64::INFINITY) } else { run_len(&self.run, warm, q) };
        if t >= len && self.loaded_at.is_some() {
            self.finish();
            return;
        }
        let cpu0 = Instant::now();
        // ADR 0025: each stretch of the frame thread, back to back from `now`
        let mut seg = [0f64; CPU_STAGES.len()];
        let mut mark = now;
        let _laps = engine::prof::laps();
        macro_rules! lap {
            ($name:literal) => {{
                engine::prof::lap($name);
                let n = Instant::now();
                seg[CPU_STAGES.iter().position(|s| *s == $name).unwrap()] += (n - mark).as_secs_f64();
                mark = n;
            }};
        }
        // the sky's clock: the server's in play, else time= seconds into the world plus the run's own
        if self.run != "play" {
            self.world.time = bench::sky_time(&self.run, self.shot.is_some(), self.time0, t);
        } else if let Some((st, warp, at)) = self.clock {
            let target = st + (now - at).as_secs_f64() * warp;
            self.world.time += dt.min(0.1) * warp;
            self.world.time += (target - self.world.time) * (1.0 - (-dt / 0.3).exp());
        }
        let p = if self.run == "play" {
            // the player: mouse turns the look, keys make the input, the shared physics moves the box here in
            // the same fixed steps as on the server, whose position wins when the two drift apart
            let (mx, my) = std::mem::take(&mut self.mouse);
            // C held zooms 3x, eased over about 0.1 s, the telescope as far as it is set (put away, it is let go);
            // the mouse turns as much slower
            // (and when a menu opens: the button's release goes to the menu, bugs' review)
            // (a star telescope used holds the look without a button, `telescope`)
            if self.mount_gone() {
                self.mount = None;
            }
            self.looking = (self.looking && self.telescope_in_hand() || self.mount.is_some()) && self.menu.is_none();
            let want = if self.looking { self.glass } else if self.zoomed { ZOOM } else { 1.0 };
            self.zoom += (want - self.zoom) * (1.0 - (-dt / 0.04).exp());
            // zoomed, the mouse turns as much slower, times the settings' own factor for it (C's at the most)
            let zs = 1.0 + (self.settings.get(S::ZoomSens) - 1.0) * ((self.zoom - 1.0) / (ZOOM - 1.0)).min(1.0);
            // (and the telescope's zoom: the view pans around the point at its speed)
            let sens = 0.0025 * self.settings.get(S::Sensitivity) * zs / (self.zoom * self.scope.map_or(1.0, |s| s.zoom));
            let my = if self.settings.on(S::InvertY) { -my } else { my };
            // the look is the player's own and turns in the steps, so no frame change makes it mean another way
            self.turn -= mx * sens;
            // flight is creative's, and a spectator's always (ADR 0202); the server holds to that too
            self.flying = self.spectator || self.flying && self.creative;
            if !self.spectator && phys::free(&self.world, &self.me, self.flying) {
                // out here the mouse pitches the body itself, the head's tilt folded into it, and Q/E roll it
                self.tilt += std::mem::take(&mut self.pitch) - my * sens;
                let q = |a: Act| self.settings.held(&self.keys, a) as i32 as f64;
                self.roll += (q(Act::RollRight) - q(Act::RollLeft)) * ROLL * dt;
            } else {
                // (lain on a bed, the look goes no further down than a little under the level)
                self.pitch = (self.pitch - my * sens).clamp(if self.lies().is_some() { -0.35 } else { -1.55 }, 1.55);
            }
            let k = |a: Act| self.settings.held(&self.keys, a) as i32 as f32;
            let auto = a.get("autowalk", 0) == 1;
            let mut inp = Input {
                mv: [if auto || self.act_walk { 1.0 } else { k(Act::Forward) - k(Act::Back) }, k(Act::Right) - k(Act::Left)],
                // (auto jump, the settings: a ledge one block high in the way of the walk is jumped)
                jump: auto || self.act_jump || self.settings.held(&self.keys, Act::Jump) || (self.settings.on(S::AutoJump) && !self.flying && phys::ledge_ahead(&self.world, &self.me)),
                pitch: self.pitch as f32,
                fly: if self.flying { self.fly_speed as f32 } else { 0.0 },
                // (walking, a crouch on land, ADR 0307; in the water it swims down, ADR 0118)
                // (`crouch=1` holds it the whole run, to film the crouch off-screen)
                down: self.settings.held(&self.keys, Act::Down) || a.get("crouch", 0) == 1,
                t: self.world.time,
                // held; each step's prediction refuses it below the floor as the server will (ADR 0118)
                // (a press in flight is let go, not kept for the landing)
                sprint: crate::play::sprinting(self.settings.at(S::SprintMode) == 1, self.settings.held(&self.keys, Act::Sprint), &mut self.sprint_latch, !self.flying && (auto || k(Act::Forward) > k(Act::Back))) && !self.flying,
                ..Default::default()
            };
            // (looking through a star telescope the feet stay put)
            if self.mount.is_some() {
                (inp.mv, inp.jump) = ([0.0; 2], false);
            }
            // a crouch lowers the eye, eased over about a tenth of a second
            let low = if inp.down && !self.flying && self.me.on_ground { phys::CROUCH_EYE } else { 0.0 };
            self.crouch_eye += (low - self.crouch_eye) * (dt * 12.0).min(1.0);
            // a sprint widens the view while the last step sprinted (not a refused or blocked one)
            self.sprint_fov = crate::play::sprint_fov(self.sprint_fov, self.sprinted && !self.flying, dt);
            // nothing moves before the server says where this player starts
            self.debt = if self.spawned { self.debt + dt.min(0.1) } else { 0.0 };
            while self.debt >= phys::DT {
                self.prev = self.me.pos;
                inp.turn = std::mem::take(&mut self.turn) as f32;
                (inp.tilt, inp.roll) = (std::mem::take(&mut self.tilt) as f32, std::mem::take(&mut self.roll) as f32);
                if self.dead.is_some() {
                    // the server steps a dead player so (ADR 0040): the prediction keeps with it
                    inp = engine::vitals::still(inp);
                }
                // the jetpack's steam counted as the server counts it (`tick::jet`)
                inp.jet = engine::items::jets(&self.inv);
                inp.hook = self.hook_held(&inp);
                let jets = !self.spectator && self.seat.is_none() && phys::jetting(&self.world, &self.me, &inp).is_some();
                let burns = (jets || phys::reeled(&self.world, &self.me, &inp)) && !self.creative;
                if burns {
                    engine::items::jetted_since(&mut self.inv, 1);
                }
                let f0 = self.world.frame_at(self.me.pos);
                let in_air = !self.me.on_ground;
                let drains = !self.creative && !self.spectator && self.dead.is_none();
                let rode = self.rides().is_some();
                self.sprinted = crate::play::predict(&mut self.world, &mut self.me, &mut self.hunger, (self.creative, self.spectator), drains, &inp, &mut self.seat);
                if rode && self.seat.is_none() {
                    self.got_out = Some(self.next_step);
                }
                // the metres fallen since the ground was left (a flight or a swim is no fall)
                // (nothing is added in the step that changes the frame the place is told in: `prev` is still
                // in the old one)
                let sunk = if self.world.frame_at(self.me.pos) == f0 { -(self.me.pos - self.prev).dot(phys::up(&self.world, self.me.pos)) } else { 0.0 };
                // (a step of more than 3 m is a teleport; the water is asked only in the air)
                self.fell = if self.me.on_ground {
                    self.fell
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
                    self.walked += (self.me.pos - self.prev).length();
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
                            self.audio.play(&format!("step.{step}"), Some(feet), gain, 1.0, true);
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
            // the look turns every frame; the position is drawn between the last two physics steps, plus what
            // is left of the last correction
            self.smooth *= (-dt / CORRECT_S).exp();
            self.ride();
            let pos = self.prev.lerp(self.me.pos, self.debt / phys::DT) + self.smooth;
            // the body as last stepped, with the turn, tilt and roll the next step takes shown now; the head's
            // pitch over its horizon
            let up = self.me.body_up(phys::up(&self.world, pos));
            // a star telescope's clock drive (`telescope::drive`): the look turns with the sky
            let on = self.world.frame_at(pos);
            if let Some(m) = self.mount.as_mut().filter(|_| on != engine::world::INERTIAL) {
                let now = self.world.pose(on, self.world.time).rot;
                let h = DQuat::from_axis_angle(up, self.turn) * phys::tangent(self.me.fwd, up, self.me.fwd);
                let look = DQuat::from_axis_angle(h.cross(up).normalize(), self.pitch) * h;
                let (yaw, pitch) = crate::telescope::drive(m.sky.replace(now).unwrap_or(now), now, look, up);
                self.turn += yaw;
                self.pitch = pitch.clamp(-1.55, 1.55);
            }
            let fwd = DQuat::from_axis_angle(up, self.turn) * phys::tangent(self.me.fwd, up, self.me.fwd);
            let tilt = DQuat::from_axis_angle(fwd.cross(up).normalize(), self.tilt);
            let (up, fwd) = (tilt * up, tilt * fwd);
            let up = DQuat::from_axis_angle(fwd, self.roll) * up;
            let look = DQuat::from_axis_angle(fwd.cross(up), self.pitch) * fwd;
            self.pov(Pose { pos: pos + up * self.eye_h(), fwd: look, up })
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
            if let Some(((a, b), _)) = self.world.lines.ray(p.pos, p.fwd, crate::app::AIM_REACH) {
                let verts = hud::line_ghost(&self.world, a, b, crate::settings::outline_colour(&self.settings));
                let gpu = self.gpu.as_ref().unwrap();
                gpu.queue.write_buffer(&gpu.ghost_buf, 0, bytemuck::cast_slice(&verts));
                self.ghost_n = verts.len() as u32;
            }
        }
        // the eye: where the player aims, senses, casts its shadow and holds its lamp; `p` from here is the camera,
        // in third person off the head (ADR 0208)
        let eye = p;
        if self.run == "play" {
            self.scope_frame(&eye);
            self.dev_frame(&eye);
        }
        let p = if self.home() == Menu::Title { self.title_view(t) } else { self.camera(&eye) };
        let p = if self.run == "play" && self.loaded_at.is_some() && self.home() != Menu::Title { self.felt_camera(&eye, p, dt) } else { p };
        // (the shared coordinates turn with their body, so a step in them is over its ground; a change of frame is none)
        let vel = if dt > 0.0 && self.loaded_at.is_some() { self.world.ground_vel(self.last_pos, eye.pos, dt) } else { DVec3::ZERO };
        self.last_pos = eye.pos;
        if self.home() != Menu::Title && self.loaded_at.is_some() {
            self.sensed.eye = Some((eye.pos, eye.fwd));
            // (only where the HUD shows it: a benchmark run works it out once at its end)
            if self.run == "play" {
                self.sense(&eye);
            }
        }
        lap!("pose");

        // the server's deltas: edits land in the world and remesh their chunks here, never directly
        // the server's word on this player: answers in a row are replayed once, from the last of them (a server
        // catching up a held tick sends one a tick, back to back, each with seconds of steps to replay); any other
        // message first takes the one waiting, so the order against seats and edits holds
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
                    // each cell's delta as the tick's events said (ADR 0149, `fx::server_edits`): a dig or a
                    // place plays its effect and, for up to three cells of a message, its sound (another player's
                    // digging and building; this player's own were seen and heard at the click); a loose block's
                    // move (ADR 0079) breaks nothing and places nothing, the block arriving glides in from the cell
                    // it left (ADR 0101; ADR 0106: with the slopes, a cell a tick), one hiss a slump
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
                    self.seen = ps.iter().map(|p| (p.id, crate::looks::Seen::roster(self.seen.get(&p.id).copied(), (DVec3::from_array(p.pos), DVec3::from_array(p.fwd.map(f64::from))), now))).collect();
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
                        self.seen.insert(m.id, s);
                    }
                }
                Recv::Msg(ToClient::Looks(v)) => self.worn = v.into_iter().collect(),
                Recv::Msg(ToClient::Kinds(k)) => {
                    // shortcut: the creatures file is read here, once on join (small); the server's index wins
                    let rows = engine::creatures::rows(&std::fs::read_to_string("data/creatures.toml").unwrap_or_default()).unwrap_or_default();
                    self.kind_info = k.iter().map(|n| (n.clone(), rows.iter().find(|c| &c.name == n).map_or(0, |c| c.health))).collect();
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
                        // a new call plays its voice where it stands
                        if was.is_some_and(|o| o.call != a.call) {
                            if let Some(Some((_, voice, _))) = self.kinds.get(a.kind as usize).filter(|_| self.world.frame_at(self.me.pos) == 0) {
                                // a hunter's call as it charges is its growl (ADR 0447)
                                let growl = self.kind_info.get(a.kind as usize).map_or(String::new(), |k| format!("{}.growl", k.0));
                                let row = crate::ambience::call_row(voice, &growl, a.act, |r| self.audio.has(r));
                                if !row.is_empty() {
                                    self.audio.play(row, Some(DVec3::from_array(a.pos)), 1.0, 1.0, false);
                                }
                            }
                        }
                        // hurt more (ADR 0229): it flinches and cries out where it stands, a small one higher
                        if was.is_some_and(|o| a.hurt > o.hurt) {
                            self.animal_hits.insert(a.id, now);
                            if let Some(Some((_, _, scale))) = self.kinds.get(a.kind as usize).filter(|_| self.world.frame_at(self.me.pos) == 0) {
                                self.audio.play("hurt", Some(DVec3::from_array(a.pos)), 1.0, 1.0 / scale.max(0.25).sqrt(), false);
                            }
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
                Recv::Msg(ToClient::You { step, me, time, warp, hunger, push }) if self.run == "play" => {
                    // the first, or a jump (/time set): straight there
                    if self.clock.is_none_or(|(_, w, _)| (time - self.world.time).abs() > 2.0 * w.max(warp) + 1.0) {
                        self.world.time = time;
                    }
                    self.clock = Some((time, warp, Instant::now()));
                    you = Some((step, engine::phys::Player { push, ..me }, hunger));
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
                    }
                    crate::rigid::take(&mut self.rigid, m, std::time::Instant::now())
                }
                Recv::Msg(ToClient::Seat(s)) => {
                    let s = s.map(|(a, b)| (DVec3::from_array(a), DVec3::from_array(b)));
                    let was = self.seat.is_some();
                    (self.seat, self.seat_told) = (s.filter(|_| self.got_out.is_none()), s);
                    // just lain down on a bed: the look turned along it, head to feet, and up at the sky, and the sleep
                    // panel open (only once the server has laid the ape down; it closes when the ape gets up)
                    if let (false, Some(d), Some((at, _))) = (was, self.lies(), s) {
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
                Recv::Msg(ToClient::Spectator(on)) => (self.spectator, self.flying) = (on, on || self.flying && self.creative),
                Recv::Msg(ToClient::Inventory { creative, mut slots, water }) => {
                    (self.creative, self.bucket_water) = (creative, water);
                    // the slots once every move sent is answered: until then the prediction stands
                    if self.items_pending.is_empty() && slots.len() == engine::items::SLOTS {
                        let first = self.steps.front().map_or(u32::MAX, |s| s.0);
                        self.jetted.retain(|s| *s >= first);
                        engine::items::jetted_since(&mut slots, self.jetted.len());
                        // what came in off the ground is heard, in three sizes (bugs/2026-12-12_09-25-39); not what a
                        // window's moves and crafts bring, nor the first slots told
                        let told = std::mem::replace(&mut self.inv_told, true);
                        let came = if self.menu.is_some() || self.creative || !told { 0 } else { crate::inventory::gained(&self.inv, &slots) };
                        if came > 0 {
                            self.audio.play(crate::inventory::pickup_sound(came), None, 1.0, 1.0, true);
                        }
                        self.inv = slots;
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
                    // water a reaction boiled off (lava meeting it, liquids.md step 4): its steam, a lasting row, for
                    // the second until the next boil there
                    for e in &v {
                        self.died(e);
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
                        // a volcano erupting (bugs/2026-11-25_20-16-52): its ash plume, lava fountain and glow at the crater's
                        // lake for the second until the next, and its rumble, fainter the further off (as thunder's)
                        // (the server sends it within `events::ERUPT_SEEN`; the rumble carries `ERUPT_HEARD`)
                        // a meteorite coming in, and its impact: the flash, the flung rock, the dust and the boom
                        // (its path by gravity and the water's drag, a point a tick, as the server flies it: ADR 0343)
                        if let engine::events::Event::Meteoroid { at, from, v, secs, size } = e {
                            let d = |a: &[f32; 3]| DVec3::from_array(a.map(|x| x as f64));
                            let ticks = (*secs as f64 * engine::net::TICK_HZ).round() as usize;
                            let path = engine::impact::flight(&self.world, self.world.block_centre(*at) + d(from), d(v), *size as f64, 1.0 / engine::net::TICK_HZ, ticks);
                            self.meteors.push((Instant::now(), *at, path, *secs as f64, None, *size as f64));
                        }
                        if let engine::events::Event::Impact { at, radius, joules } = e {
                            let far = self.world.block_centre(*at).distance(self.me.pos);
                            // one rule for every strike (ADR 0340): its fireball and its cloud as large as its
                            // energy makes them (`impact::fireball_m`, `cloud_m`), the rows drawn for a 100 m fireball and
                            // a 2 km cloud; at most 5 and 1.2 times that: a planet melter's were flat grey cubes over half the sky
                            let j = *joules as f64;
                            let (kf, kc) = ((engine::impact::fireball_m(j) / 100.0).min(5.0) as f32, (engine::impact::cloud_m(j) / 2000.0).min(1.2) as f32);
                            let here = fx::At::cell(&self.world, *at, 0).flung();
                            // the rock under the strike (what glows there now is the melt it left)
                            let g = engine::impact::ground_under(&self.world, *at);
                            let m = self.world.block(Block { pos: g.pos - IVec3::Z * 6, ..g });
                            let m = if BLOCKS.get(m).is_some_and(|d| d.solid && d.radiates == 0.0) { m } else { BLOCKS.id("basalt") };
                            self.fx.throw_blocks(&fx::At { block: m, ..here }, *radius);
                            self.fx.start_scaled("impact fireball", &here, 1.0, kf);
                            self.fx.start_scaled("impact cloud", &here, 8.0, kc);
                            // (told within ERUPT_SEEN since bugs/2026-11-29_15-27-54; heard, as an eruption, within ERUPT_HEARD)
                            if far <= engine::events::ERUPT_HEARD {
                                self.audio.play("eruption", None, (1.6 - far / 1500.0).clamp(0.2, 1.5) as f32, 0.7, false);
                                self.audio.play("thunder", None, (1.4 - far / 1500.0).clamp(0.2, 1.3) as f32, 0.8, false);
                            }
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
                // a prospecting strike's answer (ADR 0138): a line to read, and the knock
                // rings higher the stronger the best band; the way to the strongest body ends the line and shows
                // on the compass for `PROSPECT_WAY_S` (ADR 0242)
                Recv::Msg(ToClient::Prospect(v, way, far)) => {
                    let line = prospect_line(&v, way, &far);
                    // (nothing near: the compass shows the way to the nearest far off)
                    self.prospect_way = way.or(far.first().map(|f| f.1)).and_then(|b| b.deg()).map(|d| (d, self.start.elapsed().as_secs_f64() + crate::play::PROSPECT_WAY_S));
                    let pitch = v.first().map_or(0.85, |(_, b)| 1.0 + 0.12 * (*b as f32 + 1.0));
                    self.audio.play("knap", Some(self.struck_at), 1.0, pitch, false);
                    self.chat_line(line);
                }
                // a furnace's window, and the fires burning in the world (ADR 0141): the model's `working`
                // state plays while one burns (its fire, smoke, sound and light)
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
                // a screen used ([draft]): its panel opens; once a second after, its reading while it is open
                Recv::Msg(ToClient::Screen { at, open, reading }) => {
                    if open && self.menu.is_none() {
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
                Recv::Msg(ToClient::Findings(v)) => self.globe.found(v),
                // what this player charted before, kept by the server (bugs/2026-11-30_20-01-19)
                Recv::Msg(ToClient::Charts(b)) => self.globe.merge(&b),
                Recv::Msg(ToClient::Marks { death, home }) => self.marks = crate::nav::game_marks(&self.world, death, home),
                // the entries this ape has done (the ticks, ADR 0405); every entry is readable whatever this says
                Recv::Msg(ToClient::Journal(v)) => {
                    // an entry done in play shows on the goal's card with a sound (ADR 0410); a save's ticks come
                    // as the server's first message since the join (sent even empty) and are no news (`news`; one that ends an age
                    // shows the age-over pop-up)
                    let new = self.book.news(&v);
                    if let Some(&k) = new.iter().find(|k| engine::journal::JOURNAL.entries[**k].age != "recipes") {
                        self.book.fresh = Some((k, Instant::now()));
                        self.audio.play("ui.pick", None, 1.0, 1.0, false);
                    }
                }
                // (the air over lava the near gas warmed, ADR 0257)
                Recv::Msg(ToClient::WarmAir(v)) => self.world.warm_air = v.into_iter().collect(),
                Recv::Msg(ToClient::DevHot(v)) => self.world.dev_hot = v.into_iter().collect(),
                // shafts and what they drive set turning or standing (the first machines): drawn working while they turn
                Recv::Msg(ToClient::Carts { seen, gone }) => self.told_carts(seen, gone),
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
                // the near gas's cells for the 3D gas overlay (ADR 0337)
                Recv::Msg(ToClient::Gas(v)) => (self.gas_cells, self.gas_dirty) = (v, true),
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
                Recv::Msg(ToClient::Totals(t)) => self.globe.totals = t,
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
                            self.streamer.touch_ring(&self.world, b, m.dir, from, m.reach + 64.0);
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
                            self.streamer.touch_region(&self.world, b, s.dir, 3.0 * s.radius + 64.0);
                            let body = &self.world.bodies[b as usize];
                            self.globe.set_scars(b as usize, body.scars(), body.melts(), body.radius);
                        }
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
                    }
                }
                Recv::Msg(ToClient::Welcome { .. } | ToClient::Map { .. }) => {}
                // (what was derived from the old rows follows `live::rev`, below, whoever applied them)
                Recv::Msg(ToClient::Defs { blocks, items }) => {
                    if let Err(e) = engine::live::apply(&blocks, &items) {
                        eprintln!("[technoape] data: the server's rows refused, the rows before stay: {e}");
                    }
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
                        let used = if self.spawned { 0 } else { self.args.get("rejoin", 0usize).min(crate::reconnect::WAITS.len()) };
                        self.reconnect = Some((crate::reconnect::Reconnect::new(crate::menu::server_addr(addr), &crate::reconnect::WAITS[used..]), now));
                        self.rejoin_used = used;
                        self.set_menu(Some(Menu::Lost));
                        break;
                    }
                    self.finish();
                    return;
                }
            }
        }
        wet_tiles.sort_unstable();
        wet_tiles.dedup();
        self.water.update(&self.world, &wet_tiles, self.start.elapsed().as_secs_f32());
        // the server answered a try: joined again as the same player, the way the title's Multiplayer joins
        if let Some((r, at)) = &mut self.reconnect {
            if r.tick((now - *at).as_secs_f64()) == crate::reconnect::Step::Rejoin {
                let addr = r.addr.clone();
                eprintln!("[technoape] {addr} answers again: joining");
                // the same name the first join gave (`Hello`), and the tries used so far
                let (name, used) = (self.args.s("name", "player"), self.rejoin_used + r.tries);
                self.start_again(vec![format!("connect={addr}"), format!("name={name}"), format!("rejoin={used}")]);
                return;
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
        lap!("msgs");

        // edits: 2000 toggles/s within 10 m of the feet, sent to the server; they count when its delta is back
        if self.run == "edit" && self.loaded_at.is_some() {
            let rate: f64 = self.args.get("edit_rate", 2000.0);
            let target = (t * rate) as u64;
            let feet = p.pos - p.up * 1.7;
            while self.edits_done < target {
                let mut r = || {
                    self.rng ^= self.rng << 13;
                    self.rng ^= self.rng >> 7;
                    self.rng ^= self.rng << 17;
                    (self.rng >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                };
                let o = loop {
                    let o = DVec3::new(r(), r(), r());
                    if o.length_squared() <= 1.0 {
                        break o * 10.0;
                    }
                };
                let b = self.world.block_at(feet + o);
                if b.pos.z < 0 {
                    continue; // below layer 0 nothing is stored
                }
                let m = if self.world.block(b) == AIR { BLOCKS.id("stone") } else { AIR };
                let me = &self.me;
                let (seq, cells) = self.pred.edit(&mut self.world, &Shape::one(b), m, !self.creative, |w, c| phys::holds(w, me, c));
                for c in cells {
                    self.streamer.touch_block(&self.world, c);
                }
                self.link.send(ToServer::Edit { seq, shape: Shape::one(b), material: m, put: None });
                self.edits_done += 1;
            }
        }
        // fxplay=name[:n] (ADR 0050): lasting effects on the ground ahead, once loaded
        if self.fx.on && !self.fx.placed && self.loaded_at.is_some() {
            self.fx.scene(&self.world, (p.pos, p.fwd), &self.args.s("fxplay", ""));
        }
        // run=fx (ADR 0031): bursts of the break on the ground 2-14 m ahead until fx_n particles are alive
        if self.run == "fx" && self.loaded_at.is_some() {
            let want: usize = self.args.get("fx_n", crate::fx::CAP[1]);
            let ahead = (p.fwd - p.up * p.fwd.dot(p.up)).normalize_or(DVec3::X);
            let side = p.up.cross(ahead);
            let brk = crate::fx::id("break");
            for _ in 0..64 {
                if self.fx.live() + 12 > want {
                    break;
                }
                let mut r = || {
                    self.rng ^= self.rng << 13;
                    self.rng ^= self.rng >> 7;
                    self.rng ^= self.rng << 17;
                    (self.rng >> 11) as f64 / (1u64 << 53) as f64
                };
                let d = (p.pos + ahead * (2.0 + 12.0 * r()) + side * (r() * 2.0 - 1.0) * 8.0 - self.world.bodies[0].centre).normalize();
                // the air cell over the ground, which lands them on its top; its look is the ground's
                let c = self.world.air_over_ground(0, d);
                let under = self.world.block(engine::world::Block { pos: c.pos - IVec3::Z, ..c });
                self.fx.play(brk, &crate::fx::At::cell(&self.world, c, under));
            }
        }
        // pour=: creative's bucket of a fluid, through the server
        // (the server takes a chat command after the tick's buckets: a change of fluid goes a frame ahead of its pour)
        while let Some(&(at, b, k)) = self.pours.last().filter(|e| self.loaded_at.is_some() && e.0 <= t) {
            if self.pour_fluid != Some(k) {
                self.pour_fluid = Some(k);
                self.link.send(ToServer::Creative(true));
                self.link.send(ToServer::Chat(format!("/fluid {}", engine::fluids::FLUIDS.get(k).name)));
                // again in a tick
                self.pours.last_mut().unwrap().0 = at.max(t) + 0.1;
                break;
            }
            self.pours.pop();
            self.link.send(ToServer::Bucket { seq: self.pred.fresh(), at: b, fill: false });
        }
        // erupt=: the nearest live volcano erupts, through the server
        if self.erupt.is_some_and(|e| self.loaded_at.is_some() && e <= t) {
            self.erupt = None;
            self.link.send(ToServer::Chat("/erupt".into()));
        }
        // fxedit=: a cell changed as a click would change it, with its effects
        while self.fx_edits.last().is_some_and(|e| self.loaded_at.is_some() && e.0 <= t) {
            let (_, b, m) = self.fx_edits.pop().unwrap();
            let was = self.world.block(b);
            if self.args.get("falls", 0) == 1 {
                // falls=1: through the server, whose loose blocks then fall as in play (ADR 0079)
                let (seq, cells) = self.pred.edit(&mut self.world, &Shape::one(b), m, !self.creative, |_, _| false);
                for c in cells {
                    self.streamer.touch_block(&self.world, c);
                }
                self.link.send(ToServer::Edit { seq, shape: Shape::one(b), material: m, put: None });
                fx::changed(&mut self.fx, &self.world, b, was, self.world.block(b));
                continue;
            }
            if m == crate::DIG {
                let loose = engine::crack::drop(&self.world, b, was);
                let roof = engine::crack::undercut(&self.world, &[b], &loose);
                eprintln!("[technoape] dig {:?}: {} more loosened, {} by undercut", b.pos, loose.len(), roof.len());
                for c in std::iter::once(b).chain(loose).chain(roof) {
                    let old = self.world.block(c);
                    let r = engine::edit::dug(old, true);
                    self.world.set_block(c, r);
                    fx::changed(&mut self.fx, &self.world, c, old, r);
                    self.streamer.touch_block(&self.world, c);
                    self.globe.touch(c);
                }
                continue;
            }
            self.world.set_block(b, m);
            self.globe.touch(b);
            fx::changed(&mut self.fx, &self.world, b, was, m);
            if self.fx.on && crate::play::grows(m) && !BLOCKS.solid(was) {
                self.grow(b, m);
            } else {
                self.streamer.touch_block(&self.world, b);
            }
        }
        // a placed block that grew into place: its mesh may show now, and the grow ends once it does
        if !self.growing.is_empty() {
            let now = self.start.elapsed().as_secs_f64();
            let (world, streamer, fxs) = (&self.world, &mut self.streamer, &mut self.fx);
            self.growing.retain_mut(|(due, b, m, tag, touched)| {
                if !*touched && now >= *due {
                    streamer.touch_block(world, *b);
                    *touched = true;
                }
                let over = world.block(*b) != *m || (*touched && streamer.shows(world, *b)) || now > *due - crate::app::GROW_S + 2.0;
                if over {
                    fxs.end(*tag);
                    if !*touched {
                        streamer.touch_block(world, *b);
                    }
                }
                !over
            });
        }
        // a glide ended: its cell meshed again, and the block drawn on until the terrain shows it (ADR 0101)
        if !self.glides.is_empty() {
            let now = self.start.elapsed().as_secs_f64();
            let (world, streamer) = (&self.world, &mut self.streamer);
            self.glides.retain_mut(|(g, shown)| {
                let gone = world.block(g.to) != g.block;
                if shown.is_none() && (g.ended(now) || gone) {
                    streamer.gliding.retain(|b| *b != g.to);
                    streamer.touch_block(world, g.to);
                    *shown = Some(now);
                }
                !(gone || shown.is_some_and(|t| streamer.shows(world, g.to) || now > t + 1.0))
            });
        }
        self.streamer.send_touched(&self.world);
        lap!("edits");
        // the bodies this place streams by their size on screen (step 6b): one wanted whose ground is not in loads
        // on a thread of its own, one left far behind goes out (before the apply, so a body let go gives its room back)
        let want = self.streamer.seen(&self.world, &View::new(p.pos, [Vec4::ZERO; 6], &self.world), (self.fov() as f64).to_radians() / h() as f64);
        self.bodies_in(&want);

        let gpu = self.gpu.as_ref().unwrap();
        let mut st = FrameStats::default();
        let budget = (upload_mb * 1e6) as usize;
        let mut ups = Vec::new();
        let sea_big = &mut self.sea_big;
        self.streamer.apply(budget, &mut st, |off, q| {
            gpu.upload(off, q);
            sea_big.insert(off, crate::gpu::sea_runs(q));
            ups.push(off);
        });
        let rt = self.rt.as_mut().unwrap();
        // a released mesh's BLAS goes the same frame (ADR 0025, G)
        for off in self.streamer.released.drain(..) {
            rt.forget(off);
            // (one released and uploaded again this frame keeps the fresh runs)
            if !ups.contains(&off) {
                self.sea_big.remove(&off);
            }
        }
        for off in ups {
            rt.forget(off);
            // new quads at an offset: its table entry is for another chunk now
            if let Some((i, _)) = self.slots.at.remove(&off) {
                self.slots.free.push(i);
            }
        }
        if !self.clicks.is_empty() {
            let (world, streamer, frame) = (&self.world, &self.streamer, self.streamer.frame);
            let mut done = Vec::new();
            self.clicks.retain(|(f, at, cells)| {
                let on = cells.iter().all(|b| streamer.shows(world, *b));
                if on {
                    done.push((frame - f, at.elapsed().as_secs_f64() * 1000.0));
                }
                !on
            });
            if keeps_frames(&self.run, &self.args) {
                self.shown.extend(done);
            }
        }
        lap!("apply");

        let aspect = w() as f32 / h() as f32;
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse((self.fov() as f32).to_radians(), aspect, 0.1);
        // the local up keeps the horizon level; a fixed axis only when the look is (almost exactly) straight up or
        // down. Swapping to it already at 78 degrees (0.98) rolled the view as the player walked, looking down.
        let up = if p.fwd.cross(p.up).length() < 1e-4 { DVec3::Z } else { p.up };
        self.cam = (p.pos, p.fwd, up);
        let viewm = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, p.fwd.as_vec3(), up.as_vec3());
        let vp = proj * viewm;
        let mut view = View::new(p.pos, frustum_planes(vp), &self.world);
        // (a telescope's zoom: another body drawn by her size on screen, `View::lod_dist`; the zoom set, not the eased
        // one, so a zoom on its way walks her once, not every frame)
        view.zoom = if self.run == "play" && self.looking { self.glass } else { 1.0 };
        let mut draws: Vec<DrawChunk> = Vec::new();
        let mut reqs = Vec::new();
        self.streamer.frame += 1;
        lap!("table");
        let ts0 = Instant::now();
        self.streamer.select(&self.world, &view, true, 1.0, &mut draws, &mut reqs, &mut st);
        let pf = self.streamer.opts.prefetch_s;
        // the look-ahead only requests chunks, so every `prefetch_every`th frame is enough
        let every: u64 = self.args.get("prefetch_every", 4);
        // (a drawn walk that asks many times what the workers hold has its own backlog: the look-ahead's asks would
        // only wait behind it)
        let backlog = reqs.len() > 16 * self.streamer.opts.max_inflight;
        if backlog {
            self.streamer.ahead_reqs.clear();
        }
        if pf > 0.0 && vel.length() > 1.0 && !backlog {
            // between refreshes the last look-ahead requests stay in the queue, or the workers fill up with
            // low-priority hidden chunks and the look-ahead arrives late
            let mut ahead_reqs = std::mem::take(&mut self.streamer.ahead_reqs);
            if self.streamer.frame % every == 0 {
                ahead_reqs.clear();
                let ahead = View::ahead(&self.world, p.pos, vel * pf, view.planes);
                let mut sink = Vec::new();
                let mut st2 = FrameStats::default();
                self.streamer.select(&self.world, &ahead, false, 1.5, &mut sink, &mut ahead_reqs, &mut st2);
            }
            reqs.extend_from_slice(&ahead_reqs);
            self.streamer.ahead_reqs = ahead_reqs;
        }
        lap!("select");
        // the Leaves setting (ADR 0069), or a run's leaves=fancy|fast: level 0 meshed again when it changes
        let fancy = self.args.0.get("leaves").map_or(self.settings.at(S::Leaves) == 1, |v| v == "fancy");
        // the block rows changed under the game (ADR 0134): this world's lights and models of placed blocks
        // again, then every chunk meshed again
        if self.streamer.set_defs(engine::live::rev()) {
            crate::fx::refresh_defs(&mut self.world);
        }
        self.streamer.set_cutout(fancy);
        let still = self.gpu.as_ref().unwrap().still.clone();
        self.streamer.set_clutter(&still, self.world.time, self.world.sky.year, engine::clutter::VEGETATION[self.vegetation()]);
        self.streamer.dispatch(&self.world, &mut reqs);
        let sel = ts0.elapsed().as_secs_f64();
        lap!("dispatch");
        // ADR 0073: chunks drawn coarser than their level may stream in while the camera flies, not once it is slow
        if measuring {
            if vel.length() < 20.0 && self.streamer.too_coarse(&self.world, &view, &draws) > 0 {
                let since = *self.coarse_since.get_or_insert(t);
                self.samples.coarse_slow_s = self.samples.coarse_slow_s.max(t - since);
            } else {
                self.coarse_since = None;
            }
        }
        if self.streamer.frame % 30 == 0 {
            self.streamer.evict(120);
            let rt = self.rt.as_mut().unwrap();
            for off in self.streamer.released.drain(..) {
                rt.forget(off);
                self.sea_big.remove(&off);
            }
        }

        // the GPU's slots (ADR 0356), before any word is packed: by each body's distance from the camera
        let at = self.world.to_inertial(p.pos);
        let body_dist: Vec<f64> = (0..self.world.bodies.len()).map(|b| (at - self.world.pose(b, self.world.time).centre).length() - self.world.bodies[b].radius).collect();
        let (of_slot, moved) = crate::gpu::set_slots(&body_dist);
        self.water.reslot(&moved);
        // the indirect args per frame; the chunk table's entries only for meshes new to it (ADR 0025, B), or whose
        // body's slot moved
        let mut table: Vec<(u32, ChunkGpu)> = Vec::new();
        let mut args: Vec<(f32, DrawIndexed)> = Vec::with_capacity(draws.len());
        let mut sea_args: Vec<DrawIndexed> = Vec::new();
        let mut sea_dist: Vec<f32> = Vec::new();
        let mut cut_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut fluff_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut glass_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut still_args: Vec<(f32, DrawIndexed)> = Vec::new();
        let mut nquads = 0u64;
        let mut insts: Vec<rt::Inst> = Vec::with_capacity(draws.len());
        let frame_no = self.streamer.frame;
        // `facing=0` draws the faces that look away from the camera too, to measure what leaving them out saves
        let all_ways = self.args.0.get("facing").is_some_and(|v| v == "0");
        let no_cast = self.args.0.get("plant_shadows").is_some_and(|v| v == "0");
        let px = (self.fov() as f64).to_radians() / h() as f64;
        let plants_far = PLANTS_FAR[self.vegetation()];
        for d in draws.iter().take(MAX_CHUNKS) {
            let k = d.key;
            let Some(gs) = crate::gpu::slot(k.body) else { continue };
            // the lattice its quads were merged in (ADR 0025 I2), as log2 at bit 16
            let lat = if self.streamer.opts.greedy { self.world.bodies[k.body as usize].lattice(k.level) } else { 1 };
            // fast leaves of level 0 (meshed as a shell, no ray_cut): the BLAS's second geometry too, whole blocks
            // to a ray unless bare, when it takes the twigs (ADR 0090; info bit 18, shader.wgsl `hit_empty`)
            let shell = k.level == 0 && d.ray_cut == 0 && d.cut > 0;
            let info = k.face as u32 | (k.level as u32) << 3 | (gs as u32) << 8 | lat.trailing_zeros() << 16 | (shell as u32) << 18;
            let (ci, new) = self.slots.get(d.off, frame_no);
            assert!((ci as usize) < MAX_CHUNKS, "chunk table full");
            if new {
                if self.slots.facing.len() <= ci as usize {
                    self.slots.facing.resize(ci as usize + 1, Default::default());
                }
                self.slots.facing[ci as usize] = self.streamer.facing(&k).unwrap_or_else(|| self.world.bodies[k.body as usize].facing(k));
            }
            // the cutout blocks' quads (ADR 0088): drawn with their holes open on level 0, fast or fancy (a coarse
            // level's are one colour, opaque); to a ray they are the BLAS's second geometry, not opaque: fancy leaves
            // take their texels, fast ones are whole blocks unless bare (above). The mesh says which: a chunk meshed
            // before the setting changed keeps its split until it is meshed again
            let (draw_cut, ray_cut) = (d.cut, if shell { d.cut } else { d.ray_cut });
            // the GPU counts a body's layers from the floor of the worlds before the mantle (`BodyGpu::r0`, ADR
            // 0152): the shaders' hashes, light seeds and f32 positions are an old world's, so its surface looks the same
            let base: [i32; 3] = (k.base() - glam::IVec3::Z * self.world.bodies[k.body as usize].mantle).into(); // as `gpu_r0`
            if new || moved.contains(&k.body) {
                table.push((ci, ChunkGpu { base, info, off: d.off, opq: d.len - d.water - d.still - ray_cut - d.glass, clim: d.clim, sto: d.len - d.water - d.still }));
            }
            // the still models' and plants' quads lie between the land's and the sea's: they cast shadows (ADR 0091)
            let land = d.len - d.water - d.still;
            // `plant_shadows=0` leaves them out, to measure what they cost (ADR 0091)
            let cast = if no_cast { 0 } else { d.still };
            // (a little past their reach: a plant stands in its column but leans out of it)
            let grass = d.dist < plants_far + 4.0;
            if land + cast > 0 {
                // the cutout (as `ray_cut` says), glass and still quads are the BLAS's second geometry, not opaque
                // (ADR 0069, 0081, 0090, 0091): [cut][glass][still] at the land's end, contiguous whether cut is in or not
                insts.push(rt::Inst { off: d.off, land: land + cast, cut: ray_cut + d.glass + cast, still: cast, low: cast.min(d.low), near: grass, dist: d.dist, base, info, body: gs as u16, ci });
            }
            if d.hidden {
                continue;
            }
            // the opaque quads, then the cutout blocks' through the pipeline that discards (ADR 0069)
            let opq = land - draw_cut - d.glass;
            debug_assert_eq!(opq, d.counts.iter().sum::<u32>());
            let (facing, cam) = (&self.slots.facing[ci as usize], view.cam_in(k.body));
            facing_draws(&mut args, d.dist, d.off, &d.counts, |dir| all_ways || facing.sees(dir, cam), ci);
            quad_draws(&mut cut_args, d.dist, d.off + opq, draw_cut, ci);
            // the fluff grows only on the cutout faces that open on air, which lead the cutout quads (ADR 0103)
            quad_draws(&mut fluff_args, d.dist, d.off + opq, d.fluff, ci);
            quad_draws(&mut glass_args, d.centre, d.off + opq + draw_cut, d.glass, ci);
            quad_draws(&mut still_args, d.dist, d.off + land, if grass { d.still } else { d.still - d.low }, ci);
            if d.water > 0 {
                // vs_sea draws each sea quad in pieces, one instance each: instance = chunk * SEA_STRIDE + grid + piece,
                // the grid as fine as the chunk's distance needs (`sea_grid`)
                let big = self.sea_big.get(&d.off).map_or(32, |r| crate::gpu::sea_big(r, d.len - d.water));
                let (start, n) = crate::gpu::sea_grid(d.dist, px, self.world.bodies[k.body as usize].radius, k.level, big);
                sea_dist.push(d.dist);
                // (a chunk's 32^3 cells never hold QUAD_INDEX sea quads)
                debug_assert!(d.water <= QUAD_INDEX);
                let pieces = crate::gpu::sea_pieces(start, n, k.level, big);
                sea_args.push(DrawIndexed { index_count: d.water * 6, instance_count: pieces, first_index: 0, base_vertex: ((d.off + land + d.still) * 4) as i32, first_instance: ci * crate::gpu::SEA_STRIDE + start });
            }
            nquads += d.len as u64;
        }
        // (shortcut: each list holds MAX_CHUNKS draws, its region of `indirect`; past that, which chunks split at
        // QUAD_INDEX quads or by the ways they face can reach, the farthest are not drawn: when a view holds over 20,000)
        // near to far, so the depth test drops what is hidden before its fragments trace their rays (ADR 0025, D)
        args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        // those near enough for their light texels to span pixels (`tl_worth`), and those with a depth prepass of their own:
        // these, or all of them looking down (`PREPASS_DOWN`)
        let asks = args.partition_point(|a| a.0 < self.args.get("prepass_m", PREPASS_M)).min(MAX_CHUNKS);
        let pre = if -p.fwd.dot(self.world.up_at(p.pos)) > self.args.get("prepass_down", PREPASS_DOWN) { args.len().min(MAX_CHUNKS) } else { asks };
        let args: Vec<DrawIndexed> = args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        cut_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let cut_args: Vec<DrawIndexed> = cut_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        fluff_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let fluff_args: Vec<DrawIndexed> = fluff_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        // glass far to near, so the nearer pane blends over the farther (ADR 0081; inside a chunk unsorted)
        glass_args.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let far = glass_args.len().saturating_sub(MAX_CHUNKS);
        let glass_args: Vec<DrawIndexed> = glass_args.into_iter().map(|a| a.1).skip(far).collect();
        still_args.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let still_args: Vec<DrawIndexed> = still_args.into_iter().map(|a| a.1).take(MAX_CHUNKS).collect();
        // the water mesh when it changed
        self.water.load_lava(&self.world, self.start.elapsed().as_secs_f32());
        self.water.load_melt_sea(&self.world, self.cam.0, self.start.elapsed().as_secs_f32());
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
        lap!("table");
        // the effects (ADR 0031): the water's spray, every particle moved on, the pool to the GPU
        self.fx_n = 0;
        self.shade_n = 0;
        self.gas_fx_n = 0;
        if self.fx.on {
            self.fx.follow(self.settings.at(S::Particles));
            self.water.spray(&self.world, &of_slot, dt as f32, &mut self.fx);
            // the weather (ADR 0076): the wind on light particles, rain or snow round the camera on the planet
            if let Some(a) = self.air.filter(|_| self.world.frame_at(p.pos) == 0) {
                self.fx.wind = crate::weather::wind_at((p.pos - self.world.bodies[0].centre).normalize(), a.wind).as_vec3();
                self.fall.drops(&mut self.fx, &self.world, p.pos, &a, self.settings.at(S::Rain), dt as f32);
            } else {
                self.fx.wind = Vec3::ZERO;
            }
            self.burning.step(&mut self.fx, &self.world, p.pos, self.start.elapsed().as_secs_f64());
            self.fx.step(&self.world, (dt as f32).min(0.1));
            self.cracks(self.start.elapsed().as_secs_f64());
            self.lay_rigid();
            // (last: its contact shadows are the buffer's last quads, `shade_n` below)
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
            if measuring {
                self.samples.fx_live += k as u64;
            }
        }
        // taken again: the cracks above needed all of self
        let gpu = self.gpu.as_ref().unwrap();
        lap!("fx");
        // the sun where the sky has it, seen from the camera's frame (ADR 0022)
        // (the eye's frame: the camera is in its coordinates, ADR 0208)
        let cf = self.world.frame_at(eye.pos);
        let sun = (self.world.from_inertial(cf, self.world.sky.sun(self.world.time)) - p.pos).normalize().as_vec3();
        let clock = self.start.elapsed().as_secs_f32();
        let (sky_m, wt) = (&self.world.sky, self.world.time);
        let sun_at = self.world.from_inertial(cf, sky_m.sun(wt)) - p.pos;
        // the moon's light: sunlight by its phase seen from the planet, less what the planet hides of the sun
        let (sp, mp, pp) = (sky_m.sun(wt), sky_m.moon(wt).centre, sky_m.planet(wt).centre);
        let phase = 0.5 * (1.0 + (sp - mp).normalize().dot((pp - mp).normalize()));
        let moon = MOON_LIGHT * (phase * (1.0 - sky_m.covered(wt, mp, pp, sky_m.planet_radius))) as f32;
        let sun_deg = self.world.up_at(p.pos).dot(sun_at.normalize()).clamp(-1.0, 1.0).asin().to_degrees();
        self.drawn = Drawn {
            chunks: args.len(),
            quads: nquads,
            rt_pending: self.drawn.rt_pending,
            sun_deg,
            moon_lit: phase,
            streaming: (st.missing, st.holes, st.requests, self.streamer.inflight),
        };
        // the sky here: the sun's height over this horizon and what the moon hides of it, and the air thinning
        let day = {
            let h = self.world.up_at(p.pos).dot(sun_at.normalize());
            let x = ((h + 0.2) / 0.35).clamp(0.0, 1.0);
            (x * x * (3.0 - 2.0 * x) * (1.0 - sky_m.eclipse(wt, self.world.to_inertial(p.pos)))) as f32
        };
        // first-hour hints (tips.rs): the first time each happens, once per player and install
        if self.run == "play" && self.spawned && self.home() != Menu::Title && self.settings.on(S::Hints) && self.tip.is_none_or(|t| t.1.elapsed().as_secs_f32() > crate::tips::SHOW_S) {
            let survival = !self.creative && !self.spectator;
            let flint = engine::items::ITEMS.named("flint");
            let level = crate::hud::core_level(self.core.0 as f32 / 10.0);
            let now_true = [
                self.inv.iter().flatten().any(|s| Some(s.item) == flint),
                survival && level < 2,
                survival && level > 2,
                // (the sun under this horizon, not `day`, which an eclipse dims too)
                self.world.up_at(p.pos).dot(sun_at.normalize()) < -0.1,
                self.dead.is_some(),
                self.menu == Some(Menu::Inventory),
            ];
            let seen = self.settings.get(S::HintsSeen) as u32;
            if let Some(k) = crate::tips::first_new(seen, now_true) {
                self.tip = Some((k, Instant::now()));
                self.settings.set(S::HintsSeen, (seen | 1 << k) as f64);
                // (as save_settings, which the gpu's borrow here keeps out)
                if self.revert.is_none() {
                    let _ = menu::write_over(&self.settings_file, &self.settings.text());
                }
            }
        }
        // the bodies with air (data/bodies.toml): the nearest one's sky
        let x = self.world.to_inertial(p.pos);
        let over_air = (0..self.world.bodies.len())
            .filter(|&i| self.world.bodies[i].air)
            .map(|i| (x - self.world.pose(i, wt).centre).length() - self.world.bodies[i].radius)
            .fold(f64::MAX, f64::min);
        let air = (1.0 - over_air.max(0.0) / engine::world::AIR_TOP_M).clamp(0.0, 1.0) as f32;
        // what the head hears (docs/design/sound.md): where it is, how much the air here carries (the
        // settings' "Sound in space"), dull under water; the volumes; and the wind, with height and speed
        if self.audio.is_open() && self.audio.device != self.settings.at(S::SoundDevice) {
            // the Sound device setting changed: the old card's thread closes as its sender is dropped
            self.audio.device = self.settings.at(S::SoundDevice);
            self.audio.open();
        }
        self.audio.ear = [p.pos, p.fwd.cross(p.up).normalize_or_zero(), p.up, p.fwd];
        self.audio.carry = [air, air.max(0.4), 1.0][self.settings.at(S::SpaceSound).min(2)];
        self.audio.dull = if self.world.water_surface(p.pos).is_some() { 0.8 } else { 0.0 };
        self.audio.listen(&|q| BLOCKS.get(self.world.block(self.world.block_at(q))).is_some_and(|d| d.solid && !d.soft), &|q| {
            self.world.bodies[self.world.nearest(q)].over_top(q)
        });
        let vol = |s: S| (self.settings.get(s) / 100.0) as f32;
        let listening = self.focused || !self.onscreen || !self.settings.on(S::MuteBack);
        self.audio.levels(if listening { vol(S::Volume) } else { 0.0 }, [vol(S::VolWorld), vol(S::VolSteps), vol(S::VolUi), vol(S::VolMusic)]);
        // (the title has its music and no wind: bug reports 2026-11-11_12-53-31 and 12-55-41)
        let title = self.home() == Menu::Title;
        // the weather where the camera is (ADR 0076): the wind rises with its speed; the rain is heard through
        // the open sky over the head, dulled where a roof is between
        let here = self.air.filter(|_| !title && cf == 0).unwrap_or_default();
        let blow = here.wind[0].hypot(here.wind[1]) as f64;
        // gusting, and mostly kept out by a cave or a roof (ADR 0268)
        let t = self.start.elapsed().as_secs_f64();
        let room = self.audio.room.0;
        // water, lava and plants round the head, the climate and a cave's ceiling, once a second (ADR 0447), a ring
        // of the look round a frame (`ambience::Scan`: the whole of it took up to 0.7 ms of one frame)
        let solid = |q: DVec3| BLOCKS.get(self.world.block(self.world.block_at(q))).is_some_and(|d| d.solid && !d.soft);
        if !title && cf == 0 && (self.ambience.scan.busy() || t - self.ambience.near_at >= 1.0 || t < self.ambience.near_at) {
            if !self.ambience.scan.busy() {
                self.ambience.near_at = t;
            }
            let t0 = Instant::now();
            let w = &self.world;
            let cell = |q: DVec3| {
                let b = w.block_at(q);
                if BLOCKS.get(w.block(b)).is_some_and(|d| d.sound == "plant" || d.sound == "grass") {
                    crate::ambience::Cell::Plant
                } else if w.lava_at(q) {
                    crate::ambience::Cell::Lava
                } else if w.water_surface(q).is_some() {
                    if w.stream(b).is_some() { crate::ambience::Cell::Flow } else { crate::ambience::Cell::Calm }
                } else {
                    crate::ambience::Cell::Air
                }
            };
            if let Some(near) = self.ambience.scan.step(p.pos, p.up, p.fwd, &cell) {
                self.ambience.near = near;
                let b = w.block_at(p.pos);
                let body = &w.bodies[b.body as usize];
                self.ambience.arid = engine::clutter::climate(body, b.face, b.pos.x, b.pos.y).map_or(0.0, |[heat, wet]| crate::ambience::arid(heat, wet));
                let depth = (body.first_air(body.col_height(b.face, b.pos.x, b.pos.y)) - b.pos.z) as f64;
                let covered = (1..=24).any(|k| solid(p.pos + p.up * k as f64));
                self.ambience.cave = crate::ambience::cave(depth, covered, room);
            }
            self.ambience.near_us = self.ambience.near_us.max(t0.elapsed().as_micros() as u32);
        }
        let wind = if title { 0.0 } else { audio::wind(over_air, self.me.vel.length(), blow) * air * crate::ambience::gust(t, blow as f32) * crate::ambience::shelter(room) };
        // a breeze most of the time, the recorded wind only when it blows hard (the developer, 2026-12-09)
        // the Weather sound setting: soft (the default, 2026-12-09) or strong, the wind and the rain half as loud again
        let loud = [1.0, 1.5][self.settings.at(S::WeatherSound).min(1)];
        let (breeze, wind) = audio::wind_mix((wind * loud).min(1.0));
        self.audio.hold("breeze", breeze);
        // the recorded wind a desert's in hot dry places (ADR 0447)
        let (wind, wind_dry) = crate::ambience::wind_dry(wind, if title { 0.0 } else { self.ambience.arid });
        self.audio.hold("wind", wind);
        self.audio.hold("wind.dry", wind_dry);
        // a fire near crackles, louder the nearer and the more of it (2026-11-28)
        self.audio.hold("fire", if title { 0.0 } else { self.burning.loud });
        // a river, a shore, lava, the eye under water, leaves in the wind and a cave's air (ADR 0447); none in a vacuum
        let under = !title && self.world.water_surface(p.pos).is_some();
        let near = if title || cf != 0 { crate::ambience::Near::default() } else { self.ambience.near };
        let [flow, calm, lava, underwater] = crate::ambience::beds(&near, under);
        self.audio.hold("water.flow", flow * air);
        self.audio.hold("water.calm", calm * air);
        self.audio.hold("lava", lava * air);
        self.audio.hold("underwater", underwater * air);
        self.audio.hold("rustle", if under { 0.0 } else { crate::ambience::rustle(near.plants, blow as f32, air) * crate::ambience::shelter(room) });
        let cave = if title || cf != 0 { 0.0 } else { self.ambience.cave * air };
        self.audio.hold("cave", cave);
        if let Some(at) = self.ambience.drip(cave, dt, p.pos, p.up, p.fwd, &solid) {
            self.audio.play("cave.drip", Some(at), 1.0, 1.0, false);
        }
        // birds by day and crickets on warm nights where things grow (ADR 0268)
        // (none heard by the dead, a spectator or a head under water: the review of 0268)
        let live = !title && cf == 0 && self.dead.is_none() && !self.spectator && self.world.water_surface(p.pos).is_none();
        if live && t - self.ambience.felt_at >= 1.0 {
            self.ambience.felt_at = t;
            let feet = self.me.pos - phys::up(&self.world, self.me.pos) * 0.25;
            let under = BLOCKS.get(self.world.block(self.world.block_at(feet)));
            self.ambience.feel(under.is_some_and(|d| d.sound == "grass" || d.sound == "plant"));
        }
        let life = if live { self.ambience.life } else { 0.0 };
        let birds = crate::ambience::birds(day, here.temp, here.rain, life, air, room);
        if let Some(at) = self.ambience.bird(birds, dt, p.pos, p.up, p.fwd) {
            self.audio.play("bird", Some(at), 1.0, 1.0, false);
        }
        self.audio.hold("crickets", crate::ambience::crickets(day, here.temp, here.rain, life, air, room));
        // a hurt ape hears its heart, louder the worse (2026-11-28)
        let hurt = if title || self.creative || self.spectator || self.dead.is_some() { 0.0 } else { crate::body::hurt(self.vitals.0) };
        self.audio.hold("heartbeat", hurt as f32);
        self.heart_from = if hurt > 0.0 { self.heart_from.or(Some(Instant::now())) } else { None };
        // (no rain heard over the clouds it falls from, ADR 0108: weighed where the drops start)
        let b0 = &self.world.bodies[0];
        let from = (p.pos - b0.centre).length() + crate::weather::RAIN_UP + 2.5;
        let cloud_k = b0.sea.map_or(1.0, |s| crate::weather::from_cloud(from - b0.layer_r(s), here.rain)) as f32;
        let wet = (audio::rain_level(here.rain) * loud).min(1.0) * air * cloud_k;
        let rain_on = self.settings.at(S::Rain) > 0 && here.temp >= 0.0 && here.rain >= 0.3;
        let open = self.fall.open;
        self.audio.hold("rain", if rain_on { wet * open } else { 0.0 });
        self.audio.hold("rain.in", if rain_on { wet * (1.0 - open) * 0.7 } else { 0.0 });
        let flash = if title || cf != 0 { 0.0 } else { self.fall.storm(wt, &mut self.audio) };
        let (menu_music, world_music) = music_voices(title, self.onscreen, self.args.0.contains_key("acts"));
        self.audio.hold("music.menu", if menu_music { 1.0 } else { 0.0 });
        self.audio.music(world_music);
        // a grey sky under cloud, darker in rain (ADR 0076)
        // (by the cover the clouds fill to, clouds.wgsl `cl_cover`: a fair sky of scattered heaps stays blue, ADR 0108)
        // (only as they close over it: between heaps the sky keeps its colours, 2026-12-07)
        let grey = {
            let x = ((crate::weather::cl_cover(here.cover) - 0.55) / 0.4).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x) * air
        };
        let sky_c = Vec3::new(0.45, 0.65, 0.95).lerp(Vec3::new(0.52, 0.56, 0.62) * (1.0 - 0.45 * wet), grey) * day * air + Vec3::new(0.01, 0.012, 0.025);
        // the dust overhead (ADR 0339): the server's column over the eye, in the air only
        let tau = if title || cf != 0 { 0.0 } else { crate::globe::sky_at(&self.sky.cur, (p.pos - b0.centre).normalize()).map_or(0.0, |c| engine::weather::dust_tau(c[6])) * air };
        let (sky_c, dust_sun, dust_sky) = dusty(sky_c, tau);
        // the bounce light on or off (off: a flat fill from the sky), and the screen's brightness
        let fill = sky_c * 0.35 + Vec3::splat(0.01);
        // the air: the horizon's colour (as `sky_colour` in shader.wgsl makes it) for far ground to fade
        // into, a third of the way by 1 km; and the bounce drawn half again as strong in the air, so a
        // shadow under the open sky keeps its colour while a cave stays dark
        // (with the night's glow at the horizon, NIGHT_GLOW in shader.wgsl `sky_colour`)
        let x = (day * air / 0.15).clamp(0.0, 1.0);
        let night = 1.0 - x * x * (3.0 - 2.0 * x);
        let haze = sky_c + Vec3::new(0.55, 0.60, 0.62) * day * air * dust_sky * 0.45 + Vec3::new(0.02, 0.03, 0.07) * air * night * 1.5;
        // under water (ADR 0071): a blue fog over everything, thick by 12 m, as dim as the day above it
        // inside lava (bug 2026-11-24_18-47-07): its own glow close around the eye and nothing through it, thick by
        // a metre; told to the composite by the fog's sign (post.wgsl). What is drawn over the composite is left
        // out below: the fluids' surfaces from inside, glass, the clouds and the aurora
        let fog = eye_fog(&self.world, p.pos);
        let in_lava = fog < 0.0;
        let deep_light = 0.04 + 0.96 * day;
        let tune = (
            crate::settings::bounce_on(&self.settings),
            [fill.x, fill.y, fill.z, self.settings.get(S::Brightness) as f32],
            [haze.x, haze.y, haze.z, air / 2500.0],
            [0.5 * air, fog, deep_light, crate::gpu::body_word(cf)],
        );
        // the sunlight through the air: the longer its way through it (the lower the sun), the more blue and
        // green it loses; at noon as it was, in space white (shader.wgsl sun_tint is the same)
        let sun_h = self.world.up_at(p.pos).dot(sun_at.normalize()) as f32;
        let tint = {
            let k = Vec3::new(0.02, 0.06, 0.16);
            let mass = (1.0 / (sun_h.max(0.0) + 0.035)).min(28.0);
            Vec3::ONE.lerp(Vec3::new((-k.x * mass).exp(), (-k.y * mass).exp(), (-k.z * mass).exp()) / Vec3::new((-k.x).exp(), (-k.y).exp(), (-k.z).exp()), air)
        };
        let sun_light = Vec3::new(0.65, 0.97 * 0.65, 0.9 * 0.65).lerp(Vec3::splat(0.65), 1.0 - air) * tint * dust_sun;
        let to_stars = glam::DMat3::from_quat(self.world.pose(cf, wt).rot).as_mat3();
        // the planet's tide (ADR 0067) in layers: the sea's shader lays its quads at it
        let tide = self.world.tide();
        let b0 = &self.world.bodies[0];
        let per_m = b0.sea.map_or(0.0, |s| 1.0 / (b0.layer_r(s) * b0.lnq));
        let pull = |d: DVec3, a: f64| [d.x as f32, d.y as f32, d.z as f32, (1.5 * a * per_m) as f32];
        // the wind seas' layer blocks (ADR 0359), before `Globals::waves` reads them
        self.sea.place(&body_dist, gpu.sea_blocks as usize);
        if self.gpu.as_mut().unwrap().waves_room(self.sea.blocks()) {
            self.sea.redo();
        }
        let gpu = self.gpu.as_ref().unwrap();
        let mut g = Globals {
            tide: [pull(tide.luna, tide.h_luna), pull(tide.sun, tide.h_sun)],
            // a shot's ripples stand still: it is taken after as many frames as the PC draws, the clock in wall time
            // w: the wind here for the leaves' sway (ADR 0090), a breeze in calm air, none in a shot
            water: [if self.shot.is_some() { 0.0 } else { self.world.time.rem_euclid(3600.0) as f32 }, fog.max(0.0), deep_light, if self.shot.is_some() { 0.0 } else { 0.5 + blow as f32 }],
            cloud: [0.0; 4],
            // the plants' sway and how far they reach (ADR 0091)
            plants: {
                let wind = match self.air.filter(|_| cf == 0 && self.shot.is_none()) {
                    Some(a) => crate::weather::wind_at((p.pos - self.world.bodies[0].centre).normalize(), a.wind).as_vec3(),
                    None => Vec3::ZERO,
                };
                [wind.x, wind.y, wind.z, PLANTS_FAR[self.vegetation()]]
            },
            // the plants' wind map (ADR 0157), as the sway's watcher last gave it
            // (w: a telescope's zoom, 3.5x to 8x, fades the moon's night gain to the day's, `moon_gain`)
            sway: [gpu.sway[0], gpu.sway[1], gpu.sway[2], ((self.zoom as f32 - 3.5) / 4.5).clamp(0.0, 1.0)],
            far: [[0.0; 4]; MAX_BODIES],
            gas: [-1.0, 0.0, 0.0, 0.0],
            gas2: [0.0; 4],
            // by slot, each body's own layers (`Sea::place`, ADR 0359)
            waves: std::array::from_fn(|s| {
                let bi = of_slot[s] as usize;
                let (m, layer) = (self.sea.m(bi), self.sea.layer(bi));
                let g = self.world.bodies.get(bi).map_or(0.0, |b| b.interior.surface_g);
                [g as f32, m as f32, layer.map_or(-1.0, |l| l as f32), (m > 0 && layer.is_some()) as u32 as f32]
            }),
            eclipse: [[0; 4]; 4],
            view_proj: vp.to_cols_array_2d(),
            sun: [sun.x, sun.y, sun.z, clock],
            bodies: bytemuck::Zeroable::zeroed(),
            inv_vp: vp.inverse().to_cols_array_2d(),
            sun_pos: [sun_at.x as f32, sun_at.y as f32, sun_at.z as f32, self.world.sky.sun_radius as f32],
            sun_col: [sun_light.x, sun_light.y, sun_light.z, crate::gpu::body_word(cf)],
            moon_col: [moon.x, moon.y, moon.z, crate::gpu::gpu_body(self.world.moon as u16) as f32],
            sky: [sky_c.x, sky_c.y, sky_c.z, day * air * dust_sky],
            n_lamps: [0; 4],
            // (`bump=k` sets Texel relief's strength to k / 2, 0 off, over the setting)
            // (`wl=0`: the water traces its lamps' shadows as the land does, 2 to 4 rays a lamp; ADR 0444)
            opt: [match self.args.0.get("bump").and_then(|v| v.parse::<u32>().ok()) {
                Some(k) => self.gfx_bits() & !0xf80 | if k > 0 { 128 | k.min(15) << 8 } else { 0 },
                None => self.gfx_bits(),
            } | ((self.args.get("wl", 1) == 1) as u32) << 20, (self.settings.get(S::Brightness) * 1000.0).round() as u32, w(), h()],
            stars: [
                [to_stars.x_axis.x, to_stars.x_axis.y, to_stars.x_axis.z, air],
                [to_stars.y_axis.x, to_stars.y_axis.y, to_stars.y_axis.z, sun_h],
                [to_stars.z_axis.x, to_stars.z_axis.y, to_stars.z_axis.z, 1.0 - dust_sun],
            ],
        };
        // per body: the camera in its coordinates, and its frame in the camera's; its centre from the camera (`ctrs`,
        // for the far points of those without a slot)
        let mut cams = vec![(DVec3::ZERO, glam::DMat3::IDENTITY); self.world.bodies.len()];
        let mut ctrs = vec![[0.0f32; 4]; self.world.bodies.len()];
        for (bi, b) in self.world.bodies.iter().enumerate() {
            // the camera in the body's frame, relative to its centre, in two floats per axis: one float is
            // 0.1 mm coarse at 1 km; and the body's frame turned into the camera's
            let (r, off) = self.world.place(cf, bi);
            let c = r * (p.pos - self.world.nominal(cf)) + off - b.centre;
            let m = glam::DMat3::from_quat(self.world.place(bi, cf).0).as_mat3();
            let col = |v: Vec3| [v.x, v.y, v.z, 0.0];
            let hi = c.as_vec3();
            let lo = (c - hi.as_dvec3()).as_vec3();
            let o = BodyGpu {
                cam_hi: hi.into(),
                r0: gpu_r0(b) as f32,
                cam_lo: lo.into(),
                lnq: b.lnq as f32,
                theta: (std::f64::consts::FRAC_PI_2 / b.n as f64) as f32,
                half_n: b.n as f32 * 0.5,
                // shortcut: only the planet (body 0) has seasons; a second planet needs its own year in `Sky`
                _p: [b.sea.map_or(-1.0, |s| (s - b.mantle as f64 + if bi == 0 { tide.base * per_m } else { 0.0 }) as f32), if bi == 0 { self.season_year(engine::sky::season_at(DVec3::Z, self.world.time, self.world.sky.year).0) as f32 } else { -1.0 }],
                // (rot0.w: the block grid's warp, ADR 0131; the shader's `body_grid`)
                rot: [[m.x_axis.x, m.x_axis.y, m.x_axis.z, b.warp as f32], col(m.y_axis), col(m.z_axis)],
                ctr: { let v = (m.as_dmat3() * -c).as_vec3(); [v.x, v.y, v.z, b.radius as f32] },
            };
            ctrs[bi] = o.ctr;
            if let Some(s) = crate::gpu::slot(bi as u16) {
                g.bodies[s] = o;
            }
            cams[bi] = (c + b.centre, m.as_dmat3());
        }
        // the far bodies as points, the giant's disc (step 6a)
        let px = (self.fov() as f64).to_radians() / h() as f64;
        let held: Vec<bool> = (0..self.world.bodies.len()).map(|b| self.world.lazy[b].is_some() && !self.streamer.ready(b)).collect();
        // the scattered air (ADR 0342): on over the planet's air while the camera is not under water or in lava, and
        // the overcast's share, whose grey only the flat sky knows
        let scatter = self.args.0.get("atmo").map_or(self.settings.on(S::Air), |v| v == "1") && b0.air && b0.sea.is_some() && fog == 0.0;
        // (the share of the sun's disc an eclipse leaves: the scattered sky darkens with it as `day` darkens the flat)
        let lit = 1.0 - sky_m.eclipse(wt, self.world.to_inertial(p.pos)) as f32;
        let mut atmo = [
            // (the sea radius as `sky_colour` and the air's table take it, the tide's base in it: the composite reads
            // the same table, and a radius of its own put its horizon a row or two off and its near haze out on a beach)
            [if scatter { g.bodies[0].r0 * (g.bodies[0]._p[0] * g.bodies[0].lnq).exp() } else { 0.0 }, grey, 0.0, 0.0],
            {
                let s = Vec3::new(0.65, 0.97 * 0.65, 0.9 * 0.65).lerp(Vec3::splat(0.65), 1.0 - air) * dust_sun * lit;
                [s.x, s.y, s.z, 0.0]
            },
        ];
        let far_points;
        (g.far, g.gas, g.gas2, far_points) = far_lights(&self.world, self.world.to_inertial(p.pos), sky_c, px, &ctrs, &frustum_planes(vp), field_scale(&self.args), &held);
        if !far_points.is_empty() {
            gpu.queue.write_buffer(&gpu.far_buf, 0, bytemuck::cast_slice(&far_points));
        }
        (g.gas2[2], g.gas2[3]) = (if scatter { 1.0 + lit } else { -lit }, grey);
        gpu.take_textures();
        // the players' bodies in the traced scene (ADR 0119): this one's while playing, the roster's near, and
        // `bodies=n` more round the camera for a measure or a still; `proxy=0` none
        let near_cams: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
        let proxies = if self.args.get("proxy", 1u32) == 0 {
            Vec::new()
        } else {
            // where the camera is drawn (eased between two physics steps), not the last step's raw place: else the
            // shadow runs a step ahead of its body and trails it in a fast flight (the review of ADR 0119)
            // (the dead cast none: their bodies lie, ADR 0231)
            let me = (self.run == "play" && self.home() != Menu::Title && self.dead.is_none() && self.watched_id().is_none()).then(|| {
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
                if let Some((feet, fwd, _)) = self.seen.get(&o.id).map(|s| s.at(at)) {
                    let fwd = crate::watch::facing(&self.turned, o.id, self.world.frame_at(feet), fwd);
                    (o.pos, o.fwd) = (feet.to_array(), fwd.as_vec3().to_array());
                }
                o
            });
            let others: Vec<engine::net::Player> = eased.chain(fake).collect();
            crate::proxy::near(&self.world, me, &others, &near_cams)
        };
        self.models.hand = crate::proxy::holder(&proxies, self.globe.id) as u32;
        // (the ape's parts, the bodies' one shape; a box of the player's size before it loads)
        let proxy_tris = crate::proxy::triangles(&self.models.list.iter().find(|l| l.0.name == crate::models::FIGURE).map_or_else(crate::proxy::plain, |l| crate::proxy::boxes(&l.0.model)));
        // the models (ADR 0047): the watcher's newest, then this frame's pieces (timed under "table")
        // (a spectator has no hand: it holds and strikes nothing, ADR 0202)
        // (a grapple gun whose hook is out is drawn without it)
        let out = self.hook.is_some();
        let hand = self.hand_shown_now().then(|| self.inv.get(self.slot).copied().flatten().map(|s| if out { crate::models::FIRED.into() } else { crate::models::stack_name(s) }));
        let off_name = self.inv.get(engine::items::OFFHAND).copied().flatten().map(crate::models::stack_name);
        // the held cubes (2026-12-06): a block with no model of its own in the hand or the offhand is drawn as its
        // painting's cube, built for this frame's hand alone (models.rs `want_held`)
        let hand_block = hand.as_ref().and_then(|s| s.as_deref()).filter(|n| crate::models::block_in_hand(n));
        let off_block = off_name.as_deref().filter(|n| crate::models::block_in_hand(n));
        self.models.want_held([hand_block, off_block]);
        // the pieces in the cells (ADR 0420): each one's model, built when it is first seen
        // shortcut: every model cell walked a frame; the near ones kept apart when a world holds many machines
        // (and those in the pack, for the hand and the slots' pictures, and those lying in piles)
        let packed = self.inv.iter().flatten().chain(self.piles.values().flatten().flatten()).map(|s| s.item);
        let mut cuts: Vec<(u16, engine::cut::Cut)> = self.world.models.values().copied().chain(packed).filter(|id| engine::cut::is(*id)).filter_map(|id| Some((id, *self.world.cuts.get(id)?))).collect();
        cuts.sort_by_key(|c| c.0);
        cuts.dedup_by_key(|c| c.0);
        self.models.want_cuts(cuts);
        self.models.take(&gpu.queue, &gpu.mquads);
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
                Some(crate::models::Beast { id: *id, model: model.clone(), act: a.act, pos: self.animal_at(*id, now)?, fwd: DVec3::from_array(a.fwd.map(f64::from)), scale: *scale, hurt: a.hurt, since, look: 0.0 })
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
        // the players' figures (ADR 0209): this player's own in third person, from the camera, not on the title nor
        // with the camera in its head (ADR 0208); and the roster's others within 128 m, eased between its rosters,
        // each in the look its name has in this universe
        let looks = &self.models.looks;
        let seed = self.seed;
        // a look is the one the server keeps for the player (ADR 0212), when this client has its model; else, and
        // on a server of before, the one its name has in this universe
        let worn = &self.worn;
        let look = |id: u32, name: &str| {
            let kept = worn.get(&id).filter(|n| looks.binary_search(n).is_ok()).cloned();
            kept.or_else(|| looks.get(crate::looks::look_of(seed, name, looks.len())).cloned()).unwrap_or_else(|| crate::models::FIGURE.into())
        };
        let me = self.globe.id;
        let my_name = self.globe.others.iter().find(|o| o.id == me).map_or_else(|| self.args.s("name", "player"), |o| o.name.clone());
        let mine = engine::items::seen_worn(&self.inv);
        self.models.look = look(me, &my_name);
        let clock = self.start.elapsed().as_secs_f64();
        let item = |id: u16| (id != 0).then(|| engine::items::ITEMS.name(id).to_string());
        let mut figures = Vec::new();
        if self.third() && self.home() != Menu::Title && p.pos.distance(eye.pos) > 0.6 && self.dead.is_none() {
            use engine::net::Mover;
            let feet = eye.pos - eye.up * self.eye_h();
            let speed = (self.me.vel - eye.up * self.me.vel.dot(eye.up)).length();
            let wet = self.world.fluid_surface(feet + eye.up * (phys::HEIGHT * 0.5)).is_some();
            let state = if self.flying { Mover::FLYING } else { 0 } | if self.me.on_ground && !self.flying { Mover::GROUND } else { 0 } | if wet { Mover::SWIMMING } else { 0 };
            let (clip, t, lean) = crate::looks::clip_at(speed, state, self.strode, clock);
            let held = self.inv.get(self.slot).copied().flatten().map(|s| crate::models::stack_name(s).into_owned());
            let pitch = eye.fwd.dot(eye.up).clamp(-1.0, 1.0).asin() as f32;
            // lain on a bed: on its back along it (the developer, 2026-11-28)
            let ((feet, fwd), lean, pitch) = match crate::looks::lain(&self.world, feet) {
                Some(l) => (l, crate::looks::LIE_LEAN, 0.0),
                None => ((feet, eye.fwd), lean, pitch),
            };
            // (this player's own hurt: its health, and its flinch from when it last fell, ADR 0229)
            let max = engine::vitals::MAX;
            let (hurt, since) = (engine::net::hurt_share(max - self.vitals.0.min(max), max), self.flash[0].0.elapsed().as_secs_f32());
            figures.push(crate::models::Figure { id: me, look: self.models.look.clone(), body: cf, at: feet - p.pos, fwd, up: eye.up, clip, t, pass: self.models.hand, pitch, swing: if out { crate::grapple::ARM_OUT } else { swing }, lean, item: held.map(|n| if out { crate::models::FIRED.into() } else { n }), off: off_name.clone().map(|n| n.into_owned()), hurt, since, crouch: (self.crouch_eye / phys::CROUCH_EYE) as f32 * crate::models::CROUCH_LEAN, look_side: 0.0 });
        }
        // (in play only: a benchmark run's fifty players stay shadows, its numbers as they were)
        let play = self.run == "play";
        let hooks = &self.hooks;
        let within = self.watched_id(); // (watch=: the view is in its head)
        for o in self.globe.others.iter().filter(|o| play && o.id != me && Some(o.id) != within) {
            // (a dead one lies as its body, ADR 0231)
            let Some(s) = self.seen.get_mut(&o.id).filter(|s| s.hurt < 255) else { continue };
            let (feet, fwd, speed) = s.at(now);
            s.strode += speed * dt;
            let body = self.world.frame_at(feet);
            let (Some(b), Some(cam)) = (self.world.bodies.get(body), cams.get(body)) else { continue };
            if feet.distance(cam.0) > 128.0 {
                continue;
            }
            let (clip, t, lean) = crate::looks::clip_at(speed, s.state, s.strode, clock + o.id as f64 * 0.37);
            let ((feet, fwd), lean, pitch) = match crate::looks::lain(&self.world, feet) {
                Some(l) => (l, crate::looks::LIE_LEAN, 0.0),
                None => ((feet, fwd), lean, s.pitch),
            };
            figures.push(crate::models::Figure {
                id: o.id,
                look: look(o.id, &o.name),
                body,
                at: feet - cam.0,
                fwd,
                up: (feet - b.centre).normalize_or(DVec3::Z),
                clip,
                t,
                pass: crate::proxy::holder(&proxies, o.id) as u32,
                pitch,
                swing: if hooks.get(&o.id).is_some_and(|h| clock - h.2 < crate::grapple::TOLD_S) { crate::grapple::ARM_OUT } else { s.swing_at(now, clock) },
                lean,
                item: item(o.hand),
                off: item(o.off),
                hurt: s.hurt,
                since: s.hit.map_or(f32::MAX, |h| now.duration_since(h).as_secs_f32()),
                crouch: if s.state & engine::net::Mover::CROUCH != 0 { crate::models::CROUCH_LEAN } else { 0.0 },
                look_side: 0.0,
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
        // dressed (ADR 0300): this player in its own clothes slots, the others as the roster says
        let look = self.models.look.clone();
        self.models.look = self.models.dressed(&look, mine);
        for f in figures.iter_mut() {
            let wear = if f.id == me { Some(mine) } else { self.globe.others.iter().find(|o| o.id == f.id).map(|o| o.wear) };
            if let Some(w) = wear {
                f.look = self.models.dressed(&f.look, w);
            }
        }
        self.models.figures = figures;
        self.models.ropes = self.ropes(&eye);
        self.models.carts = self.carts_shown();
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
        // the lamps: gathered again when they change or every 10 frames, placed and gridded every frame
        let ec = self.world.lights_rev;
        if self.lamps_at.1 != ec || self.streamer.frame >= self.lamps_at.0 + 10 {
            let c: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
            self.lamps = gather_lamps(&self.world, &c[..self.world.bodies.len()]);
            self.lamps.truncate([16, 64, MAX_LAMPS][self.settings.at(S::Lamps)]);
            self.lamps_at = (self.streamer.frame, ec);
        }
        // the lamps of the world, then the glowing lasting effects' and the models' states' (ADR 0050)
        let near: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
        let cap = [16, 64, MAX_LAMPS][self.settings.at(S::Lamps)];
        // and the block in hand's, when it gives light, while the hand is there (not on the title or the death
        // screen, nor with a tool of its own up), and the other players' (their roster's hands, ADR 0117); none
        // between the bodies, in the inertial frame: lamps belong to a body
        let held = (hand_shown(self.run == "play", self.hammer, false, self.home(), self.menu) && cf < self.world.bodies.len())
            .then(|| [self.slot, engine::items::OFFHAND].into_iter().find_map(|k| crate::gpu::held_lamp(&self.world, self.slot_block(k).and_then(|m| BLOCKS.get(m)), cf as u16, eye.pos, eye.fwd, eye.up))).flatten();
        let others_held = crate::gpu::others_lamps(&self.world, &self.globe.others, self.globe.id);
        let others: Vec<_> = others_held.iter().map(|o| o.1).collect();
        // a held lamp's rays pass through its holder's body (ADR 0119): its place in the proxies plus one
        let holders: Vec<(DVec3, f32)> = held.iter().map(|h| (h.1, crate::proxy::holder(&proxies, self.globe.id))).chain(others_held.iter().map(|o| (o.1 .1, crate::proxy::holder(&proxies, o.0)))).collect();
        // (`lamps=0`: none, to measure what they cost)
        let lamps: Vec<LampGpu> = crate::gpu::cap_lamps(self.lamps.iter().chain(self.fx.lamps()).chain(self.models.lamps()).chain(held.as_ref()).chain(&others), &near, cap)
            .iter()
            .filter_map(|&(bi, x, l)| {
                // (a lamp on a body without a GPU slot is not drawn, ADR 0356)
                let s = crate::gpu::slot(bi)?;
                let (cam, m) = cams[bi as usize];
                let v = (m * (x - cam)).as_vec3();
                let w = holders.iter().find(|h| h.0 == x).map_or(0.0, |h| h.1);
                Some(LampGpu { pos: [v.x, v.y, v.z, s as f32], col: [l[0], l[1], l[2], w] })
            })
            .filter(|_| self.args.get("lamps", 1) != 0)
            .collect();
        g.n_lamps[0] = lamps.len() as u32;
        // the light texels' table this frame (ADR 0433), with the land's depth prepass; `tl=0` lights every pixel
        // itself. The shader looks in the table only when it was filled this frame (n_lamps.w)
        let tlv = self.args.get("tl", 2);
        let tl = tlv >= 1 && self.args.get("prepass", 1) == 1 && !self.view.as_ref().is_some_and(|v| v.bare);
        g.n_lamps[3] = if tl { tlv as u32 } else { 0 };
        g.n_lamps[1] = self.gi.as_ref().unwrap().frame() as u32;
        // the far points `fs_sky` loops (ADR 0359)
        g.n_lamps[2] = far_points.len() as u32;
        if !lamps.is_empty() {
            gpu.queue.write_buffer(&gpu.lamps, 0, bytemuck::cast_slice(&lamps));
            gpu.queue.write_buffer(&gpu.lamp_cells, 0, bytemuck::cast_slice(&lamp_grid(&lamps)));
        }
        // the wind seas (ADR 0255), every body's
        self.sea.upload(&gpu.queue, &gpu.waves_tex);
        // the clouds (ADR 0076): their map blended to this moment, and where the planet and its sea are
        // (none on the title: its planet is so small that they hang a planet's radius off it, bugs/2026-12-08_20-54-30)
        let clouds_on = !title && self.settings.at(S::Clouds) > 0 && b0.sea.is_some() && self.sky.m() > 0 && !in_lava;
        if b0.sea.is_some() && self.sky.m() > 0 {
            // a shot's clock stands still, so it shows the newest map whole rather than a blend stuck where a
            // message's time left it (a forced weather= came in as a step: ADR 0073)
            self.sky.upload(&gpu.queue, &gpu.sky_tex, if self.shot.is_some() { f64::INFINITY } else { wt });
            // a shot's clouds stand at its time=, however long its load took (the views compare it by pixels)
            g.cloud = self.sky.cloud(if self.shot.is_some() { self.time0 } else { wt }, b0.layer_r(b0.sea.unwrap()));
            if !clouds_on {
                g.cloud[1] = 0.0;
            }
        }
        let mut cl = {
            let b = &g.bodies[crate::gpu::gpu_body(0) as usize];
            let sky_amb = Vec3::new(0.42, 0.55, 0.75) * 0.6 * dust_sky;
            // (the air's share is taken off where the clouds are: clouds.wgsl `cl_sun`)
            let cloud_sun = 0.65 * dust_sun;
            let eclipse = 1.0 - sky_m.eclipse(wt, self.world.to_inertial(p.pos)) as f32;
            [
                [b.ctr[0], b.ctr[1], b.ctr[2], if clouds_on { g.cloud[2] } else { 0.0 }],
                b.rot[0],
                b.rot[1],
                b.rot[2],
                [sun.x, sun.y, sun.z, eclipse],
                [cloud_sun, cloud_sun, cloud_sun, self.settings.at(S::Clouds) as f32],
                [sky_amb.x, sky_amb.y, sky_amb.z, flash],
                g.cloud,
                aurora_post(&self.world, field_scale(&self.args), day * air, if self.shot.is_some() { self.time0 } else { wt }),
            ]
        };
        // none of either oval in view: the clouds' pass skips its march, or is not run at all for it
        let v3 = |a: [f32; 4]| Vec3::new(a[0], a[1], a[2]);
        if in_lava || title || cl[8][1] > 0.0 && !aurora_seen(&frustum_planes(vp), v3(cl[0]), [v3(cl[1]), v3(cl[2]), v3(cl[3])], sun, cl[8]) {
            cl[8][1] = 0.0;
        }
        let aurora_on = cl[8][1] > 0.0;
        let ring = if in_lava { 0.0 } else { ring_post(&self.world, wt) * (1.0 - 0.6 * day * air) };
        atmo[0][2] = ring;
        // where `clouds` (post.wgsl) draws none at all its passes are not run: no map yet, or the camera under the sea level
        let clouds_seen = clouds_on && cl[7][3] > 0.0 && v3(cl[0]).length() >= cl[0][3];
        // the volumetric fog (ADR 0275): the setting or `vfog=off|low|high`; none under water or in lava
        let fog_level = self.args.0.get("vfog").and_then(|v| ["off", "low", "high"].iter().position(|n| n == v)).unwrap_or(self.settings.at(S::Fog));
        // (the mist lies on the ground under the camera: the planet's ground there over its sea)
        let b0 = &self.world.bodies[0];
        let ground = if fog_level > 0 && cf == 0 && b0.sea.is_some() {
            let (face, i, j) = b0.locate((p.pos - b0.centre).normalize());
            (b0.ground_r(face, i, j) - b0.layer_r(b0.sea.unwrap())).max(0.0) as f32
        } else {
            0.0
        };
        // (the shader's mist and haze are the planet's: body 0's sea and ground)
        let vfog = if fog == 0.0 && cf == 0 { fog_numbers(fog_level, sun_h, air, self.args.get("fog_k", 1.0), ground, self.args.0.get("fog_rays").map(|v| v.as_str())) } else { None };
        // (a lightning's light in it, for the gas: both passes write the one buffer)
        let vfog = vfog.map(|[a, b, c]| [a, b, [c[0], c[1], c[2], flash]]);
        // the traced scene's lanes (step 6b): the bodies with chunks or players in it, nearest first; a ray on a body
        // reads its lane from rot1.w
        {
            // (by slot: an instance's body is its slot, a proxy's its body)
            let near: Vec<(usize, f64)> = insts.iter().map(|i| i.body as usize).chain(proxies.iter().filter_map(|p| crate::gpu::slot(p.body))).map(|s| (s, body_dist[of_slot[s] as usize])).collect();
            let rt = self.rt.as_mut().unwrap();
            rt.lanes = rt::lanes(&rt.lanes, &near);
            for (b, lane) in g.bodies.iter_mut().zip(rt.lanes) {
                b.rot[1][3] = if lane == rt::NO_LANE { -1.0 } else { lane as f32 };
            }
        }
        let rows = crate::gpu::eclipse_masks_by_receiver(&g);
        g.eclipse = crate::gpu::eclipse_words(crate::gpu::eclipse_union(&rows));
        gpu.queue.write_buffer(&gpu.ecl_buf, 0, bytemuck::cast_slice(&rows));
        gpu.queue.write_buffer(&gpu.globals, 0, bytemuck::bytes_of(&g));
        self.slots.sweep(frame_no);
        for (ci, c) in &table {
            gpu.queue.write_buffer(&gpu.chunks, (*ci as usize * std::mem::size_of::<ChunkGpu>()) as u64, bytemuck::bytes_of(c));
        }
        if !args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_LAND, bytemuck::cast_slice(&args));
        }
        if !sea_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_SEA, bytemuck::cast_slice(&sea_args));
        }
        if !cut_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_CUT, bytemuck::cast_slice(&cut_args));
        }
        if !still_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_STILL, bytemuck::cast_slice(&still_args));
        }
        if !fluff_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_FLUFF, bytemuck::cast_slice(&fluff_args));
        }
        if !glass_args.is_empty() {
            gpu.queue.write_buffer(&gpu.indirect, IND_GLASS, bytemuck::cast_slice(&glass_args));
        }

        let mut sky = wgpu::Color { r: sky_c.x as f64, g: sky_c.y as f64, b: sky_c.z as f64, a: 1.0 };
        if self.shot.is_some() {
            // the crack detector's colour: no block or sky has it, so every such pixel is a hole or sky
            sky = wgpu::Color { r: 1.0, g: 0.0, b: 1.0, a: 1.0 };
        }
        lap!("table");

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                self.surface_misses = 0;
                f
            }
            other => {
                self.surface_misses += 1;
                eprintln!("[technoape] surface: {other:?} ({} in a row)", self.surface_misses);
                // (a lost device never comes back: every texture behind it is gone. A views batch spun on this for
                // its 240 s cap, 2026-12-04, saying only `surface: Discriminant(6)`; an off-screen run with no one
                // at the window gives up too. An on-screen window may be back next frame - minimised, locked.)
                let lost = crate::gpu::DEVICE_LOST.load(std::sync::atomic::Ordering::Relaxed);
                if surface_gives_up(!self.onscreen, lost, self.surface_misses) {
                    eprintln!(
                        "[technoape] giving up: the surface gave no texture in {} frames{}",
                        self.surface_misses,
                        if lost { ", the GPU device is lost" } else { "" }
                    );
                    std::process::exit(2);
                }
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
        };
        let cpu_a = cpu0.elapsed().as_secs_f64();
        let acq = cpu_a;
        lap!("acquire");
        let cpu1 = Instant::now();
        let fview = frame.texture.create_view(&Default::default());
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        // the air's table before anything reads it (gpu.rs `AirTable`): the eye from the planet's centre, the sun and
        // the sea radius as `sky_colour` takes them
        if g.gas2[2] > 0.5 && g.bodies[0]._p[0] >= 0.0 {
            let b0 = &g.bodies[0];
            gpu.air.record(&gpu.queue, &mut enc, [-b0.ctr[0], -b0.ctr[1], -b0.ctr[2]], [g.sun_pos[0], g.sun_pos[1], g.sun_pos[2]], b0.r0 * (b0._p[0] * b0.lnq).exp());
        }
        // timestamp slot: read a finished one, then reuse
        let mut ts_use = None;
        let gbsplit = self.args.get("gbsplit", 0) == 1;
        if let Some((_, _, ring)) = &gpu.ts {
            let i = self.ts_slot % TS_RING;
            let (rb, flag, pending) = &ring[i];
            if *pending {
                if flag.load(Ordering::Acquire) {
                    let data = rb.slice(..).get_mapped_range().unwrap();
                    let v: Vec<u64> = bytemuck::cast_slice(&data).to_vec();
                    drop(data);
                    rb.unmap();
                    let ms = |a: u64, b: u64| b.wrapping_sub(a) as f64 * gpu.ts_period as f64 / 1e6;
                    // the old gpu_ms (G-buffer start to screen end) stays comparable; the stages are new
                    let old = ms(v[1], v[7]);
                    let f = self.ts_frames[i];
                    let gap = match self.gpu_end {
                        Some((pf, end)) if pf + 1 == f => ms(end, v[0]),
                        _ => f64::NAN,
                    };
                    self.gpu_end = Some((f, v[7]));
                    let st: Vec<f64> = (0..7).map(|k| ms(v[k], v[k + 1])).chain([ms(v[0], v[7]), gap]).collect();
                    if old < 1000.0 {
                        if measuring {
                            self.samples.gpu_ms.push(old as f32);
                            let g = &mut self.samples.gpu_st;
                            g.resize(GPU_STAGES.len(), Vec::new());
                            for (k, x) in st.iter().enumerate() {
                                if x.is_finite() {
                                    g[k].push(*x as f32);
                                }
                            }
                            // the G-buffer's draw groups: from its start (1) through slots 8..18 to its end (2); a slot never
                            // written (the Studio's bare view draws no land) reads 0
                            let at: Vec<u64> = if gbsplit { [v[1]].into_iter().chain(v[8..8 + crate::gpu::GB_STAGES.len() - 1].iter().copied()).chain([v[2]]).collect() } else { Vec::new() };
                            // the screen's parts: from its start (6) through slots 19.. to its end (7)
                            let sc: Vec<u64> = if gbsplit { [v[6]].into_iter().chain(v[19..19 + crate::gpu::SC_STAGES.len() - 1].iter().copied()).chain([v[7]]).collect() } else { Vec::new() };
                            if gbsplit && !sc.contains(&0) {
                                let st = &mut self.samples.sc_st;
                                st.resize(crate::gpu::SC_STAGES.len(), Vec::new());
                                for k in 0..crate::gpu::SC_STAGES.len() {
                                    st[k].push(ms(sc[k], sc[k + 1]) as f32);
                                }
                            }
                            if gbsplit && !at.contains(&0) {
                                let gb = &mut self.samples.gb_st;
                                gb.resize(crate::gpu::GB_STAGES.len(), Vec::new());
                                for k in 0..crate::gpu::GB_STAGES.len() {
                                    gb[k].push(ms(at[k], at[k + 1]) as f32);
                                }
                            }
                        }
                        if let Some(s) = self.samples.spikes.iter_mut().find(|s| s.0 == f) {
                            s.2 = Some(GPU_STAGES.iter().zip(&st).map(|(n, x)| format!("\"{n}\":{:.2}", if x.is_finite() { *x } else { -1.0 })).collect::<Vec<_>>().join(","));
                        }
                    }
                    self.gpu_last = old;
                    ts_use = Some(i);
                }
            } else {
                ts_use = Some(i);
            }
        }
        // (its own handle of the query set: `gpu` is taken again below when the TLAS grows)
        let ts_qs = gpu.ts.as_ref().map(|t| t.0.clone());
        let stamp = |enc: &mut wgpu::CommandEncoder, k: usize| {
            // (slots 8.. are `gbsplit=1`'s alone)
            if let (Some(i), Some(qs), true) = (ts_use, &ts_qs, k < 8 || gbsplit) {
                enc.write_timestamp(qs, (i * TS_N + k) as u32);
            }
        };
        stamp(&mut enc, 0);
        let rt = self.rt.as_mut().unwrap();
        rt.record(&gpu.device, &gpu.queue, &mut enc, &insts, &proxy_tris, &proxies);
        let rt_pending = rt.pending;
        // a larger TLAS, a new wind map for the plants, or a map's or wind seas' buffer that grew: bound before this frame's passes (ADR 0111)
        let swayed = self.gpu.as_mut().unwrap().take_sway();
        let grown = std::mem::take(&mut self.gpu.as_mut().unwrap().grown);
        if rt.grew || swayed || grown {
            let (g, rt) = (self.gpu.as_mut().unwrap(), self.rt.as_ref().unwrap());
            g.rebind(&rt.tlas);
            if rt.grew {
                self.gi.as_mut().unwrap().rebind(&g.device, g.shared(&rt.tlas));
            }
        }
        let gpu = self.gpu.as_ref().unwrap();
        self.drawn.rt_pending = rt_pending;
        stamp(&mut enc, 1);
        lap!("rt");
        {
            // the G-buffer: the sky and the terrain; the bounce light and the composite come after
            let gi = self.gi.as_mut().unwrap();
            // the map covers the whole screen with its own picture: the world behind it is not drawn
            let map_only = map_hides_world(self.menu, self.args.get("hud", 1) == 1, self.args.get("map_world", 0) != 0);
            let gas = self.fx_n..self.fx_n + if in_lava { 0 } else { self.gas_fx_n };
            if map_only {
                // the light's history would otherwise carry the world from before the map into its first frame after
                gi.drop_history();
                for k in [2usize, 3, 4, 5, 6] {
                    stamp(&mut enc, k);
                }
                if gbsplit {
                    for k in 8..=25 {
                        stamp(&mut enc, k);
                    }
                }
            } else {
            let [tdirect, talbedo, tgbuf] = gi.targets();
            // the Studio's view with no background: a plain grey where the sky and the land would be
            const BARE: wgpu::Color = wgpu::Color { r: 0.3, g: 0.3, b: 0.32, a: 1.0 };
            let bare = self.view.as_ref().is_some_and(|v| v.bare);
            let target = |view, clear| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })
            };
            if tl {
                enc.clear_buffer(&gpu.tl_h, 0, None);
            }
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gbuffer"),
                color_attachments: &[target(tdirect, if bare { BARE } else { sky }), target(talbedo, wgpu::Color::TRANSPARENT), target(tgbuf, wgpu::Color::TRANSPARENT)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_bind_group(0, &gpu.bind, &[]);
            // the crowns' fluff (ADR 0090); `fluff=0` leaves it out to measure it
            let fluff = self.args.get("fluff", 1) == 1;
            let prepass = self.args.get("prepass", 1) == 1;
            if bare {
                // (the land is still there for the light: only its picture is left out)
            } else {
                // the cutout blocks' depth first, the plants' too (ADR 0103: the ground under the grass is never
                // shaded), the terrain, then their colour where their depth is (ADR 0090); all indexed over
                // `quad_index` (ADR 0103)
                rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                let mdi = self.args.get("mdi", 1) == 1;
                let each = |rp: &mut wgpu::RenderPass, p: &wgpu::RenderPipeline, at: u64, list: &[DrawIndexed]| {
                    if list.is_empty() {
                        return;
                    }
                    rp.set_pipeline(p);
                    if mdi {
                        rp.multi_draw_indexed_indirect(&gpu.indirect, at, list.len() as u32);
                    } else {
                        for d in list {
                            rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + 1);
                        }
                    }
                };
                let no: &[DrawIndexed] = &[];
                // the G-buffer's pass again over what it drew so far (the light texels' table between, or `gbsplit=1`)
                macro_rules! reopen {
                    () => {{
                        let load = |view| {
                            Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })
                        };
                        let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("gbuffer lit"),
                            color_attachments: &[load(tdirect), load(talbedo), load(tgbuf)],
                            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                                view: &gpu.depth,
                                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                                stencil_ops: None,
                            }),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rp.set_bind_group(0, &gpu.bind, &[]);
                        rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                        rp
                    }};
                }
                // `gbsplit=1`: the pass cut after a draw group and timed (slot 8 + k, gpu.rs GB_STAGES)
                macro_rules! cut {
                    ($k:expr) => {
                        if gbsplit {
                            drop(rp);
                            stamp(&mut enc, 8 + $k);
                            rp = reopen!();
                        }
                    };
                }
                // the land's depth first, so its costly light (`fs`) runs once a pixel; `prepass=0` the old one pass
                if prepass {
                    each(&mut rp, &gpu.land_depth_pipeline, IND_LAND, &args[..pre]);
                }
                cut!(0);
                each(&mut rp, &gpu.cut_depth_pipeline, IND_CUT, &cut_args);
                cut!(1);
                each(&mut rp, &gpu.fluff_depth_pipeline, IND_FLUFF, if fluff { &fluff_args } else { no });
                cut!(2);
                each(&mut rp, &gpu.still_depth_pipeline, IND_STILL, &still_args);
                cut!(3);
                if tl {
                    // the seen land asks for its light texels, each is lit once, and the lit pass goes on in a pass
                    // of its own (the table's writes done before it reads them)
                    each(&mut rp, &gpu.land_request_pipeline, IND_LAND, &args[..asks]);
                    drop(rp);
                    stamp(&mut enc, 12);
                    {
                        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("light texels"), timestamp_writes: None });
                        cp.set_pipeline(&gpu.tl_pipeline);
                        cp.set_bind_group(0, &gpu.bind, &[]);
                        cp.dispatch_workgroups((crate::gpu::TL_TEXELS / 64) as u32, 1, 1);
                    }
                    stamp(&mut enc, 13);
                    rp = reopen!();
                }
                if gbsplit && !tl {
                    drop(rp);
                    stamp(&mut enc, 12);
                    stamp(&mut enc, 13);
                    rp = reopen!();
                }
                let lit = if prepass { pre } else { 0 };
                each(&mut rp, &gpu.land_lit_pipeline, IND_LAND, &args[..lit]);
                cut!(6);
                each(&mut rp, &gpu.pipeline, IND_LAND + lit as u64 * 20, &args[lit..]);
                // the sky, only where nothing drawn so far is nearer (a depth of 0, the pass's clear; the cutouts' depth
                // is there already). The crack detector's shots keep the plain clear colour; so does the Studio's view
                // with no background
                if self.shot.is_none() {
                    rp.set_pipeline(&gpu.sky_pipeline);
                    rp.draw(0..3, 0..1);
                }
                cut!(7);
                each(&mut rp, &gpu.cut_lit_pipeline, IND_CUT, &cut_args);
                cut!(8);
                each(&mut rp, &gpu.fluff_lit_pipeline, IND_FLUFF, if fluff { &fluff_args } else { no });
                cut!(9);
                each(&mut rp, &gpu.still_pipeline, IND_STILL, &still_args);
                cut!(10);
            }
            // the models (ADR 0047): one draw per part, one instance per piece
            if !self.models.draws.is_empty() {
                // (`prepass=0`: the old single pass, every covered face lit)
                let (both, one) = ([&gpu.model_depth_pipeline, &gpu.model_pipeline], [&gpu.model_pipeline_one]);
                for pl in if prepass { &both[..] } else { &one[..] } {
                    rp.set_pipeline(pl);
                    for d in &self.models.draws {
                        rp.draw(0..d.quads * 6, d.first..d.first + d.count);
                    }
                }
            }
            drop(rp);
            stamp(&mut enc, 2);
            // the effects (ADR 0031): over the terrain into the same G-buffer, in a pass of their own to time it
            if self.fx_n > 0 {
                let load = |view| {
                    Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })
                };
                let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("fx"),
                    color_attachments: &[load(tdirect), load(talbedo), load(tgbuf)],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &gpu.depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rp.set_bind_group(0, &gpu.bind, &[]);
                rp.set_pipeline(&gpu.fx_pipeline);
                rp.draw(0..36, 0..self.fx_n - self.shade_n);
                if self.shade_n > 0 {
                    rp.set_pipeline(&gpu.shade_pipeline);
                    rp.draw(0..6, self.fx_n - self.shade_n..self.fx_n);
                }
            }
            // the gas's light, once a billow, and its shadows (ADR 0400)
            if !gas.is_empty() {
                gi.gas_lit(&gpu.queue, &mut enc, &gpu.bind, vfog, tune.2, flash, gas.clone());
            }
            stamp(&mut enc, 3);
            gi.record(&gpu.queue, &mut enc, vp, p.pos, cf, self.shot.is_some(), &movers, tune, cl, atmo, &mut |e, k| stamp(e, 4 + k));
            if let Some(f) = vfog {
                gi.fog_march(&gpu.queue, &mut enc, f, &gpu.bind);
            }
            stamp(&mut enc, 6);
            }
            // `gbsplit=1`: the screen's stage cut into its parts too (slot 19 + k, gpu.rs SC_STAGES)
            let sc = |enc: &mut wgpu::CommandEncoder, k: usize| {
                if gbsplit {
                    stamp(enc, 19 + k);
                }
            };
            // the clouds' march at half resolution (ADR 0206), counted in the screen's stage as the full march is;
            // `clouds_res=full` keeps the march per pixel to compare,
            // `clouds_res=half` that of every half-resolution pixel each frame
            let clouds_half = self.args.0.get("clouds_res").is_none_or(|v| v != "full");
            if !map_only && clouds_seen && clouds_half {
                gi.clouds_half(&mut enc, self.args.0.get("clouds_res").is_some_and(|v| v == "half"));
            }
            sc(&mut enc, 0);
            // (where `fs_water` reads it; from under the sea's level too, in a low pool)
            if !map_only && clouds_on && cl[7][3] > 0.0 && cf == 0 && air > 0.5 && (!sea_args.is_empty() || self.wquad_n > 0) {
                gi.clouds_mirror(&mut enc);
            }
            sc(&mut enc, 1);
            if !map_only {
                gi.composite_pass(&mut enc);
            }
            sc(&mut enc, 2);
            // the sea, the water and the glass, each by its pipeline (with no background the sea goes with the land); of the
            // sea, finely cut far out, only the chunks nearer than `till` when given
            let bare = in_lava || self.view.as_ref().is_some_and(|v| v.bare);
            let mdi = self.args.get("mdi", 1) == 1;
            let clear = |rp: &mut wgpu::RenderPass, [sea, water, glass]: [&wgpu::RenderPipeline; 3], till: Option<f32>| {
                if !sea_args.is_empty() && !bare {
                    rp.set_pipeline(sea);
                    rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                    if mdi && till.is_none() {
                        rp.multi_draw_indexed_indirect(&gpu.indirect, IND_SEA, sea_args.len() as u32);
                    } else {
                        for (d, _) in sea_args.iter().zip(&sea_dist).filter(|(_, &at)| till.is_none_or(|t| at <= t)) {
                            rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + d.instance_count);
                        }
                    }
                }
                if self.wquad_n > 0 && !bare {
                    rp.set_pipeline(water);
                    rp.draw(0..self.wquad_n * 6, 0..1);
                }
                if !glass_args.is_empty() && !bare {
                    rp.set_pipeline(glass);
                    rp.set_index_buffer(gpu.quad_index.slice(..), wgpu::IndexFormat::Uint32);
                    if mdi {
                        rp.multi_draw_indexed_indirect(&gpu.indirect, IND_GLASS, glass_args.len() as u32);
                    } else {
                        for d in &glass_args {
                            rp.draw_indexed(0..d.index_count, d.base_vertex, d.first_instance..d.first_instance + 1);
                        }
                    }
                }
            };
            // with gas in the world, how near the first of those is (cleared when there is none)
            let veiled = !gas.is_empty() && !bare && (!sea_args.is_empty() || self.wquad_n > 0 || !glass_args.is_empty());
            if !map_only && !gas.is_empty() {
                let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("veil"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: gi.veil(), depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rp.set_bind_group(0, &gpu.bind, &[]);
                clear(&mut rp, gpu.veil_pipelines.each_ref(), Some(self.fx.gas_far()));
            }
            sc(&mut enc, 3);
            // the screen: direct and bounced light, then the water and the overlays over it; under a render scale
            // the scene's target, upscaled to the window before the overlays (ADR 0272)
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: gpu.up.as_ref().map_or(&fview, |u| &u.scene),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gpu.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: if gbsplit { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard } }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // (`gbsplit=1`: the screen's pass cut after a part and timed, then opened again over what it drew)
            macro_rules! sc_cut {
                ($k:expr) => {
                    if gbsplit {
                        drop(rp);
                        stamp(&mut enc, 19 + $k);
                        rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("screen"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: gpu.up.as_ref().map_or(&fview, |u| &u.scene),
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                            })],
                            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                                view: &gpu.depth,
                                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                                stencil_ops: None,
                            }),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        rp.set_bind_group(0, &gpu.bind, &[]);
                    }
                };
            }
            if !map_only {
            gi.composite(&mut rp);
            rp.set_bind_group(0, &gpu.bind, &[]);
            let sky = |rp: &mut wgpu::RenderPass<'_>| {
                if clouds_seen || aurora_on || ring > 0.0 {
                    gi.clouds(rp, clouds_seen && clouds_half);
                    // what comes after it draws with the globals at group 0 again
                    rp.set_bind_group(0, &gpu.bind, &[]);
                }
            };
            // from under the clouds they are behind the water and the glass, and behind the gas behind those
            // shortcut: from up among them they are drawn over a pane too; when anyone builds up there, split them at the veil
            let under = v3(cl[0]).length() < cl[0][3] as f32 + crate::weather::CL_BASE as f32;
            if under {
                sky(&mut rp);
            }
            // the opaque fluids' depth first: the sea, the water and their own sheets behind them are not shaded
            if self.wquad_opaque && self.wquad_n > 0 && !in_lava && !self.view.as_ref().is_some_and(|v| v.bare) {
                rp.set_pipeline(&gpu.opaque_pipeline);
                rp.draw(0..self.wquad_n * 6, 0..1);
            }
            if veiled {
                gi.gas(&mut rp, true, gas.clone());
            }
            sc_cut!(4);
            // from over the clouds: no water or glass is shaded where they hide it whole (not with anything drawn after that
            // tests this depth: the gas, its cells, the outline); `clouds_hide=0` shades it all
            if !under && clouds_seen && clouds_half && gas.is_empty() && self.gas_n == 0 && self.ghost_n == 0 && self.args.get("clouds_hide", 1) == 1 {
                gi.clouds_hide(&mut rp);
                rp.set_bind_group(0, &gpu.bind, &[]);
            }
            // glass over the water (ADR 0081; shortcut: glass under the water's surface draws over it; when
            // anyone builds under water, sort the two by chunk)
            clear(&mut rp, [&gpu.sea_pipeline, &gpu.water_pipeline, &gpu.glass_pipeline], None);
            sc_cut!(5);
            if vfog.is_some() {
                gi.fog_up(&mut rp);
                rp.set_bind_group(0, &gpu.bind, &[]);
            }
            if !under {
                sky(&mut rp);
            }
            sc_cut!(6);
            // the billows of gas, seen through (ADR 0397): over the clouds, which fill the sky behind them (those before
            // them are in their own light, `cs_puff`)
            if !gas.is_empty() {
                gi.gas(&mut rp, false, gas);
            }
            if self.gas_n > 0 {
                rp.set_pipeline(&gpu.gas_pipeline);
                rp.set_vertex_buffer(0, gpu.gas_buf.borrow().slice(..));
                rp.draw(0..self.gas_n, 4..5); // the middle of ghost_vs's nine: no pixel offset
            }
            }
            if let Some(up) = &gpu.up {
                drop(rp);
                rp = up.record(&mut enc, &fview);
                rp.set_bind_group(0, &gpu.bind, &[]);
            }
            // hud=0: a film's frames without the outline, the HUD and the menus
            let hud = self.args.get("hud", 1) == 1;
            if self.ghost_n > 0 && hud {
                rp.set_pipeline(&gpu.ghost_pipeline);
                rp.set_vertex_buffer(0, gpu.ghost_buf.slice(..));
                rp.draw(0..self.ghost_n, 0..9); // nine times, a pixel apart: overlay.wgsl ghost_vs
            }
            if self.ui_n > 0 && hud {
                rp.set_pipeline(&gpu.ui_pipeline);
                rp.set_vertex_buffer(0, gpu.ui_buf.borrow().slice(..));
                // (a guide's picture lies over the rects before it and under those after, guide.rs)
                let mut pic = self.guide.pic.borrow_mut();
                pic.upload(&gpu.device, &gpu.queue, frame.texture.format());
                let at = pic.place.map_or(self.ui_n, |p| (p.0 as u32).min(self.ui_n));
                rp.draw(0..6, 0..at);
                if at < self.ui_n {
                    pic.draw(&mut rp, w() as f32, h() as f32);
                    rp.set_bind_group(0, &gpu.bind, &[]);
                    rp.set_pipeline(&gpu.ui_pipeline);
                    rp.draw(0..6, at..self.ui_n);
                }
            }
        }
        stamp(&mut enc, 7);
        if let (Some(i), Some((qs, resolve, ring))) = (ts_use, &gpu.ts) {
            // only the slots written: an unwritten one sends wgpu down its slower deferred resolve every frame
            let n = if gbsplit { 19 + crate::gpu::SC_STAGES.len() - 1 } else { 8 };
            enc.resolve_query_set(qs, (i * TS_N) as u32..(i * TS_N + n) as u32, resolve, (i * 256) as u64);
            enc.copy_buffer_to_buffer(resolve, (i * 256) as u64, &ring[i].0, 0, (n * 8) as u64);
            self.ts_frames[i] = self.streamer.frame;
        }
        // a shot waits exactly SHOT_FRAMES frames after loading, whatever the clock says: the bounce light settles
        // by frames, a shot beside a build got a handful of them and came out dark (2026-11-12), and one on a quiet
        // PC averaged more frames than one on a busy PC (ADR 0073)
        let cap_at = if self.shot.is_some() { 0.0 } else { self.next_cap };
        let film = self.shot.is_some() || self.args.get("capture_ms", 0.0) > 0.0;
        let settled = self.shot.is_none() || bench::shot_settled(self.streamer.frame - self.loaded_frame);
        let cap_now = film && gpu.capture.is_some() && self.loaded_at.is_some() && t >= cap_at && settled;
        // F9: this frame, without the form, is the report's screenshot
        let bug_now = self.bug_grab && gpu.capture.is_some();
        let view_now = self.view.as_ref().is_some_and(|v| v.wants()) && self.loaded_at.is_some();
        // a clip's frame (ADR 0228): its own buffer, mapped after the submit, read on the clips thread
        let clip_slot = self.clips.as_mut().filter(|_| self.loaded_at.is_some()).and_then(|c| c.due(t, &gpu.device));
        if let (Some(i), Some(c)) = (clip_slot, &self.clips) {
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: c.buf(i),
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes()), rows_per_image: Some(h()) },
                },
                wgpu::Extent3d { width: w(), height: h(), depth_or_array_layers: 1 },
            );
        }
        // a film's frame: a buffer of its own too, read on the film's thread
        let film_slot = if film_now {
            let bgra = matches!(gpu.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
            self.film.get_or_insert_with(|| bench::Film::start(&self.args, film_fps, bgra)).due(&gpu.device)
        } else {
            None
        };
        if let (Some(i), Some(f)) = (film_slot, &self.film) {
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: f.buf(i),
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes()), rows_per_image: Some(h()) },
                },
                wgpu::Extent3d { width: w(), height: h(), depth_or_array_layers: 1 },
            );
        }
        if cap_now || bug_now || view_now {
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: gpu.capture.as_ref().unwrap(),
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes()), rows_per_image: Some(h()) },
                },
                wgpu::Extent3d { width: w(), height: h(), depth_or_array_layers: 1 },
            );
        }
        lap!("encode");
        let tsub = Instant::now();
        gpu.queue.submit([enc.finish()]);
        let sub = tsub.elapsed().as_secs_f64();
        lap!("submit");
        if let (Some(i), Some(f)) = (film_slot, &self.film) {
            f.sent(i, self.film_tick);
        }
        if let (Some(i), Some(c)) = (clip_slot, &mut self.clips) {
            c.sent(i, t, matches!(gpu.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb));
        }
        if let (Some(i), Some((_, _, ring))) = (ts_use, &gpu.ts) {
            let f = ring[i].1.clone();
            f.store(false, Ordering::Release);
            ring[i].0.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                if r.is_ok() {
                    f.store(true, Ordering::Release)
                }
            });
        }
        if let (Some(i), Some((_, _, ring))) = (ts_use, &mut self.gpu.as_mut().unwrap().ts) {
            ring[i].2 = true;
        }
        self.ts_slot += 1;
        let gpu = self.gpu.as_ref().unwrap();
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let cpu_b = cpu1.elapsed().as_secs_f64();
        gpu.window.pre_present_notify();
        lap!("post");
        let tpres = Instant::now();
        gpu.queue.present(frame);
        let pres = tpres.elapsed().as_secs_f64();
        lap!("present");
        let tail0 = Instant::now();
        if self.bug_grab {
            let shot = if bug_now { Some(self.read_frame()) } else { None };
            self.bug_shot = shot;
            (self.bug_grab, self.bug) = (false, Some(String::new()));
        }
        if view_now {
            self.view_send();
        }
        if cap_now && self.shot.is_some() {
            self.take_shot();
            self.finish();
        } else if cap_now {
            self.capture_frame(t);
        }

        // a filmstrip grab stalls on a readback: keep that frame and the next out of the numbers
        let skip = cap_now || bug_now || view_now || self.cap_prev;
        self.cap_prev = cap_now || bug_now || view_now;
        self.recent.push_back((dt * 1000.0) as f32);
        if self.recent.len() > 240 {
            self.recent.pop_front();
        }
        if self.f3 && self.streamer.frame % 30 == 0 {
            self.mem = (sys::ram_mb(), sys::vram_mb());
        }
        if measuring && skip {
            self.samples.capture_stalls += 1;
        }
        if measuring && !skip {
            let s = &mut self.samples;
            // this frame's interval is the last frame's stretches and the wait before this one (ADR 0025)
            let mut fs = self.seg_prev;
            fs[CPU_STAGES.len() - 1] = between;
            s.cpu_st.resize(CPU_STAGES.len(), Vec::new());
            for (v, x) in s.cpu_st.iter_mut().zip(fs) {
                v.push((x * 1000.0) as f32);
            }
            // every frame over the 120 fps budget names where its time went (ADR 0004); the GPU's stages are
            // the last frame's, filled in when they are read back
            if dt * 1000.0 > 8.3 && s.spikes.len() < 50 {
                let stages: Vec<String> = CPU_STAGES.iter().zip(fs).map(|(n, x)| format!("\"{n}\":{:.2}", x * 1000.0)).collect();
                s.spikes.push((
                    self.streamer.frame - 1,
                    format!(
                        "\"t\":{:.2},\"frame_ms\":{:.2},\"cpu_ms\":{:.2},\"select_ms\":{:.2},\"submit_ms\":{:.2},\"present_ms\":{:.2},\"prev_tail_ms\":{:.2},\"between_ms\":{:.2},\"chunks_applied\":{},\"cpu\":{{{}}}",
                        t,
                        dt * 1000.0,
                        (cpu_a + cpu_b) * 1000.0,
                        sel * 1000.0,
                        sub * 1000.0,
                        pres * 1000.0,
                        self.tail_prev * 1000.0,
                        between * 1000.0,
                        st.applied,
                        stages.join(",")
                    ),
                    None,
                ));
            }
            s.frame_ms.push((dt * 1000.0) as f32);
            s.cpu_ms.push(((cpu_a + cpu_b) * 1000.0) as f32);
            s.sel_ms.push((sel * 1000.0) as f32);
            s.submit_ms.push((sub * 1000.0) as f32);
            s.acq_ms.push((acq * 1000.0) as f32);
            s.draws += args.len() as u64;
            s.quads += nquads;
            s.frames += 1;
            s.missing_max = s.missing_max.max(st.missing);
            s.holes_max = s.holes_max.max(st.holes);
            s.applied += st.applied as u64;
            s.applied_nonempty += st.applied_nonempty as u64;
            if s.frames % 60 == 1 {
                s.ram_max = s.ram_max.max(sys::ram_mb());
                s.vram_max = s.vram_max.max(sys::vram_mb());
            }
        }
        // stream_log=1: the streamer's state every 30th frame, one JSON line on stderr (how long a /goto's ground takes)
        if self.streamer.frame % 30 == 0 && self.args.get("stream_log", 0) == 1 {
            eprintln!(
                "{{\"stream_t\":{:.2},\"missing\":{},\"holes\":{},\"requests\":{},\"inflight\":{},\"slots\":{},\"rt_pending\":{}}}",
                self.start.elapsed().as_secs_f64(),
                st.missing,
                st.holes,
                st.requests,
                self.streamer.inflight,
                self.streamer.slot_count(),
                rt_pending
            );
        }
        // a shot waits longer than a run for the whole world: one of half of it on a busy PC was compared (ADR 0073)
        if self.loaded_at.is_none() {
            let el = self.start.elapsed().as_secs_f64();
            // (a played world opens on the view it shows: the drawn walk also asks for chunks behind the horizon, and a
            // broken save waited out the 60 s cap for them. The view must hold for 2 s. Every other run measures or
            // compares, so it waits for the streamer to be done)
            let visible = view_complete(st.missing, rt_pending, self.streamer.frame);
            self.settled_at = if visible { self.settled_at.or(Some(Instant::now())) } else { None };
            let held = self.run == "play" && self.shot.is_none() && self.settled_at.is_some_and(|t| t.elapsed().as_secs_f64() > 2.0);
            let ready = visible && (held || self.streamer.idle());
            let cap = if self.shot.is_some() { 180.0 } else { 60.0 };
            if ready || el > cap {
                eprintln!(
                    "[technoape] loaded in {:.2} s{}, {} chunks, {} quads, {} visible missing",
                    el,
                    if el > cap { " (capped)" } else { "" },
                    self.streamer.slot_count(),
                    self.streamer.alloc.used,
                    st.missing
                );
                self.loaded_at = Some(Instant::now());
                self.loaded_frame = self.streamer.frame;
                if let (Some(gi), true) = (self.gi.as_mut(), self.shot.is_some()) {
                    gi.drop_history();
                }
                self.jobs_at_load = (self.streamer.job_us_total, self.streamer.jobs_done as u64);
                if self.run == "play" {
                    self.chat_line("Welcome to Terra. T chats, / runs a command, Esc opens the menu.".to_string());
                }
                self.last_pos = p.pos;
            }
        }
        lap!("tail");
        self.seg_prev = seg;
        let end = mark;
        self.tail_prev = (end - tail0).as_secs_f64();
        self.frame_end = Some(end);
    }
}

impl crate::app::App {
    /// Player `by`'s jetpack pushes (ADR 0402): a puff down out of its nozzles and its hiss.
    fn jet_steam(&mut self, by: u32) {
        let mine = by == self.globe.id;
        let (feet, fwd) = if mine { (self.me.pos, self.me.fwd) } else {
            let Some(s) = self.seen.get(&by) else { return };
            let (feet, fwd, _) = s.at(Instant::now());
            (feet, fwd)
        };
        let body = self.world.frame_at(feet);
        let Some(c) = self.world.bodies.get(body).map(|b| b.centre) else { return };
        let up = (feet - c).normalize_or(DVec3::Z);
        let back = feet + up * 0.62 - fwd.reject_from(up).normalize_or_zero() * 0.42;
        let vel = if mine { self.me.vel } else { DVec3::ZERO };
        self.fx.play_named("jet", &fx::At::point(body as u16, back - c, vel - up * 5.0, 0.0));
        self.audio.play("jet", (!mine).then_some(feet), 1.0, 1.0, false);
    }

    /// A strike's bolt ([draft] lightning, `weather::bolt`) from `top` to `ground` (world points), `far` m off: glowing dots
    /// along its channel, spaced and sized up with the distance so a far one still reads as a line; sparks where it struck.
    fn bolt(&mut self, at: Block, ground: DVec3, top: DVec3, far: f64) {
        let body = at.body;
        let c = self.world.bodies[body as usize].centre;
        let seed = engine::world::fnv(engine::world::FNV0, &[at.pos.x, at.pos.y, at.pos.z, self.world.time as i32].map(|v| v.to_le_bytes()).concat());
        let k = (far / 150.0).max(1.0);
        let mut dots = Vec::new();
        for (a, b) in crate::weather::bolt(seed, top, ground) {
            let n = (a.distance(b) / (0.5 * k)).ceil().max(1.0) as usize;
            dots.extend((0..n).map(|i| fx::At::point(body, a + (b - a) * (i as f64 / n as f64) - c, DVec3::ZERO, 0.0)));
        }
        self.fx.play_scaled_all("lightning bolt", &dots, k as f32);
        if far < 300.0 {
            self.fx.play(fx::id("sparks"), &fx::At::cell(&self.world, at, 0));
        }
    }

    /// A death among the events (ADR 0231): an animal killed or a player died leaves its body where it fell, an
    /// animal with its cry (a player's cry is its hurt's).
    fn died(&mut self, e: &engine::events::Event) {
        use engine::events::Event;
        let now = Instant::now();
        let corpse = match e {
            Event::Killed { id, kind, pos, fwd, .. } => {
                let Some(Some((model, _, scale))) = self.kinds.get(*kind as usize).cloned() else { return };
                let feet = DVec3::from_array(*pos);
                if self.world.frame_at(self.me.pos) == 0 {
                    self.audio.play("hurt", Some(feet), 1.0, 1.0 / scale.max(0.25).sqrt(), false);
                }
                // its last drawn place, so it falls where it was seen
                let feet = self.animal_at(*id, now).unwrap_or(feet);
                let fwd = self.watch.get(id).map_or(DVec3::from_array(fwd.map(f64::from)), |w| w.1);
                self.animals.remove(id);
                self.animal_hits.remove(id);
                // knocked away from the one who killed it, when that was you near it (ADR 0232)
                let up = (feet - self.world.bodies[0].centre).normalize_or(DVec3::Z);
                let away = (feet - self.me.pos).reject_from(up);
                let push = if away.length() < 8.0 { away.normalize_or_zero() * 2.5 } else { DVec3::ZERO } + up * 1.5;
                crate::models::Corpse { model, figure: false, id: *id, body: 0, feet, fwd, scale, push, t: 0.0 }
            }
            Event::Died { by } => {
                let name = self.globe.others.iter().find(|o| o.id == *by).map_or_else(String::new, |o| o.name.clone());
                let look = self.worn.get(by).cloned().unwrap_or_else(|| self.models.looks.get(crate::looks::look_of(self.seed, &name, self.models.looks.len())).cloned().unwrap_or_else(|| crate::models::FIGURE.into()));
                let (feet, fwd) = if *by == self.globe.id { (self.me.pos, self.me.fwd) } else {
                    let Some(s) = self.seen.get(by) else { return };
                    let (feet, fwd, _) = s.at(now);
                    (feet, fwd)
                };
                // (it falls the way its body was drawn)
                let fwd = crate::watch::facing(&self.turned, *by, self.world.frame_at(feet), fwd);
                let model = if *by == self.globe.id { self.models.look.clone() } else { look };
                // its live figure goes now, not at the next `Near` (the next after its respawn shows it again)
                if let Some(s) = self.seen.get_mut(by) {
                    s.hurt = 255;
                }
                // no killer is known: it sags to a side of its own, a little up and back (ADR 0232)
                let body = self.world.frame_at(feet);
                let up = self.world.bodies.get(body).map_or(DVec3::Z, |b| (feet - b.centre).normalize_or(DVec3::Z));
                let side = up.cross(fwd).normalize_or_zero() * if *by % 2 == 0 { 1.0 } else { -1.0 };
                crate::models::Corpse { model, figure: true, id: *by, body, feet, fwd, scale: 1.0, push: side * 1.2 - fwd.reject_from(up).normalize_or_zero() * 0.5 + up, t: 0.0 }
            }
            _ => return,
        };
        self.corpses.retain(|c| c.0.figure != corpse.figure || c.0.id != corpse.id);
        self.corpses.push((corpse, now));
    }

    /// Where animal `id` is drawn now (ADR 0083): lerped from where it was to its last view over a
    /// tick and a half, so a view a little late does not stop it in between (as `looks::NEAR_SPAN`).
    pub(crate) fn animal_at(&self, id: u32, now: Instant) -> Option<DVec3> {
        let (a, from, at) = self.animals.get(&id)?;
        let k = (now.duration_since(*at).as_secs_f64() * engine::net::TICK_HZ / 1.5).min(1.0);
        Some(from.lerp(DVec3::from_array(a.pos), k))
    }
}

/// Whether anything is shown in hand at the lower right (ADR 0115): in play, no hammer or bucket up, no F3, not
/// the title's world, not dead.
fn hand_shown(play: bool, tool: bool, f3: bool, home: Menu, menu: Option<Menu>) -> bool {
    play && !tool && !f3 && home != Menu::Title && menu != Some(Menu::Dead)
}

/// Whether the frame leaves the world out behind an opaque screen: the globe map open, with the HUD on and no
/// `map_world=1` asking for the old path (ADR 0534).
fn map_hides_world(menu: Option<Menu>, hud: bool, map_world: bool) -> bool {
    menu == Some(Menu::Globe) && hud && !map_world
}

impl App {
    /// Whether this frame draws the hand at the lower right: `hand_shown` and every view that hides it (a spectator,
    /// the third person, the telescope's look and the dev scope).
    pub(crate) fn hand_shown_now(&self) -> bool {
        hand_shown(self.run == "play", self.hammer, self.f3, self.home(), self.menu) && (!self.spectator || self.watched_id().is_some()) && !self.third() && self.scope.is_none() && !self.looking
    }
}

/// The music's two voices: the title's (`music.menu`) and a world's. They play only where someone is at the window
/// and has not scripted the run: a test, a benchmark, a shot or the gate's runs go off screen (or are `acts=`
/// scripted) and must not start music on the developer's machine.
fn music_voices(title: bool, onscreen: bool, scripted: bool) -> (bool, bool) {
    let listen = onscreen && !scripted;
    (listen && title, listen && !title)
}

/// The `field=` argument: the home's field is scaled by it for this run (0164-magnetic-field).
/// Not a finite number reads as none given (1); a number is held to 0..10 (at 10 the oval is 6 degrees from the
/// pole, its band clear of it).
pub(crate) fn field_scale(args: &Args) -> f64 {
    let f: f64 = args.get("field", 1.0);
    if f.is_finite() { f.clamp(0.0, 10.0) } else { 1.0 }
}

/// The far bodies' points and the gas giant's disc for the sky's shader (step 6a; `Globals::far`, `gas`, `gas2`):
/// The pixel angle a far body's point is handed to its disc by (`sky::disc_share`): a body `held` (loaded on
/// approach, its ground not drawn whole yet: step 6b) keeps its whole point HELD_HAND times longer, from 6 to 16
/// pixels across instead of 1.5 to 4, so a ground still coming in shows the point, and a ground that never comes
/// whole (a full quad buffer) never has a point over a wide disc.
pub(crate) fn held_px(px: f64, held: bool) -> f64 {
    if held {
        px * HELD_HAND
    } else {
        px
    }
}
pub(crate) const HELD_HAND: f64 = 4.0;

#[test]
fn a_held_point_never_sits_on_a_wide_disc() {
    let (r, px) = (1000.0, 1e-3);
    let share = |disc_px: f64, held: bool| engine::sky::disc_share(r, 2.0 * r / (disc_px * px), held_px(px, held));
    assert_eq!((share(1.0, true), share(5.0, true)), (0.0, 0.0), "the whole point while it is small");
    assert_eq!((share(16.0, true), share(1744.0, true)), (1.0, 1.0), "the disc's alone once wide");
    assert_eq!((share(1.0, false), share(4.0, false)), (0.0, 1.0), "not held: handed over at 1.5 to 4 px");
}

/// The far bodies' points of light and the gas giant's disc (step 6a): `Globals::far` by slot, `gas`, `gas2`, and
/// the points of the bodies without a slot (ADR 0359: past the 256 nearest, a point is all they show). Each body's
/// point by `sky::point_light` from the eye at inertial `eye`, in its row's colour, none where another body is in the
/// way (`sky::hidden`: the eye's own horizon too) or the sky is light (the stars' darkness from `sky_c`); the giant's
/// slot only while its disc is a pixel or more, in the frustum and not wholly behind a body, so the shader skips it
/// otherwise. `px` a pixel's angle, `ctrs` each body's centre from the camera in the camera's frame, w its radius
/// (`BodyGpu::ctr`, one a body), `planes` the camera-centred frustum, `field` the `field=` scale.
pub(crate) fn far_lights(world: &World, eye: DVec3, sky_c: Vec3, px: f64, ctrs: &[[f32; 4]], planes: &[Vec4; 6], field: f64, held: &[bool]) -> ([[f32; 4]; MAX_BODIES], [f32; 4], [f32; 4], Vec<crate::gpu::FarGpu>) {
    let t = world.time;
    let sun = world.sky.sun(t);
    let balls: Vec<(DVec3, f64)> = (0..world.bodies.len()).map(|i| (world.pose(i, t).centre, world.bodies[i].radius)).collect();
    let home_sun = (balls[0].0 - sun).length();
    let x = (sky_c.dot(Vec3::new(0.3, 0.5, 0.2)) as f64 - 0.004) / (0.08 - 0.004);
    let dark = 1.0 - x.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    // (by slot, ADR 0356; gas2.y the slots in use, the sky's loops)
    let (mut far, mut gas, mut gas2, mut points) = ([[0.0; 4]; MAX_BODIES], [-1.0, 0.0, 0.0, 0.0], [0.0, world.bodies.len().min(MAX_BODIES) as f32, 0.0, 0.0], Vec::new());
    for (i, &(c, r)) in balls.iter().enumerate() {
        let slot = crate::gpu::slot(i as u16);
        let dist = (c - eye).length();
        if dist <= r {
            continue;
        }
        let phase = (sun - c).normalize().dot((eye - c).normalize());
        // a body `held` (loaded on approach, its ground not yet drawn whole: step 6b) keeps its point till its disc
        // is 6 to 16 pixels across (`held_px`), so no frame shows neither and none a point on a wide disc
        let b = engine::sky::point_light(r, dist, home_sun / (c - sun).length(), phase, held_px(px, held.get(i) == Some(&true)), dark);
        // a dark slotless body needs no occlusion test; the rest test the others in place (no list a body: 1024
        // bodies would copy a million balls a frame)
        if (slot.is_none() && b <= 0.0) || engine::sky::hidden(eye, c, &balls[..i]) || engine::sky::hidden(eye, c, &balls[i + 1..]) {
            continue;
        }
        let col = world.rows[i].colour;
        let lit = [col[0] * b as f32, col[1] * b as f32, col[2] * b as f32, 0.0];
        // every lit point the sky draws, slotted or not, in one list (fs_sky loops it alone): only those whose glow
        // reaches the view (the shader's pixel up to twice `px`, its glow out to 3 of its widths: 10 `px` a sqrt of
        // its brightness over the cap is past it), w 1 for the giant drawn (its own disc never hides it)
        let ctr = Vec3::new(ctrs[i][0], ctrs[i][1], ctrs[i][2]);
        let reach = (10.0 * px * (b * col.iter().fold(0.0f32, |m, &c| m.max(c)) as f64).max(1.0).sqrt()).min(1.0) as f32 * ctr.length();
        if b > 0.0 && points.len() < crate::gpu::MAX_FAR && planes.iter().all(|p| p.truncate().dot(ctr) + p.w >= -reach) {
            points.push(crate::gpu::FarGpu { pos: ctrs[i], col: lit });
        }
        let Some(s) = slot else {
            continue;
        };
        far[s] = lit;
        if world.bodies[i].gas {
            let share = engine::sky::disc_share(r, dist, px);
            let seen = planes.iter().all(|p| p.truncate().dot(ctr) + p.w >= -(r as f32));
            if share > 0.0 && seen {
                let day = world.rows[i].day.map_or(f64::INFINITY, |d| d * engine::sky::DAY);
                let a = engine::sky::aurora(world.field(i) * field);
                gas = [s as f32, (std::f64::consts::TAU * t.rem_euclid(world.sky.repeat) / day).rem_euclid(std::f64::consts::TAU) as f32, share as f32, a.colat as f32];
                gas2[0] = a.bright as f32;
                if let Some(p) = points.last_mut().filter(|p| p.pos == ctrs[i]) {
                    p.col[3] = 1.0;
                }
            }
        }
    }
    (far, gas, gas2, points)
}

/// The aurora's numbers for post.wgsl (`Post::aurora`, 0164-magnetic-field): the oval's colatitude, its
/// brightness at the home's field times `scale` (the `field=` argument) faded out by the daylight in the air here
/// (`Globals::sky` w), the home's sea radius and the sky's clock in the hour. Body 0 is the home.
/// The fog per metre with the eye inside lava: the world is gone within a metre (98 % at 1 m).
const LAVA_FOG: f32 = 4.0;
/// The fog per metre with the eye under water (ADR 0071): thick by 12 m.
const WATER_FOG: f32 = 0.09;

/// The fog of the fluid the eye at world point `eye` is in, per metre: water's, lava's as a negative number (the
/// composite's sign for its glow, post.wgsl), 0 in the air.
/// The volumetric fog's numbers (ADR 0275, shader.wgsl `FogU`): None when it is off or there is no air. `level`
/// 1 low, 2 high; `sun_h` the sun's height (sine); `air` the air at the camera (0 in space); `k` a multiplier
/// (`fog_k=`); `ground` the ground's height over the sea under the camera, where the mist lies.
/// The volumetric fog's shadow rays: one every this many steps of its march (ADR 0275, the march's cost).
const FOG_RAY_EVERY: f32 = 4.0;

pub(crate) fn fog_numbers(level: usize, sun_h: f32, air: f32, k: f32, ground: f32, rays: Option<&str>) -> Option<[[f32; 4]; 3]> {
    if level == 0 || air <= 0.0 {
        return None;
    }
    // a mist low over the sea level, thickest while the sun is low (dawn and dusk), and a thin haze always
    let low_sun = 1.0 - ((sun_h + 0.05) / 0.4).clamp(0.0, 1.0);
    let mist = (0.0008 + 0.004 * low_sun * low_sun) * air * k;
    let haze = 0.00025 * air * k;
    let (steps, far) = if level >= 2 { (20.0, 320.0) } else { (8.0, 160.0) };
    // a shadow ray every FOG_RAY_EVERY steps, the steps between only at a shadow's edge (shader.wgsl fog_march);
    // `fog_rays=all` traces every step, the reference, `fog_rays=2..4` another spacing
    let every = match rays { Some("all") => 1.0, Some(v) => v.parse::<f32>().unwrap_or(FOG_RAY_EVERY).clamp(1.0, 4.0), None => FOG_RAY_EVERY };
    Some([[mist, 30.0, haze, 600.0], [steps, far, 0.45, 1.0], [ground, every, 0.0, 0.0]])
}

pub(crate) fn eye_fog(world: &World, eye: DVec3) -> f32 {
    if world.lava_at(eye) { -LAVA_FOG } else if world.water_surface(eye).is_some() { WATER_FOG } else { 0.0 }
}

/// How much of the home planet's debris ring is drawn (post.wgsl `ring`), 0 to 1: thrown up by the strike that melted
/// all of it (`Melt::whole`), spread into a ring over its first 5 minutes. Only drawn: nothing of it is simulated.
fn ring_post(world: &World, t: f64) -> f32 {
    let b = &world.bodies[0];
    b.melts().iter().filter(|m| m.end > b.radius * std::f64::consts::PI).map(|m| ((t - m.born) / 300.0).clamp(0.0, 1.0) as f32).fold(0.0, f32::max)
}

pub(crate) fn aurora_post(world: &World, scale: f64, day: f32, clock: f64) -> [f32; 4] {
    let a = engine::sky::aurora(world.field(0) * scale);
    // it fades out as the air here lightens through twilight (a day sky drowns it)
    let x = ((day - 0.02) / 0.25).clamp(0.0, 1.0);
    let b0 = &world.bodies[0];
    let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
    // (at 70 % of the field's brightness: the developer found it too intense, 2026-11-28)
    [a.colat as f32, 0.7 * a.bright as f32 * (1.0 - x * x * (3.0 - 2.0 * x)), sea as f32, clock.rem_euclid(3600.0) as f32]
}

/// Whether any of the aurora's light can reach the screen this frame (0164-magnetic-field, Speed): false only when
/// no piece of either oval's band (post.wgsl `aurora`: 450 to 900 m over the sea, `AU_BAND` either side of the
/// oval) is at once in the frustum, over the sea's horizon and where its own sun is down. Conservative: each of
/// `AU_SEGS` pieces a ring is tested as a sphere round it. `planes` are `frustum_planes` of the camera-centred
/// view-projection; `ctr`, `rot` and `sun` as `Post` (the planet's centre from the camera, its frame's columns,
/// the sun's direction, all in the camera's frame); `post` is `aurora_post`'s.
pub(crate) fn aurora_seen(planes: &[Vec4; 6], ctr: Vec3, rot: [Vec3; 3], sun: Vec3, post: [f32; 4]) -> bool {
    const AU_SEGS: usize = 48;
    let (colat, sea) = (post[0] as f64, post[2] as f64);
    let (ctr, sun) = (ctr.as_dvec3(), sun.as_dvec3().normalize());
    let o = -ctr; // the camera from the planet's centre
    let (r0, r1) = (sea + 450.0, sea + 900.0);
    // under the sea level the shader draws none; the horizon: how far round the planet the shell can be seen
    if post[1] <= 0.0 || o.length() < sea {
        return false;
    }
    let reach = (sea / o.length()).min(1.0).acos() + (sea / r1).acos();
    let (lo, hi) = ((colat - 0.07).max(0.0), (colat + 0.07).min(std::f64::consts::FRAC_PI_2));
    let (th, dth, dph) = ((lo + hi) * 0.5, (hi - lo) * 0.5, std::f64::consts::PI / AU_SEGS as f64);
    // a piece's angular half size round its centre, and its radius as a sphere (radial, then along the surface)
    let ang = dth + hi.sin() * dph;
    let rad = (r1 - r0) * 0.5 + r1 * ang;
    let night = 0.05f64.acos(); // post.wgsl `au_glow`: no light where the sun's height there is over 0.05
    let [x, y, z] = rot.map(|v| v.as_dvec3());
    let (oh, sh) = (o.normalize(), sun);
    for pole in [1.0, -1.0] {
        for k in 0..AU_SEGS {
            let ph = (k as f64 + 0.5) * 2.0 * dph;
            let up = x * (th.sin() * ph.cos()) + y * (th.sin() * ph.sin()) + z * (pole * th.cos());
            let gap = |a: DVec3| a.dot(up).clamp(-1.0, 1.0).acos();
            if gap(oh) - ang > reach || gap(sh) + ang < night {
                continue;
            }
            let c = (ctr + up * (r0 + r1) * 0.5).as_vec3();
            if planes[..5].iter().all(|p| p.truncate().dot(c) + p.w >= -rad as f32) {
                return true;
            }
        }
    }
    false
}

/// A prospecting strike's answer in plain words (bugs/2026-11-30_20-29-17: "coal: strong -> NW, level" was unclear):
/// each ore by how near its body is (the band is a distance, `ore::band`), then the way to the nearest.
/// After it what rings faintly from further than the tool reaches (`ore::prospect_far`), each with its way: a heading to walk.
pub(crate) fn prospect_line(v: &[(String, u8)], way: Option<engine::ore::Bearing>, far: &[(String, engine::ore::Bearing)]) -> String {
    let words = |w: &str| match w {
        "N" => "north", "NE" => "north-east", "E" => "east", "SE" => "south-east",
        "S" => "south", "SW" => "south-west", "W" => "west", "NW" => "north-west",
        "down" => "deeper down", "up" => "higher up", "level" => "at this depth",
        "below" => "straight below", "above" => "straight above", w => w,
    }
    .to_string();
    let faint: Vec<String> = far.iter().map(|(e, b)| format!("{e} {}{}", if b.ways > 0 { "to the " } else { "" }, words(&b.text()))).collect();
    let faint = if faint.is_empty() { String::new() } else { format!(". A faint ring from further off: {}", faint.join(", ")) };
    if v.is_empty() {
        return format!("Prospecting: no ore within reach of this rock{faint}");
    }
    let near = ["far off", "a way off", "close", "very close"];
    let ores: Vec<String> = v.iter().map(|(e, b)| format!("{e} {}", near.get(*b as usize).unwrap_or(&"?"))).collect();
    let mut line = format!("Prospecting: {}", ores.join(", "));
    if let Some(b) = way {
        let t = b.text();
        let mut parts = t.split(", ").map(words);
        let dir = parts.next().unwrap_or_default();
        let dir = if b.ways > 0 { format!("to the {dir}") } else { dir };
        let rest: Vec<String> = parts.collect();
        line += &format!(". Nearest, {}: {dir}{}", v[0].0, rest.iter().map(|r| format!(", {r}")).collect::<String>());
    }
    line + &faint
}

/// The sky's colour and the light's shares under dust of optical depth `tau` overhead (ADR 0339): (the sky,
/// the sun's direct light, the sky's light). The sun's beam keeps exp(-tau); the sky's light, scattered on down through
/// the dust, keeps exp(-tau / 2) and turns a brown grey of the sky's own brightness as the dust thickens.
/// shortcut: the half is a forward-scattering dust's rough share, not a radiative transfer; one would give the sky's light
/// by the sun's height.
pub(crate) fn dusty(sky: Vec3, tau: f32) -> (Vec3, f32, f32) {
    if tau <= 0.0 {
        return (sky, 1.0, 1.0);
    }
    let (sun, light) = ((-tau).exp(), (-0.5 * tau).exp());
    let brown = Vec3::new(1.2, 0.95, 0.7) * sky.dot(Vec3::new(0.3, 0.5, 0.2));
    (sky.lerp(brown, 1.0 - sun) * light, sun, light)
}

/// The load's view is in: every visible chunk drawn and no ray-tracing build pending, after the first walk. What the
/// load waits for is this, not an idle streamer: the drawn walk also asks for chunks behind the horizon, so `idle`
/// lags the view by far on a big world (perf-debt, 2026-12-04: a broken save waited out the 60 s cap).
pub(crate) fn view_complete(missing: u32, rt_pending: usize, frame: u64) -> bool {
    missing == 0 && rt_pending == 0 && frame > 10
}

/// Whether a run with no one at the window gives up on a lost surface: an **off-screen** run (a shot, a bench)
/// stops instead of retrying every frame (a views batch hung its 240 s cap on it, 2026-12-04), while an on-screen
/// window may come back (minimised, the desktop locked). Three frames: the miss rate off-screen is thousands a second; one
/// when the GPU device is `lost`. Play on screen with a lost device leaves by its event loop instead (`about_to_wait`):
/// the local server saves after it, which an exit here would skip.
pub(crate) fn surface_gives_up(off_screen: bool, lost: bool, misses: u32) -> bool {
    off_screen && (lost || misses >= 3)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_map_leaves_the_world_out_unless_asked_to_draw_it() {
        assert!(super::map_hides_world(Some(Menu::Globe), true, false));
        assert!(!super::map_hides_world(Some(Menu::Globe), true, true), "map_world=1 keeps the old path");
        assert!(!super::map_hides_world(Some(Menu::Globe), false, false), "hud=0 draws the world for a film");
        assert!(!super::map_hides_world(Some(Menu::Pause), true, false));
        assert!(!super::map_hides_world(None, true, false));
    }

    /// A chunk's draws hold every group that may be seen, once, and leave out those that look away, but for a small one
    /// between two drawn.
    #[test]
    fn a_chunks_draws_leave_out_the_groups_that_look_away() {
        let runs = |counts: [u32; 6], sees: [bool; 6]| {
            let mut out = Vec::new();
            super::facing_draws(&mut out, 0.0, 1000, &counts, |d| sees[d], 7);
            out.iter().map(|(_, d)| (d.base_vertex as u32 / 4 - 1000, d.index_count / 6)).collect::<Vec<_>>()
        };
        let (y, n) = (true, false);
        assert_eq!(runs([100; 6], [y; 6]), [(0, 600)]);
        assert_eq!(runs([100; 6], [y, n, n, y, y, n]), [(0, 100), (300, 200)]);
        assert_eq!(runs([100, 64, 100, 65, 100, 9], [y, n, y, n, y, n]), [(0, 264), (329, 100)], "64 quads are drawn along, 65 not");
        assert_eq!(runs([0, 0, 50, 0, 0, 80], [n, y, n, y, y, y]), [(50, 80)], "nothing before the first seen");
        assert_eq!(runs([100; 6], [n; 6]), []);
    }

    #[test]
    fn an_off_screen_run_gives_up_on_a_lost_surface_and_an_on_screen_one_does_not() {
        assert!(!super::surface_gives_up(true, false, 1), "one miss: the surface may be back next frame");
        assert!(super::surface_gives_up(true, false, 3), "an off-screen run's third miss stops it");
        assert!(super::surface_gives_up(true, true, 1), "a lost device never comes back");
        assert!(!super::surface_gives_up(false, false, 100), "an on-screen window waits for its player");
        assert!(!super::surface_gives_up(false, true, 100), "play leaves by its event loop, so the local server saves");
    }

    #[test]
    fn the_load_waits_for_the_view_not_an_idle_streamer() {
        assert!(super::view_complete(0, 0, 11), "the visible view in, a streamer still asking behind the horizon");
        assert!(!super::view_complete(1, 0, 11), "a visible chunk still pending");
        assert!(!super::view_complete(0, 1, 11), "a ray-tracing build pending");
        assert!(!super::view_complete(0, 0, 10), "before the first walk");
    }

    #[test]
    fn a_prospect_reads_in_plain_words() {
        use engine::ore::Bearing;
        let v = vec![("coal".to_string(), 2u8), ("copper".to_string(), 0)];
        assert_eq!(super::prospect_line(&v, Some(Bearing { ways: 8, sector: 7, tilt: Some(0) }), &[]), "Prospecting: coal close, copper far off. Nearest, coal: to the north-west, at this depth");
        assert_eq!(super::prospect_line(&v[..1], Some(Bearing { ways: 0, sector: 0, tilt: Some(-1) }), &[]), "Prospecting: coal close. Nearest, coal: straight below");
        assert_eq!(super::prospect_line(&[], None, &[]), "Prospecting: no ore within reach of this rock");
        let far = [("iron".to_string(), Bearing { ways: 8, sector: 1, tilt: None }), ("tin".to_string(), Bearing { ways: 0, sector: 0, tilt: Some(-1) })];
        assert_eq!(super::prospect_line(&[], None, &far), "Prospecting: no ore within reach of this rock. A faint ring from further off: iron to the north-east, tin straight below");
        assert_eq!(super::prospect_line(&v[..1], None, &far[..1]), "Prospecting: coal close. A faint ring from further off: iron to the north-east");
    }

    use super::*;

    /// ADR 0359: a body past the 256 nearest is still a point of light. A world of 400 bodies: the 144 without a GPU
    /// slot each have a point in the far list (its centre from the camera, finite, and its colour lit), and the
    /// slotted ones keep theirs in `Globals::far` and in the same list.
    #[test]
    fn the_bodies_without_a_slot_are_far_points() {
        let w = many_bodies(400);
        // far out across the line the moons stand on (each its own point, none behind another; the slots are the
        // process's default: the first 256 bodies)
        let home = w.pose(0, w.time).centre;
        let along = (w.pose(300, w.time).centre - home).normalize();
        let eye = home + along.cross(DVec3::Z).normalize() * w.bodies[0].radius * 400.0;
        let ctrs: Vec<[f32; 4]> = (0..w.bodies.len()).map(|b| { let c = (w.pose(b, w.time).centre - eye).as_vec3(); [c.x, c.y, c.z, w.bodies[b].radius as f32] }).collect();
        let planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let (far, _, _, points) = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &planes, 1.0, &[]);
        assert_eq!(points.iter().filter(|p| ctrs[256..].iter().any(|c| c[..3] == p.pos[..3])).count(), 144, "every body without a slot");
        for p in &points {
            assert!(p.pos.iter().all(|v| v.is_finite()) && p.col[..3].iter().all(|v| v.is_finite()) && p.col[..3].iter().sum::<f32>() > 0.0, "{p:?}");
        }
        assert!(points.iter().any(|p| p.pos == ctrs[255]), "slot 255's point in the list the sky loops");
        // a view of half the sky (x >= 0) keeps only the points whose glow reaches it
        let half = [Vec4::new(1.0, 0.0, 0.0, 0.0), planes[1], planes[2], planes[3], planes[4], planes[5]];
        let kept = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &half, 1.0, &[]).3;
        let reach = |p: &crate::gpu::FarGpu| Vec3::from_slice(&p.pos[..3]).length() * 0.05;
        assert!(kept.iter().all(|p| p.pos[0] >= -reach(p)), "none far behind the view");
        assert!(kept.len() >= points.iter().filter(|p| p.pos[0] >= 0.0).count() && kept.len() < points.len(), "{} of {}", kept.len(), points.len());
        assert!(far[255][..3].iter().sum::<f32>() > 0.0, "slot 255's point as before");
    }

    /// A clear sky is left as it was; dust dims the sun by its optical depth and the sky with it, the thicker the
    /// darker and the browner (red over blue).
    #[test]
    fn dust_dims_the_sun_and_browns_the_sky() {
        let sky = Vec3::new(0.45, 0.65, 0.95);
        assert_eq!(dusty(sky, 0.0), (sky, 1.0, 1.0));
        let mut last = (sky, 1.0, 1.0);
        for tau in [1.0, 10.0, 100.0] {
            let (c, sun, light) = dusty(sky, tau);
            assert!((sun - (-tau as f32).exp()).abs() < 1e-6, "the sun's beam at tau {tau}: {sun}");
            assert!(light < last.2 && c.length() < last.0.length() && c.x / c.z > last.0.x / last.0.z, "tau {tau}: {c} {light}");
            last = (c, sun, light);
        }
        assert!(last.0.length() < 0.01 && last.2 < 0.01, "a sky under tau 100 is dark");
    }

    /// The in-view test never hides an aurora that a dense sampling of the band finds on screen, over the
    /// horizon and in the night (it may draw one that is not there), over many camera poses; and it does skip
    /// some (the equator at night with the oval at 70 degrees among them).
    #[test]
    fn the_aurora_is_drawn_whenever_any_of_it_is_seen() {
        let sea = 3900.0f64;
        let mut s = 0x2545f4914f6cdd1du64;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut seen, mut skipped, mut wrongly_drawn) = (0, 0, 0);
        for pose in 0..240 {
            // a camera from the ground to far orbit, anywhere, looking anywhere; the planet turned anyhow
            let colat = [0.35, 0.65, 1.0, 1.4][pose % 4] as f32;
            let lat = (rnd() * 2.0 - 1.0).asin();
            let lon = rnd() * std::f64::consts::TAU;
            let alt = [2.0, 50.0, 800.0, 5000.0, 30000.0][(rnd() * 5.0) as usize];
            let q = glam::DQuat::from_euler(glam::EulerRot::XYZ, rnd() * 6.3, rnd() * 6.3, rnd() * 6.3);
            let up_b = DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
            let cam_b = up_b * (sea + alt);
            let fwd = DVec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5).normalize();
            let sun = DVec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5).normalize();
            let rot = [q * DVec3::X, q * DVec3::Y, q * DVec3::Z];
            let ctr = q * -cam_b;
            let up = if fwd.cross(q * up_b).length() < 1e-3 { DVec3::Z } else { q * up_b };
            let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(70f32.to_radians(), 16.0 / 9.0, 0.1);
            let vp = proj * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, fwd.as_vec3(), up.as_vec3());
            let post = [colat, 1.0, sea as f32, 0.0];
            let fast = aurora_seen(&frustum_planes(vp), ctr.as_vec3(), rot.map(|v| v.as_vec3()), sun.as_vec3(), post);
            // brute force: every point of the band, projected, under the sea's horizon or not, in the night or not
            let sun_b = q.inverse() * sun;
            let (lo, hi) = ((colat as f64 - 0.07).max(0.0), (colat as f64 + 0.07).min(std::f64::consts::FRAC_PI_2));
            let mut brute = false;
            'b: for i in 0..=8 {
                let th = lo + (hi - lo) * i as f64 / 8.0;
                for h in 0..=4 {
                    let r = sea + 450.0 + 450.0 * h as f64 / 4.0;
                    for j in 0..720 {
                        let ph = j as f64 / 720.0 * std::f64::consts::TAU;
                        for pole in [1.0, -1.0] {
                            let pu = DVec3::new(th.sin() * ph.cos(), th.sin() * ph.sin(), pole * th.cos());
                            if pu.dot(sun_b) >= 0.05 {
                                continue;
                            }
                            let d = pu * r - cam_b;
                            // the segment from the camera to the point meets the sea's sphere
                            let b = -cam_b.dot(d) / d.length_squared();
                            let near = cam_b + d * b.clamp(0.0, 1.0);
                            if near.length() < sea {
                                continue;
                            }
                            let c = vp * (q * d).as_vec3().extend(1.0);
                            if c.w > 0.0 && c.x.abs() <= c.w && c.y.abs() <= c.w {
                                brute = true;
                                break 'b;
                            }
                        }
                    }
                }
            }
            assert!(fast || !brute, "pose {pose}: seen by brute force, skipped (cam {cam_b:?} fwd {fwd:?} colat {colat})");
            seen += brute as u32;
            skipped += !fast as u32;
            wrongly_drawn += (fast && !brute) as u32;
        }
        assert!(seen > 30 && skipped > 60, "seen {seen}, skipped {skipped}: the poses test both answers");
        // the equator at midnight, the oval at 70 degrees, looking north: nothing in view
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(70f32.to_radians(), 16.0 / 9.0, 0.1);
        let vp = proj * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, Vec3::new(0.0, 0.42, 0.91).normalize(), Vec3::Y);
        let eq = aurora_seen(&frustum_planes(vp), Vec3::new(0.0, -3902.0, 0.0), [Vec3::X, Vec3::Y, Vec3::Z], Vec3::new(0.0, -1.0, 0.0), [0.35, 1.0, 3900.0, 0.0]);
        assert!(!eq, "the equator at night: no aurora in view");
        // its cost on the frame thread: the worst case, every piece tested and none seen (debug build: an upper bound)
        let t = std::time::Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(aurora_seen(&frustum_planes(vp), Vec3::new(0.0, -3902.0, 0.0), [Vec3::X, Vec3::Y, Vec3::Z], Vec3::new(0.0, -1.0, 0.0), std::hint::black_box([0.35, 1.0, 3900.0, 0.0])));
        }
        eprintln!("aurora_seen: {:.2} us a call", t.elapsed().as_secs_f64() * 1e3);
        eprintln!("seen {seen}, skipped {skipped}, drawn though not seen {wrongly_drawn} of 240");
    }

    /// `field=` is a finite scale from 0 to 10: anything else would print a JSON line no reader takes and draw NaN.
    #[test]
    fn the_field_argument_is_finite_and_bounded() {
        let at = |v: &str| field_scale(&Args([("field".to_string(), v.to_string())].into_iter().collect()));
        assert_eq!(field_scale(&Args(Default::default())), 1.0, "none given");
        assert_eq!((at("0.4"), at("0"), at("10")), (0.4, 0.0, 10.0));
        assert_eq!((at("nan"), at("inf"), at("-inf")), (1.0, 1.0, 1.0), "not a number: as if none were given");
        assert_eq!((at("100"), at("-1")), (10.0, 0.0), "held to 0..10");
    }

    /// `field=` scales the home's field, and the scaled field is the one the aurora is drawn from; daylight hides it.
    #[test]
    fn the_field_argument_reaches_the_aurora() {
        let w = World::new(768, 256, 1);
        for scale in [1.0, 0.4, 0.2] {
            let a = engine::sky::aurora(w.field(0) * scale);
            let u = aurora_post(&w, scale, 0.0, 4000.0);
            assert_eq!((u[0], u[1]), (a.colat as f32, 0.7 * a.bright as f32), "field={scale}");
            assert!(u[1] > 0.0 && u[2] > 0.0 && u[3] == 400.0, "{u:?}");
        }
        assert_eq!(aurora_post(&w, 0.0, 0.0, 0.0)[1], 0.0, "field=0: none");
        assert_eq!(aurora_post(&w, 1.0, 1.0, 0.0)[1], 0.0, "by day: none");
        assert!(aurora_post(&w, 1.0, 0.1, 0.0)[1] < aurora_post(&w, 1.0, 0.0, 0.0)[1], "fading through twilight");
    }

    /// The music starts only where someone is at the window: the gate's runs, a benchmark, a shot and every test run
    /// off screen, and music on the developer's machine for each of them is what they asked to stop.
    #[test]
    fn the_music_plays_only_with_someone_at_the_window() {
        assert_eq!(music_voices(true, true, false), (true, false), "the title's, on screen");
        assert_eq!(music_voices(false, true, false), (false, true), "a world's, on screen");
        assert_eq!(music_voices(true, false, false), (false, false), "none on the title's run off screen");
        assert_eq!(music_voices(false, false, false), (false, false), "none in a benchmark's or a shot's");
        assert_eq!(music_voices(false, true, true), (false, false), "none in a run acts= scripts, on screen or not");
        assert_eq!(music_voices(true, true, true), (false, false), "nor on its title");
    }

    /// ADR 0115: the hand (an item or the bare arm) shows in play, not with a tool of its own up, the numbers'
    /// overlay, the title's world behind its menu, or the death screen.
    #[test]
    fn the_hand_shows_in_play_only() {
        assert!(hand_shown(true, false, false, Menu::Pause, None));
        assert!(hand_shown(true, false, false, Menu::Pause, Some(Menu::Inventory)), "as the held item does today");
        assert!(!hand_shown(false, false, false, Menu::Pause, None), "not in a benchmark run");
        assert!(!hand_shown(true, true, false, Menu::Pause, None), "the hammer or the bucket up");
        assert!(!hand_shown(true, false, true, Menu::Pause, None), "F3");
        assert!(!hand_shown(true, false, false, Menu::Title, None), "the title's world");
        assert!(!hand_shown(true, false, false, Menu::Pause, Some(Menu::Dead)), "dead");
    }

    #[test]
    fn indexed_quads_draw_both_triangles_of_every_split_with_its_own_provoking_corner() {
        use crate::gpu::{CORNER_K, QUAD_TRIS};
        // shader.wgsl `quad_corner`'s six corners (u, v): plain, and a slope split along the other diagonal
        let cu = [[0, 1, 1, 0, 1, 0], [0, 1, 0, 1, 1, 0]];
        let cv = [0, 0, 1, 0, 1, 1];
        // a triangle as its corners from its lowest, so the winding counts
        let tri = |c: [(u32, u32); 3]| {
            let i = (0..3).min_by_key(|&i| c[i]).unwrap();
            [c[i], c[(i + 1) % 3], c[(i + 2) % 3]]
        };
        for s in 0..2 {
            let at = |k: u32| (cu[s][k as usize], cv[k as usize]);
            let want: Vec<_> = (0..2).map(|t| tri([at(3 * t), at(3 * t + 1), at(3 * t + 2)])).collect();
            for t in 0..2 {
                let ks = [0, 1, 2].map(|j| CORNER_K[s][QUAD_TRIS[3 * t + j] as usize]);
                let got = tri(ks.map(at));
                let which = want.iter().position(|w| *w == got);
                assert!(which.is_some(), "split {s}: indexed triangle {t} {got:?} is none of {want:?}");
                // its provoking (first) corner is one of its own triangle's: the flat slope normal is the right one
                assert_eq!(ks[0] / 3, which.unwrap() as u32, "split {s}: triangle {t}'s first corner is the other triangle's");
            }
        }
    }

    #[test]
    fn quad_draws_cover_every_quad_once_within_the_index_buffer() {
        let mut out = Vec::new();
        quad_draws(&mut out, 1.0, 10, 0, 7);
        assert!(out.is_empty(), "no quads, no draw");
        let n = 2 * QUAD_INDEX + 5;
        quad_draws(&mut out, 1.0, 10, n, 7);
        assert!(out.iter().all(|(_, d)| d.index_count <= QUAD_INDEX * 6 && d.first_index == 0 && d.first_instance == 7));
        assert_eq!(out.iter().map(|(_, d)| d.index_count).sum::<u32>(), n * 6);
        // one after the other: each starts at the quad where the one before ends
        let mut at = 10 * 4;
        for (_, d) in &out {
            assert_eq!(d.base_vertex, at);
            at += (d.index_count / 6 * 4) as i32;
        }
    }

    /// Bug 2026-11-24_18-47-07 and its review: the frame's fog is lava's (negative, thick by a metre) with the eye
    /// in lava, water's under water and none in the air.
    #[test]
    fn the_fog_is_thickest_round_dawn_marches_further_on_high_and_is_none_off_or_in_space() {
        assert!(fog_numbers(0, 0.5, 1.0, 1.0, 0.0, None).is_none() && fog_numbers(1, 0.5, 0.0, 1.0, 0.0, None).is_none());
        let (dawn, noon) = (fog_numbers(1, 0.05, 1.0, 1.0, 0.0, None).unwrap(), fog_numbers(1, 0.9, 1.0, 1.0, 0.0, None).unwrap());
        assert!(dawn[0][0] > 2.0 * noon[0][0] && noon[0][0] > 0.0, "{dawn:?} {noon:?}");
        let high = fog_numbers(2, 0.9, 1.0, 1.0, 0.0, None).unwrap();
        assert!(high[1][0] > noon[1][0] && high[1][1] > noon[1][1] && noon[1][0] >= 4.0);
        assert_eq!(fog_numbers(1, 0.9, 1.0, 2.0, 0.0, None).unwrap()[0][0], 2.0 * noon[0][0]);
        assert_eq!(fog_numbers(1, 0.9, 1.0, 1.0, 120.0, None).unwrap()[2][0], 120.0, "the mist lies on the ground");
        let every = |r| fog_numbers(2, 0.9, 1.0, 1.0, 0.0, r).unwrap()[2][1];
        assert_eq!((every(None), every(Some("all")), every(Some("2")), every(Some("9"))), (FOG_RAY_EVERY, 1.0, 2.0, 4.0), "the shadow rays' spacing");
    }

    /// A pile lying on the ground is aimed at (bugs/2026-11-30_19-15-13): the ray through its cell's foot finds it.
    #[test]
    fn a_pile_on_the_ground_is_aimed_at() {
        let w = World::new(256, 32, 1);
        let feet = w.bodies[0].centre + w.bodies[0].spawn_point();
        let up = phys::up(&w, feet);
        let b = w.block_at(feet + up * 0.1);
        let c = w.block_centre(b);
        let side = up.any_orthonormal_vector();
        let eye = c + up * 1.2 + side * 1.5;
        let fwd = ((c - up * 0.35) - eye).normalize();
        let stick = engine::items::Stack::new(engine::items::ITEMS.named("stick").unwrap(), 2);
        let mut piles = std::collections::HashMap::new();
        assert_eq!(crate::play::pile_aimed(&w, &piles, eye, fwd), None);
        piles.insert(b, vec![Some(stick)]);
        assert_eq!(crate::play::pile_aimed(&w, &piles, eye, fwd), Some((b, stick)));
        assert_eq!(crate::play::pile_aimed(&w, &piles, eye, -fwd), None, "looking away");
    }

    #[test]
    fn every_riders_car_is_lifted_under_its_feet() {
        let mut w = World::new(256, 32, 1);
        let (p, up) = crate::weather::tests::lava_at_spawn(&mut w, 0);
        let b = w.block_at(p + up * 3.0);
        w.set_block(b, BLOCKS.id("lift lit"));
        let c = w.block_centre(b);
        let riding = c - up * 0.2;
        let standing = c + up * 0.52;
        let l = lifted(&w, &[riding, standing, c + up * 4.0]);
        assert_eq!(l.len(), 1, "only the rider's car: {l:?}");
        assert_eq!(l[0].0, b);
        assert!((l[0].1 - 0.2).abs() < 1e-3, "its feet 0.2 m over its floor: {}", l[0].1);
    }

    #[test]
    fn the_eye_in_lava_gets_lavas_fog_and_in_water_waters() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let (lava, up) = crate::weather::tests::lava_at_spawn(&mut w, 0);
        assert_eq!(eye_fog(&w, lava), -LAVA_FOG);
        assert!(1.0 - (-LAVA_FOG).exp() > 0.98, "the world is gone within a metre");
        assert_eq!(eye_fog(&w, lava + up * 3.0), 0.0, "in the air over it");
        let sea = b.layer_r(b.sea.unwrap());
        let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
        assert_eq!(eye_fog(&w, b.centre + d * (sea - 1.0)), WATER_FOG);
    }
}

/// Each lift car a rider's feet are in, and how far over its floor they are, m ([draft]): drawn there, so a car rises with its
/// rider rather than a cell at a time, this client's own ride and every other player's alike (their feet eased as any figure's).
/// A player standing on a car at rest has its feet in the cell over it: none.
pub(crate) fn lifted(world: &engine::world::World, feet: &[glam::DVec3]) -> Vec<(engine::world::Block, f32)> {
    feet.iter()
        .map(|&s| (world.block_at(s), s))
        .filter(|(b, _)| phys::is_lift(world.block(*b)))
        .map(|(b, s)| (b, ((s - world.block_centre(b)).dot(phys::up(world, s)) + 0.4) as f32))
        .collect()
}

/// The radius of layer 0 as the GPU has it: the floor of the worlds before the mantle (ADR 0152), so the shaders'
/// hashes, light seeds and f32 positions are an old world's; a chunk's or a cell look's layer counts from there.
pub(crate) fn gpu_r0(b: &engine::world::Body) -> f64 {
    b.layer_r(b.mantle as f64)
}

/// The bodies lying at `now` (ADR 0231); one lain `models::CORPSE_S` is gone in a puff of white at its middle.
/// `mids`: where each was last drawn lying, its middle in its own frame (`models::Models::corpse_mids`).
fn lying(corpses: &mut Vec<(crate::models::Corpse, Instant)>, world: &engine::world::World, fx: &mut fx::Fx, mids: &std::collections::BTreeMap<(bool, u32), glam::Vec3>, now: Instant) -> Vec<crate::models::Corpse> {
    let mut out = Vec::new();
    for (mut c, at) in std::mem::take(corpses) {
        c.t = now.duration_since(at).as_secs_f32();
        if c.t < crate::models::CORPSE_S {
            out.push(c.clone());
            corpses.push((c, at));
            continue;
        }
        let Some(b) = world.bodies.get(c.body) else { continue };
        let up = (c.feet - b.centre).normalize_or(DVec3::Z);
        let z = (c.fwd - up * c.fwd.dot(up)).normalize_or(up.any_orthonormal_vector());
        let m = mids.get(&(c.figure, c.id)).copied().unwrap_or(glam::Vec3::Y * 0.25 * c.scale).as_dvec3();
        let mid = c.feet + up.cross(z) * m.x + up * m.y + z * m.z;
        let floor = b.layer_r(world.block_at(c.feet).pos.z as f64);
        fx.play(fx::id("poof"), &fx::At::point(c.body as u16, mid - b.centre, DVec3::ZERO, floor));
    }
    out
}

/// A world of `n` bodies: the home, its moon and small moons of it ever farther out.
#[cfg(test)]
fn many_bodies(n: usize) -> World {
    let mut rows = engine::bodies::of(0).to_vec();
    let moon = rows[1].clone();
    rows.extend((0..n - rows.len()).map(|k| engine::bodies::Row { name: format!("Moon {k}"), orbit: Some((3.0 + k as f64 * 0.05, 0.0)), ..moon.clone() }));
    let list = (0..n).map(|b| ([1536, 64].get(b).copied().unwrap_or(32), None)).collect();
    World::of(&rows, list, 1337, 0.0, 0)
}

#[cfg(test)]
mod many_body_cost {
    use super::*;

    /// `far_lights` at 23, 256 and 1024 bodies (small moons of the home on a line of orbits, the eye far across them,
    /// each body its own point): printed, for `docs/perf-debt.md`.
    #[test]
    #[ignore = "measures: far_lights at 23, 256 and 1024 bodies"]
    fn far_lights_cost_at_many_bodies() {
        for n in [23, 256, 1024] {
            let w = many_bodies(n);
            let home = w.pose(0, w.time).centre;
            let along = (w.pose(w.bodies.len() - 1, w.time).centre - home).normalize();
            let eye = home + along.cross(DVec3::Z).normalize() * w.bodies[0].radius * 400.0;
            let ctrs: Vec<[f32; 4]> = (0..w.bodies.len()).map(|b| { let c = (w.pose(b, w.time).centre - eye).as_vec3(); [c.x, c.y, c.z, w.bodies[b].radius as f32] }).collect();
            let planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
            let reps = if n > 256 { 5 } else { 50 };
            let mut points = 0;
            let t = std::time::Instant::now();
            for _ in 0..reps {
                points = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &planes, 1.0, &[]).3.len();
            }
            println!("far_lights, {} bodies ({points} far points): {:.3} ms", w.bodies.len(), t.elapsed().as_secs_f64() / reps as f64 * 1e3);
        }
    }
}

/// The pole lines strung by hand ([draft]): each of `spans` from crossarm to crossarm `LINE_UP` over its poles' cells, sagging a fortieth
/// of its length at its middle, in eight straight pieces (`Models::lines`).
pub(crate) fn pole_lines(w: &engine::world::World, spans: &[(Block, Block)]) -> Vec<(usize, DVec3, DVec3)> {
    let mut out = Vec::with_capacity(spans.len() * engine::lines::PIECES);
    for &(a, b) in spans {
        out.extend(engine::lines::curve(w, a, b).windows(2).map(|s| (a.body as usize, s[0], s[1])));
    }
    out
}
