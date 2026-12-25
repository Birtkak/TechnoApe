//! The benchmark runs: their camera poses and lengths, the samples and the JSON line, filmstrips and shots (ADR 0025 L: moved out of main.rs).
use super::*;

/// The frame budget at p99, ms: 80 fps (ADR 0004 as the developer raised it, 2026-12-22).
pub(crate) const FRAME_MS: f32 = 12.5;

/// Camera pose for the run at time t (seconds after load).
#[derive(Clone, Copy)]
pub(crate) struct Pose {
    pub(crate) pos: DVec3,
    pub(crate) fwd: DVec3,
    pub(crate) up: DVec3,
}

pub(crate) fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn pose(run: &str, t: f64, w: &World, speed: f64, alt: f64, warm: f64, q: f64, a: &Args) -> Pose {
    let planet = &w.bodies[0];
    let moon = &w.bodies[w.moon];
    // the spawn: land nearest the +y pole (ADR 0021)
    let pole = planet.spawn * (planet.height(planet.spawn) + 1.7);
    match run {
        "fly" => {
            let r0 = planet.radius + alt;
            let th = speed * t / r0;
            // at= starts the great circle there (the see-through spike's forest fly-through, ADR 0068)
            let (d0, t0) = match a.0.contains_key("at").then(|| crate::stand_at(a).ok()).flatten() {
                Some(d) => (d, d.cross(DVec3::Y).try_normalize().unwrap_or(DVec3::X)),
                None => (DVec3::Z, DVec3::X),
            };
            let dir = d0 * th.cos() + t0 * th.sin();
            let pos = dir * (planet.top(dir) + alt);
            Pose { pos, fwd: t0 * th.cos() - d0 * th.sin(), up: dir }
        }
        "orbit" => {
            // Waypoints where bodies are now, in the inertial frame; each drawn in its own frame (ADR 0022).
            let (pp, pm) = (w.pose(0, w.time), w.pose(1, w.time));
            let a = pp.to_inertial(planet.centre, pole);
            // high over both bodies: 3.3 planet radii, as 3.5 km was over the 1 km planet
            let high = planet.radius * 3.3;
            let b = pp.to_inertial(planet.centre, DVec3::new(0.0, high, 0.0));
            // c as high over the moon on the same side, and d landing below it: the run starts when the moon
            // stands 90 degrees from the spawn's zenith (`orbit_start`), so no leg passes through a body
            let up = pp.rot * DVec3::Y;
            let c = pm.centre + up * high;
            let mu = pm.rot.inverse() * up;
            let d = pm.centre + up * (moon.height(mu) + 1.7);
            let legs = [(a, b, 0), (b, c, 0), (c, d, 1), (d, d, 2), (d, c, 3), (c, b, 3), (b, a, 3)];
            let durs = [10.0, 10.0, 10.0, 5.0, 10.0, 10.0, 10.0].map(|d| d * q);
            let mut tt = (t - warm).max(0.0);
            let mut i = 0;
            while i < legs.len() - 1 && tt > durs[i] {
                tt -= durs[i];
                i += 1;
            }
            if t < warm {
                return Pose { pos: pole, fwd: DVec3::Z, up: DVec3::Y };
            }
            let (p0, p1, look) = legs[i];
            let x = p0.lerp(p1, smooth(tt / durs[i]));
            // up from the nearest body, and the look, in the inertial frame
            let near = if (x - pm.centre).length() - moon.radius < x.length() - planet.radius { pm } else { pp };
            let up = (x - near.centre).normalize();
            let fwd = match look {
                0 | 1 => (pm.centre - x).normalize(),
                2 => pm.rot * DVec3::Z,
                _ => (pp.centre - x).normalize(),
            };
            let fwd = if i == legs.len() - 1 && tt >= durs[i] { pp.rot * DVec3::Z } else { fwd };
            let (pos, f) = w.locate(x);
            let back = w.pose(f, w.time).rot.inverse();
            Pose { pos, fwd: back * fwd, up: back * up }
        }
        // Approach/leave films (step 6b): `body=` (Mars) from 3,000 km to 2 m over its day side and back.
        "approach" | "leave" => {
            let b = a.get("body", 2usize).min(w.bodies.len() - 1);
            let p = w.pose(b, w.time);
            let sun = (w.sky.sun(w.time) - p.centre).normalize();
            let side = (sun + sun.any_orthonormal_vector() * 0.6).normalize();
            let s = smooth((t - warm).max(0.0) / (30.0 * q));
            let s = if run == "leave" { 1.0 - s } else { s };
            // (from its centre: 2 m over the ground there at the end)
            let near = w.bodies[b].top(p.rot.inverse() * side) + 2.0;
            let x = p.centre + side * near * (3.0e6 / near).powf(1.0 - s);
            let (pos, f) = w.locate(x);
            let back = w.pose(f, w.time).rot.inverse();
            Pose { pos, fwd: back * (p.centre - x).normalize(), up: back * side }
        }
        "edit" => Pose { pos: pole, fwd: DVec3::new(0.0, -1.0, 1.0).normalize(), up: DVec3::Y },
        // stand: at=x,y,z picks the spot (a direction from the centre of body= 0 Terra or 1 Luna), yaw and pitch
        // turn the head; look=terra or look=luna looks at that body's centre instead (ADR 0070)
        _ => {
            // `trip=Terra,Jupiter,300`: aboard a ship on its way between the two instead
            if let Some(t) = trip(w, a) {
                let (yaw, pitch) = (a.get("yaw", 0f64).to_radians(), a.get("pitch", 0f64).to_radians());
                let up = DVec3::Z.reject_from(t.way).normalize_or(t.way.any_orthonormal_vector());
                let fwd = (t.way * yaw.cos() + up.cross(t.way) * yaw.sin()) * pitch.cos() + up * pitch.sin();
                let (pos, f) = w.locate(t.at);
                let back = w.pose(f, w.time).rot.inverse();
                return Pose { pos, fwd: back * fwd, up: back * up };
            }
            // (a bad at= ends the run with its reason before this: `stand_at`)
            let up = crate::stand_at(a).unwrap_or(DVec3::Y);
            let i = a.get("body", 0usize).min(w.bodies.len() - 1);
            let b = &w.bodies[i];
            let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
            let ahead = (r - up * r.dot(up)).normalize();
            // a film's moves, over the run: yaw2=, pitch2= and eye2= where the head ends (a pan, a tilt, a crane),
            // move=ahead,right the metres the eye glides along yaw='s heading, level with where it began
            let s = move_share(t, warm, q, a.get("ease", 0) == 1);
            let to = |k: &str, k2: &str, d: f64| { let v0: f64 = a.get(k, d); v0 + (a.get(k2, v0) - v0) * s };
            let (yaw, pitch, eye) = (to("yaw", "yaw2", 0.0).to_radians(), to("pitch", "pitch2", 0.0).to_radians(), to("eye", "eye2", 1.7));
            let ground = b.top(up) - crate::stand_depth(a, b, up);
            let mv: Vec<f64> = a.s("move", "").split(',').filter_map(|v| v.parse().ok()).collect();
            let (up, ahead) = match mv[..] {
                [f, r] if f != 0.0 || r != 0.0 => {
                    let y0 = a.get("yaw", 0f64).to_radians();
                    let head = ahead * y0.cos() + up.cross(ahead) * y0.sin();
                    let m = head * f + head.cross(up) * r;
                    let turn = glam::DQuat::from_axis_angle(up.cross(m).normalize(), m.length() * s / (ground + eye));
                    (turn * up, turn * ahead)
                }
                _ => (up, ahead),
            };
            // depth=m (or floor=k): stand that far under the ground (place= digs the room, ADR 0152)
            let pos = b.centre + up * (ground + eye);
            // path=a,r,u;a,r,u;..: the eye goes through these places, m ahead (by yaw=), right and up of where it began
            let pos = crate::ocean::way(&a.s("path", ""), s).map_or(pos, |p| {
                let (_, head, up) = stand_from(a, w);
                pos + head * p.x + head.cross(up) * p.y + up * p.z
            });
            let fwd = match a.s("look", "").as_str() {
                // the other body's centre, now, in this body's frame
                l if engine::bodies::find(l).is_some_and(|j| j < w.bodies.len()) => {
                    let (me, it) = (w.pose(i, w.time), w.pose(engine::bodies::find(l).unwrap(), w.time));
                    (b.centre + me.rot.inverse() * (it.centre - me.centre) - pos).normalize()
                }
                // a film's craft (`craft=`), and a little where it goes next
                "craft" => {
                    let (from, head, up) = stand_from(a, w);
                    let to = crate::ocean::way(&a.s("craft", ""), s + 0.03).unwrap_or(DVec3::X);
                    (from + head * to.x + head.cross(up) * to.y + up * to.z - pos).normalize()
                }
                // the sun, the middle of the rainbow (across from it), the brightest comet or the shooting star, at the hour
                // the run holds
                l @ ("sun" | "bow" | "comet" | "streak") => {
                    let me = w.pose(i, w.time);
                    let at = me.centre + me.rot * (pos - b.centre);
                    let sun = (w.sky.sun(w.time) - at).normalize();
                    let to = match l {
                        "sun" => sun,
                        "bow" => -sun,
                        "streak" => engine::comets::streak(&w.sky, w.time).map_or(-sun, |s| s.head),
                        _ => engine::comets::brightest(&w.sky, at, DVec3::ZERO, w.time).map_or(sun, |s| s.head),
                    };
                    (me.rot.inverse() * to).normalize()
                }
                _ => (ahead * yaw.cos() + up.cross(ahead) * yaw.sin()) * pitch.cos() + up * pitch.sin(),
            };
            // An eye past a body's sphere of influence (eye= far out over a small moon) goes in the frame it lies in.
            let (_, f) = w.locate(w.pose(i, w.time).to_inertial(b.centre, pos));
            if f != i {
                let (rot, off) = w.place(i, f);
                return Pose { pos: rot * (pos - b.centre) + off, fwd: rot * fwd, up: rot * up };
            }
            Pose { pos, fwd, up }
        }
    }
}

/// A ship on its way as `trip=<from>,<to>,<seconds into the crossing>[,<engine>]` says (the engine `fusion` if left out): where it is against
/// the stars, the way it goes, and how fast, m/s.
pub(crate) struct Trip {
    pub at: DVec3,
    pub way: DVec3,
    pub speed: f64,
}

pub(crate) fn trip(w: &World, a: &Args) -> Option<Trip> {
    let spec = a.0.get("trip")?;
    let v: Vec<&str> = spec.split(',').collect();
    let [from, to] = [0, 1].map(|k| v.get(k).and_then(|n| w.rows.iter().position(|r| r.name.eq_ignore_ascii_case(n))));
    let (from, to, s) = (from?, to?, v.get(2)?.parse::<f64>().ok()?);
    let all = engine::ship::crossing(v.get(3).unwrap_or(&"fusion"), &w.rows[from].name, &w.rows[to].name, &w.rows[0].name, false)?;
    let up = (w.sky.sun(w.time) - w.pose(from, w.time).centre).normalize();
    let c = engine::ship::Crossing { from: from as u16, to: to as u16, off: up * (w.bodies[from].radius + engine::ship::CLEAR), gone: 0.0, all };
    let at = |s: f64| c.way(w, s, engine::ship::CLEAR, None);
    let went = at(s + 0.05) - at(s - 0.05);
    Some(Trip { at: at(s), way: went.normalize_or(up), speed: went.length() / 0.1 })
}

/// Where the eye of a `run=stand` begins, and the way `yaw=` and up are there.
pub(crate) fn stand_from(a: &Args, w: &World) -> (DVec3, DVec3, DVec3) {
    let up = crate::stand_at(a).unwrap_or(DVec3::Y);
    let b = &w.bodies[a.get("body", 0usize).min(w.bodies.len() - 1)];
    let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
    let ahead = (r - up * r.dot(up)).normalize();
    let yaw = a.get("yaw", 0f64).to_radians();
    (b.centre + up * (b.top(up) - crate::stand_depth(a, b, up) + a.get("eye", 1.7)), ahead * yaw.cos() + up.cross(ahead) * yaw.sin(), up)
}

/// film=file: every frame whole, `film_fps=` a second (30). The frame thread copies a tick's frame (frame.rs, ADR 0228)
/// to a buffer; the film thread writes it raw to `<file>.raw` (8 MB at 1080p; a pipe took 27 ms and lost ticks; disk
/// takes it in 2). A frameless tick repeats the next. At the end ffmpeg (`ffmpeg=`, else PATH) encodes by `film_enc=`.
pub(crate) struct Film {
    slots: Vec<(wgpu::Buffer, Arc<AtomicBool>)>,
    tx: Option<std::sync::mpsc::Sender<(u64, wgpu::Buffer, Arc<AtomicBool>)>>,
    done: Option<std::thread::JoinHandle<(u64, bool, [f64; 2])>>,
    skipped: u32,
    /// The frame's size when the film began: a frame of another size (a window resized) is skipped, as the file is one size.
    size: (u32, u32),
}

impl Film {
    pub(crate) fn start(a: &Args, fps: f64, bgra: bool) -> Film {
        let (tx, rx) = std::sync::mpsc::channel::<(u64, wgpu::Buffer, Arc<AtomicBool>)>();
        let (path, enc) = (a.s("film", "out/film.mp4"), a.s("film_enc", "-c:v libx264 -preset veryfast -crf 14 -pix_fmt yuv420p"));
        let raw = format!("{path}.raw");
        let mut cmd = std::process::Command::new(a.s("ffmpeg", "ffmpeg"));
        cmd.args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", if bgra { "bgra" } else { "rgba" }]);
        cmd.args(["-s", &format!("{}x{}", w(), h()), "-r", &fps.to_string(), "-i", &raw]);
        cmd.args(enc.split_whitespace()).arg(&path);
        let (row, wide, high) = (row_bytes() as usize, w() as usize * 4, h() as usize);
        let done = std::thread::spawn(move || {
            use std::io::Write;
            if let Some(dir) = std::path::Path::new(&raw).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let Ok(mut file) = std::fs::File::create(&raw).map_err(|e| eprintln!("[technoape] film: {raw}: {e}")) else { return (0, false, [0.0; 2]) };
            let (mut first, mut n, mut px) = (None, 0u64, Vec::with_capacity(wide * high));
            // this thread's seconds reading the frames and writing them out
            let mut spent = [0.0; 2];
            for (tick, buf, free) in rx {
                let t0 = Instant::now();
                px.clear();
                {
                    let data = buf.slice(..).get_mapped_range().unwrap();
                    for y in 0..high {
                        px.extend_from_slice(&data[y * row..y * row + wide]);
                    }
                }
                buf.unmap();
                free.store(true, Ordering::Release);
                spent[0] += t0.elapsed().as_secs_f64();
                let t0 = Instant::now();
                for _ in 0..film_copies(tick.saturating_sub(*first.get_or_insert(tick)), n) {
                    n += 1;
                    // (a write that fails, a full disk: the encoder then says so of the short file)
                    let _ = file.write_all(&px);
                }
                spent[1] += t0.elapsed().as_secs_f64();
            }
            drop(file);
            let ok = cmd.status().map_err(|e| eprintln!("[technoape] film: ffmpeg did not start: {e}")).is_ok_and(|s| s.success());
            // the frames are kept when the encoder failed: a long run is not lost to a typo in film_enc=
            if ok {
                let _ = std::fs::remove_file(&raw);
            } else {
                eprintln!("[technoape] film: not encoded, the raw frames are kept in {raw}");
            }
            (n, ok, spent.map(|s| s * 1e3 / n.max(1) as f64))
        });
        Film { slots: Vec::new(), tx: Some(tx), done: Some(done), skipped: 0, size: (w(), h()) }
    }

    /// The buffer this frame copies to, if one is free: with all 8 in flight the frame is skipped, never waited for.
    pub(crate) fn due(&mut self, device: &wgpu::Device) -> Option<usize> {
        if (w(), h()) != self.size {
            self.skipped += 1;
            return None;
        }
        let i = self.slots.iter().position(|s| s.1.load(Ordering::Acquire)).or_else(|| {
            (self.slots.len() < 8).then(|| {
                self.slots.push((crate::gpu::capture_buf(device), Arc::new(AtomicBool::new(true))));
                self.slots.len() - 1
            })
        });
        match i {
            Some(i) => self.slots[i].1.store(false, Ordering::Release),
            None => self.skipped += 1,
        }
        i
    }

    pub(crate) fn buf(&self, i: usize) -> &wgpu::Buffer {
        &self.slots[i].0
    }

    /// After the submit that copied tick `tick`'s frame into slot `i`: map it; the film's thread gets it once the GPU is done.
    pub(crate) fn sent(&self, i: usize, tick: u64) {
        let (Some(tx), (buf, free)) = (self.tx.clone(), self.slots[i].clone()) else { return };
        self.slots[i].0.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            // (the film's thread gone, its file not made: the slot is free again, not held for the rest of the run)
            if r.is_err() || tx.send((tick, buf, free.clone())).is_err() {
                free.store(true, Ordering::Release);
            }
        });
    }
}

/// Writes for film tick `k` (from 0), `n` written before it: extra after empty ticks, so frame k shows tick k.
pub(crate) fn film_copies(k: u64, n: u64) -> u64 {
    (k + 1).saturating_sub(n)
}

/// Stand-run camera move at time t: progress 0 to 1 after warm-up, steady (`ease=1`: slow in and out).
pub(crate) fn move_share(t: f64, warm: f64, q: f64, ease: bool) -> f64 {
    let s = ((t - warm) / (30.0 * q)).clamp(0.0, 1.0);
    if ease { smooth(s) } else { s }
}

/// The yaw and pitch (degrees) of run=stand that look along `fwd` from a spot whose up is `up`.
pub(crate) fn stand_angles(up: DVec3, fwd: DVec3) -> (f64, f64) {
    let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
    let ahead = (r - up * r.dot(up)).normalize();
    let pitch = fwd.dot(up).clamp(-1.0, 1.0).asin();
    (fwd.dot(up.cross(ahead)).atan2(fwd.dot(ahead)).to_degrees(), pitch.to_degrees())
}

/// World time the orbit run starts: the first moment the moon is 90 degrees from spawn's zenith (ADR 0022).
pub(crate) fn orbit_start(w: &World) -> f64 {
    let side = |t: f64| (w.pose(0, t).rot * DVec3::Y).dot(w.pose(1, t).centre - w.pose(0, t).centre);
    let mut t = 0.0;
    while t < engine::sky::DAY && side(t).signum() == side(t + 0.5).signum() {
        t += 0.5;
    }
    t
}

/// The first time the sun stands `deg` degrees over a stand's place (`sun=`), or where it is highest if it never does; for `deg`
/// under 0 the first time it passes that angle, going down or coming up, or where it is nearest to it.
pub(crate) fn sun_time(w: &World, a: &Args, deg: f64) -> f64 {
    let (up, b) = (crate::stand_at(a).unwrap_or(DVec3::Y), a.get("body", 0usize).min(w.bodies.len() - 1));
    let high = |t: f64| engine::power::sun_at(w, b, t).0.dot(up);
    let (mut t, mut best) = (0.0, (f64::MIN, 0.0));
    // (`over=saturn,12,sun`: the first time that world hangs over the ground here well lit, the sun up behind the back)
    if let Some(it) = a.s("over", "").strip_suffix(",sun").and_then(|v| engine::bodies::find(v.split(',').next()?)).filter(|&j| j < w.bodies.len()) {
        let apart = |t: f64| {
            let me = w.pose(b, t);
            engine::power::sun_at(w, b, t).0.dot((me.rot.inverse() * (w.pose(it, t).centre - me.centre)).normalize()).acos().to_degrees()
        };
        return (0..200_000).map(|k| k as f64 * 10.0).find(|&t| (112.0..128.0).contains(&apart(t))).unwrap_or(0.0);
    }
    let want = deg.to_radians().sin();
    // (under the horizon the first moment it is over the angle may be noon, and the first it is under it midnight)
    let above = high(0.0) >= want;
    while t < 200_000.0 {
        let h = high(t);
        if if deg < 0.0 { (h >= want) != above } else { h >= want } {
            return t;
        }
        let good = if deg < 0.0 { -(h - want).abs() } else { h };
        if good > best.0 {
            best = (good, t);
        }
        t += 10.0;
    }
    best.1
}

/// Where a stand is and looks, by the sky at time `t`: `over=` picks its place, `from_sun=150` its yaw, degrees round from the sun.
pub(crate) fn over(w: &World, a: &mut Args, t: f64) {
    over_place(w, a, t);
    if let Some(deg) = a.0.get("from_sun").and_then(|d| d.parse::<f64>().ok()) {
        let up = crate::stand_at(a).unwrap_or(DVec3::Y);
        let sun = engine::power::sun_at(w, a.get("body", 0usize).min(w.bodies.len() - 1), t).0;
        let yaw = stand_angles(up, (sun - up * sun.dot(up)).normalize_or(up.any_orthonormal_vector())).0;
        a.0.insert("yaw".into(), format!("{}", yaw + deg));
    }
}

/// `over=saturn,12,90`: moves a stop's place to where that world stands 12 degrees over the ground, on the side 90 degrees round.
/// `over=sun` too, and `over=magnet,75`: where the stand's own northern magnetic pole does, the side counted from the night's: 15 degrees off the pole, at midnight.
fn over_place(w: &World, a: &mut Args, t: f64) {
    let spec = a.s("over", "");
    let v: Vec<&str> = spec.split(',').collect();
    let deg = |k: usize| v.get(k).and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0).to_radians();
    let b = a.get("body", 0usize).min(w.bodies.len() - 1);
    let me = w.pose(b, t);
    let sun = (me.rot.inverse() * (w.sky.sun(t) - me.centre)).normalize();
    let (to, side) = match v[0] {
        "sun" => (sun, sun.any_orthonormal_vector()),
        "magnet" => {
            let p = crate::aurora::pole(w, b, if w.bodies[b].gas { crate::frame::giant_turn(w, b, t) as f64 } else { 0.0 });
            (p, (p * sun.dot(p) - sun).normalize_or(p.any_orthonormal_vector()))
        }
        name => {
            let Some(it) = engine::bodies::find(name).filter(|&j| j < w.bodies.len()) else { return };
            let to = (me.rot.inverse() * (w.pose(it, t).centre - me.centre)).normalize();
            (to, if v.get(2) == Some(&"sun") { (sun - to * sun.dot(to)).normalize_or(to.any_orthonormal_vector()) } else { to.any_orthonormal_vector() })
        }
    };
    let up = to * deg(1).sin() + (side * deg(2).cos() + to.cross(side) * deg(2).sin()) * deg(1).cos();
    a.0.insert("at".into(), format!("{},{},{}", up.x, up.y, up.z));
}

/// One line of a `stops=` file: the picture's name and the stand's arguments there (`shore body=17 yaw=40 sun=30`); what a
/// line leaves out stays as the lines before it had it. Each picture is written whole beside `shot=`.
pub(crate) struct Stop {
    name: String,
    args: Vec<(String, String)>,
}

pub(crate) fn stops(text: &str) -> std::collections::VecDeque<Stop> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut f = l.split_whitespace();
            Stop { name: f.next().unwrap().into(), args: f.filter_map(|a| a.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect() }
        })
        .collect()
}

impl Stop {
    pub(crate) fn put(&self, a: &mut Args) {
        for (k, v) in &self.args {
            a.0.insert(k.clone(), v.clone());
        }
    }
}

impl App {
    /// Writes this stop's picture and moves to the next; true after the last.
    pub(crate) fn next_stop(&mut self) -> bool {
        let Some(at) = self.stops.pop_front() else { return true };
        let file = std::path::Path::new(self.shot.as_deref().unwrap_or("out/stops.png")).with_file_name(format!("{}.png", at.name));
        match image::DynamicImage::ImageRgba8(self.read_frame()).to_rgb8().save(&file) {
            Ok(()) => eprintln!("[technoape] stop {} at time {:.0}: {}", at.name, self.time0, file.display()),
            Err(e) => eprintln!("[technoape] stop {}: {e}", at.name),
        }
        let Some(next) = self.stops.front() else { return true };
        next.put(&mut self.args);
        over(&self.world, &mut self.args, self.time0);
        self.time0 = match self.args.0.get("sun").and_then(|d| d.parse().ok()) {
            Some(d) => sun_time(&self.world, &self.args, d),
            None => self.args.get("time", self.time0),
        };
        over(&self.world, &mut self.args, self.time0);
        (self.loaded_at, self.settled_at, self.start) = (None, None, Instant::now());
        false
    }
}

pub(crate) static LOW_WORKERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a run keeps every frame's numbers for its JSON line: an open-ended play (no `seconds=`) keeps none, as they
/// would grow forever; a play run with `seconds=` and the benchmark runs keep them.
pub(crate) fn keeps_frames(run: &str, a: &Args) -> bool {
    run != "play" || a.0.contains_key("seconds")
}

pub(crate) fn run_len(run: &str, warm: f64, q: f64) -> f64 {
    warm + q * match run {
        "fly" => 60.0,
        "orbit" => 65.0,
        _ => 30.0,
    }
}

#[derive(Default)]
pub(crate) struct Samples {
    pub(crate) frame_ms: Vec<f32>,
    pub(crate) cpu_ms: Vec<f32>,
    pub(crate) gpu_ms: Vec<f32>,
    pub(crate) draws: u64,
    pub(crate) quads: u64,
    pub(crate) frames: u64,
    pub(crate) missing_max: u32,
    pub(crate) holes_max: u32,
    /// The longest a visible chunk was drawn coarser than its level while the camera was slow, s (ADR 0073).
    pub(crate) coarse_slow_s: f64,
    pub(crate) applied: u64,
    pub(crate) applied_nonempty: u64,
    pub(crate) ram_max: f64,
    pub(crate) vram_max: f64,
    pub(crate) edits: u64,
    pub(crate) sel_ms: Vec<f32>,
    pub(crate) acq_ms: Vec<f32>,
    pub(crate) submit_ms: Vec<f32>,
    /// Per stage of `CPU_STAGES` and `GPU_STAGES`, every measured frame.
    pub(crate) cpu_st: Vec<Vec<f32>>,
    pub(crate) gpu_st: Vec<Vec<f32>>,
    /// `gbsplit=1`: per draw group of the G-buffer (`gpu::GB_STAGES`)
    pub(crate) gb_st: Vec<Vec<f32>>,
    /// `gbsplit=1`: per part of the screen's stage (`gpu::SC_STAGES`)
    pub(crate) sc_st: Vec<Vec<f32>>,
    /// A frame over budget: its frame number, the CPU part, and the GPU stages once they are read back.
    pub(crate) spikes: Vec<(u64, String, Option<String>)>,
    pub(crate) capture_stalls: u32,
    /// Particles drawn, summed over the measured frames (ADR 0031).
    pub(crate) fx_live: u64,
    /// the models' quads drawn, summed over the measured frames
    pub(crate) model_quads: u64,
}

pub(crate) fn pct(v: &mut Vec<f32>, p: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

impl App {
    /// The frame copied to the capture buffer, at full size.
    pub(crate) fn read_frame(&self) -> image::RgbaImage {
        let gpu = self.gpu.as_ref().unwrap();
        let buf = gpu.capture.as_ref().unwrap();
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let data = buf.slice(..).get_mapped_range().unwrap();
        let bgra = matches!(gpu.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut img = image::RgbaImage::new(w(), h());
        let row = row_bytes() as usize;
        for (x, y, px) in img.enumerate_pixels_mut() {
            let i = y as usize * row + x as usize * 4;
            let d = &data[i..i + 4];
            *px = image::Rgba(if bgra { [d[2], d[1], d[0], 255] } else { [d[0], d[1], d[2], 255] });
        }
        drop(data);
        buf.unmap();
        img
    }

    pub(crate) fn capture_frame(&mut self, t: f64) {
        let every: f64 = self.args.get("capture_ms", 0.0) / 1000.0;
        self.next_cap = t + every;
        let full = self.read_frame();
        let tw: u32 = self.args.get("capture_w", 384);
        let th = tw * h() / w();
        let img = image::RgbaImage::from_fn(tw, th, |x, y| *full.get_pixel(x * w() / tw, y * h() / th));
        self.sheet.push(img);
    }

    /// shot= (ADR 0018): counts cracks and clear-colour pixels where rays must meet a body (inside the lowest terrain),
    /// then stores a third-size frame and counts pixels off `baseline=` by over 8 of 255.
    pub(crate) fn take_shot(&mut self) {
        let img = self.read_frame();
        let (pos, fwd, up) = self.cam;
        let right = fwd.cross(up).normalize();
        let cu = right.cross(fwd);
        let th = (self.fov().to_radians() / 2.0).tan();
        let aspect = w() as f64 / h() as f64;
        let mut cracks = 0u64;
        let mut at: Vec<String> = Vec::new();
        for (x, y, px) in img.enumerate_pixels() {
            if px.0[..3] != [255, 0, 255] {
                continue;
            }
            let nx = (2.0 * (x as f64 + 0.5) / w() as f64 - 1.0) * th * aspect;
            let ny = (1.0 - 2.0 * (y as f64 + 0.5) / h() as f64) * th;
            let d = (fwd + right * nx + cu * ny).normalize();
            let hits = |c: DVec3, r: f64| {
                let oc = pos - c;
                let (b, cc) = (oc.dot(d), oc.dot(oc) - r * r);
                b * b - cc >= 0.0 && -b + (b * b - cc).sqrt() > 0.0
            };
            // (under the lowest ground: the old AMP of 140, not ADR 0105's, which bounds the peaks upward)
            if self.world.bodies.iter().any(|b| hits(b.centre, b.radius - 141.0)) {
                cracks += 1;
                if at.len() < 8 {
                    at.push(format!("[{x},{y}]"));
                    // where the ray meets the terrain the generator makes, to find the hole in the world
                    let mut t = 0.0;
                    while t < 5000.0 {
                        let q = pos + d * t;
                        let b = &self.world.bodies[self.world.nearest(q)];
                        let r = (q - b.centre).length();
                        if r < b.height((q - b.centre) / r) {
                            eprintln!("[technoape] crack [{x},{y}] meets the ground {t:.2} m away at {:?}: {:?}", q.to_array(), self.world.block_at(q));
                            break;
                        }
                        t += 0.02;
                    }
                }
            }
        }
        let small = image::imageops::resize(&img, w() / 3, h() / 3, image::imageops::FilterType::Triangle);
        let base = self.args.0.get("baseline").and_then(|b| image::open(b).ok()).map(|i| i.to_rgba8());
        let diff = base.filter(|b| b.dimensions() == small.dimensions()).map(|b| {
            let n = small.pixels().zip(b.pixels()).filter(|(p, q)| p.0.iter().zip(q.0.iter()).any(|(u, v)| u.abs_diff(*v) > 8)).count();
            n as f64 / (small.width() * small.height()) as f64 * 100.0
        });
        let path = self.shot.clone().unwrap();
        if let Some(d) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = small.save(&path) {
            eprintln!("[technoape] shot {path}: {e}");
        }
        self.shot_json = format!("\"shot\":{{\"file\":{path:?},\"cracks\":{cracks},\"crack_px\":[{}],\"diff_pct\":{}}},", at.join(","), diff.map_or("null".into(), |d| format!("{d:.3}")));
    }

    /// run=play's feel report (fundamentals section 1, ADR 0018) as a JSON field, or nothing in other runs.
    pub(crate) fn feel(&self) -> String {
        if self.run != "play" {
            return String::new();
        }
        let mut mags: Vec<f32> = self.jerks.iter().map(|j| j.1 as f32).collect();
        let mut top = self.jerks.clone();
        top.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top: Vec<String> = top.iter().take(5).map(|(t, j)| format!("{{\"t\":{t:.2},\"jerk\":{j:.0}}}")).collect();
        let frames = self.shown.iter().map(|c| c.0).max().unwrap_or(0);
        let ms = self.shown.iter().map(|c| c.1).fold(0.0, f64::max);
        format!(
            "\"feel\":{{\"corrections\":{},\"corrections_at\":[{}],\"drift_max_m\":{:.3},\"jerk_p50\":{:.0},\"jerk_p99\":{:.0},\"jerk_max\":{:.0},\"jerk_top\":[{}],\"clicks\":{},\"clicks_not_shown\":{},\"click_to_change_frames_max\":{},\"click_to_change_ms_max\":{:.2}}},",
            self.snaps,
            self.snap_t.iter().map(|(t, d)| format!("{{\"t\":{t:.2},\"m\":{d:.2}}}")).collect::<Vec<_>>().join(","),
            self.drift_max,
            pct(&mut mags, 0.5),
            pct(&mut mags, 0.99),
            pct(&mut mags, 1.0),
            top.join(","),
            self.shown.len(),
            self.clicks.len(),
            frames,
            ms
        )
    }

    pub(crate) fn finish(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        // the run's end (a GIF encoded, a sheet saved, waited for) is no frame: the watch ends here
        self.beat = None;
        self.globe_save();
        // the felt temperature at the eye and the look-at panel's lines when the run ended, all rays at once
        let (felt, look) = self.sensed_at_end();
        let gpu = self.gpu.as_ref().unwrap();
        let s = &mut self.samples;
        let secs: f64 = s.frame_ms.iter().map(|v| *v as f64).sum::<f64>() / 1000.0;
        let o = &self.streamer.opts;
        let a = &self.args;
        let job_us = self.streamer.job_us_total / self.streamer.jobs_done.max(1) as f64;
        let later = self.streamer.jobs_done.saturating_sub(self.jobs_at_load.1);
        let job_us_after = (self.streamer.job_us_total - self.jobs_at_load.0) / later.max(1) as f64;
        let (p99, max) = (pct(&mut s.frame_ms, 0.99), pct(&mut s.frame_ms, 1.0));
        // ADR 0004; an unknown RAM or VRAM reading fails
        let budget_ok = p99 <= FRAME_MS && max <= 16.7 && s.ram_max > 0.0 && s.ram_max <= 8192.0 && s.vram_max > 0.0 && s.vram_max <= 6144.0;
        let line = format!(
            concat!(
                "{{\"run\":\"{}\",\"label\":\"{}\",\"quick\":{},\"planet_n\":{},\"planet_radius_m\":{:.0},\"field\":{:.4},\"budget_ok\":{},",
                "\"fps_avg\":{:.1},\"frame_p50_ms\":{:.3},\"frame_p99_ms\":{:.3},\"frame_max_ms\":{:.3},",
                "\"cpu_ms_p50\":{:.3},\"cpu_ms_p99\":{:.3},\"gpu_ms_p50\":{:.3},\"gpu_ms_p99\":{:.3},",
                "\"ram_mb\":{:.0},\"vram_mb\":{:.0},\"chunks_meshed_per_s\":{:.1},\"chunks_nonempty_per_s\":{:.1},",
                "\"missing_chunks_max\":{},\"holes_max\":{},\"draws_avg\":{:.0},\"quads_avg\":{:.0},\"quad_buffer_mb\":{:.1},",
                "\"select_ms_p50\":{:.3},\"submit_ms_p50\":{:.3},\"pre_acquire_ms_p50\":{:.3},\"edits_per_s\":{:.0},\"job_us_avg\":{:.0},",
                "\"felt\":{},\"look\":{},",
                "\"edits_sent\":{},\"edits_applied\":{},\"players\":{},\"feet\":[{:.2},{:.2},{:.2}],\"snaps\":{},\"drift_max_m\":{:.2},\"frames\":{},\"capture_stalls\":{},\"speed\":{},\"k\":{},\"greedy\":{},\"horizon\":{},\"mdi\":{},\"prefetch_s\":{},",
                "\"coarse_slow_s\":{:.2},\"threads\":{},\"low_workers\":{},\"alloc_fail\":{},\"backend\":\"{}\",\"adapter\":\"{}\",\"spikes\":[{}]}}"
            ),
            self.run,
            a.s("label", ""),
            a.get("quick", 0),
            self.world.bodies[0].n,
            self.world.bodies[0].radius,
            self.world.field(0) * crate::frame::field_scale(a),
            budget_ok,
            s.frames as f64 / secs.max(1e-9),
            pct(&mut s.frame_ms, 0.5),
            p99,
            max,
            pct(&mut s.cpu_ms, 0.5),
            pct(&mut s.cpu_ms, 0.99),
            pct(&mut s.gpu_ms, 0.5),
            pct(&mut s.gpu_ms, 0.99),
            s.ram_max,
            s.vram_max,
            s.applied as f64 / secs.max(1e-9),
            s.applied_nonempty as f64 / secs.max(1e-9),
            s.missing_max,
            s.holes_max,
            s.draws as f64 / s.frames.max(1) as f64,
            s.quads as f64 / s.frames.max(1) as f64,
            self.streamer.alloc.used as f64 * 8.0 / 1e6,
            pct(&mut s.sel_ms, 0.5),
            pct(&mut s.submit_ms, 0.5),
            pct(&mut s.acq_ms, 0.5),
            s.edits as f64 / secs.max(1e-9),
            job_us,
            felt.map_or("null".into(), |f| format!("{{\"temp\":{:.2},\"air\":{:.2},\"mrt\":{:.2}}}", f.temp, f.air, f.mrt)),
            look.map_or("null".into(), |l| format!("{{\"name\":{:?},\"note\":{:?}}}", l.name, l.note)),
            self.edits_done,
            self.edits_applied,
            self.players,
            self.me.pos.x,
            self.me.pos.y,
            self.me.pos.z,
            self.snaps,
            self.drift_max,
            s.frames,
            s.capture_stalls,
            a.get("speed", 60.0),
            o.k,
            o.greedy as u8,
            o.horizon as u8,
            a.get("mdi", 1),
            o.prefetch_s,
            s.coarse_slow_s,
            rayon::current_num_threads(),
            LOW_WORKERS.load(std::sync::atomic::Ordering::Relaxed),
            self.streamer.alloc_fail,
            gpu.backend,
            gpu.adapter_name,
            s.spikes.iter().map(|(_, c, g)| format!("{{{c},\"gpu\":{{{}}}}}", g.as_deref().unwrap_or(""))).collect::<Vec<_>>().join(",")
        );
        // ADR 0025: every stage's p50 and p99, the frame thread's and the GPU's
        let mut stages = String::new();
        for (key, names, v) in [("cpu", &CPU_STAGES[..], &mut s.cpu_st), ("gpu", &GPU_STAGES[..], &mut s.gpu_st)] {
            v.resize(names.len(), Vec::new());
            for p in [0.5, 0.99] {
                let f: Vec<String> = names.iter().zip(v.iter_mut()).map(|(n, x)| format!("\"{n}\":{:.3}", pct(x, p))).collect();
                stages += &format!("\"{key}_p{}\":{{{}}},", (p * 100.0) as u32, f.join(","));
            }
        }
        if !s.gb_st.is_empty() {
            let f: Vec<String> = crate::gpu::GB_STAGES.iter().zip(s.gb_st.iter_mut()).map(|(n, x)| format!("\"{n}\":{:.3}", pct(x, 0.5))).collect();
            stages += &format!("\"gb_p50\":{{{}}},", f.join(","));
        }
        if !s.sc_st.is_empty() {
            let f: Vec<String> = crate::gpu::SC_STAGES.iter().zip(s.sc_st.iter_mut()).map(|(n, x)| format!("\"{n}\":{:.3}", pct(x, 0.5))).collect();
            stages += &format!("\"sc_p50\":{{{}}},", f.join(","));
        }
        // the shot's and the feel report's fields go in before the spikes
        // what wgpu itself holds at the end, finer than the driver's 256 MB blocks in vram_mb (ADR 0025, G)
        if let Some(r) = gpu.device.generate_allocator_report() {
            stages += &format!("\"gpu_alloc_mb\":{:.0},\"gpu_reserved_mb\":{:.0},", r.total_allocated_bytes as f64 / 1e6, r.total_reserved_bytes as f64 / 1e6);
            // `gpu_list=1`: what holds it, by name, largest first, on stderr
            if self.args.0.get("gpu_list").is_some_and(|v| v == "1") {
                let mut by = std::collections::HashMap::<&str, (u64, u32)>::new();
                for a in &r.allocations {
                    let e = by.entry(&a.name).or_default();
                    *e = (e.0 + a.size, e.1 + 1);
                }
                let mut by: Vec<_> = by.into_iter().collect();
                by.sort_unstable_by_key(|(_, (size, _))| std::cmp::Reverse(*size));
                for (name, (size, n)) in by.into_iter().take(40) {
                    eprintln!("[technoape] gpu {:7.1} MB {n:5} x {name}", size as f64 / 1e6);
                }
            }
        }
        stages += &format!("\"fx_live_avg\":{:.0},\"model_quads_avg\":{:.0},", s.fx_live as f64 / s.frames.max(1) as f64, s.model_quads as f64 / s.frames.max(1) as f64);
        stages += &format!("\"job_us_after_load\":{job_us_after:.0},\"jobs_after_load\":{later},\"walks\":{},\"tlas_builds\":{},\"rt_dead_peak\":{},", self.streamer.walks, self.rt.as_ref().map_or(0, |r| r.tlas_builds), self.rt.as_ref().map_or(0, |r| r.dead_peak()));
        // ADR 0025, S: server ticks, worker jobs, and cores' share over the measured time; `play` drains ticks for F3.
        if let Some(v) = self.tick_log.as_ref().filter(|_| self.run != "play") {
            let mut v = v.lock().unwrap().clone();
            let busy = v.iter().map(|x| *x as f64).sum::<f64>() / 1000.0;
            stages += &format!(
                "\"ticks\":{},\"tick_ms_p50\":{:.3},\"tick_ms_p99\":{:.3},\"tick_ms_max\":{:.3},\"tick_cores\":{:.3},",
                v.len(),
                pct(&mut v, 0.5),
                pct(&mut v, 0.99),
                pct(&mut v, 1.0),
                busy / secs.max(1e-9)
            );
        }
        if self.run == "play" {
            // ADR 0040: health and hunger at the end, the lowest health, and whether the player is dead
            stages += &format!(
                "\"vitals\":{{\"creative\":{},\"health\":{},\"hunger\":{},\"breath\":{},\"health_min\":{},\"dead\":{}}},",
                self.creative,
                self.vitals.0,
                self.vitals.1,
                self.breath,
                self.health_min,
                self.dead.as_ref().map_or("null".into(), |c| format!("{c:?}"))
            );
        }
        let jobs = std::mem::take(&mut self.streamer.job_times);
        let (mut wait, work): (Vec<f32>, Vec<f32>) = jobs.iter().map(|&(w, u)| (w / 1000.0, u)).unzip();
        let frame_busy = s.cpu_ms.iter().map(|x| *x as f64).sum::<f64>() / 1000.0;
        stages += &format!(
            "\"jobs_measured\":{},\"job_wait_ms_p50\":{:.3},\"job_wait_ms_p99\":{:.3},\"job_wait_ms_max\":{:.3},\"worker_cores\":{:.3},\"frame_cores\":{:.3},",
            jobs.len(),
            pct(&mut wait, 0.5),
            pct(&mut wait, 0.99),
            pct(&mut wait, 1.0),
            work.iter().map(|x| *x as f64).sum::<f64>() / 1e6 / secs.max(1e-9),
            frame_busy / secs.max(1e-9)
        );
        stages += &self.audio.json();
        // (the once-a-second look round the head for the ambience's beds, ADR 0447: its longest, us)
        stages += &format!("\"ambience\":{{\"near_us\":{},\"cave\":{:.2},\"arid\":{:.2}}},", self.ambience.near_us, self.ambience.cave, self.ambience.arid);
        let line = line.replacen("\"spikes\":", &format!("{}{}{}\"spikes\":", self.shot_json, self.feel(), stages), 1);
        println!("{}", line);
        if let Some(path) = a.0.get("out") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
            writeln!(f, "{}", line).unwrap();
        }
        // gif= (ADR 0228): the frames in flight first, then the clip of the run's last 30 s
        if let (Some(path), Some(c)) = (a.0.get("gif"), &self.clips) {
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            // (an F8 save still running is waited for once first; its line is printed too)
            let wait = std::time::Duration::from_secs(120);
            let mut sent = c.save(path.clone());
            if !sent {
                if let Ok(line) = c.said.recv_timeout(wait) {
                    eprintln!("[technoape] {line}");
                }
                sent = c.save(path.clone());
            }
            match c.said.recv_timeout(wait) {
                Ok(line) if sent => eprintln!("[technoape] {line}"),
                _ => eprintln!("[technoape] gif {path}: not written in 120 s"),
            }
        }
        if let Some(mut f) = self.film.take() {
            // the frames in flight first, then the encoding
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            f.tx = None;
            let (n, ok, [read, wrote]) = f.done.take().and_then(|d| d.join().ok()).unwrap_or((0, false, [0.0; 2]));
            eprintln!("[technoape] film {} ({n} frames, {} ticks without a buffer; a frame read in {read:.1} ms, written in {wrote:.1} ms{})", a.s("film", ""), f.skipped, if ok { "" } else { ", ffmpeg failed" });
        }
        if !self.sheet.is_empty() {
            let cols = 6.min(self.sheet.len() as u32);
            let rows = (self.sheet.len() as u32).div_ceil(cols);
            // a run resized (`size:` acts) has frames of other heights: each cell as tall as the tallest
            let (tw, th) = (self.sheet[0].width(), self.sheet.iter().map(|i| i.height()).max().unwrap());
            let mut big = image::RgbaImage::new(tw * cols, th * rows);
            for (i, im) in self.sheet.iter().enumerate() {
                image::imageops::replace(&mut big, im, ((i as u32 % cols) * tw) as i64, ((i as u32 / cols) * th) as i64);
            }
            let path = a.s("sheet", &format!("{}_strip.png", self.run));
            match save_sheet(&big, &path) {
                Ok(()) => eprintln!("[technoape] filmstrip {} ({} frames)", path, self.sheet.len()),
                Err(e) => eprintln!("[technoape] filmstrip {path}: {e}"),
            }
        }
    }
}

/// Filmstrip to `path` (`sheet=`): PNG if its extension names no format (bugs/2026-12-01_14-46-59-crash).
pub(crate) fn save_sheet(img: &image::RgbaImage, path: &str) -> image::ImageResult<()> {
    img.save_with_format(path, image::ImageFormat::from_path(path).unwrap_or(image::ImageFormat::Png))
}

/// Frames a shot waits after loading before it is taken (`shot=`, ADR 0018).
pub(crate) const SHOT_FRAMES: u64 = 400;
/// Whether a shot `frames` after loading has its light settled.
pub(crate) fn shot_settled(frames: u64) -> bool {
    frames >= SHOT_FRAMES
}

/// The sky's clock from the server, `t` seconds into the run; a view or shot holds it at `time=` so the `lod` view
/// repeats (ADR 0073).
pub(crate) fn sky_time(run: &str, shot: bool, time0: f64, t: f64) -> f64 {
    if run == "view" || shot { time0 } else { time0 + t }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film keeps the run's time: a frame a tick, the ticks that got none made up by the next, none twice.
    #[test]
    fn a_film_keeps_time() {
        assert_eq!(film_copies(0, 0), 1, "the first frame");
        assert_eq!(film_copies(1, 1), 1, "on time");
        assert_eq!(film_copies(4, 2), 3, "ticks 2 and 3 got no frame: tick 4's is written for them too");
        assert_eq!(film_copies(1, 2), 0, "a tick written already");
        // a run of uneven ticks ends with a frame a tick
        let mut n = 0;
        for k in [0, 1, 2, 5, 6, 9, 10, 11, 29] {
            n += film_copies(k, n);
        }
        assert_eq!(n, 30);
    }

    /// `sun=-20` and `sun=-2` are that far under the horizon wherever the world's clock starts, by day or by night.
    #[test]
    fn a_sun_under_the_horizon_is_found_by_day_and_by_night() {
        let w = World::new(64, 32, 1);
        let args = |at: &str| Args([("at".to_string(), at.to_string())].into_iter().collect());
        for at in ["1,0.2,0", "-1,0.2,0", "0,0.2,1", "0,0.2,-1"] {
            for deg in [-20.0, -2.0] {
                let a = args(at);
                let up = crate::stand_at(&a).unwrap();
                let got = engine::power::sun_at(&w, 0, sun_time(&w, &a, deg)).0.dot(up).asin().to_degrees();
                assert!((got - deg).abs() < 3.0, "{at} sun={deg}: {got}");
            }
        }
    }

    /// A stand run's move starts after the warm-up and ends with the run.
    #[test]
    fn a_move_spans_the_run() {
        assert_eq!(move_share(2.0, 3.0, 0.5, false), 0.0);
        assert!((move_share(3.0 + 7.5, 3.0, 0.5, false) - 0.5).abs() < 1e-12);
        assert_eq!(move_share(99.0, 3.0, 0.5, true), 1.0);
        assert_eq!(move_share(run_len("stand", 3.0, 0.5), 3.0, 0.5, false), 1.0, "the move ends with the run");
        assert!(move_share(run_len("stand", 3.0, 0.5) - 0.1, 3.0, 0.5, false) < 1.0);
        assert!(move_share(3.0 + 1.5, 3.0, 0.5, true) < 0.1, "eased: slow at first");
    }

    /// `sheet=` with an extension no image format has (bugs/2026-12-01_14-46-59-crash) is written as a PNG, not a panic.
    #[test]
    fn a_sheet_of_an_unknown_extension_is_a_png() {
        let dir = std::env::temp_dir().join(format!("technoape-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("strip.sheet").to_string_lossy().into_owned();
        save_sheet(&image::RgbaImage::new(4, 2), &path).unwrap();
        assert_eq!(image::ImageReader::open(&path).unwrap().with_guessed_format().unwrap().format(), Some(image::ImageFormat::Png));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_shot_shows_the_sky_at_its_time_however_long_loading_took() {
        assert_eq!(sky_time("stand", true, 225.0, 1.5), sky_time("stand", true, 225.0, 6.0), "a shot on a busy PC is the quiet PC's");
        assert_eq!(sky_time("stand", true, 225.0, 6.0), 225.0);
        assert_eq!(sky_time("stand", false, 225.0, 6.0), 231.0, "a benchmark's sky runs");
    }

    /// Eye far over a small moon, past its sphere of influence (eye=40000): put in the frame it lies in, not read as
    /// inertial (10^10 m off).
    #[test]
    fn a_stand_eye_past_its_bodys_sphere_is_in_the_frame_it_lies_in() {
        let w = World::with_grid(1536, engine::bodies::moon_columns(1536), 1, None, None, 0.0, 7);
        let i = engine::bodies::find("callisto").unwrap();
        let args = |eye: &str| Args([("body", "4"), ("at", "1,0.15,0"), ("eye", eye)].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        let b = &w.bodies[i];
        for eye in ["2", "40000", "150000"] {
            let p = pose("stand", 0.0, &w, 0.0, 0.0, 0.0, 1.0, &args(eye));
            let up = crate::stand_at(&args(eye)).unwrap();
            let want = w.pose(i, w.time).to_inertial(b.centre, b.centre + up * (b.top(up) + eye.parse::<f64>().unwrap()));
            assert!((w.to_inertial(p.pos) - want).length() < 0.01,"eye {eye}: {:?} against {want:?}", w.to_inertial(p.pos));
        }
    }

    #[test]
    fn an_open_ended_play_session_keeps_no_frame_numbers() {
        let args = |kv: &[(&str, &str)]| Args(kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert!(!keeps_frames("play", &args(&[])), "a session played until it is closed");
        assert!(keeps_frames("play", &args(&[("seconds", "20")])), "the gate's feel report");
        assert!(keeps_frames("stand", &args(&[])), "a benchmark run");
    }
}
