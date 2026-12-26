//! One frame: input, the server's messages, streaming, the passes in order and their timing (ADR 0025 L: moved out of main.rs).
use super::*;

mod airs;
mod edits;
mod eye;
mod figures;
pub(crate) mod hear;
mod lists;
mod messages;
mod passes;
use hear::Heard;
use lists::Lists;
use passes::{Scene, Stamps};

/// This frame's time: when it began, how long the last one took, the run's own clock in seconds, whether it is measured.
#[derive(Clone, Copy)]
struct Tick {
    now: Instant,
    dt: f64,
    t: f64,
    measuring: bool,
}

/// How a run's own path goes (`pose`): the run's length factor, its warmup in seconds, its speed and its height.
struct Path {
    q: f64,
    warm: f64,
    speed: f64,
    alt: f64,
}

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

/// Plant reach per Vegetation setting, m (ADR 0091): 55-100 % of this, shrinking into ground over last fifth.
const PLANTS_FAR: [f32; 3] = [48.0, 80.0, 112.0];
// shader.wgsl `trace` skips a near plant's reach hash on the bound a shrub keeps only to 120 m (ADR 0104)
const _: () = assert!(PLANTS_FAR[2] <= 120.0);

/// The crowns' fluff reaches this far, m: its cards draw in to their faces over the last third (`fluff_m=`; 0: all the way).
const FLUFF_M: f32 = 64.0;

/// Land nearer than this (m): depth first, so light runs once a pixel; farther, double draws cost more.
const PREPASS_M: f32 = 100.0;
/// Steeper than this sine looking down: all land is depth-first (crowns and ground are then equally far).
const PREPASS_DOWN: f64 = 0.4;

/// Chunk-table entry `ci`'s `n` quads from quad `first`, as indexed draws over `quad_index` (ADR 0103: four corners
/// a quad, so the vertex shader runs four times a quad, not six), split at `QUAD_INDEX` quads; `key` sorts them.
fn quad_draws(out: &mut Vec<(f32, DrawIndexed)>, key: f32, first: u32, n: u32, ci: u32) {
    for at in (0..n).step_by(QUAD_INDEX as usize) {
        let k = (n - at).min(QUAD_INDEX);
        out.push((key, DrawIndexed { index_count: k * 6, instance_count: 1, first_index: 0, base_vertex: ((first + at) * 4) as i32, first_instance: ci }));
    }
}

/// How far the crowns' fluff reaches (`FLUFF_M`, farther through a telescope), m; infinite for `fluff_m=0`.
fn fluff_reach(args: &Args, zoom: f64) -> f32 {
    match args.get("fluff_m", FLUFF_M) {
        m if m > 0.0 => (m * zoom as f32).min(2047.0),
        _ => f32::INFINITY,
    }
}

/// `quad_draws` for a chunk's opaque quads by the six facings (`counts`), skipping groups `sees` says face away (the
/// GPU would drop them after their vertices); a few quads between drawn groups are drawn along.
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
    /// Step 6b: bodies load on approach; finished ones go in; each in `want` (`Streamer::seen`) loads on its own
    /// thread; one let go (under `OUT_PX`, out of frame) goes out, its map freed once no mesh job holds it.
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
        // (the body a camera drone's pilot stands on stays in too: their steps are predicted on it)
        let mine = if self.drone.is_some() { self.world.frame_at(self.me.pos) } else { cf };
        for b in 0..self.world.bodies.len() {
            if self.world.lazy[b].is_some() && self.world.loaded(b) && !self.streamer.on[b] && mine != b && cf != b && !want.contains(&b) {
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
        let mut pct = crate::upscale::percent(&self.args, &self.settings);
        // (`dynamic=ms` holds the card to that on any run)
        let want = match self.args.0.get("dynamic") {
            Some(ms) => ms.parse().ok(),
            None => self.cap_hz().filter(|_| self.settings.on(S::DynamicRes)).map(|hz| 1000.0 / hz),
        };
        if let Some(want) = want {
            if self.dynamic.pct == 0 && self.gpu.is_some() {
                // turned on, at the load or in the menu: the upscale's pipelines made now, not at the first step in play
                crate::gpu::SCALE.store(50, Ordering::Relaxed);
                crate::upscale::POST.store(crate::upscale::post(&self.args, &self.settings), Ordering::Relaxed);
                self.scene_targets();
            }
            // (in the background or behind the map the card's time says nothing of the world's: the scale waits)
            pct = if self.focused && !map_hides_world(self.menu, self.args.get("hud", 1) == 1, self.args.get("map_world", 0) != 0) {
                self.dynamic.step(pct, self.gpu_all, want, self.last_frame.elapsed().as_secs_f64())
            } else if self.dynamic.pct > 0 {
                self.dynamic.pct.min(pct)
            } else {
                pct
            };
        } else {
            self.dynamic = Default::default();
        }
        let post = crate::upscale::post(&self.args, &self.settings);
        if self.gpu.is_some() && crate::upscale::differs((pct, post), (crate::gpu::SCALE.load(Ordering::Relaxed), crate::upscale::POST.load(Ordering::Relaxed))) {
            crate::gpu::SCALE.store(pct, Ordering::Relaxed);
            crate::upscale::POST.store(post, Ordering::Relaxed);
            self.scene_targets();
        }
        // NVIDIA's library has started (dlss.rs): DLSS takes over from our rebuilt picture
        if crate::upscale::dlss() && self.gi.as_ref().is_some_and(|g| !g.has_dlss()) && self.gpu.as_ref().is_some_and(|g| g.dlss.ready()) {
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
        // (film_step=1: every frame a tick, however long it took: an even film from a machine that is slow)
        let stepped = filming && a.get("film_step", 0) == 1;
        if let Some(l) = self.loaded_at.filter(|_| filming && !stepped) {
            let wait = (self.film_tick + 1) as f64 / film_fps - l.elapsed().as_secs_f64();
            if wait > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(wait));
            }
        }
        let now = Instant::now();
        let dt = if stepped { 1.0 / film_fps } else { (now - self.last_frame).as_secs_f64() };
        let between = self.frame_end.map_or(0.0, |e| (now - e).as_secs_f64());
        self.last_frame = now;
        let t = self.loaded_at.map(|l| (now - l).as_secs_f64()).unwrap_or(0.0);
        // (and the run's time is the tick's own, not when its frame came: the camera's moves are even)
        let t = if filming {
            self.film_tick = if stepped { self.film_tick + 1 } else { (t * film_fps) as u64 };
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
        let tick = Tick { now, dt, t, measuring };
        let len = if self.run == "play" || self.run == "view" { a.get("seconds", f64::INFINITY) } else { run_len(&self.run, warm, q) };
        if t >= len && self.loaded_at.is_some() && self.stops.is_empty() {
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
        let p = self.eye(tick, keep, Path { q, warm, speed, alt });
        // The eye: aims, senses, casts the shadow, holds the lamp; `p` here is the camera (ADR 0208).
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
        if !self.take_messages(tick, &p) {
            return;
        }
        lap!("msgs");
        self.edit_world(tick, &p);
        lap!("edits");
        let mut st = self.apply_meshes(&p, upload_mb);
        lap!("apply");

        let aspect = w() as f32 / h() as f32;
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse((self.fov() as f32).to_radians(), aspect, 0.1);
        // the local up keeps the horizon level; a fixed axis only when the look is (almost exactly) straight up or
        // down. Swapping to it already at 78 degrees (0.98) rolled the view as the player walked, looking down.
        let up = if p.fwd.cross(p.up).length() < 1e-4 { DVec3::Z } else { p.up };
        self.cam = (p.pos, p.fwd, up);
        let viewm = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, p.fwd.as_vec3(), up.as_vec3());
        // the view moved by a part of a pixel while the picture is rebuilt over frames
        let jit = crate::upscale::jitter(self.gi.as_ref().unwrap().frame());
        let jit_ndc = [2.0 * jit[0], -2.0 * jit[1]];
        let vp = proj * viewm;
        let mut view = View::new(p.pos, frustum_planes(vp), &self.world);
        let vp = Mat4::from_translation(Vec3::new(jit_ndc[0], jit_ndc[1], 0.0)) * vp;
        // (Telescope zoom: body drawn by screen size, `View::lod_dist`; set zoom not eased, so walked once.)
        self.models.planes = Some(view.planes);
        // (`model_far=0`: every machine by all its pixels, to compare)
        self.models.pixel = if self.args.get("model_far", 1) == 1 { 2.0 * (self.fov() as f32 * 0.5).to_radians().tan() / sh() as f32 } else { 0.0 };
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
        // (A drawn walk asking the workers many times has its own backlog; look-ahead asks would wait behind it.)
        let backlog = reqs.len() > 16 * self.streamer.opts.max_inflight;
        if backlog {
            self.streamer.ahead_reqs.clear();
        }
        if pf > 0.0 && vel.length() > 1.0 && !backlog {
            // Last look-ahead requests stay queued between refreshes, else hidden chunks fill the workers.
            let mut ahead_reqs = std::mem::take(&mut self.streamer.ahead_reqs);
            if self.streamer.frame.is_multiple_of(every) {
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
        // Block rows changed live (ADR 0134): lights and placed-block models again, then every chunk re-meshed.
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
        if self.streamer.frame.is_multiple_of(30) {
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
        let lists = self.draw_lists(&p, &view, &draws, &moved);
        self.near_falls(p.pos);
        self.load_water();
        lap!("table");
        self.draw_fx(tick, &p, &of_slot);
        lap!("fx");
        // The sun where the sky has it, in the camera's frame (ADR 0022; camera in its coordinates, ADR 0208).
        let cf = self.world.frame_at(eye.pos);
        let sun = (self.world.from_inertial(cf, self.world.sky.sun(self.world.time)) - p.pos).normalize().as_vec3();
        let clock = self.start.elapsed().as_secs_f32();
        let (sky_m, wt) = (&self.world.sky, self.world.time);
        let sun_at = self.world.from_inertial(cf, sky_m.sun(wt)) - p.pos;
        // the moon's light: sunlight by its phase seen from the planet, less what the planet hides of the sun
        let (sp, mp, pp) = (sky_m.sun(wt), sky_m.moon(wt).centre, sky_m.planet(wt).centre);
        let phase = 0.5 * (1.0 + (sp - mp).normalize().dot((pp - mp).normalize()));
        // (a molten one shines by itself too, whatever its phase, and fainter as far off as another planet)
        let moon = MOON_LIGHT * (phase * (1.0 - sky_m.covered(wt, mp, pp, sky_m.planet_radius))) as f32 + crate::gpu::MOLTEN_LIGHT * (self.world.bodies[self.world.moon].blaze() * ((mp - pp).length_squared() / (mp - at).length_squared().max(1.0)).min(1.0)) as f32;
        let sun_deg = self.world.up_at(p.pos).dot(sun_at.normalize()).clamp(-1.0, 1.0).asin().to_degrees();
        self.drawn = Drawn {
            chunks: lists.args.len(),
            quads: lists.nquads,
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
        self.hint(&p, sun_at);
        let avatar_lamp = self.avatar_lamp(cf, &eye, self.world.up_at(eye.pos).dot(sun_at.normalize()));
        // the bodies with air (data/bodies.toml): the nearest one's sky
        let x = self.world.to_inertial(p.pos);
        let (over_air, sky_of) = (0..self.world.bodies.len())
            .filter(|&i| self.world.bodies[i].air)
            .map(|i| ((x - self.world.pose(i, wt).centre).length() - self.world.bodies[i].radius, i))
            .fold((f64::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
        let air = engine::world::air_left(over_air) as f32;
        let Heard { title, here, blow, t, wet, flash } = self.hear(dt, &p, eye.pos, cf, day, air, over_air);
        let air = sky_left(over_air);
        let fogged = self.fog_here(dt as f32, title || cf != 0, &p, here.fog);
        let bow = self.bow_here(dt as f32, title || cf != 0, &p, sun_at, day, air);
        let (sky_m, b0) = (&self.world.sky, &self.world.bodies[0]);
        // The thin dusty air of a world of dust storms (Mars): `air` for the picture alone, from here on; what the ear, the lungs and
        // the weather take of it (above) stays the airless body's.
        let desert = if title || engine::duststorm::row(&self.world, cf).is_none() { None } else {
            let up = (x - self.world.pose(cf, wt).centre).length() - self.world.bodies[cf].radius;
            let thin = sky_left(up);
            (thin > air).then(|| (thin, engine::duststorm::thick(&self.world, cf, wt) as f32, engine::duststorm::light(&self.world, cf, wt) as f32))
        };
        // An air so thick that its cloud never opens (Venus's): whole under its deck, gone over it, where the sky is space's
        let thick = murk_of(self.world.rows[sky_of].gases, self.world.bodies[sky_of].air, self.world.bodies[sky_of].icy);
        let murk = thick.map_or(0.0, |m| m.under(over_air));
        let air = if thick.is_some() { murk } else { desert.map_or(air, |d| d.0) };
        let open = if desert.is_some_and(|d| d.1 > 0.0) || murk > 0.0 { self.fall.over_head(&self.world, p.pos, dt as f32) } else { 1.0 };
        // Grey under closed cloud, darker in rain (ADR 0076), by the cover (clouds.wgsl `cl_cover`: scattered heaps
        // stay blue, ADR 0108); between heaps the sky keeps its colours (2026-12-07).
        let grey = {
            let x = ((crate::weather::cl_cover(here.cover) - 0.55) / 0.4).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x) * if desert.is_some() { 0.0 } else { air }
        };
        let sky_c = Vec3::new(0.45, 0.65, 0.95).lerp(Vec3::new(0.52, 0.56, 0.62) * (1.0 - 0.45 * wet), grey) * day * air + Vec3::new(0.01, 0.012, 0.025);
        // the dust overhead (ADR 0339): the server's column over the eye, in the air only
        let tau = if title || cf != 0 { 0.0 } else { self.sky.over((p.pos - b0.centre).normalize(), self.shot.is_none().then_some(dt)) * air };
        // a planet molten from a strike lights its ash from below, day and night, and the ash closes the sky as an overcast does
        let ember = if title || cf != 0 { 0.0 } else { b0.blaze() as f32 };
        let grey = grey.max(ember.sqrt() * air);
        let (sky_c, dust_sun, dust_sky) = match desert {
            Some((thin, storm, light)) => dust_sky_of(day * thin, storm, light),
            None => dusty(sky_c, tau),
        };
        // the morning fog round the eye takes the sun's own light and leaves the sky's
        let dust_sun = dust_sun * (1.0 - 0.7 * fogged.eye);
        // under an air so thick that its cloud never opens (Venus's): an orange sky, no sun in it, the land gone in it soon
        let (sky_c, dust_sun, dust_sky, grey) = thick.unwrap_or(&VENUS).sky(sky_c, (dust_sun, dust_sky, grey), day, murk);
        // in a gas planet's clouds: ever darker with depth, in its own colours, until the gas glows itself
        let gas_air = self.world.deep_at(p.pos).filter(|_| !title).and_then(|a| Some((self.world.rows[a.body].deep.as_ref()?, a)));
        let (sky_c, dust_sun, dust_sky, grey) = gas_air.map_or((sky_c, dust_sun, dust_sky, grey), |(deep, a)| crate::deep::sky(sky_c, (dust_sun, dust_sky, grey), day, deep, &a));
        let sky_c = sky_c + Vec3::new(0.30, 0.065, 0.014) * ember * air;
        // the bounce light on or off (off: a flat fill from the sky), and the screen's brightness
        // (near the ground of a world without air the eye opens to its rock and the stars, `airs::eye_opens`; none of the stars' light down a cave)
        // (between the worlds there is no ground: `cf` is none of them)
        let (gain, stars, deep) = self.world.bodies.get(cf).filter(|_| !title).map_or((1.0, 0.0, 0.0), |b| {
            let (gain, stars) = airs::eye_opens(self.world.rows[cf].gain, !b.air && !b.gas, air, body_dist[cf] / b.radius);
            let x = p.pos - b.centre;
            (gain, stars, ((b.height(x) - x.length()) / 4.0).clamp(0.0, 1.0) as f32)
        });
        let fill = sky_c * 0.35 + Vec3::splat(0.01) + airs::STAR_AMB * stars * (1.0 - day) * (1.0 - deep);
        // (with the bounce on it is only the light of a gas planet's deep layers, which no ray meets: post.wgsl)
        let fill = if crate::settings::bounce_on(&self.settings) { Vec3::ZERO } else { fill };
        let fill = gas_air.map_or(fill, |(deep, a)| fill.max(crate::deep::fill(deep, &a)));
        // Air: horizon colour (as `sky_colour` in shader.wgsl) for far ground to fade into, a third of the way by 1 km;
        // bounce half again as strong in air, so open-sky shadows keep colour and caves stay dark (`NIGHT_GLOW` in
        // `sky_colour`).
        let x = (day * air / 0.15).clamp(0.0, 1.0);
        let night = 1.0 - x * x * (3.0 - 2.0 * x);
        let haze = sky_c + Vec3::new(0.55, 0.60, 0.62) * day * air * dust_sky * 0.45 + Vec3::new(0.02, 0.03, 0.07) * air * night * 1.5;
        // Under water (ADR 0071): blue fog, thick by 12 m, as dim as the day above; in lava (bug 2026-11-24_18-47-07):
        // glow round the eye, nothing through, thick by a metre; the composite reads the fog's sign (post.wgsl); fluid
        // surfaces from inside, glass, clouds, aurora are left out.
        let fog = eye_fog(&self.world, p.pos);
        let in_lava = fog < 0.0;
        // (no day comes through kilometres of ice)
        let deep_light = if fog == crate::ocean::FOG { crate::ocean::LIGHT } else { 0.04 + 0.96 * day };
        let tune = (
            crate::settings::bounce_on(&self.settings),
            [fill.x, fill.y, fill.z, self.settings.get(S::Brightness) as f32],
            [haze.x, haze.y, haze.z, desert.map_or(if murk > 0.0 { murk * thick.map_or(0.0, |m| m.takes(open)) } else { air / 2500.0 }, |(thin, storm, _)| thin * dust_haze(storm, open))],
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
        let sun_light = sun_light * gain;
        let to_stars = glam::DMat3::from_quat(self.world.pose(cf, wt).rot).as_mat3();
        // the slow waves of the nearest world of lakes, and its floods
        let lakes = (0..self.world.bodies.len()).filter(|&b| self.world.bodies[b].lakes.is_some() && of_slot.contains(&(b as u16))).min_by(|a, b| body_dist[*a].total_cmp(&body_dist[*b]));
        let (mut swell, mut floods) = ([0.0, 0.0, -1.0, 0.0], [[0.0f32; 4]; 2 * engine::floods::VALLEYS]);
        // (so far off neither shows, and the map need not be read)
        if let Some(b) = lakes.filter(|&b| body_dist[b] < 20_000.0) {
            let (body, t) = (&self.world.bodies[b], self.world.time);
            if let Some(s) = body.swell().filter(|_| body.map().is_some()) {
                self.sea.swell(b, s);
                let slot = of_slot.iter().position(|&s| s as usize == b).unwrap();
                swell = [(engine::swell::MOST * self.world.sea_runs(b)) as f32, body.radius as f32, slot as f32, t.rem_euclid(3600.0) as f32];
            }
            for (k, v) in self.world.valleys(b).iter().enumerate() {
                let rise = self.world.flood_now(b, k).map_or(0.0, |f| f.rise(t));
                let row = |d: DVec3, w: f64| [d.x as f32, d.y as f32, d.z as f32, w as f32];
                (floods[2 * k], floods[2 * k + 1]) = (row(v.mouths[0], rise), row(v.mouths[1], v.flat));
            }
        }
        // the wind seas' layer blocks (ADR 0359), before `Globals::waves` reads them
        self.sea.place(&body_dist, self.gpu.as_ref().unwrap().sea_blocks as usize);
        if self.gpu.as_mut().unwrap().waves_room(self.sea.blocks()) {
            self.sea.redo();
        }
        let gpu = self.gpu.as_ref().unwrap();
        let mut g = Globals {
            // Shot ripples stand still; w: wind for leaf sway (ADR 0090): a breeze in calm air, none in a shot.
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
            // Plants' wind map (ADR 0157); w: telescope zoom 3.5x to 8x fades the moon's night gain (`moon_gain`).
            sway: [gpu.sway[0], gpu.sway[1], gpu.sway[2], ((self.zoom as f32 - 3.5) / 4.5).clamp(0.0, 1.0)],
            far: [[0.0; 4]; MAX_BODIES],
            gas: [-1.0, 0.0, 0.0, 0.0],
            gas2: [0.0; 4],
            giants: [bytemuck::Zeroable::zeroed(); crate::gpu::MAX_GIANTS],
            murk: [[0.0; 4]; 6],
            // by slot, each body's own layers (`Sea::place`, ADR 0359)
            kept: bytemuck::Zeroable::zeroed(),
            waves: std::array::from_fn(|s| {
                let bi = of_slot[s] as usize;
                let (m, layer) = (self.sea.m(bi), self.sea.layer(bi));
                let g = self.world.bodies.get(bi).map_or(0.0, |b| b.interior.surface_g);
                [g as f32, m as f32, layer.map_or(-1.0, |l| l as f32), (m > 0 && layer.is_some()) as u32 as f32]
            }),
            swell,
            floods,
            comet: self.comet_sky(cf, p.pos, day, air),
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
            // (`bump=k` sets Bump mapping's strength to k / 2, 0 off, over the setting)
            // (`wl=0`: the water traces its lamps' shadows as the land does, 2 to 4 rays a lamp; ADR 0444)
            opt: [match self.args.0.get("bump").and_then(|v| v.parse::<u32>().ok()) {
                Some(k) => self.gfx_bits() & !0xf80 | if k > 0 { 128 | k.min(15) << 8 } else { 0 },
                None => self.gfx_bits(),
            } | ((self.args.get("wl", 1) == 1) as u32) << 20 | (Some(fluff_reach(&self.args, self.zoom)).filter(|m| m.is_finite()).map_or(0, |m| m as u32)) << 21, (self.settings.get(S::Brightness) * 1000.0).round() as u32, w(), h()],
            jit: [jit_ndc[0], jit_ndc[1], if gpu.up.as_ref().is_some_and(|u| u.grown.is_some()) { sw() as f32 / w() as f32 } else { 1.0 }, 0.0],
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
                _p: [b.sea_level().map_or(-1.0, |s| (s - b.mantle as f64) as f32), if bi == 0 { self.season_year(engine::sky::season_at(DVec3::Z, self.world.time, self.world.sky.year).0) as f32 } else { -1.0 }],
                // (rot0.w: the block grid's warp, ADR 0131; the shader's `body_grid`)
                rot: [[m.x_axis.x, m.x_axis.y, m.x_axis.z, b.warp as f32], col(m.y_axis), col(m.z_axis)],
                ctr: { let v = (m.as_dmat3() * -c).as_vec3(); [v.x, v.y, v.z, b.radius as f32] },
                glow: { let h = self.world.rows[bi].glow.unwrap_or_default(); [h[0], h[1], h[2], if bi == cf { stars } else { 0.0 }] },
            };
            ctrs[bi] = o.ctr;
            if let Some(s) = crate::gpu::slot(bi as u16) {
                g.bodies[s] = o;
            }
            cams[bi] = (c + b.centre, m.as_dmat3());
        }
        // the haze and the closed cloud of the nearest world that has them, from under, in and over them (murk.wgsl);
        // `murk=0`: neither, to compare
        let murk_gpu = (0..self.world.bodies.len())
            .filter(|_| !title && self.args.get("murk", 1) != 0)
            .filter_map(|i| Some((i, murk_of(self.world.rows[i].gases, self.world.bodies[i].air, self.world.bodies[i].icy)?)))
            .min_by(|a, b| body_dist[a.0].total_cmp(&body_dist[b.0]))
            .map_or([[0.0; 4]; 6], |(i, m)| {
                let q = glam::DQuat::from_mat3(&cams[i].1.transpose()).as_quat();
                let c = m.colour(day);
                // (its foot under the camera; from far off, where the deck hides it, or before her ground is there: the datum)
                let b = &self.world.bodies[i];
                let foot = if body_dist[i] < 2000.0 && self.world.loaded(i) { murk_foot(b.radius, (cams[i].0 - b.centre).normalize(), |d| b.top(d)) as f32 } else { 0.0 };
                [ctrs[i], q.to_array(), [c.x, c.y, c.z, if fog == 0.0 { m.takes(open) } else { 0.0 }], [m.deck.0, m.deck.1, m.thin, if self.shot.is_some() { 0.0 } else { wt.rem_euclid(36000.0) as f32 }], [foot, m.top.x, m.top.y, m.top.z], [m.heaped, 0.0, 0.0, 0.0]]
            });
        g.murk = murk_gpu;
        // a gas planet's air and clouds, near and in them (deep.wgsl); `deep=0`: only its disc, to compare
        let shut = self.dives();
        let deep_gpu = (0..self.world.bodies.len())
            .filter(|&i| !title && i == cf && self.world.bodies[i].gas && self.args.get("deep", 1) != 0)
            .map(|i| self.deep.gpu(&self.world, i, cams[i].0, cams[i].1, Vec3::new(ctrs[i][0], ctrs[i][1], ctrs[i][2]), shut))
            .next()
            .unwrap_or([[0.0; 4]; std::mem::size_of::<crate::deep::Gpu>() / 16]);
        let veil = self.veil([ctrs[0][0], ctrs[0][1], ctrs[0][2]], fogged, if fog == 0.0 { bow } else { 0.0 }, haze, sun_light, sun_h);
        // the monolith's light in the air round it (post.wgsl `aura`), stronger as the sky darkens; `aura=0`: none, to compare
        let aura = self.world.monolith_line().filter(|_| fog == 0.0 && self.args.get("aura", 1) != 0).map_or([[0.0; 4]; 4], |(foot, top)| {
            let at = |v: DVec3| (cams[0].1 * (v - cams[0].0)).as_vec3();
            // (gone 40 km off, where the tower is a line)
            let strength = (0.42 - 0.18 * day.clamp(0.0, 1.0)) * (1.0 - self.world.monolith_off(p.pos) as f32 / 40_000.0).max(0.0);
            // (its two pairs of sides: which way they look, and how far they are from its middle)
            let sides = self.world.monolith_sides().unwrap_or_default();
            let side = |i: usize| (cams[0].1 * sides[i].0).as_vec3().extend(sides[i].1 as f32).to_array();
            [at(foot).extend(strength).to_array(), at(top).extend(engine::world::MONOLITH_WIDE as f32 * 0.55).to_array(), side(0), side(1)]
        });
        // a strike's fireball, from the camera, and how far round it its light is day's (post.wgsl `blaze`); under a roof or in a cave
        // less of it, as of the wind
        let shelter = crate::ambience::shelter(self.audio.room.0) as f64;
        let blaze = self.fall.blazing(&self.world, &cams).filter(|_| !title).map_or([0.0; 4], |(b, at, r)| (cams[b].1 * (at - cams[b].0)).as_vec3().extend((r * shelter.sqrt()) as f32).to_array());
        // the jets of the nearest world with geysers (plume.wgsl), from its ground and from space; `jets=0`: none, to compare
        let mut jets = (0..self.world.bodies.len())
            .filter(|&i| !self.world.bodies[i].jets.is_empty() && fog == 0.0 && !title && self.args.get("jets", 1) != 0 && body_dist[i] < 60_000.0)
            .min_by(|&a, &b| body_dist[a].total_cmp(&body_dist[b]))
            .map_or([[0.0; 4]; 65], |i| plumes(&self.world.bodies[i], self.world.rows[i].gases.is_some(), cams[i].0, cams[i].1, wt));
        // the far bodies as points, the giant's disc (step 6a)
        let px = self.fov().to_radians() / h() as f64;
        let held: Vec<bool> = (0..self.world.bodies.len()).map(|b| self.world.lazy[b].is_some() && !self.streamer.ready(b)).collect();
        // Scattered air (ADR 0342): on over planet air unless under water or in lava; the overcast share.
        let scatter = self.args.0.get("atmo").map_or(self.settings.on(S::Air), |v| v == "1") && desert.is_none() && b0.air && b0.sea.is_some() && fog == 0.0 && murk == 0.0;
        // (the share of the sun's disc an eclipse leaves: the scattered sky darkens with it as `day` darkens the flat)
        let lit = 1.0 - sky_m.eclipse(wt, self.world.to_inertial(p.pos)) as f32;
        let mut atmo = [
            // (the sea radius as `sky_colour` and the air's table take it: the composite reads
            // the same table, and a radius of its own put its horizon a row or two off and its near haze out on a beach)
            [if scatter { g.bodies[0].r0 * (g.bodies[0]._p[0] * g.bodies[0].lnq).exp() } else { 0.0 }, grey, 0.0, 0.0],
            {
                let s = Vec3::new(0.65, 0.97 * 0.65, 0.9 * 0.65).lerp(Vec3::splat(0.65), 1.0 - air) * dust_sun * lit;
                [s.x, s.y, s.z, 0.5 * ember]
            },
        ];
        // the smog near the camera (smog.wgsl): how high over the sea it lies, on the ground round the camera; `smog=0`: none, to compare
        if fog == 0.0 && murk == 0.0 && desert.is_none() && !title && b0.sea.is_some() && self.args.get("smog", 1) != 0 {
            let d = (p.pos - b0.centre).normalize();
            if body_dist[0] < 3000.0 && self.sky.smog_near(d, 3500.0, b0.radius) {
                let ground = if self.world.loaded(0) { b0.top(d) - b0.layer_r(b0.sea.unwrap()) } else { 0.0 };
                // (it goes with the climb out of the air, and with the way down a mine, where no daylight lights it)
                let deep = if self.world.loaded(0) { b0.top(d) - (p.pos - b0.centre).length() } else { 0.0 };
                let strength = (1.0 - (body_dist[0] - 2000.0) / 1000.0).min(1.0 - (deep - 4.0) / 12.0).clamp(0.0, 1.0);
                atmo[0][3] = crate::weather::smog_word(ground + 25.0, strength);
            }
        }
        let (far_points, giants);
        (g.far, giants, g.gas2, far_points) = far_lights(&self.world, self.world.to_inertial(p.pos), sky_c, px, &ctrs, &frustum_planes(vp), field_scale(&self.args), self.args.get("sunstorm", engine::radiation::blows(self.seed, wt)), &held);
        g.gas[0] = giants.len() as f32;
        g.giants[..giants.len()].copy_from_slice(&giants);
        if !far_points.is_empty() {
            gpu.queue.write_buffer(&gpu.far_buf, 0, bytemuck::cast_slice(&far_points));
        }
        (g.gas2[2], g.gas2[3]) = (if scatter { 1.0 + lit } else { -lit }, grey);
        gpu.take_textures();
        // Players' bodies in the traced scene (ADR 0119): this one's, the near roster, `bodies=n` more; `proxy=0` none.
        let near_cams: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
        let proxies = self.proxies(&eye, &p, up, &near_cams);
        self.models.hand = crate::proxy::holder(&proxies, self.globe.id) as u32;
        // (the ape's parts, the bodies' one shape; a box of the player's size before it loads)
        let proxy_tris = crate::proxy::triangles(&self.models.list.iter().find(|l| l.0.name == crate::models::FIGURE).map_or_else(crate::proxy::plain, |l| crate::proxy::boxes(&l.0.model)));
        let movers = self.draw_models(tick, &eye, &p, up, cf, &cams, &proxies);
        let (gpu, sky_m, b0) = (self.gpu.as_ref().unwrap(), &self.world.sky, &self.world.bodies[0]);
        // the lamps: gathered again when one in reach changes or every 10 frames, placed and gridded every frame
        let c: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
        let was = std::mem::replace(&mut self.lamps_at.1, self.world.lights.mark());
        let near = |b: Block| (self.world.block_centre(b) - c[b.body as usize]).length() < crate::gpu::LAMP_REACH;
        if self.streamer.frame >= self.lamps_at.0 + 10 || self.world.lights.since(was).is_none_or(|mut v| v.any(near)) {
            let year = engine::clutter::year(self.world.time, self.world.sky.year);
            let lies = |b: Block, th: &engine::clutter::Thing| engine::clutter::lies(&engine::clutter::CLUTTER[th.row], self.streamer.taken.get(&b).copied(), year);
            self.lamps = gather_lamps(&self.world, &c[..self.world.bodies.len()], lies);
            self.lamps.truncate([16, 64, MAX_LAMPS][self.settings.at(S::Lamps)]);
            self.lamps_at.0 = self.streamer.frame;
        }
        // the lights past those, and the machines' signal lights (`glints=0`: none, to compare)
        if self.args.get("glints", 1) != 0 {
            if self.glints.idle() {
                self.glints.start(gpu);
            }
            self.glints.step(&self.world, &mut self.models, &cams);
            self.glints.upload(&gpu.queue, !moved.is_empty(), t as f32 % 3600.0, tune.2[3].max(0.0) + tune.3[1].abs(), (self.fov() as f32).to_radians());
        } else {
            self.models.turned.clear();
        }
        // the lamps of the world, then the glowing lasting effects' and the models' states' (ADR 0050)
        let near: Vec<DVec3> = cams.iter().map(|c| c.0).collect();
        let cap = [16, 64, MAX_LAMPS][self.settings.at(S::Lamps)];
        // And the held block's light while the hand shows (not on title or death screen, nor with a tool up), and
        // others' (roster hands, ADR 0117); none between bodies, in the inertial frame: lamps belong to a body.
        let held = (self.drone.is_none() && self.avatar.is_none() && hand_shown(self.run == "play", self.hammer, false, self.home(), self.menu) && cf < self.world.bodies.len())
            .then(|| [self.slot, engine::items::OFFHAND].into_iter().find_map(|k| crate::gpu::held_lamp(&self.world, self.slot_block(k).and_then(|m| BLOCKS.get(m)), cf as u16, eye.pos, eye.fwd, eye.up))).flatten().or_else(|| self.drone_lamp(cf, &eye)).or(avatar_lamp);
        let others_held = crate::gpu::others_lamps(&self.world, &self.globe.others, self.globe.id);
        let others: Vec<_> = others_held.iter().map(|o| o.1).chain(self.rover_lamps()).chain(self.ocean.lamps()).collect();
        // (in the sea under the ice the lamps are beams, and what glows has light round it)
        if fog == crate::ocean::FOG && !title && cf < self.world.bodies.len() {
            // (a lamp in a hand shines where its holder looks, whatever the camera does)
            let theirs = others_held.iter().filter_map(|o| Some((o.1, DVec3::from_array(self.globe.others.iter().find(|p| p.id == o.0)?.fwd.map(f64::from)))));
            let hands: Vec<_> = held.iter().map(|h| (*h, eye.fwd)).chain(theirs).collect();
            jets = self.sea_lights(&hands, p.pos, cams[cf].1);
        }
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
                let w = self.fx.along(x).map(|(d, wide)| crate::gpu::lamp_way((m * d).as_vec3(), wide)).or(holders.iter().find(|h| h.0 == x).map(|h| h.1)).unwrap_or(0.0);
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
        self.tell_hull(eye.pos, &cams);
        // the wind seas (ADR 0255), every body's
        self.sea.upload(&gpu.queue, &gpu.waves_tex);
        // the clouds (ADR 0076): their map blended to this moment, and where the planet and its sea are
        // (none on the title: its planet is so small that they hang a planet's radius off it, bugs/2026-12-08_20-54-30)
        let clouds_on = !title && self.settings.at(S::Clouds) > 0 && b0.sea.is_some() && self.sky.m() > 0 && !in_lava;
        if b0.sea.is_some() && self.sky.m() > 0 {
            // Shot clock stands still: newest map shown whole, not a blend stuck at a message's time (ADR 0073).
            self.sky.upload(&gpu.queue, &gpu.sky_tex, if self.shot.is_some() { f64::INFINITY } else { wt });
            // a shot's clouds stand at its time=, however long its load took (the views compare it by pixels)
            g.cloud = self.sky.cloud(if self.shot.is_some() { self.time0 } else { wt }, b0.layer_r(b0.sea.unwrap()));
            if !clouds_on {
                g.cloud[1] = 0.0;
            }
        }
        // the auroras and the thin haze of the world here (aurora.rs)
        let clock = if self.shot.is_some() { self.time0 } else { wt };
        let storm = self.args.get("sunstorm", engine::radiation::blows(self.seed, wt));
        let now = crate::aurora::Now { scale: field_scale(&self.args), day: day * air, clock, storm };
        let place = |b: usize| crate::gpu::slot(b as u16).map(|s| (g.bodies[s].ctr, g.bodies[s].rot));
        let mut aur = crate::aurora::gpu(&self.world, self.world.to_inertial(p.pos), now, &place, &|b| if self.world.bodies[b].gas { giant_turn(&self.world, b, self.world.time) as f64 } else { 0.0 });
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
                [0.0, aur[6][1], b0.sea.map_or(b0.radius, |s| b0.layer_r(s)) as f32, clock.rem_euclid(3600.0) as f32],
            ]
        };
        // none of either oval in view: the clouds' pass skips its march, or is not run at all for it
        let v3 = |a: [f32; 4]| Vec3::new(a[0], a[1], a[2]);
        if in_lava || title || !crate::aurora::seen(&frustum_planes(vp), sun, &aur) {
            (cl[8][1], aur[6][1]) = (0.0, 0.0);
        }
        if in_lava || title {
            aur[8][3] = 0.0;
        }
        let aurora_on = cl[8][1] > 0.0 || aur[8][3] > 0.0;
        let ring = if in_lava { 0.0 } else { ring_post(&self.world, wt) * (1.0 - 0.6 * day * air) * self.args.get("ring", 1.0) };
        atmo[0][2] = ring;
        // where `clouds` (post.wgsl) draws none at all its passes are not run: no map yet, or the camera under the sea level
        let clouds_seen = clouds_on && cl[7][3] > 0.0 && v3(cl[0]).length() >= cl[0][3];
        // the volumetric fog (ADR 0275): the setting or `vfog=off|low|high`; none under water or in lava
        let fog_level = self.args.0.get("vfog").and_then(|v| ["off", "low", "high"].iter().position(|n| n == v)).unwrap_or(self.settings.at(S::Fog));
        // (the mist lies on the ground under the camera: the planet's ground there over its sea)
        let b0 = &self.world.bodies[0];
        let ground = if fog_level > 0 && cf == 0 && b0.sea.is_some() {
            let (face, i, j) = b0.locate((p.pos - b0.centre).normalize());
            // (over the monolith, what it stands on)
            let h = b0.rock_top(face as u8, i as i32, j as i32, b0.ground_r(face, i, j));
            (h - b0.layer_r(b0.sea.unwrap())).max(0.0) as f32
        } else {
            0.0
        };
        // (the shader's mist and haze are the planet's: body 0's sea and ground)
        let vfog = if fog == 0.0 && cf == 0 { fog_numbers(fog_level, sun_h, if over_air > engine::world::AIR_TOP_M { 0.0 } else { air }, self.args.get("fog_k", 1.0), ground, self.args.0.get("fog_rays").map(|v| v.as_str())) } else { None };
        // (a lightning's light in it, for the gas: both passes write the one buffer)
        let vfog = vfog.map(|[a, b, c]| [a, b, [c[0], c[1], c[2], flash]]);
        // the gas has the morning fog before it too; where the marched fog shows its shafts it is part of it, and the veil the rest
        let (vfog, gas_fog) = if veil[1][3] > 0.0 {
            let (dens, high) = (veil[1][3], veil[2][0]);
            let on = veil[0][3] - b0.layer_r(b0.sea.unwrap_or(0.0)) as f32;
            let gas = [[dens, high, 0.0, 600.0], [1.0, 2500.0, 0.45, 1.0], [on.max(0.0), 1.0, 0.0, flash]];
            // (its height and foot go over to the fog's by the fog's share of it, so a thin fog moves the mist little)
            let both = |[a, b, c]: [[f32; 4]; 3]| {
                let k = 0.6 * dens / (a[0] + 0.6 * dens);
                [[a[0] + 0.6 * dens, a[1] + (high - a[1]) * k, a[2], a[3]], b, [c[0] + (on.max(0.0) - c[0]) * k, c[1], c[2], c[3]]]
            };
            (vfog.map(both), Some(gas))
        } else {
            (vfog, vfog)
        };
        let mut veil = veil;
        if vfog.is_some() {
            veil[1][3] *= 0.4;
        }
        // Traced scene's lanes (6b): bodies with chunks or players, nearest first; rays read their lane from rot1.w.
        {
            // (by slot: an instance's body is its slot, a proxy's its body)
            let near: Vec<(usize, f64)> = lists.insts.iter().map(|i| i.body as usize).chain(proxies.iter().filter_map(|p| crate::gpu::slot(p.body))).map(|s| (s, body_dist[of_slot[s] as usize])).collect();
            let rt = self.rt.as_mut().unwrap();
            rt.lanes = rt::lanes(&rt.lanes, &near);
            for (b, lane) in g.bodies.iter_mut().zip(rt.lanes) {
                b.rot[1][3] = if lane == rt::NO_LANE { -1.0 } else { lane as f32 };
            }
        }
        let rows = crate::gpu::eclipse_masks_by_receiver(&g);
        g.eclipse = crate::gpu::eclipse_words(crate::gpu::eclipse_union(&rows));
        gpu.queue.write_buffer(&gpu.ecl_buf, 0, bytemuck::cast_slice(&rows));
        // (after the eclipses: it is no other body to cast one)
        if let Some((bi, eye)) = crate::rigid::far_out(&self.world, self.view_at()) {
            let mut b = g.bodies[crate::gpu::slot(bi as u16).expect("the nearest has one")];
            b.cam_hi = (cams[bi].0 - self.world.bodies[bi].centre - eye).as_vec3().into();
            (b.cam_lo, b.rot[1][3], b._p[1], b.glow[3]) = ([0.0; 3], -1.0, -2.0, 0.0);
            g.bodies[crate::rigid::EYE_SLOT] = b;
        }
        gpu.queue.write_buffer(&gpu.globals, 0, bytemuck::bytes_of(&g));
        self.see_rocks(cf, p.pos, vp, &view.planes, sun, sun_light);
        let gpu = self.gpu.as_ref().unwrap();
        self.slots.sweep(self.streamer.frame);
        lists.upload(gpu);
        let deck = cl[0][3] + crate::weather::CL_BASE as f32;
        self.flames.upload(gpu, crate::rigid::on_body(&self.world, p.pos, DQuat::IDENTITY).1, deck, t as f32 % 3600.0, tune.2[3].max(0.0) + tune.3[1].abs());

        let mut sky = wgpu::Color { r: sky_c.x as f64, g: sky_c.y as f64, b: sky_c.z as f64, a: 1.0 };
        if self.shot.is_some() && !self.args.0.contains_key("stops") {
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
        let gbsplit = self.args.get("gbsplit", 0) == 1;
        let ts_use = self.gpu_times(measuring, gbsplit);
        let gpu = self.gpu.as_ref().unwrap();
        // (its own handle of the query set: `gpu` is taken again below when the TLAS grows)
        let stamps = Stamps { slot: ts_use, qs: gpu.ts.as_ref().map(|t| t.0.clone()), split: gbsplit };
        stamps.at(&mut enc, 0);
        let rt = self.rt.as_mut().unwrap();
        rt.record(&gpu.device, &gpu.queue, &mut enc, &lists.insts, &proxy_tris, &proxies);
        let rt_pending = rt.pending;
        // The sun's shadows kept between frames (sunkeep.rs; `sun_keep=n` one place in n traced a frame, 0 off): anew
        // where a player stands or a near chunk was just built, the players first, then the nearest chunks
        {
            let from = |b: usize, v: DVec3| (cams[b].1 * (v - cams[b].0)).as_vec3();
            let ball = |v: Vec3, r: f32| [v.x, v.y, v.z, r];
            let near = |l: &mut Vec<[f32; 4]>| l.sort_by(|a, b| Vec3::from_slice(a).length().total_cmp(&Vec3::from_slice(b).length()));
            let mut balls: Vec<[f32; 4]> = proxies.iter().map(|q| {
                let b = q.body as usize;
                let (mid, r) = self.sun_keep.body_ball(q, q.id == self.globe.id);
                ball(from(b, self.world.bodies[b].centre + mid), r)
            }).collect();
            near(&mut balls);
            balls.truncate(crate::gpu::SK_BALLS / 2);
            let mut fresh: Vec<[f32; 4]> = rt.fresh.iter().map(|&(s, face, base)| {
                let bi = of_slot[s as usize] as usize;
                let b = &self.world.bodies[bi];
                let at = b.dir(face as usize, base[0] as f64 + 16.0, base[1] as f64 + 16.0) * b.layer_r((base[2] + b.mantle) as f64 + 16.0) + b.centre;
                ball(from(bi, at), 32.0)
            }).collect();
            near(&mut fresh);
            balls.extend(fresh);
            // (none kept in a shot: what loading traced is never filmed, and a view is the same from run to run)
            let every = if gpu.device.features().contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST) && self.settings.on(S::RayTracing) && self.shot.is_none() { self.args.get("sun_keep", if self.settings.on(S::KeepShadows) { crate::sunkeep::EVERY } else { 0 }) } else { 0 };
            let kept = self.sun_keep.next(every, vp, p.pos, cf, sun_at.normalize(), [crate::gpu::sw(), crate::gpu::sh()], &balls);
            gpu.queue.write_buffer(&gpu.globals, std::mem::offset_of!(Globals, kept) as u64, bytemuck::bytes_of(&kept));
            // the half this frame writes holds no answer of an older one where nothing is kept (sky, models, water)
            if every > 0 {
                let half = u64::from(kept.size[2]) * u64::from(kept.size[3]) * 8;
                enc.clear_buffer(&gpu.sk_buf, u64::from(kept.size[1]) * 8, Some(half));
            }
            // (reset also with nothing kept, or the last list would be traced for ever)
            gpu.queue.write_buffer(&gpu.sk_asks, 0, bytemuck::cast_slice(&[0u32, 0, 1, 1]));
        }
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
        self.drawn.rt_pending = rt_pending;
        stamps.at(&mut enc, 1);
        lap!("rt");
        let scene = Scene { p: &p, vp, jit, cf, air, sky, flash, in_lava, tune, movers: &movers, cl, atmo, aur, murk: murk_gpu, deep: deep_gpu, aura, blaze, jets, veil, gas_fog, clouds_on, clouds_seen, aurora_on, ring, tl, vfog, frame: &frame, fview: &fview };
        self.draw_scene(&mut enc, &stamps, &lists, &scene);
        let gpu = self.gpu.as_ref().unwrap();
        stamps.at(&mut enc, 7);
        if let (Some(i), Some((qs, resolve, ring))) = (ts_use, &gpu.ts) {
            // only the slots written: an unwritten one sends wgpu down its slower deferred resolve every frame (under DLSS those before its own commands do)
            let n = if gbsplit { 19 + crate::gpu::SC_STAGES.len() - 1 } else { 8 };
            enc.resolve_query_set(qs, (i * TS_N) as u32..(i * TS_N + n) as u32, resolve, (i * 256) as u64);
            enc.copy_buffer_to_buffer(resolve, (i * 256) as u64, &ring[i].0, 0, (n * 8) as u64);
            self.ts_frames[i] = self.streamer.frame;
        }
        // A shot waits exactly SHOT_FRAMES frames after loading, whatever the clock: bounce light settles by frames (a
        // shot beside a build came out dark, 2026-11-12); a quiet PC averaged more than a busy one (ADR 0073).
        let cap_at = if self.shot.is_some() { 0.0 } else { self.next_cap };
        let film = self.shot.is_some() || self.args.get("capture_ms", 0.0) > 0.0;
        let settled = self.shot.is_none() || self.streamer.frame - self.loaded_frame >= self.args.get("settle", 0u64) && (!self.stops.is_empty() || bench::shot_settled(self.streamer.frame - self.loaded_frame));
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
        // a picture for the player (ADR 0625, `photo`): a buffer of its own, read and written on a thread of its own
        let photo = (self.photo_grab && self.loaded_at.is_some()).then(|| crate::photo::Shot::new(&gpu.device));
        if let Some(p) = &photo {
            enc.copy_texture_to_buffer(
                frame.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &p.buf,
                    layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row_bytes()), rows_per_image: Some(h()) },
                },
                wgpu::Extent3d { width: w(), height: h(), depth_or_array_layers: 1 },
            );
        }
        lap!("encode");
        let tsub = Instant::now();
        let before = self.gi.as_mut().map(|g| std::mem::take(&mut g.before)).unwrap_or_default();
        gpu.queue.submit(before.into_iter().chain([enc.finish()]));
        let sub = tsub.elapsed().as_secs_f64();
        lap!("submit");
        if let Some(p) = photo {
            p.save("screenshots", matches!(gpu.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb), self.photo_said.0.clone());
            self.photo_taken();
        }
        let gpu = self.gpu.as_ref().unwrap();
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
            (self.bug_grab, self.bug, self.bug_about) = (false, Some(String::new()), 0);
        }
        if view_now {
            self.view_send();
        }
        if cap_now && !self.stops.is_empty() {
            if self.next_stop() {
                self.finish();
            }
        } else if cap_now && self.shot.is_some() {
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
        if self.f3 && self.streamer.frame.is_multiple_of(30) {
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
            // Frames over the budget name where time went (ADR 0004); GPU stages are read back a frame late.
            if dt as f32 * 1000.0 > crate::bench::FRAME_MS && s.spikes.len() < 50 {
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
            s.draws += lists.args.len() as u64;
            s.quads += lists.nquads;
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
        if self.streamer.frame.is_multiple_of(30) && self.args.get("stream_log", 0) == 1 {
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
        if self.loaded_at.is_none() {
            self.settle(&p, &st, rt_pending);
        }
        lap!("tail");
        self.seg_prev = seg;
        let end = mark;
        self.tail_prev = (end - tail0).as_secs_f64();
        self.frame_end = Some(end);
    }
}

/// Where the two nozzles are of a jetpack worn by one whose feet are at `feet` and whose body faces `fwd`, as `models::dress` hangs it on the back:
/// between those of the lowest slung (a gorilla) and the highest (a mandrill), a hand off either at most.
pub(crate) fn nozzles(feet: DVec3, fwd: DVec3, up: DVec3) -> [DVec3; 2] {
    let ahead = fwd.reject_from(up).normalize_or_zero();
    [-0.19, 0.19].map(|side| feet + up * 0.4 - ahead * 0.42 + ahead.cross(up) * side)
}

impl crate::app::App {
    /// Player `by`'s jetpack pushes (ADR 0402): a stream down out of each of its nozzles, the steam it breaks up into, and its hiss.
    fn jet_steam(&mut self, by: u32) {
        let mine = by == self.globe.id;
        let (feet, fwd, vel) = if mine { (self.me.pos, self.me.fwd, self.me.vel) } else {
            let Some(s) = self.seen.get(&by) else { return };
            let (feet, fwd, _) = s.at(Instant::now());
            (feet, fwd, s.vel())
        };
        let body = self.world.frame_at(feet);
        let Some(c) = self.world.bodies.get(body).map(|b| b.centre) else { return };
        let up = (feet - c).normalize_or(DVec3::Z);
        // (the way its body is drawn, which comes round after the look)
        let fwd = crate::watch::facing(&self.turned, by, body, fwd);
        // (a stream as long as goes by between two pushes, so it has no gaps)
        for at in nozzles(feet, fwd, up) {
            self.fx.play_named("jet", &fx::At::point(body as u16, at - up * 0.3 - c, vel - up * 6.0, 0.0));
            self.fx.play_named("jet steam", &fx::At::point(body as u16, at - up * 0.2 - c, vel - up * 3.0, 0.0));
        }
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

    /// A death event (ADR 0231): the body stays where it fell; an animal also cries (a player's is its hurt).
    fn died(&mut self, e: &engine::events::Event) {
        use engine::events::Event;
        let now = Instant::now();
        let corpse = match e {
            Event::Killed { id, kind, pos, fwd, .. } => {
                let Some(Some((model, _, scale))) = self.kinds.get(*kind as usize).cloned() else { return };
                let feet = DVec3::from_array(*pos);
                self.animal_struck(*kind, feet, true);
                // its last drawn place, so it falls where it was seen
                let feet = self.animal_at(*id, now).unwrap_or(feet);
                let fwd = self.watch.get(id).map_or(DVec3::from_array(fwd.map(f64::from)), |w| w.1);
                let blow = self.blow_on(*id, feet, scale, now);
                self.animals.remove(id);
                self.animal_hits.remove(id);
                self.blows.remove(id);
                // knocked away from the one who killed it, when that was you near it (ADR 0232)
                let up = (feet - self.world.bodies[0].centre).normalize_or(DVec3::Z);
                let away = (feet - self.me.pos).reject_from(up);
                let push = if away.length() < 8.0 { away.normalize_or_zero() * 2.5 } else { DVec3::ZERO } + up * 1.5;
                crate::models::Corpse { model, figure: false, id: *id, body: 0, feet, fwd, scale, push, blow, t: 0.0 }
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
                crate::models::Corpse { model, figure: true, id: *by, body, feet, fwd, scale: 1.0, push: side * 1.2 - fwd.reject_from(up).normalize_or_zero() * 0.5 + up, blow: None, t: 0.0 }
            }
            _ => return,
        };
        self.corpses.retain(|c| c.0.figure != corpse.figure || c.0.id != corpse.id);
        self.corpses.push((corpse, now));
    }

    /// The blow that hurt animal `id`, its feet at `feet`: this player's own click of just now, or the nearest other player's within reach, at its
    /// middle; the place it came from as seen from its feet, and its way. None when nobody is near: a fall, thirst or another animal.
    pub(crate) fn blow_on(&self, id: u32, feet: DVec3, scale: f32, now: Instant) -> Option<(DVec3, DVec3)> {
        if let Some((from, way, _)) = self.blows.get(&id).filter(|b| now.duration_since(b.2).as_secs_f32() < BLOW_S) {
            return Some((*from, *way));
        }
        let up = engine::phys::up(&self.world, feet);
        // (the roster has this player too, a second old)
        let eyes = self.seen.iter().filter(|(id, s)| **id != self.globe.id && s.hurt < 255).map(|(_, s)| s.at(now).0 + up * engine::phys::EYE - feet);
        let from = eyes.filter(|e| e.length() < engine::herds::HIT_REACH + 1.5).min_by(|a, b| a.length().total_cmp(&b.length()))?;
        Some((from, up * 0.45 * scale as f64 - from))
    }

    /// Animal `id`'s spot (ADR 0083): lerped over a tick and a half, so late views don't stall it (`looks::NEAR_SPAN`).
    pub(crate) fn animal_at(&self, id: u32, now: Instant) -> Option<DVec3> {
        let (a, from, at) = self.animals.get(&id)?;
        let k = (now.duration_since(*at).as_secs_f64() * engine::net::TICK_HZ / 1.5).min(1.0);
        Some(from.lerp(DVec3::from_array(a.pos), k))
    }
}

/// How long after this player's click the hurt it did may come, in seconds.
pub(crate) const BLOW_S: f32 = 1.5;

/// Whether the hand shows, lower right (ADR 0115): in play, no hammer or bucket up, no F3, not title, not dead.
fn hand_shown(play: bool, tool: bool, f3: bool, home: Menu, menu: Option<Menu>) -> bool {
    play && !tool && !f3 && home != Menu::Title && menu != Some(Menu::Dead)
}

/// Whether the frame omits the world: the globe map or a pilot's "Where to?" open with HUD on, unless `map_world=1` (ADR 0534).
fn map_hides_world(menu: Option<Menu>, hud: bool, map_world: bool) -> bool {
    menu == Some(Menu::Globe) && hud && !map_world
}

impl App {
    /// The map covers the whole screen now: the world behind it is not drawn.
    pub(crate) fn map_only(&self) -> bool {
        map_hides_world(self.menu, self.args.get("hud", 1) == 1, self.args.get("map_world", 0) != 0)
    }
    /// Hand drawn at lower right: `hand_shown` unless hidden (spectator, third person, telescope, dev scope).
    pub(crate) fn hand_shown_now(&self) -> bool {
        hand_shown(self.run == "play", self.hammer, self.f3, self.home(), self.menu) && (!self.spectator || self.watched_id().is_some()) && !self.third() && self.scope.is_none() && self.drone.is_none() && self.avatar.is_none() && !self.looking && self.helm.is_none() && self.rover_in().is_none_or(|r| r.1 != 0)
    }
}

/// Two music voices: the title's (`music.menu`) and a world's. Music plays only with someone at the window and no
/// `acts=` script: tests, benchmarks, shots and gate runs stay silent.
fn music_voices(title: bool, onscreen: bool, scripted: bool) -> (bool, bool) {
    let listen = onscreen && !scripted;
    (listen && title, listen && !title)
}

/// `field=` scales the home's field for this run (0164-magnetic-field); a non-finite value reads as 1, a number is held
/// to 0..10 (at 10 the oval is 6 degrees from the pole, its band clear of it).
pub(crate) fn field_scale(args: &Args) -> f64 {
    let f: f64 = args.get("field", 1.0);
    if f.is_finite() { f.clamp(0.0, 10.0) } else { 1.0 }
}

/// Far points and giant disc for the sky shader (`Globals::far`, `gas`, `gas2`): the angle a far point hands its disc
/// (`sky::disc_share`); a `held` body keeps its point HELD_HAND times longer, 6 to 16 px not 1.5 to 4, so a coming
/// ground shows it.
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

/// Far points and giant disc (step 6a): `Globals::far` by slot, `gas`, `gas2`, and points of slotless bodies (ADR 0359:
/// past the 256 nearest, a point is all they show). Each by `sky::point_light` from the inertial `eye`, in its row's
/// colour; none where another body is in the way (`sky::hidden`) or the sky is light (`sky_c`); the giant's slot only
/// while its disc is a pixel or more, in the frustum, not wholly behind a body. `px`: pixel angle; `ctrs`: body centres
/// from the camera; w: radius (`BodyGpu::ctr`); `planes`: camera-centred frustum; `field`: the `field=` scale.
pub(crate) fn far_lights(world: &World, eye: DVec3, sky_c: Vec3, px: f64, ctrs: &[[f32; 4]], planes: &[Vec4; 6], field: f64, storm: f64, held: &[bool]) -> ([[f32; 4]; MAX_BODIES], Vec<crate::gpu::GiantGpu>, [f32; 4], Vec<crate::gpu::FarGpu>) {
    let t = world.time;
    let sun = world.sky.sun(t);
    let balls: Vec<(DVec3, f64)> = (0..world.bodies.len()).map(|i| (world.pose(i, t).centre, world.bodies[i].radius)).collect();
    let home_sun = (balls[0].0 - sun).length();
    let x = (sky_c.dot(Vec3::new(0.3, 0.5, 0.2)) as f64 - 0.004) / (0.08 - 0.004);
    let dark = 1.0 - x.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    // (by slot, ADR 0356; gas2.y the slots in use, the sky's loops)
    let (mut far, mut giants, gas2, mut points) = ([[0.0; 4]; MAX_BODIES], Vec::<(f64, crate::gpu::GiantGpu, Option<usize>)>::new(), [0.0, world.bodies.len().min(MAX_BODIES) as f32, 0.0, 0.0], Vec::new());
    for (i, &(c, r)) in balls.iter().enumerate() {
        let slot = crate::gpu::slot(i as u16);
        let dist = (c - eye).length();
        // (inside a giant its clouds are still drawn, round the camera; no disc: `giant`)
        if let (true, true, Some(s)) = (dist <= r, world.bodies[i].gas, slot) {
            giants.push((dist, giant_gpu(&world.rows[i], r, ring_rate(world, i), t, [s as f32, giant_turn(world, i, world.time), 1.0, 0.0], 0.0), None));
        }
        if dist <= r {
            continue;
        }
        let phase = (sun - c).normalize().dot((eye - c).normalize());
        // `held` body keeps its point till its disc is 6 to 16 px across (`held_px`), so no frame shows neither.
        let b = engine::sky::point_light(r, dist, home_sun / (c - sun).length(), phase, held_px(px, held.get(i) == Some(&true)), dark);
        // a molten world shines by itself, on its night side too (`gpu::MOLTEN_LIGHT`: three full moons' light in orange)
        // (none from Titan's slush; told also while its middle is hidden, as part of its disc still shows)
        let blaze = if world.bodies[i].cold_melt() { 0.0 } else { world.bodies[i].blaze() };
        if let Some(s) = slot {
            far[s][3] = blaze as f32;
        }
        let hot = if blaze > 0.0 { engine::sky::point_light(r, dist, (3.0 * blaze).sqrt(), 1.0, held_px(px, held.get(i) == Some(&true)), dark) } else { 0.0 };
        // a dark slotless body needs no occlusion test; the rest test the others in place (no list a body: 1024
        // bodies would copy a million balls a frame)
        let covered = (slot.is_none() && b.max(hot) <= 0.0) || engine::sky::hidden(eye, c, &balls[..i]) || engine::sky::hidden(eye, c, &balls[i + 1..]);
        // (a planet whose middle a moon covers still shows its rings to either side: the moon is drawn over them)
        if covered && world.rows[i].rings.is_empty() {
            continue;
        }
        let (b, hot) = if covered { (0.0, 0.0) } else { (b, hot) };
        let ember = crate::gpu::MOLTEN_LIGHT / crate::gpu::MOLTEN_LIGHT.x;
        let col = Vec3::from(world.rows[i].colour) * b as f32 + ember * hot as f32;
        let b = b.max(hot);
        // (w: how much of it blazes, for its aureole: shader_sky_fx.wgsl `moon_aureole`)
        let lit = [col.x, col.y, col.z, blaze as f32];
        // every lit point the sky draws, slotted or not, in one list (fs_sky loops it alone): only those whose glow
        // reaches the view (the shader's pixel up to twice `px`, its glow out to 3 of its widths: 10 `px` a sqrt of
        // its brightness over the cap is past it), w 1 for the giant drawn (its own disc never hides it)
        let ctr = Vec3::new(ctrs[i][0], ctrs[i][1], ctrs[i][2]);
        let reach = (10.0 * px * (col.max_element() as f64).max(1.0).sqrt()).min(1.0) as f32 * ctr.length();
        if b > 0.0 && points.len() < crate::gpu::MAX_FAR && planes.iter().all(|p| p.truncate().dot(ctr) + p.w >= -reach) {
            points.push(crate::gpu::FarGpu { pos: ctrs[i], col: [lit[0], lit[1], lit[2], 0.0] });
        }
        let Some(s) = slot else {
            continue;
        };
        far[s] = lit;
        if world.bodies[i].gas {
            let share = engine::sky::disc_share(r, dist, px);
            // (its rings reach as far as the outermost one's edge)
            let wide = world.rows[i].rings.iter().fold(1.0, |m, e| e.outer.max(m)) * r as f32;
            let seen = planes.iter().all(|p| p.truncate().dot(ctr) + p.w >= -wide);
            if share > 0.0 && seen {
                let (colat, bright) = crate::aurora::oval(world, i, field, storm);
                let own = (points.last().is_some_and(|p| p.pos == ctrs[i])).then(|| points.len() - 1);
                giants.push((dist, {
                    let mut g = giant_gpu(&world.rows[i], r, ring_rate(world, i), t, [s as f32, giant_turn(world, i, world.time), share as f32, colat as f32], (bright * (1.0 - crate::aurora::near(world, i, dist))) as f32);
                    let p = crate::aurora::pole(world, i, g.at[1] as f64);
                    g.pole[..3].copy_from_slice(&p.as_vec3().to_array());
                    g
                }, own));
            }
        }
    }
    // the nearest few, the farthest of them first: each is drawn over those behind it
    giants.sort_by(|a, b| a.0.total_cmp(&b.0));
    giants.truncate(crate::gpu::MAX_GIANTS);
    giants.reverse();
    for (k, g) in giants.iter().enumerate() {
        if let Some(p) = g.2 {
            points[p].col[3] = (k + 1) as f32;
        }
    }
    (far, giants.into_iter().map(|g| g.1).collect(), gas2, points)
}

/// How far a gas giant's bands have turned about its pole now, radians.
pub(crate) fn giant_turn(world: &World, i: usize, t: f64) -> f32 {
    let day = world.rows[i].day.map_or(f64::INFINITY, |d| d * engine::sky::DAY);
    (std::f64::consts::TAU * t.rem_euclid(world.sky.repeat) / day).rem_euclid(std::f64::consts::TAU) as f32
}

/// Seconds the clouds' eddies ride the winds before fresh ones take over (shader_sky_fx.wgsl `GI_CARRY`).
const GIANT_CARRY: f64 = 240.0;
/// The storm's arms turn at this share of its rim's wind.
const ARMS_TURN: f64 = 0.75;

/// The rings' clock starts again after so many seconds: their finest grain is another then (shader_sky_fx.wgsl `ring_near`, whose lumps live 128 s).
const RING_CLOCK: f64 = 4096.0;
/// Turns a second of what goes round body `i` at its own radius; at `r` radii it is so much over r^1.5.
pub(crate) fn ring_rate(world: &World, i: usize) -> f64 {
    (engine::orbit::mu(world, i) / world.bodies[i].radius.powi(3)).sqrt() / std::f64::consts::TAU
}

/// A gas giant's row as the sky's shader draws it (`GiantGpu`), `r` m in radius, its rings going round at `rate` (`ring_rate`), at time `t`, at `at` with an aurora of brightness `glow`.
/// Its clouds go with its air's own winds (`[body.deep]`); one without that air keeps them still.
fn giant_gpu(row: &engine::bodies::Row, r: f64, rate: f64, t: f64, at: [f32; 4], glow: f32) -> crate::gpu::GiantGpu {
    use std::f64::consts::TAU;
    let vw = |c: [f32; 3], w: f64| [c[0], c[1], c[2], w as f32];
    let v = |c: [f32; 3]| vw(c, 0.0);
    let blows = |z: f64| row.deep.as_ref().map_or(0.0, |d| d.band(z));
    let mut g = crate::gpu::GiantGpu { at, look: [glow, 2.0, row.rings.len() as f32, 9.0], ..bytemuck::Zeroable::zeroed() };
    g.bands = [v(row.colour); engine::bodies::BANDS];
    if let Some(c) = &row.clouds {
        let n = c.bands.len() as f64;
        for (k, (b, &col)) in g.bands.iter_mut().zip(&c.bands).enumerate() {
            *b = vw(col, blows((k as f64 + 0.5) / n * 2.0 - 1.0));
        }
        (g.look[1], g.look[3]) = (c.bands.len() as f32, c.ovals.map_or(9.0, f32::to_radians));
        // (the ovals ride the wind of their own latitude)
        let lat = c.ovals.map_or(0.0, |o| (o as f64).to_radians());
        let carried = blows(lat.sin()) / (r * lat.cos()) * t;
        g.wind = [c.torn, c.eddies, c.polygon as f32, carried.rem_euclid(TAU) as f32];
        if let Some(s) = &c.storm {
            g.storm = [s.at[0], s.at[1], s.size[0], s.size[1]].map(f32::to_radians);
            let wind = row.deep.as_ref().and_then(|d| d.storm.as_ref()).map_or(0.0, |s| s.wind);
            let rim = r * (s.size[0] as f64 * s.size[1] as f64).sqrt().to_radians();
            let turned = (wind / (rim + 1.0) * ARMS_TURN * t).rem_euclid(TAU);
            (g.eye, g.arms, g.collar) = (vw(s.eye, (t / GIANT_CARRY).rem_euclid(256.0)), vw(s.arms, turned), vw(s.collar, wind));
        }
    }
    // (the thick clouds of dust first: the shader marches those alone)
    let clouds = row.rings.iter().filter(|r| r.thick > 0.0);
    g.pole[3] = clouds.clone().count() as f32;
    for (k, r) in clouds.chain(row.rings.iter().filter(|r| r.thick == 0.0)).enumerate() {
        g.rings[k] = [r.inner, r.outer, r.depth, r.grain];
        g.ring_col[k] = vw(r.colour, r.dust as f64);
        let mid = (r.inner + r.outer) as f64 / 2.0;
        g.ring_more[k] = [r.thick, r.clumps, r.spokes, (rate / mid.powf(1.5) * t).rem_euclid(1.0) as f32];
    }
    // (what they send back to the planet: the wide, thick, pale ones)
    let shine: f32 = row.rings.iter().map(|r| (r.outer - r.inner) * (1.0 - (-2.0 * r.depth).exp()) * r.colour[1]).sum();
    let flat = row.rings.iter().filter(|r| r.thick == 0.0).fold(0.0, |m, r| r.outer.max(m));
    g.ring_go = [rate as f32, t.rem_euclid(RING_CLOCK) as f32, 0.03 * shine, flat];
    if let Some(a) = &row.aurora {
        g.glow = v(a.low);
    }
    g
}

/// Lava fog per metre inside: gone within a metre (98 % at 1 m).
const LAVA_FOG: f32 = 4.0;
/// The fog per metre with the eye under water (ADR 0071): thick by 12 m.
const WATER_FOG: f32 = 0.09;
/// Under liquid methane, amber and murkier with soot: over 0.2 the shaders take the fog for it (post.wgsl, shader_sky_fx.wgsl).
const METHANE_FOG: f32 = 0.3;

/// Fluid fog per metre at world point `eye`: water's, lava's negative (the composite's sign, post.wgsl), 0 in air.
/// Volumetric fog (ADR 0275, shader.wgsl `FogU`): None if off or airless; `level` 1 low, 2 high; `sun_h` sun height;
/// `air` at camera; `k` multiplier (`fog_k=`); `ground` height over the sea under the camera. Shadow rays: one every
/// this many steps.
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
    if world.lava_at(eye) {
        -LAVA_FOG
    } else if world.water_surface(eye).is_some() {
        if engine::depths::at(world, eye).is_some() { crate::ocean::FOG } else { WATER_FOG }
    } else if world.fluid_surface(eye).is_some_and(|(_, k)| engine::fluids::FLUIDS.kind("methane") == Some(k)) {
        METHANE_FOG
    } else {
        0.0
    }
}

/// How much of the home planet's debris ring is drawn (post.wgsl `ring`), 0 to 1: thrown up by the strike that melted
/// all of it (`Melt::whole`), spread into a ring over its first 5 minutes. Only drawn: nothing of it is simulated.
fn ring_post(world: &World, t: f64) -> f32 {
    let b = &world.bodies[0];
    b.melts().iter().filter(|m| m.end > b.radius * std::f64::consts::PI).map(|m| ((t - m.born) / 300.0).clamp(0.0, 1.0) as f32).fold(0.0, f32::max)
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

/// Where the last of a planet's sky is gone, metres over its datum (atmo.wgsl `ATMO_TOP`).
const SKY_TOP: f64 = 2500.0;
/// The share of a planet's sky still round an eye `up` metres over its datum: as good as in step with the height near the ground, then
/// ever slower to nothing at `SKY_TOP`, so a climb has no height where the sky ends.
fn sky_left(up: f64) -> f32 {
    (1.0 - up / SKY_TOP).clamp(0.0, 1.0).powi(2) as f32
}

/// The look of an air whose cloud or haze never opens (murk.wgsl): its closed deck's foot and top over the datum, m, and under it a haze.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Murk {
    deck: (f32, f32),
    /// How far one sees in the haze at the ground, m (light falls to a third), and by how many metres up it thins to a third.
    see: f32,
    thin: f32,
    /// How much its deck's billows differ, 1 heaped cloud, 0 an even haze.
    heaped: f32,
    /// The share of the sun's beam that comes through, and of the sky's light.
    sun: f32,
    light: f32,
    /// The sky and the haze by day and by night, and the deck's top in the sun.
    sky: [Vec3; 2],
    haze: [Vec3; 2],
    top: Vec3,
}

/// The pressure past which an air has one, Pa.
const MURK_PA: f64 = 1e6;
/// Venus's. Her own deck hangs at 48 to 70 km; here as low as a planet of 4 km can carry it, over all but the highest peaks. The ground's
/// horizon is some 115 m off at the eye's height, so a haze of half a kilometre was not seen at all (2026-12-23). A dim orange by
/// day, no more than an overcast lets down; by night the faint red of ground at 460 C, so a night of a day and more of play
/// is dark but not black. Some 3 % of the sun comes straight through (her landers' pictures).
const VENUS: Murk = Murk {
    deck: (420.0, 700.0),
    see: 65.0,
    thin: 75.0,
    heaped: 1.0,
    sun: 0.03,
    light: 0.4,
    // (never redder than 2.5 times its blue: `sky_colour` takes such a sky for a molten world's)
    sky: [Vec3::new(0.66, 0.43, 0.27), Vec3::new(0.19, 0.115, 0.078)],
    haze: [Vec3::new(0.76, 0.48, 0.23), Vec3::new(0.17, 0.09, 0.045)],
    top: Vec3::new(0.98, 0.88, 0.66),
};
/// Titan's: soot the sun makes of methane high up hangs in a thick orange shell nothing shows through from space, and under it the air is
/// clear enough to see a few hundred metres of land (Huygens's pictures from under 30 km). shortcut: the light is an
/// overcast day's, not the thousandth of Terra's it is there, so the land can be seen at all.
const TITAN: Murk = Murk {
    deck: (560.0, 980.0),
    see: 520.0,
    thin: 260.0,
    heaped: 0.3,
    sun: 0.16,
    light: 0.55,
    sky: [Vec3::new(0.74, 0.485, 0.30), Vec3::new(0.034, 0.024, 0.016)],
    haze: [Vec3::new(0.80, 0.50, 0.20), Vec3::new(0.026, 0.017, 0.009)],
    top: Vec3::new(0.95, 0.63, 0.24),
};

/// The jets of body `b`'s geysers as plume.wgsl takes them, seen from `eye` (its frame) and turned into the camera's by `m`, at world
/// time `t`: those that blow, up to 16. Drawn half as high again as their gas carries an ape: the grains fly on.
pub(crate) fn plumes(b: &engine::world::Body, soot: bool, eye: DVec3, m: glam::DMat3, t: f64) -> crate::gi::Jets {
    let mut out = [[0.0; 4]; 65];
    let mut n = 0;
    for j in b.jets.iter().take(16) {
        let blows = j.blows(t) as f32;
        if blows <= 0.0 {
            continue;
        }
        // (its foot is not known before the world's ground is there)
        let foot = if j.foot > 0.0 { j.foot } else { b.radius };
        let at = |v: DVec3, w: f64| (m * v).as_vec3().extend(w as f32).to_array();
        // clean ice from an icy world without air, soot from one whose thin air holds the dust up (Triton's)
        let colour = if soot { [0.34, 0.29, 0.28] } else { [0.93, 0.97, 1.0] };
        let k = 1 + 4 * n;
        out[k] = at(b.centre + j.mouth * foot - eye, blows as f64);
        out[k + 1] = at(j.mouth + j.wind * j.lean, 1.5 * j.high);
        out[k + 2] = at(j.mouth, j.wide);
        out[k + 3] = [colour[0], colour[1], colour[2], j.flare as f32];
        out[0][3] = foot as f32;
        n += 1;
    }
    out[0][0] = n as f32;
    out[0][1] = t.rem_euclid(3600.0) as f32;
    out
}

/// The murk of a world by its air at the datum and whether it is one of ice; None: its sky opens.
pub(crate) fn murk_of(gases: Option<engine::bodies::Gases>, air: bool, icy: bool) -> Option<&'static Murk> {
    match gases {
        Some(g) if air && icy && g.pa > 1e5 => Some(&TITAN),
        Some(g) if air && g.pa > MURK_PA => Some(&VENUS),
        _ => None,
    }
}

impl Murk {
    /// The share of that air's own light and sky at `up` metres over the datum: whole up to the deck's foot, none over its top.
    pub(crate) fn under(&self, up: f64) -> f32 {
        let x = ((self.deck.1 - up as f32) / (self.deck.1 - self.deck.0)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }
    /// How much of the view the haze takes a metre, under `open` sky; under a roof a quarter of it, so a cave is no glowing fog.
    pub(crate) fn takes(&self, open: f32) -> f32 {
        (0.25 + 0.75 * open.clamp(0.0, 1.0)) / self.see
    }
    /// The haze's own colour by the day's share.
    pub(crate) fn colour(&self, day: f32) -> Vec3 {
        self.haze[0] * day + self.haze[1] * (1.0 - day)
    }
    /// The sky under a share `murk` (0 to 1) of it: one colour from edge to edge by day, a little of the sun coming straight through, its light all
    /// from the sky; (the sky's colour, the sun's share, the sky's, the grey).
    pub(crate) fn sky(&self, sky: Vec3, (sun, light, grey): (f32, f32, f32), day: f32, murk: f32) -> (Vec3, f32, f32, f32) {
        let to = |a: f32, b: f32| a + (b - a) * murk;
        (sky.lerp(self.sky[0] * day + self.sky[1] * (1.0 - day), murk), to(sun, self.sun), to(light, self.light), grey.max(murk))
    }
}

/// The height over the datum the haze lies at round direction `d`, m, `top` the ground's radius: the mean of the country some 250 m
/// about, or 25 m under the hill one stands on where that is higher, so high ground and hilltops are as foggy as the plains
/// (from the datum alone the haze was gone 150 m up, 2026-12-23). Means of many places, so it glides as one walks or flies.
pub(crate) fn murk_foot(radius: f64, d: DVec3, top: impl Fn(DVec3) -> f64) -> f64 {
    let a = d.any_orthonormal_vector();
    let c = d.cross(a);
    let ring = |m: f64| (0..6).map(|k| { let t = (k as f64 * 60.0).to_radians(); top((d + (a * t.cos() + c * t.sin()) * (m / radius)).normalize()) - radius }).sum::<f64>() / 6.0;
    let near = (top(d) - radius + ring(12.0) + ring(25.0)) / 3.0;
    let wide = (near + ring(120.0) + ring(250.0)) / 3.0;
    wide.max(near - 25.0).max(0.0)
}

/// The sky of a world of dust storms (Mars) as `dusty` gives one: (the sky's colour, the sun's direct light, the sky's light). By day the
/// tan the fine dust always in her air gives it, `lit` the day's share; in a storm (`storm` 0 to 1) a dark brown, the sun down to the
/// share `light` and the sky's own light to half.
pub(crate) fn dust_sky_of(lit: f32, storm: f32, light: f32) -> (Vec3, f32, f32) {
    let c = Vec3::new(0.60, 0.42, 0.30).lerp(Vec3::new(0.40, 0.26, 0.17), storm);
    (c * lit + Vec3::new(0.012, 0.011, 0.018), light, 1.0 - 0.5 * storm)
}

/// How much of the view that air takes a metre: 6 km in the calm, some 70 m at a storm's height, and out of it (`open`, the sky's
/// share over the head: under a roof, in a lava tube) the calm's again.
pub(crate) fn dust_haze(storm: f32, open: f32) -> f32 {
    1.0 / 6000.0 + storm * open.clamp(0.0, 1.0) / 70.0
}

/// The load's view is in: every visible chunk drawn and no ray-tracing build pending, after the first walk. What the
/// load waits for is this, not an idle streamer: the drawn walk also asks for chunks behind the horizon, so `idle`
/// lags the view by far on a big world (perf-debt, 2026-12-04: a broken save waited out the 60 s cap).
pub(crate) fn view_complete(missing: u32, rt_pending: usize, frame: u64) -> bool {
    missing == 0 && rt_pending == 0 && frame > 10
}

/// Whether a run with no one at the window gives up on a lost surface: off-screen (a shot, a bench) it stops rather
/// than retrying each frame (a views batch hung its 240 s cap, 2026-12-04); on-screen it may come back. When the device
/// is `lost`, play on screen leaves by its event loop (`about_to_wait`), so the local server saves.
pub(crate) fn surface_gives_up(off_screen: bool, lost: bool, misses: u32) -> bool {
    off_screen && (lost || misses >= 3)
}

#[cfg(test)]
mod tests {
    /// Mars's sky is redder than blue by day and darker in a storm, never so red it reads as a molten world's (`sky_colour`: red over
    /// 2.5 times the blue); a storm closes the view, but not under a roof.
    #[test]
    fn marss_sky_is_tan_and_a_storm_darkens_and_closes_it() {
        use super::{dust_haze, dust_sky_of};
        let (calm, storm) = (dust_sky_of(1.0, 0.0, 1.0), dust_sky_of(1.0, 1.0, 0.08));
        assert!(calm.0.x > 1.5 * calm.0.z && storm.0.element_sum() < 0.7 * calm.0.element_sum() && storm.1 < 0.1 && calm.1 == 1.0);
        for c in [calm.0, storm.0] {
            assert!(c.x < 2.5 * c.z, "{c}");
        }
        assert!(dust_haze(1.0, 1.0) > 50.0 * dust_haze(0.0, 1.0) && dust_haze(1.0, 0.0) == dust_haze(0.0, 1.0));
    }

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

    use super::*;

    /// A molten Luna shone grey from Terra (bug 2026-12-25_23-55-32): she shines by herself, orange, and is as she was once cold.
    #[test]
    fn a_molten_moon_shines_orange() {
        let w = World::with_grid(1536, engine::bodies::moon_columns(1536), 1, None, None, 0.0, 7);
        let (c, r) = (w.pose(w.moon, w.time).centre, w.bodies[w.moon].radius);
        let eye = c - (w.sky.sun(w.time) - c).normalize() * r * 3000.0;
        let ctrs: Vec<[f32; 4]> = (0..w.bodies.len()).map(|b| { let c = (w.pose(b, w.time).centre - eye).as_vec3(); [c.x, c.y, c.z, w.bodies[b].radius as f32] }).collect();
        let light = |stage: Option<u8>| {
            if let Some(stage) = stage {
                w.bodies[w.moon].set_melt(engine::world::Melt { stage, ..engine::world::Melt::whole(DVec3::Y, r, r * 4.0, 0.0) });
            }
            far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &[Vec4::new(0.0, 0.0, 0.0, 1.0); 6], 1.0, 0.0, &[]).0[w.moon]
        };
        let before = light(None);
        let molten = light(Some(0));
        assert!(molten[0] > 0.1 && molten[0] > 2.0 * molten[1] && molten[1] > molten[2] && molten[3] == 1.0, "her night side: {molten:?}");
        assert_eq!(light(Some(engine::world::STEPS)), before, "cold again");
    }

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
        let (far, _, _, points) = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &planes, 1.0, 0.0, &[]);
        assert_eq!(points.iter().filter(|p| ctrs[256..].iter().any(|c| c[..3] == p.pos[..3])).count(), 144, "every body without a slot");
        for p in &points {
            assert!(p.pos.iter().all(|v| v.is_finite()) && p.col[..3].iter().all(|v| v.is_finite()) && p.col[..3].iter().sum::<f32>() > 0.0, "{p:?}");
        }
        assert!(points.iter().any(|p| p.pos == ctrs[255]), "slot 255's point in the list the sky loops");
        // a view of half the sky (x >= 0) keeps only the points whose glow reaches it
        let half = [Vec4::new(1.0, 0.0, 0.0, 0.0), planes[1], planes[2], planes[3], planes[4], planes[5]];
        let kept = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &half, 1.0, 0.0, &[]).3;
        let reach = |p: &crate::gpu::FarGpu| Vec3::from_slice(&p.pos[..3]).length() * 0.05;
        assert!(kept.iter().all(|p| p.pos[0] >= -reach(p)), "none far behind the view");
        assert!(kept.len() >= points.iter().filter(|p| p.pos[0] >= 0.0).count() && kept.len() < points.len(), "{} of {}", kept.len(), points.len());
        assert!(far[255][..3].iter().sum::<f32>() > 0.0, "slot 255's point as before");
    }

    /// Venus's sky is orange by day and a dim ember by night, never red enough to be drawn as a molten world's, with next to
    /// no sun straight through; out of her air, and under every other, nothing changes.
    #[test]
    fn a_murky_sky_is_orange_without_a_sun() {
        let sky = Vec3::new(0.45, 0.65, 0.95);
        assert_eq!(VENUS.sky(sky, (1.0, 0.9, 0.2), 1.0, 0.0), (sky, 1.0, 0.9, 0.2));
        let (day, sun, _, grey) = VENUS.sky(sky, (1.0, 1.0, 0.2), 1.0, 1.0);
        assert!(day.x > day.y && day.y > day.z && day.x <= 2.5 * day.z && sun < 0.05 && grey == 1.0, "{day}");
        let night = VENUS.sky(sky, (1.0, 1.0, 0.2), 0.0, 1.0).0;
        assert!(night.max_element() < 0.2 && night.x <= 2.5 * night.z, "{night}");
        let rows = engine::bodies::of(engine::world::GENERATION);
        let thick: Vec<&str> = rows.iter().filter(|r| murk_of(r.gases, r.air, r.makeup.kind == engine::bodies::Kind::Icy).is_some()).map(|r| r.name.as_str()).collect();
        assert_eq!(thick, ["Venus", "Titan"]);
        assert!(TITAN.sky.iter().all(|c| c.x > c.y && c.y > c.z && c.x <= 2.5 * c.z), "nor is Titan's taken for a molten world's");
        // (on Titan one sees the shore across a bay, and no farther than the next hills)
        assert!((-150.0 * TITAN.takes(1.0)).exp() > 0.7 && (-2500.0 * TITAN.takes(1.0)).exp() < 0.01);
    }

    /// The haze lies on the country, not on the datum: on a plateau at its height, on a hill near its top, never under the datum.
    #[test]
    fn venus_haze_lies_on_high_ground_too() {
        let r = 4000.0;
        assert_eq!((murk_foot(r, DVec3::Y, |_| r), murk_foot(r, DVec3::Y, |_| r - 50.0)), (0.0, 0.0));
        assert!((murk_foot(r, DVec3::Y, |_| r + 150.0) - 150.0).abs() < 1e-6);
        // a cone 200 m high with a foot 300 m wide
        let cone = |d: DVec3| r + 200.0 * (1.0 - d.angle_between(DVec3::Y) * r / 300.0).max(0.0);
        let at = |m: f64| murk_foot(r, DVec3::new(m / r, 1.0, 0.0).normalize(), cone);
        assert!((150.0..200.0).contains(&at(0.0)) && at(600.0) < 1.0, "{} {}", at(0.0), at(600.0));
        assert!((0..600).all(|m| (at(m as f64) - at(m as f64 + 1.0)).abs() < 1.5), "it glides");
    }

    /// The sky thins out over the whole climb: never more than a tenth of it in 100 m, and it ends without a kink where atmo.wgsl's air does.
    #[test]
    fn the_sky_fades_with_height_and_has_no_edge() {
        assert!(include_str!("atmo.wgsl").contains(&format!("const ATMO_TOP: f32 = {SKY_TOP:.1};")));
        assert_eq!((sky_left(-300.0), sky_left(SKY_TOP), sky_left(1e9)), (1.0, 0.0, 0.0));
        for k in 0..25 {
            let (a, b) = (sky_left(k as f64 * 100.0), sky_left(k as f64 * 100.0 + 100.0));
            assert!(a > b && a - b < 0.1, "{k}: {a} to {b}");
        }
        assert!(sky_left(SKY_TOP - 100.0) < 0.002);
    }

    /// Under the deck her air is whole and over it gone; from the ground the horizon (115 m off) is five sixths lost in the haze and
    /// a hill 300 m off all of it, while under a roof one still sees across a cave.
    #[test]
    fn venus_is_lost_in_haze_within_a_few_hundred_metres() {
        assert_eq!((VENUS.under(0.0), VENUS.under(VENUS.deck.0 as f64), VENUS.under(VENUS.deck.1 as f64), VENUS.under(1e9)), (1.0, 1.0, 0.0, 0.0));
        let left = |m: f32, open: f32| (-m * VENUS.takes(open)).exp();
        assert!(left(115.0, 1.0) < 0.2 && left(300.0, 1.0) < 0.02 && left(5.0, 1.0) > 0.9 && left(20.0, 0.0) > 0.9);
        let c = VENUS.colour(1.0);
        assert!(c.x > c.y && c.y > c.z);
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
            assert!((sun - (-tau).exp()).abs() < 1e-6, "the sun's beam at tau {tau}: {sun}");
            assert!(light < last.2 && c.length() < last.0.length() && c.x / c.z > last.0.x / last.0.z, "tau {tau}: {c} {light}");
            last = (c, sun, light);
        }
        assert!(last.0.length() < 0.01 && last.2 < 0.01, "a sky under tau 100 is dark");
    }

    /// The in-view test never hides an aurora that dense sampling finds on screen (over the horizon, at night), over
    /// many camera poses; it may draw one not there, and skips some (the equator at night, oval at 70 degrees).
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
            let fast = crate::aurora::seen(&frustum_planes(vp), sun.as_vec3(), &home_oval(ctr.as_vec3(), rot.map(|v| v.as_vec3()), post));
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
        let eq = crate::aurora::seen(&frustum_planes(vp), Vec3::new(0.0, -1.0, 0.0), &home_oval(Vec3::new(0.0, -3902.0, 0.0), [Vec3::X, Vec3::Y, Vec3::Z], [0.35, 1.0, 3900.0, 0.0]));
        assert!(!eq, "the equator at night: no aurora in view");
        // its cost on the frame thread: the worst case, every piece tested and none seen (debug build: an upper bound)
        let t = std::time::Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(crate::aurora::seen(&frustum_planes(vp), Vec3::new(0.0, -1.0, 0.0), std::hint::black_box(&home_oval(Vec3::new(0.0, -3902.0, 0.0), [Vec3::X, Vec3::Y, Vec3::Z], [0.35, 1.0, 3900.0, 0.0]))));
        }
        eprintln!("aurora::seen: {:.2} us a call", t.elapsed().as_secs_f64() * 1e3);
        eprintln!("seen {seen}, skipped {skipped}, drawn though not seen {wrongly_drawn} of 240");
    }

    /// What the shader takes for granted of a giant's rings: the thick clouds of dust stand first, as many as `pole.w` says, none is lost,
    /// `ring_go.w` is the farthest flat edge, and their clumps come round again after one time round.
    #[test]
    fn a_giants_thick_rings_stand_first() {
        for row in engine::bodies::of(u8::MAX).iter().filter(|r| r.gas()) {
            let (rate, big) = (1e-3, 1e4);
            let g = giant_gpu(row, big, rate, 0.0, [0.0; 4], 0.0);
            let (n, thick) = (g.look[2] as usize, g.pole[3] as usize);
            assert_eq!((n, thick), (row.rings.len(), row.rings.iter().filter(|r| r.thick > 0.0).count()), "{}", row.name);
            assert!((0..n).all(|k| (g.ring_more[k][0] > 0.0) == (k < thick)), "{}", row.name);
            assert_eq!(g.ring_go[3], (thick..n).fold(0.0, |m: f32, k| g.rings[k][1].max(m)), "{}", row.name);
            for r in &row.rings {
                let k = (0..n).find(|&k| g.rings[k] == [r.inner, r.outer, r.depth, r.grain]).unwrap();
                assert_eq!(g.ring_col[k], [r.colour[0], r.colour[1], r.colour[2], r.dust]);
                let round = ((r.inner + r.outer) as f64 / 2.0).powf(1.5) / rate;
                let later = giant_gpu(row, big, rate, round * 1.25, [0.0; 4], 0.0).ring_more[k][3];
                assert!((later - 0.25).abs() < 1e-4, "{}: {later}", row.name);
            }
        }
    }

    /// A giant's clouds go with the winds of its own air, its storm turns, and what holds no such air stands still.
    #[test]
    fn a_giants_clouds_go_with_its_winds() {
        let rows = engine::bodies::of(u8::MAX);
        let row = rows.iter().find(|r| r.name == "Jupiter").unwrap();
        let (deep, clouds) = (row.deep.as_ref().unwrap(), row.clouds.as_ref().unwrap());
        let at = |row, t| giant_gpu(row, 1e4, 1e-3, t, [0.0; 4], 0.0);
        let (a, b) = (at(row, 1000.0), at(row, 1010.0));
        for k in 0..clouds.bands.len() {
            assert_eq!(a.bands[k][3], deep.band((k as f64 + 0.5) / clouds.bands.len() as f64 * 2.0 - 1.0) as f32, "band {k}");
        }
        assert!(a.bands.iter().any(|b| b[3] > 50.0) && a.bands.iter().any(|b| b[3] < -20.0), "jets both ways");
        let wind = deep.storm.as_ref().unwrap().wind;
        assert_eq!(a.collar[3], wind as f32);
        let turned = (b.arms[3] - a.arms[3]).rem_euclid(std::f32::consts::TAU);
        assert!(turned > 0.1 && turned < 1.0, "the arms turn with the storm's wind: {turned}");
        assert!((b.eye[3] - a.eye[3] - 10.0 / GIANT_CARRY as f32).abs() < 1e-4);
        assert_ne!(a.wind[3], b.wind[3], "the ovals drift");
        // (a world a year old is as smooth as a new one)
        let old = at(row, 3e8);
        assert!(old.eye[3] < 256.0 && old.arms[3] < 6.3 && (0.0..6.3).contains(&old.wind[3]));
        let still = engine::bodies::Row { deep: None, ..row.clone() };
        assert_eq!((at(&still, 1000.0).arms, at(&still, 1000.0).bands), (at(&still, 1010.0).arms, at(&still, 1010.0).bands));
        assert!(include_str!("shader_sky_fx.wgsl").contains(&format!("const GI_CARRY: f32 = {GIANT_CARRY:.1};")), "one clock on both sides");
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

    /// The home's oval as `aurora::seen` takes it: `post` its angle, brightness, sea radius and clock.
    fn home_oval(ctr: Vec3, rot: [Vec3; 3], post: [f32; 4]) -> crate::aurora::Gpu {
        let mut g = [[0.0; 4]; 10];
        g[0] = ctr.extend(post[2]).to_array();
        (g[1], g[2], g[3]) = (rot[0].extend(450.0).to_array(), rot[1].extend(900.0).to_array(), rot[2].extend(0.07).to_array());
        g[6] = [post[0], post[1], post[3], 0.0];
        g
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

    /// ADR 0115: the hand shows in play, not with a tool up, numbers' overlay, title's world, or death screen.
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

    /// `fluff_m=0` draws the crowns' cards all the way; any other reach fits the shader's eleven bits of whole metres.
    #[test]
    fn the_fluffs_reach_is_whole_metres_or_all_the_way() {
        let args = |v: &str| Args(std::iter::once(("fluff_m".to_string(), v.to_string())).collect());
        assert_eq!(fluff_reach(&Args(Default::default()), 1.0), FLUFF_M);
        assert!(fluff_reach(&args("0"), 1.0).is_infinite());
        assert_eq!(fluff_reach(&args("500"), 8.0), 2047.0);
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

/// Each lift car a rider's feet are in, and how far over its floor they are, m ([draft]): drawn there, so a car rises
/// with its rider, own ride and others' alike. A player standing on a car at rest: its feet in the cell over it, none.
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
                points = far_lights(&w, eye, Vec3::ZERO, 1e-3, &ctrs, &planes, 1.0, 0.0, &[]).3.len();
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
