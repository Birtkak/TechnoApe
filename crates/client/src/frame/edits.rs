//! What a run's script changes in the world, and the meshes the changes and the walk brought.
use super::*;

impl App {
    /// A run's edits and effects, and what grows or glides, put in the world.
    pub(super) fn edit_world(&mut self, tick: Tick, p: &Pose) {
        let t = tick.t;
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
        // pour=: creative's bucket of a fluid through the server (chat commands come after the tick's buckets).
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
    }

    /// The bodies in view loaded, and finished meshes to the GPU, `upload_mb` MB of them at the most.
    pub(super) fn apply_meshes(&mut self, p: &Pose, upload_mb: f64) -> FrameStats {
        // Bodies streamed by screen size (6b): wanted ones load on threads; far-left ones go out before the apply.
        let mut want = self.streamer.seen(&self.world, &View::new(p.pos, [Vec4::ZERO; 6], &self.world), self.fov().to_radians() / h() as f64);
        // (the world ahead too, while its pilot has the map open: a base is laid out on its real ground; it stays in as long)
        let map = self.menu == Some(crate::menu::Menu::Globe) || self.lay_choosing();
        want.extend(self.world_ahead().filter(|b| map && !self.world.bodies[*b].gas && !want.contains(b)));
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
        st
    }

    /// The load done once the view holds: a shot waits longer than a run for the whole world, one of half of it on a busy PC
    /// was compared (ADR 0073).
    pub(super) fn settle(&mut self, p: &Pose, st: &FrameStats, rt_pending: usize) {
        let el = self.start.elapsed().as_secs_f64();
        // (a played world opens on the view it shows: the drawn walk also asks for chunks behind the horizon, and a
        // broken save waited out the 60 s cap for them. The view must hold for 2 s. Every other run measures or
        // compares, so it waits for the streamer to be done)
        // (stops on several worlds: the one stood on may still be on its way in, nothing of it missing yet)
        let here = self.stops.is_empty() || self.world.loaded(self.args.get("body", 0usize).min(self.world.bodies.len() - 1));
        let visible = here && view_complete(st.missing, rt_pending, self.streamer.frame);
        self.settled_at = if visible { self.settled_at.or(Some(Instant::now())) } else { None };
        let held = self.run == "play" && self.shot.is_none() && self.settled_at.is_some_and(|t| t.elapsed().as_secs_f64() > 2.0);
        let steady = self.stops.is_empty() || self.settled_at.is_some_and(|t| t.elapsed().as_secs_f64() > 1.0);
        let ready = visible && steady && (held || self.streamer.idle());
        let cap = if self.shot.is_some() { self.args.get("wait", 180.0) } else { 60.0 };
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
            self.jobs_at_load = (self.streamer.job_us_total, self.streamer.jobs_done);
            if self.run == "play" {
                self.chat_line(welcome(&self.world, p.pos));
            }
            self.last_pos = p.pos;
        }
    }
}

/// The first line of the chat: the world stood on by name, for who left the game on Mars is back on Mars.
fn welcome(world: &World, at: DVec3) -> String {
    let here = world.bodies.get(world.frame_at(at)).map_or("space", |b| b.name.as_str());
    format!("Welcome to {here}. T chats, / runs a command, Esc opens the menu.")
}

#[test]
fn the_welcome_names_the_world_stood_on() {
    let w = World::new(64, 32, 1);
    let on = |b: usize| welcome(&w, w.bodies[b].centre + DVec3::Z * (w.bodies[b].radius + 2.0));
    assert!(on(0).starts_with("Welcome to Terra. T chats"), "{}", on(0));
    assert!(on(1).starts_with("Welcome to Luna. T chats"), "{}", on(1));
}
