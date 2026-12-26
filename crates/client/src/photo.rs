//! Photo mode (ADR 0625): the picture without the interface, from a camera the player moves a little way round its own head, saved as a PNG
//! in `screenshots/`. The game goes on meanwhile and the body stands still. The camera sees no more than the head could by leaning: it
//! keeps within `REACH`, in the open and in the head's own sight, so no wall is looked behind and nothing far is scouted.
//! The screenshot key alone saves what is on the screen.
use super::*;
use crate::settings::Act;

/// The farthest the camera goes from the head, m; the room it keeps to what is solid, so the near plane stays out of it.
const REACH: f64 = 6.0;
const ROOM: f64 = 0.25;
/// The step along the way out from the head, m.
const STEP: f64 = 0.1;
/// The camera's pace, and with sprint held, m/s; its tilt, radians a second.
const PACE: f64 = 2.0;
const FAST: f64 = 5.0;
const TILT: f64 = 0.8;
/// The most the wheel zooms in (the zoom key's own), and a notch of it.
const ZOOM_MOST: f64 = 3.0;
const NOTCH: f64 = 1.1;

pub(crate) struct Photo {
    /// The camera from the head, m, in the frame of the body the head was in at the last frame, and up there.
    off: DVec3,
    frame: usize,
    /// The head's own view then.
    eye: Pose,
    /// The camera's look: level, its pitch over that and its tilt, radians.
    ahead: DVec3,
    pitch: f64,
    tilt: f64,
    pub(crate) zoom: f64,
    /// Which of its places F5 put it at last.
    spot: u8,
    health: u8,
    since: Instant,
    /// The last picture taken, and what came of it.
    taken: Option<Instant>,
    pub(crate) said: Option<(String, Instant)>,
}

/// As far of `off` from `eye` as the camera gets: within `reach`, all the way there with `ROOM` round it.
fn held(solid: impl Fn(DVec3) -> bool, eye: DVec3, off: DVec3, reach: f64) -> DVec3 {
    let Some(way) = off.try_normalize() else { return DVec3::ZERO };
    let far = off.length().min(reach);
    // the ball round it by its six ends and its eight corners
    let c = ROOM / 3f64.sqrt();
    let round = (0..14).map(|k| match k {
        0..6 => DVec3::AXES[k / 2] * if k % 2 == 0 { ROOM } else { -ROOM },
        _ => DVec3::new(if k & 1 == 0 { c } else { -c }, if k & 2 == 0 { c } else { -c }, if k - 6 < 4 { c } else { -c }),
    });
    let free = |t: f64| !solid(eye + way * t) && !round.clone().any(|d| solid(eye + way * t + d));
    let mut t = 0.0;
    while t < far {
        let next = (t + STEP).min(far);
        if !free(next) {
            break;
        }
        t = next;
    }
    way * t
}

/// Where point `p` beside body `b` as it is drawn, at `at` and so turned, lies beside the body of the last tick: a frame shows it up to a
/// tick behind, which is metres on a fast ship.
fn from_drawn(b: &engine::rigid::Rigid, at: (DVec3, DQuat), p: DVec3) -> DVec3 {
    b.pos + b.rot * (at.1.inverse() * (p - at.0))
}

impl Photo {
    fn new(eye: &Pose, cam: &Pose, frame: usize, health: u8) -> Photo {
        let mut p = Photo { off: cam.pos - eye.pos, frame, eye: *eye, ahead: DVec3::X, pitch: 0.0, tilt: 0.0, zoom: 1.0, spot: 0, health, since: Instant::now(), taken: None, said: None };
        p.look(cam.fwd);
        p
    }

    /// Looks along `fwd`, no tilt.
    fn look(&mut self, fwd: DVec3) {
        let up = self.eye.up;
        self.ahead = phys::tangent(fwd, up, self.eye.fwd);
        (self.pitch, self.tilt) = (fwd.dot(up).clamp(-1.0, 1.0).asin().clamp(-1.55, 1.55), 0.0);
    }

    /// The next of its places: before the face looking back at it, behind the head, the head itself.
    fn next(&mut self) {
        self.spot = (self.spot + 1) % 3;
        let flat = phys::tangent(self.eye.fwd, self.eye.up, self.eye.fwd);
        let (off, fwd) = [(DVec3::ZERO, self.eye.fwd), (flat * 2.5, -flat), (-flat * 3.5, flat)][self.spot as usize];
        self.off = off;
        self.look(fwd);
    }

    /// The camera, `eye` the head now.
    pub(crate) fn pose(&self, eye: &Pose) -> Pose {
        let fwd = DQuat::from_axis_angle(self.ahead.cross(eye.up).normalize(), self.pitch) * self.ahead;
        // (up square to the look, or the tilt at a steep look would be none)
        let up = (eye.up - fwd * fwd.dot(eye.up)).normalize();
        Pose { pos: eye.pos + self.off, fwd, up: DQuat::from_axis_angle(fwd, self.tilt) * up }
    }

    /// The head came to `eye`: the camera goes along, turned as up turned.
    fn carry(&mut self, eye: &Pose) {
        let turn = DQuat::from_rotation_arc(self.eye.up, eye.up);
        self.off = turn * self.off;
        self.ahead = phys::tangent(turn * self.ahead, eye.up, eye.fwd);
        self.eye = *eye;
    }
}

impl App {
    /// Whether anything solid holds point `p`, for a camera out from the head (ADR 0208).
    pub(crate) fn solid_to_camera(&self) -> impl Fn(DVec3) -> bool + '_ {
        let w = &self.world;
        // (this player's own seat is no wall: lain on a bed the eye is in its cell, and the camera would stay in the head)
        let mine = self.seat.map(|(s, _)| w.block_at(s));
        move |p: DVec3| {
            let b = w.block_at(p);
            b.pos.z >= 0 && BLOCKS.solid(w.block(b)) && Some(b) != mine
        }
    }

    /// Photo mode's inputs while it is on; false: not its. Every key of the game's own is quiet then.
    pub(crate) fn photo_act(&mut self, a: &str) -> bool {
        if self.photo.is_none() || self.menu.is_some() || self.texting() {
            return false;
        }
        let p = self.photo.as_mut().unwrap();
        match a {
            "photo" | "esc" => self.photo = None,
            // (the form shows what the player sees, its interface too)
            "f9" => {
                self.photo = None;
                return false;
            }
            "L" | "screenshot" => self.photo_grab = true,
            "up" => p.zoom = (p.zoom * NOTCH).min(ZOOM_MOST),
            "down" => p.zoom = (p.zoom / NOTCH).max(1.0),
            "f5" => p.next(),
            "emotes" | "emotes-" => return false,
            // (off-screen films: photo:<right>,<up>,<ahead> of the head in metres, looking at it)
            a if a.starts_with("photo:") => {
                if let [right, up, ahead] = a[6..].split(',').filter_map(|v| v.parse::<f64>().ok()).collect::<Vec<_>>()[..] {
                    let e = p.eye;
                    let flat = phys::tangent(e.fwd, e.up, e.fwd);
                    p.off = flat.cross(e.up) * right + e.up * up + flat * ahead;
                    p.look(-(p.off + e.up * 0.4).normalize_or(e.fwd));
                }
            }
            a => return settings::ACTS.iter().any(|d| d.press == a || d.release == a),
        }
        true
    }

    /// Photo mode on: from the view there is, so nothing jumps. What the hands held is let go.
    pub(crate) fn photo_start(&mut self) {
        if self.run != "play" || !self.spawned || self.dead.is_some() || self.drone.is_some() || self.menu.is_some() {
            return;
        }
        self.mount_leave();
        (self.scope, self.looking, self.zoomed) = (None, false, false);
        self.hands_off();
        self.guide.hold = None;
        self.link.send(ToServer::Dig(None));
        let up = self.me.body_up(phys::up(&self.world, self.me.pos));
        let flat = phys::tangent(self.me.fwd, up, self.me.fwd);
        let eye = Pose { pos: self.me.pos + up * self.eye_h(), fwd: DQuat::from_axis_angle(flat.cross(up), self.pitch) * flat, up };
        let cam = self.camera(&eye);
        self.photo = Some(Photo::new(&eye, &cam, self.world.frame_at(eye.pos), self.vitals.0));
        self.photo.as_mut().unwrap().spot = if self.person < 3 { [0, 2, 1][self.person as usize] } else { 0 };
    }

    /// The mouse's move for the player's own look: none while it turns the camera.
    pub(crate) fn photo_look(&mut self, (mx, my): (f64, f64)) -> (f64, f64) {
        let sens = 0.0025 * self.settings.get(S::Sensitivity);
        let my = if self.settings.on(S::InvertY) { -my } else { my };
        let Some(p) = self.photo.as_mut() else { return (mx, my) };
        p.ahead = DQuat::from_axis_angle(p.eye.up, -mx * sens / p.zoom) * p.ahead;
        p.pitch = (p.pitch - my * sens / p.zoom).clamp(-1.55, 1.55);
        (0.0, 0.0)
    }

    /// The camera a frame on by the keys, the head now at `eye`: kept where it may be. Photo mode ends when the player is hurt, dies, or comes
    /// into another body's frame.
    pub(crate) fn photo_fly(&mut self, dt: f64, eye: &Pose) {
        let Some(mut p) = self.photo.take() else { return };
        if self.vitals.0 < p.health && !self.creative {
            return self.notice(engine::notice::Notice::new(engine::notice::Tone::Bad, "photo", "You are being hurt", "Photo mode closed"));
        }
        if self.dead.is_some() || self.drone.is_some() || self.menu.is_some() || self.world.frame_at(eye.pos) != p.frame {
            return;
        }
        p.health = self.vitals.0;
        p.carry(eye);
        if !self.texting() {
            let k = |a: Act| self.settings.held(&self.keys, a) as i32 as f64;
            let cam = p.pose(eye);
            let go = cam.fwd * (k(Act::Forward) - k(Act::Back)) + p.ahead.cross(eye.up) * (k(Act::Right) - k(Act::Left)) + eye.up * (k(Act::Jump) - k(Act::Down));
            let pace = if self.settings.held(&self.keys, Act::Sprint) { FAST } else { PACE };
            p.off += go.clamp_length_max(1.0) * pace * dt.min(0.1);
            p.tilt += (k(Act::RollRight) - k(Act::RollLeft)) * TILT * dt.min(0.1);
        }
        p.off = self.photo_held(eye, p.off);
        self.photo = Some(p);
    }

    /// `off` from the head, as far as the camera may go.
    fn photo_held(&self, eye: &Pose, off: DVec3) -> DVec3 {
        let (w, ground) = (&self.world, self.solid_to_camera());
        let reach = self.camera_reach(REACH) + self.risen_by();
        // (a ship's walls too, where it is drawn; at its helm the whole of it is in view, as in third person)
        let near = |b: &&engine::rigid::Rigid| b.loose.is_none() && Some(b.id) != self.helm.map(|h| h.body);
        let close = |(b, at): &(&engine::rigid::Rigid, (DVec3, DQuat))| b.shape.as_ref().is_some_and(|s| at.0.distance(eye.pos) < s.radius + reach + 1.0);
        let builds: Vec<_> = w.rigid.list.iter().filter(near).map(|b| (b, self.rigid.get(&b.id).map_or((b.pos, b.rot), |s| s.pose(self.posed_at)))).filter(close).collect();
        let solid = |p: DVec3| ground(p) || builds.iter().any(|(b, at)| b.solid(b.to_local(from_drawn(b, *at, p)).floor().as_ivec3()));
        held(solid, eye.pos, off, reach)
    }

    /// How far a camera goes from the head: `own`, or at a ship's helm far enough for the whole ship (ADR 0625).
    pub(crate) fn camera_reach(&self, own: f64) -> f64 {
        self.helm.and_then(|h| Some(self.world.rigid.get(h.body)?.dims.as_dvec3().length() * 1.6 + own)).unwrap_or(own)
    }

    /// The layer over the picture in photo mode: what stands in the world but is drawn flat, and on no saved picture the keys and what became
    /// of the last one.
    pub(crate) fn photo_layer(&self, eye: &Pose) -> hud::Paint {
        let (lw, lh) = self.ui_size();
        let mut paint = hud::Paint::new(lw, lh);
        let Some(p) = &self.photo else { return paint };
        let cam = p.pose(eye);
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse((self.fov() as f32).to_radians(), w() as f32 / h() as f32, 0.1);
        let vp = proj * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, cam.fwd.as_vec3(), cam.up.as_vec3());
        self.sky_lights(&mut paint, &vp, &cam, false);
        self.signs(&mut paint, &vp, cam.pos);
        if self.photo_grab {
            return paint;
        }
        self.gesture_draw(&mut paint);
        let mid = |paint: &mut hud::Paint, y: f32, s: &str, a: f32| paint.text_px(lw / 2.0 - hud::text_width(s) / 2.0, y, s, [1.0, 1.0, 1.0, a], hud::SMALL);
        if let Some(at) = p.taken.map(|t| t.elapsed().as_secs_f32()).filter(|t| *t < 0.25) {
            paint.rect(0.0, 0.0, lw, lh, [1.0, 1.0, 1.0, 0.5 * (1.0 - at / 0.25)], 0);
        }
        if let Some((s, at)) = p.said.as_ref().map(|s| (&s.0, s.1.elapsed().as_secs_f32())).filter(|s| s.1 < 4.0) {
            mid(&mut paint, 24.0, s, (4.0 - at).min(1.0));
        }
        let age = p.since.elapsed().as_secs_f32();
        if age < 12.0 {
            let a = 0.85 * (12.0 - age).min(1.0);
            let key = |a: Act| self.settings.binds[a as usize].iter().flatten().next().map_or("-".to_string(), |b| b.label());
            mid(&mut paint, lh - 64.0, "Photo mode: the walk keys, jump and crouch move the camera", a);
            mid(&mut paint, lh - 44.0, &format!("{}: take a photo   Wheel: zoom   {} and {}: tilt", key(Act::Dig), key(Act::RollLeft), key(Act::RollRight)), a);
            mid(&mut paint, lh - 24.0, &format!("{}: face, back or your own eyes   {} held: emotes   {} or Esc: leave", key(Act::Person), key(Act::Emotes), key(Act::Photo)), a);
        }
        paint
    }

    /// The frame's picture is on its way to its file: the camera's click, and in photo mode a flash.
    pub(crate) fn photo_taken(&mut self) {
        self.photo_grab = false;
        self.audio.play("ui.click", None, 1.0, 1.0, false);
        if let Some(p) = self.photo.as_mut() {
            p.taken = Some(Instant::now());
        }
    }

    /// The word that a picture is saved, or why not.
    pub(crate) fn photo_told(&mut self) {
        while let Ok(line) = self.photo_said.1.try_recv() {
            if let Some(p) = self.photo.as_mut() {
                p.said = Some((line.clone(), Instant::now()));
            }
            self.notice(told(&line));
        }
    }
}

/// The card of what became of a picture.
fn told(line: &str) -> engine::notice::Notice {
    use engine::notice::{Notice, Tone};
    match line.strip_prefix("Saved ") {
        Some(at) => Notice::new(Tone::Info, "photo", "Picture saved", at.split_once('/').map_or(String::new(), |a| format!("In the folder {}", a.0))),
        None => Notice::told(Tone::Care, "photo", line),
    }
}

/// A frame on its way from the graphics card to a PNG: copied into a buffer of its own, read and written on a thread of its own.
pub(crate) struct Shot {
    pub(crate) buf: wgpu::Buffer,
    size: (u32, u32),
    row: usize,
}

impl Shot {
    pub(crate) fn new(device: &wgpu::Device) -> Shot {
        let (size, row) = ((w(), h()), row_bytes());
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("photo"), size: row as u64 * size.1 as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        Shot { buf, size, row: row as usize }
    }

    /// The copy is submitted: saved in `dir` once it is there, `said` told how it went.
    pub(crate) fn save(self, dir: &'static str, bgra: bool, said: std::sync::mpsc::Sender<String>) {
        let buf = self.buf.clone();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            if r.is_err() {
                let _ = said.send("The picture could not be read from the graphics card".into());
                return;
            }
            let job = move || {
                let img = match self.buf.slice(..).get_mapped_range() {
                    Ok(data) => opaque(&data, self.size, self.row, bgra),
                    Err(e) => return said.send(format!("The picture could not be read: {e}")),
                };
                self.buf.unmap();
                said.send(match write(std::path::Path::new(dir), &img) {
                    Ok(p) => format!("Saved {}", p.display().to_string().replace('\\', "/")),
                    Err(e) => format!("The picture could not be saved: {e}"),
                })
            };
            let _ = std::thread::Builder::new().name("photo".into()).spawn(move || drop(job()));
        });
    }
}

/// A frame's bytes with padded rows as a picture.
fn opaque(data: &[u8], (w, h): (u32, u32), row: usize, bgra: bool) -> image::RgbImage {
    let (r, b) = if bgra { (2, 0) } else { (0, 2) };
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h as usize {
        out.extend(data[y * row..][..w as usize * 4].as_chunks::<4>().0.iter().flat_map(|p| [p[r], p[1], p[b]]));
    }
    image::RgbImage::from_raw(w, h, out).expect("three bytes a pixel")
}

/// Writes `img` under this moment's name in `dir`, never over another: a second one of the same second gets a number.
fn write(dir: &std::path::Path, img: &image::RgbImage) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let stamp = sys::utc_stamp(now);
    for k in 1..100 {
        let p = dir.join(if k == 1 { format!("{stamp}.png") } else { format!("{stamp}-{k}.png") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return img.write_to(&mut std::io::BufWriter::new(f), image::ImageFormat::Png).map(|_| p).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("too many pictures this second".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: DVec3 = DVec3::new(10.0, 20.0, 30.0);

    #[test]
    fn the_camera_keeps_near_and_out_of_the_walls() {
        let open = |_: DVec3| false;
        assert_eq!(held(open, EYE, DVec3::X * 2.0, REACH), DVec3::X * 2.0);
        assert!((held(open, EYE, DVec3::new(30.0, 40.0, 0.0), REACH).length() - REACH).abs() < 1e-9, "no scouting");
        assert_eq!(held(open, EYE, DVec3::ZERO, REACH), DVec3::ZERO);
        // a wall 2 m off: short of it by its room, however far behind it the camera was sent
        let wall = |p: DVec3| (12.0..13.0).contains(&p.x);
        let got = held(wall, EYE, DVec3::X * 5.0, REACH);
        assert!((1.6..=1.75 + 1e-9).contains(&got.x), "at {}", got.x);
        // nor round its end: what stands behind it is not in the head's sight
        let end = |p: DVec3| wall(p) && p.y < 21.0;
        let got = held(end, EYE, DVec3::new(4.0, 0.5, 0.0), REACH);
        assert!(got.x < 1.8, "behind the wall: {got}");
        // grazing a wall alongside it is stopped with its room to spare, not with the near plane in it
        let side = |p: DVec3| p.y > 20.4;
        let got = held(side, EYE, DVec3::new(5.0, 1.0, 0.0), REACH);
        assert!(got.y <= 0.15 + 1e-9 && got.x > 0.3, "{got}");
        // a head in a solid block: the camera stays in it
        assert_eq!(held(|_| true, EYE, DVec3::X * 3.0, REACH), DVec3::ZERO);
    }

    /// A ship's walls stand where they are drawn, not where its last tick put it.
    #[test]
    fn a_moving_ships_wall_is_where_it_is_drawn() {
        let mut bodies = engine::rigid::Bodies::default();
        let id = bodies.spawn(IVec3::splat(3), vec![BLOCKS.id("stone"); 27], EYE + DVec3::X * 40.0, DQuat::from_rotation_z(0.3), false);
        let b = bodies.get(id).unwrap();
        let at = (EYE, DQuat::from_rotation_z(0.1));
        let was = b.to_local(from_drawn(b, at, at.0 + at.1 * DVec3::new(0.2, 0.1, 0.3)));
        let is = b.to_local(b.pos + b.rot * DVec3::new(0.2, 0.1, 0.3));
        assert!(was.distance(is) < 1e-9, "{was} {is}");
        let wall = |p: DVec3| b.solid(b.to_local(from_drawn(b, at, p)).floor().as_ivec3());
        assert!(wall(EYE) && !wall(b.pos));
    }

    #[test]
    fn photo_mode_starts_at_the_view_there_is_and_turns_with_up() {
        let up = DVec3::Z;
        let fwd = DVec3::new(0.8, 0.0, -0.6);
        let eye = Pose { pos: EYE, fwd, up };
        let mut p = Photo::new(&eye, &eye, 0, 100);
        let got = p.pose(&eye);
        assert!(got.pos == EYE && got.fwd.distance(fwd) < 1e-9 && got.up.dot(fwd).abs() < 1e-9, "{:?} {:?}", got.fwd, got.up);
        // before the face, looking back at it level
        p.next();
        let got = p.pose(&eye);
        assert!(got.pos.distance(EYE + DVec3::X * 2.5) < 1e-9 && got.fwd.distance(-DVec3::X) < 1e-9);
        // tilted, up leans to the side and the look stays
        p.tilt = 0.5;
        let tilted = p.pose(&eye);
        assert!(tilted.fwd.distance(got.fwd) < 1e-9 && (tilted.up.dot(DVec3::Z) - 0.5f64.cos()).abs() < 1e-9);
        p.tilt = 0.0;
        // the head carried to where up is another way: the camera is still before the face
        let to = Pose { pos: DVec3::ZERO, fwd: -DVec3::Z, up: DVec3::X };
        p.carry(&to);
        let got = p.pose(&to);
        assert!(got.pos.distance(-DVec3::Z * 2.5) < 1e-9 && got.fwd.distance(DVec3::Z) < 1e-9, "{:?} {:?}", got.pos, got.fwd);
    }

    /// A picture is news, so a card and no line of the chat; one that failed says so.
    #[test]
    fn a_saved_picture_is_a_card() {
        let n = told("Saved screenshots/2026-12-25_08-13-46.png");
        assert_eq!((n.title.as_str(), n.todo.as_str(), n.tone), ("Picture saved", "In the folder screenshots", engine::notice::Tone::Info));
        let n = told("The picture could not be saved: disk full");
        assert_eq!((n.title.as_str(), n.todo.as_str(), n.tone), ("The picture could not be saved", "Disk full", engine::notice::Tone::Care));
    }

    #[test]
    fn a_picture_is_saved_as_it_was_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("technoape-photo-{}", std::process::id()));
        // two pixels a row, the row padded to 12 bytes, blue first
        let data = [3, 2, 1, 0, 6, 5, 4, 0, 9, 9, 9, 9, 30, 20, 10, 0, 60, 50, 40, 0, 9, 9, 9, 9];
        let img = opaque(&data, (2, 2), 12, true);
        assert_eq!(img.as_raw()[..], [1, 2, 3, 4, 5, 6, 10, 20, 30, 40, 50, 60]);
        let (a, b) = (write(&dir, &img).unwrap(), write(&dir, &img).unwrap());
        assert_ne!(a, b);
        assert_eq!(image::open(&a).unwrap().to_rgb8(), img);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
