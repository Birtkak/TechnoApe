//! The camera drone flown ([draft], `engine::drone`): a drone console used, the server hands over a drone and the view is its
//! camera's, on whatever body it hangs. The walk keys fly it, jump and crouch climb and sink, sprint is fast, the mouse looks; the
//! dig button is its lamp, the wheel takes the next drone, H sends it over its dock, the place button or Esc leaves it. The one
//! view is drawn from there, not a second one beside the player's own, so a frame costs what it costs to stand there. The own body
//! stands still at the console.
// shortcut: the pilot's own body is not drawn when the drone looks at it (the server tells nobody of themselves); draw it as in
// third person when that is missed
// shortcut: the land round the console is let go by the streamer as for a teleport, and loads again on leaving
use super::*;
use engine::drone::{self as d, Order, Stick, Told};

/// How often the server is told where the drone is, seconds.
const TELL_S: f64 = 0.05;
/// Seconds a drone's move is eased over, between two of the server's messages of it.
const EASE_S: f64 = 0.12;
/// The lamp: warm white, the colour of the electric lamp's light.
const LAMP: [f32; 3] = [1.3, 1.2, 1.0];

/// The sound of a drone's jets, how far they are heard, m (its row's `reach`), and how far from its dock's middle one is in flight:
/// the one that waits hangs a metre over it, still.
pub(crate) const FLY: &str = "drone.fly";
pub(crate) const HEARD_M: f32 = 26.0;
const OFF_DOCK_M: f64 = 2.0;
/// How loud the jets of the drone one flies are to its pilot, still and at full speed: a hum that tells it is flown, not a noise.
const OWN: [f32; 2] = [0.12, 0.4];

/// The jets of a drone at `at` whose dock's middle is `dock`, for `Hall`: none while it waits there.
fn jets(dock: DVec3, at: DVec3, ear: DVec3, hall: &mut crate::models::Hall) {
    if at.distance(dock) > OFF_DOCK_M {
        hall.add(FLY, at - ear, HEARD_M);
    }
}

/// How loud the own drone's jets are to its pilot at `pace`, a share of its full speed.
fn own_gain(pace: f64) -> f32 {
    OWN[0] + (OWN[1] - OWN[0]) * pace.min(1.0) as f32
}

/// The drone this player flies.
pub(crate) struct View {
    pub(crate) feed: d::Feed,
    pub(crate) flight: d::Flight,
    /// Its battery, a share of full; its lamp on.
    battery: f32,
    lamp: bool,
    /// When the server was last told of it.
    told: Instant,
}

/// A drone near the view, eased from where it was to where the server last told it is.
pub(crate) struct Near {
    from: (DVec3, DVec3),
    to: (DVec3, DVec3),
    /// A player drone.
    player: bool,
    at: Instant,
}

impl Near {
    fn now(&self) -> (DVec3, DVec3) {
        let k = (self.at.elapsed().as_secs_f64() / EASE_S).min(1.0);
        (self.from.0.lerp(self.to.0, k), self.from.1.lerp(self.to.1, k).normalize_or(self.to.1))
    }
}

impl App {
    /// Whether a relay satellite works over `body` (the server's `relayed`, from the satellites it told).
    pub(crate) fn relayed(&self, body: u16) -> bool {
        self.globe.sats.iter().any(|s| s.id != engine::orbit::PLANNED && s.kind == engine::orbit::Does::Relay && s.orbit.body == body)
    }
}

fn key(b: Block) -> (u16, u8, i32, i32, i32) {
    (b.body, b.face, b.pos.x, b.pos.y, b.pos.z)
}

impl App {
    /// Whether a drone at some base waits for this player, of either kind.
    pub(crate) fn drone_waits(&self) -> bool {
        self.globe.places.iter().any(|p| p.pilot.is_empty() && match p.what {
            engine::ship::What::Avatar { covered, .. } => covered,
            engine::ship::What::Drone { battery, .. } => battery > 0,
            _ => false,
        })
    }

    /// Where what lies about is drawn round: the drone flown, else the feet; aboard a ship under way ([draft]) where they are drawn, a
    /// tick behind with the ship: at 15 km/s between planets that is 750 m, out of sight of it.
    pub(crate) fn view_at(&self) -> DVec3 {
        let behind = self.aboard.filter(|a| a.1.elapsed().as_secs_f64() < 0.3).and_then(|a| Some(self.rigid.get(&a.0)?.pose(self.posed_at).0 - self.world.rigid.get(a.0)?.pos));
        self.drone.as_ref().map_or(self.me.pos + behind.unwrap_or(DVec3::ZERO), |v| v.flight.pos)
    }

    /// The server's word on the drone this player flies.
    pub(crate) fn told_drone(&mut self, t: Told) {
        match t {
            Told::Link(feed) => {
                // (another way of seeing far, or a menu, left; a shape or a dig held, let go)
                self.mount_leave();
                (self.scope, self.looking, self.zoomed, self.held) = (None, false, false, None);
                if self.menu.is_some() {
                    self.set_menu(None);
                }
                self.link.send(ToServer::Dig(None));
                let flight = d::Flight { pos: DVec3::from_array(feed.pos), vel: DVec3::ZERO, fwd: DVec3::from_array(feed.fwd.map(f64::from)), pitch: feed.pitch as f64 };
                let lamp = self.drone.as_ref().is_some_and(|v| v.lamp);
                self.drone = Some(View { battery: feed.battery, feed, flight, lamp, told: Instant::now() });
            }
            Told::At { dock, pos, fwd } => {
                if let Some(v) = self.drone.as_mut().filter(|v| v.feed.dock == dock) {
                    (v.flight.pos, v.flight.vel) = (DVec3::from_array(pos), DVec3::ZERO);
                    v.flight.fwd = DVec3::from_array(fwd.map(f64::from));
                }
            }
            Told::Battery(b) => {
                if let Some(v) = self.drone.as_mut() {
                    v.battery = b;
                }
            }
            Told::Off(why) => {
                self.drone = None;
                // (the blueprints opened over there)
                if self.menu == Some(Menu::Prints) {
                    self.set_menu(None);
                }
                if let Some(why) = why {
                    self.notice(engine::notice::Notice::told(engine::notice::Tone::Care, "drone", &why));
                }
            }
        }
    }

    /// The drones near the view, as the server tells them: the whole list each time.
    pub(crate) fn told_drones(&mut self, v: Vec<d::Seen>) {
        let mut was = std::mem::take(&mut self.drones);
        for s in v {
            let to = (DVec3::from_array(s.pos), DVec3::from_array(s.fwd.map(f64::from)));
            // (one that jumped, sent home, is there at once)
            let from = was.remove(&key(s.dock)).map(|n| n.now()).filter(|f| f.0.distance(to.0) < 8.0).unwrap_or(to);
            self.drones.insert(key(s.dock), Near { from, to, player: s.player, at: Instant::now() });
        }
    }

    /// The mouse's move for the player's own look: none while it turns a drone's camera.
    pub(crate) fn drone_look(&mut self, (mx, my): (f64, f64)) -> (f64, f64) {
        let Some(v) = self.drone.as_mut() else { return (mx, my) };
        let sens = 0.0025 * self.settings.get(S::Sensitivity);
        let my = if self.settings.on(S::InvertY) { -my } else { my };
        let up = phys::up(&self.world, v.flight.pos);
        v.flight.fwd = glam::DQuat::from_axis_angle(up, -mx * sens) * v.flight.fwd;
        v.flight.pitch = (v.flight.pitch - my * sens).clamp(-1.55, 1.55);
        (0.0, 0.0)
    }

    /// Flies the drone a frame on by the keys, tells the server, and gives its camera's view; None when none is flown.
    pub(crate) fn drone_fly(&mut self, dt: f64) -> Option<Pose> {
        let k = |a: Act| self.settings.held(&self.keys, a) as i32 as f64;
        let still = self.menu.is_some() || self.typing.is_some();
        let stick = if still {
            Stick::default()
        } else {
            Stick { ahead: k(Act::Forward) - k(Act::Back), right: k(Act::Right) - k(Act::Left), up: k(Act::Jump) - k(Act::Down), fast: self.settings.held(&self.keys, Act::Sprint) }
        };
        let dock = self.drone.as_ref()?.feed.dock;
        // (its body's ground not in yet, it waits: nothing is solid there)
        let ready = self.world.loaded(dock.body as usize);
        let reach = d::reach(self.relayed(dock.body));
        let v = self.drone.as_mut()?;
        if ready {
            d::step(&self.world, dock, &mut v.flight, stick, reach, dt.min(0.1));
            if v.told.elapsed().as_secs_f64() >= TELL_S {
                v.told = Instant::now();
                let f = &v.flight;
                self.link.send(ToServer::Drone(Order::Fly { dock, pos: f.pos.to_array(), fwd: f.fwd.as_vec3().to_array(), pitch: f.pitch as f32 }));
            }
        }
        let f = &v.flight;
        let up = phys::up(&self.world, f.pos);
        let fwd = phys::tangent(f.fwd, up, f.fwd);
        Some(Pose { pos: f.pos, fwd: glam::DQuat::from_axis_angle(fwd.cross(up), f.pitch) * fwd, up })
    }

    /// The buttons and the wheel while a drone is flown; false: not its (the menus, the chat).
    pub(crate) fn drone_act(&mut self, a: &str) -> bool {
        if self.drone.is_none() || self.menu.is_some() || self.typing.is_some() {
            return false;
        }
        // (a blueprint in hand, or its corners being picked, has the buttons and the wheel first)
        if self.blue.busy() && matches!(a, "L" | "R" | "l" | "r" | "up" | "down" | "esc") {
            return self.print_act(a);
        }
        match a {
            "R" | "esc" => {
                self.link.send(ToServer::Drone(Order::Leave));
                self.drone = None;
            }
            "L" => {
                if let Some(v) = self.drone.as_mut() {
                    v.lamp = !v.lamp;
                }
            }
            "up" | "down" => self.link.send(ToServer::Drone(Order::Next(a == "down"))),
            "h" => self.link.send(ToServer::Drone(Order::Home)),
            // (the hands are on the console)
            "l" | "r" | "b" | "q" | "fly" | "telescope" | "C" | "c" | "zoom" | "unzoom" | "f5" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {}
            _ => return false,
        }
        true
    }

    /// The drone's lamp, ahead of its camera, on the body `cf` the view is on.
    pub(crate) fn drone_lamp(&self, cf: usize, eye: &Pose) -> Option<(u16, DVec3, [f32; 3])> {
        let on = self.drone.as_ref().is_some_and(|v| v.lamp) && cf < self.world.bodies.len();
        on.then(|| (cf as u16, eye.pos + eye.fwd * 0.4, LAMP))
    }

    /// The jets of the drones in flight near the ear.
    pub(crate) fn drones_heard(&self, ear: DVec3, hall: &mut crate::models::Hall) {
        // (one just taken over is still in the server's last list: `own_jets` sounds it)
        let own = self.drone.as_ref().map(|v| v.feed.dock).or(self.avatar.as_ref().map(|a| a.pad)).map(key);
        for (k, n) in self.drones.iter().filter(|(k, _)| Some(**k) != own) {
            let dock = Block { body: k.0, face: k.1, pos: glam::IVec3::new(k.2, k.3, k.4) };
            jets(self.world.block_centre(dock), n.now().0, ear, hall);
        }
    }

    /// The jets of the drone this player flies or works through, by its speed; 0 with none.
    pub(crate) fn own_jets(&self) -> f32 {
        let pace = match (&self.drone, &self.avatar) {
            (Some(v), _) => v.flight.vel.length() / d::FAST,
            (_, Some(_)) => self.me.vel.length() / engine::avatar::FAST,
            _ => return 0.0,
        };
        own_gain(pace)
    }

    /// The drones near the view for `Models::frame`: the body, the middle, the way it faces, and whether it is a player drone.
    pub(crate) fn drones_shown(&self) -> Vec<(usize, DVec3, DVec3, bool)> {
        self.drones.iter().map(|(k, n)| (k.0 as usize, n.now(), n.player)).map(|(b, (p, f), w)| (b, p, f, w)).collect()
    }
}

/// What is written over a drone's picture: which it is, how high and far it hangs, its battery and signal (its keys stand at the left: `modes`).
pub(crate) fn draw(app: &App, paint: &mut hud::Paint, lw: f32, lh: f32) {
    let Some(v) = &app.drone else { return };
    let ink = [0.9, 0.95, 1.0, 0.9];
    // the picture's corners, as a finder's
    let (m, arm) = (28.0, 34.0);
    for (x, y) in [(m, m), (lw - m, m), (m, lh - m), (lw - m, lh - m)] {
        let (w, h) = (if x > lw / 2.0 { -arm } else { arm }, if y > lh / 2.0 { -arm } else { arm });
        paint.rect(x.min(x + w), y - 1.0, arm, 2.0, ink, 0);
        paint.rect(x - 1.0, y.min(y + h), 2.0, arm, ink, 0);
    }
    paint.rect(lw / 2.0 - 1.0, lh / 2.0 - 1.0, 2.0, 2.0, ink, 0);
    let far = v.flight.pos.distance(app.world.block_centre(v.feed.dock));
    let relay = app.relayed(v.feed.dock.body);
    let signal = d::signal(far, d::reach(relay)) as f32;
    let place = &app.world.bodies[v.feed.dock.body as usize];
    let high = {
        let b = app.world.block_at(v.flight.pos);
        v.flight.pos.distance(place.centre) - place.ground_r(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5)
    };
    let red = [1.0, 0.45, 0.35, 1.0];
    let left = (v.battery as f64 * d::BATTERY_S) as u32;
    let says = [
        (format!("LIVE  {}  ({} of {})", v.feed.name, v.feed.nth.0, v.feed.nth.1), false),
        (format!("{:.0} m from its dock, {:.0} m over the ground", far, high.max(0.0)), signal < 0.2),
        (format!("Battery {:.0}%, {}:{:02} left", v.battery * 100.0, left / 60, left % 60), v.battery < 0.15),
        (format!("Signal {:.0}%{}", signal * 100.0, if relay { " by relay satellite" } else { "" }), signal < 0.2),
    ];
    // (on a pane: bare, it was lost over grass and snow)
    let (x, mut y) = (m + 14.0, lh - m - 90.0);
    let w = says.iter().map(|s| hud::text_width(&s.0)).fold(0.0, f32::max);
    hud::glass(paint, x - 8.0, y - 6.0, w + 16.0, 20.0 * says.len() as f32 + 6.0);
    for (s, bad) in says {
        paint.text_px(x, y, &s, if bad { red } else { ink }, hud::SMALL);
        y += 20.0;
    }
    let mid = |paint: &mut hud::Paint, y: f32, s: &str, c: [f32; 4]| paint.text_px(lw / 2.0 - hud::text_width(s) / 2.0, y, s, c, hud::SMALL);
    if !app.world.loaded(v.feed.dock.body as usize) {
        mid(paint, lh / 2.0 + 30.0, &format!("Waiting for the picture from {}", place.name), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drone waiting over its dock is silent, of either kind; one in flight is heard from its side; the own one by its speed.
    #[test]
    fn a_drone_in_flight_is_heard_and_a_waiting_one_is_not() {
        let w = World::new(768, 256, 1);
        let dock = w.air_over_ground(0, w.bodies[0].spawn);
        let (c, up) = (w.block_centre(dock), phys::up(&w, w.block_centre(dock)));
        let ear = c + up.any_orthonormal_vector() * 5.0;
        let hear = |at: DVec3| {
            let mut h = crate::models::Hall::default();
            jets(c, at, ear, &mut h);
            h.heard(&[]).pop()
        };
        assert!(hear(d::home(&w, dock)).is_none(), "a camera drone");
        assert!(hear(engine::avatar::home(&w, dock) + up * (phys::HEIGHT * 0.5)).is_none(), "a player drone");
        let at = c + up * 4.0;
        let (row, g, way) = hear(at).unwrap();
        assert!(row == FLY && g > 0.3 && way.dot((at - ear).normalize()) > 0.9, "{g} {way}");
        assert!(own_gain(0.0) > 0.0 && own_gain(0.5) > own_gain(0.0) && own_gain(3.0) == OWN[1]);
    }
}
