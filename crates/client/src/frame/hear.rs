//! What the head hears, and the first hours' hints.
use super::*;
use crate::ambience::Far;

/// The sound of a lift under way, and how far off it is gone, m.
pub(crate) const LIFT: &str = "lift.run";
pub(crate) const LIFT_M: f32 = 20.0;

/// A lift's car with someone in it: where it is, where it was when it last had moved `STIR` m and when that was, and when it was last seen.
pub(crate) struct Winch {
    at: DVec3,
    mark: (DVec3, Instant),
    seen: Instant,
    /// It has moved since it was first seen.
    went: bool,
}
const STIR: f64 = 0.05;
/// How long a car is remembered that is not seen, or that stands, s: another's feet, drawn a little late, are between two of its cells now and then.
const HOLD: f64 = 0.4;

impl Winch {
    /// Its winch turns: a car held up by a brown-out or by someone in its way is silent.
    fn runs(&self, now: Instant) -> bool {
        self.went && now.saturating_duration_since(self.mark.1).as_secs_f64() < HOLD
    }
}

/// The `cars` with someone in them this frame taken into those of the frames before: the same one twice (its rider and that rider's own figure) is one.
fn winches(known: &mut Vec<Winch>, cars: impl Iterator<Item = DVec3>, now: Instant) {
    for at in cars {
        match known.iter_mut().find(|w| w.at.distance(at) < 1.2) {
            Some(w) => {
                (w.at, w.seen) = (at, now);
                if at.distance(w.mark.0) > STIR {
                    (w.mark, w.went) = ((at, now), true);
                }
            }
            None => known.push(Winch { at, mark: (at, now), seen: now, went: false }),
        }
    }
    known.retain(|w| now.saturating_duration_since(w.seen).as_secs_f64() < HOLD);
}

#[test]
fn a_lift_is_heard_while_it_moves() {
    let t0 = Instant::now();
    let mut known = Vec::new();
    let mut run = |from: f64, till: f64, y: &dyn Fn(f64) -> Option<f64>| {
        let mut t = from;
        while t < till {
            let car = y(t).map(|y| DVec3::Y * y);
            winches(&mut known, car.into_iter().chain(car), t0 + std::time::Duration::from_secs_f64(t));
            t += 0.01;
        }
        (known.len(), known.iter().filter(|w| w.runs(t0 + std::time::Duration::from_secs_f64(t))).count())
    };
    assert_eq!(run(0.0, 0.3, &|_| Some(0.0)), (1, 0), "someone got in: it stands");
    assert_eq!(run(0.3, 1.0, &|t| Some(2.0 * (t - 0.3))), (1, 1), "it rides, once, though named twice");
    assert_eq!(run(1.0, 1.1, &|_| None), (1, 1), "between two cells");
    assert_eq!(run(1.1, 1.6, &|t| Some(2.0 * (t - 0.3))), (1, 1));
    assert_eq!(run(1.6, 2.1, &|_| Some(2.6)), (1, 0), "a brown-out holds it up");
    assert_eq!(run(2.1, 2.6, &|_| None), (0, 0), "they got out");
}

/// What the weather and the water are at the head, as `hear` took them: the sky and the fog are drawn from it too.
pub(super) struct Heard {
    pub title: bool,
    pub here: engine::weather::Here,
    pub blow: f64,
    /// Seconds since the start.
    pub t: f64,
    pub wet: f32,
    pub flash: f32,
}

impl App {
    /// First-hour hints (tips.rs): the first time each happens, once per player and install.
    pub(super) fn hint(&mut self, p: &Pose, sun_at: DVec3) {
        if self.run == "play" && self.spawned && self.home() != Menu::Title && self.menu != Some(Menu::Console) && self.settings.on(S::Hints) && self.tip.is_none_or(|t| t.1.elapsed().as_secs_f32() > crate::tips::SHOW_S) {
            let survival = !self.creative && !self.spectator;
            let flint = engine::items::ITEMS.named("flint");
            let level = crate::hud::core_level(self.core.0 as f32 / 10.0);
            let now_true = [
                self.inv.iter().flatten().any(|s| Some(s.item) == flint),
                survival && level < 2,
                survival && level > 2,
                // (the sun under this horizon, not `day`, which an eclipse dims too)
                // (and not on a bed: who sleeps through it needs no telling)
                self.world.up_at(p.pos).dot(sun_at.normalize()) < -0.1 && self.lies().is_none(),
                // (it says where one's things lie)
                self.dead.is_some() && !self.rules.has(engine::rules::Rule::Keep),
                // (not a chest's, a fire's or a workbench's window: the line is about the inventory's own grid)
                self.menu == Some(Menu::Inventory) && self.screen() == crate::inventory::Screen::Inventory,
            ];
            // (not in orbit over Terra either)
            let now_true = crate::tips::at_home(now_true, self.avatar.is_none() && self.world.frame_at(p.pos) == 0 && self.world.altitude(p.pos) < engine::world::AIR_TOP_M);
            let seen = self.settings.get(S::HintsSeen) as u32;
            if let Some(k) = crate::tips::first_new(seen, now_true) {
                self.tip = Some((k, Instant::now()));
                self.settings.set(S::HintsSeen, (seen | 1 << k) as f64);
                if self.revert.is_none() {
                    let _ = menu::write_over(&self.settings_file, &self.settings.text());
                }
            }
        }
    }

    /// The sounds of each place: ice that creaks, rock that knocks as it cools, pebbles in a cave, the winds of other airs and
    /// the suit's own. Where there is no air the ground's come through the boots alone: dull, and only standing on it.
    #[allow(clippy::too_many_arguments)]
    fn places(&mut self, dt: f64, p: &Pose, cf: usize, title: bool, day: f32, air: f32, ice: f32, cave: f32) {
        let on = !title && self.dead.is_none();
        let body = self.world.bodies.get(cf).filter(|_| on);
        let up = body.map_or(f64::MAX, |b| (p.pos - b.centre).length() - b.radius);
        let left = engine::world::air_left(up) as f32;
        let (gas, pa) = (body.is_some_and(|b| b.gas), body.and(crate::ambience::pressure(&self.world, cf)));
        let dust = if body.is_some() { engine::duststorm::thick(&self.world, cf, self.world.time) as f32 } else { 0.0 };
        let [thin, deep] = crate::ambience::far_winds(pa, gas, left, dust);
        let cover = crate::ambience::shelter(self.audio.room.0);
        // (a hurricane howls over the haze's hush)
        let gale = if body.is_some() { (engine::hurricane::wind(&self.world, p.pos).length() / 14.0).min(1.0) as f32 } else { 0.0 };
        let thin = thin.max(0.9 * gale);
        self.audio.hold("wind.thin", thin * cover);
        self.audio.hold("wind.deep", deep * cover * self.ambience.gas);
        self.audio.hold("suit.air", crate::ambience::suit(on && !self.spectator && engine::items::suit_worn(&self.inv).is_some(), air.max(deep)));
        // through the ground where the air carries nothing
        let ground = air < 0.05;
        let aboard = self.aboard.is_some_and(|a| a.1.elapsed().as_secs_f64() < 0.3);
        let hears = body.is_some() && !gas && !self.spectator && (!ground || self.me.on_ground && !self.flying && !aboard);
        let far = if ground { (4.0, 20.0) } else { (12.0, 50.0) };
        let rate = |r: f32| if hears { r } else { 0.0 };
        if let Some(at) = self.ambience.far(Far::Ice, rate(crate::ambience::ice(ice, day)), dt, p.pos, p.up, p.fwd, far, -1.6) {
            let row = if self.ambience.cracks() { "ice.crack" } else { "ice.creak" };
            self.audio.play(row, Some(at), 1.0, 1.0, ground);
        }
        let knock = if ground { crate::ambience::settling(day, ice) } else { 0.0 };
        if let Some(at) = self.ambience.far(Far::Rock, rate(knock), dt, p.pos, p.up, p.fwd, (3.0, 18.0), -1.6) {
            self.audio.play("rock.settle", Some(at), 1.0, 1.0, true);
        }
        if let Some(at) = self.ambience.far(Far::Pebbles, rate(crate::ambience::pebbles(cave)), dt, p.pos, p.up, p.fwd, (6.0, 20.0), -1.0) {
            self.audio.play("cave.stone", Some(at), 1.0, 1.0, false);
        }
    }

    /// The sounds of a gas planet's deep layers and its bed where the camera is (`deep_at`; None: in no such air, and they stop): what is
    /// always there held, and what comes now and then from round about; how much of the wind is left there.
    fn depths(&mut self, dt: f64, p: &Pose, a: Option<engine::deep::Here>) -> f32 {
        let here = a.and_then(|a| Some((a, self.world.rows[a.body].deep.as_ref()?)));
        let o = here.map_or(crate::deep::Depths::NONE, |(a, d)| {
            crate::deep::depths(d, -a.over, a.over + self.world.bodies[a.body].radius - self.world.gas_floor(a.body))
        });
        // (a hull keeps most of it out, as it does the storm)
        let k = if o.gas < 1.0 && self.world.in_a_hull(p.pos) { crate::deep::HULL as f32 } else { 1.0 };
        for (row, gain) in [("deep.sea", o.sea), ("deep.drops", o.drops), ("deep.metal", o.metal), ("deep.bed", o.bed)] {
            self.audio.hold(row, gain * k);
        }
        // (what falls and flows is all round, over and under the head; the bed is underfoot)
        for (kind, row, rate, far, high) in [
            (Far::Groan, "deep.groan", 0.09 * o.metal, (15.0, 60.0), 8.0),
            (Far::Arc, "deep.arc", 0.35 * o.metal, (5.0, 45.0), 2.0),
            (Far::Gem, "deep.gem", 3.2 * o.gems, (1.0, 28.0), 1.0),
            (Far::Bed, "deep.crack", 0.14 * o.bed, (4.0, 40.0), -1.6),
        ] {
            if let Some(at) = self.ambience.far(kind, rate, dt, p.pos, p.up, p.fwd, far, high) {
                self.audio.play(row, Some(at), k, 1.0, false);
            }
        }
        o.gas
    }

    /// Whether a head at `eye` is in the shut cabin of a ship with life support, looked at twice a second.
    fn in_cabin(&mut self, eye: DVec3) -> bool {
        let Some(b) = self.aboard.filter(|a| a.1.elapsed().as_secs_f64() < 0.3).and_then(|a| self.world.rigid.get(a.0)) else { return false };
        let now = self.start.elapsed().as_secs_f64();
        if now >= self.ambience.cabin.0 {
            let air = b.cells.iter().any(|m| engine::ship::is_air(*m));
            let shut = air && !engine::ship::cabin(b, b.to_local(eye).floor().as_ivec3(), engine::ship::MOST).is_empty();
            self.ambience.cabin = (now + 0.5, shut);
        }
        self.ambience.cabin.1
    }

    /// The sounds held and played round the camera `p`, the ape's own head at `head` (docs/design/sound.md).
    pub(super) fn hear(&mut self, dt: f64, p: &Pose, head: DVec3, cf: usize, day: f32, air: f32, over_air: f64) -> Heard {
        let wt = self.world.time;
        // what the head hears (docs/design/sound.md): where it is, how much the air here carries (the
        // settings' "Sound in space"), dull under water; the volumes; and the wind, with height and speed
        if self.audio.is_open() && self.audio.device != self.settings.at(S::SoundDevice) {
            // the Sound device setting changed: the old card's thread closes as its sender is dropped
            self.audio.device = self.settings.at(S::SoundDevice);
            self.audio.open();
        }
        self.audio.ear = [p.pos, p.fwd.cross(p.up).normalize_or_zero(), p.up, p.fwd];
        self.dressed();
        if self.soarers.beats(self.start.elapsed().as_secs_f64()) {
            self.audio.play("wings.flap", None, 1.0, 1.0, true);
        }
        // (a gas planet's air carries sound as Terra's does)
        let air = self.world.deep_at(p.pos).map_or(air, |a| air.max(a.share as f32));
        // (and so does water, under Europa's ice too)
        let wet = self.world.water_surface(p.pos).is_some();
        self.audio.carry = if wet { 1.0 } else { [air, air.max(0.4), 1.0][self.settings.at(S::SpaceSound).min(2)] };
        self.audio.dull = if wet { 0.8 } else { 0.0 };
        self.audio.listen(&|q| BLOCKS.get(self.world.block(self.world.block_at(q))).is_some_and(|d| d.solid && !d.soft), &|q| {
            self.world.bodies[self.world.nearest(q)].over_top(q)
        });
        let vol = |s: S| (self.settings.get(s) / 100.0) as f32;
        let listening = self.focused || !self.onscreen || !self.settings.on(S::MuteBack);
        self.audio.captions.turn(self.settings.on(S::Subtitles), self.menu.is_none() && !self.f3 && self.helm.is_none() && self.dead.is_none());
        self.audio.levels(if listening { vol(S::Volume) } else { 0.0 }, [vol(S::VolWorld), vol(S::VolSteps), vol(S::VolUi), vol(S::VolMusic)]);
        // (the title has its music and no wind: bug reports 2026-11-11_12-53-31 and 12-55-41)
        let title = self.home() == Menu::Title;
        // (in a vacuum only faintly, through the cabin's own air: bugs/2026-12-23_20-02-46)
        let hull = if self.in_cabin(head) { 0.25 } else { 0.0 };
        // Weather at camera (ADR 0076): wind rises with speed; rain through open sky overhead, dulled under roofs.
        let here = self.air.filter(|_| !title).unwrap_or_default();
        let blow = here.wind[0].hypot(here.wind[1]) as f64;
        // gusting, and mostly kept out by a cave or a roof (ADR 0268)
        let t = self.start.elapsed().as_secs_f64();
        let room = self.audio.room.0;
        // (a gas planet's layers under its clouds: a liquid has no wind)
        let deep = self.world.deep_at(p.pos).filter(|_| !title);
        self.ambience.gas = self.depths(dt, p, deep);
        // water, lava and plants round the head, the climate and a cave's ceiling, once a second (ADR 0447), a ring
        // of the look round a frame (`ambience::Scan`: the whole of it took up to 0.7 ms of one frame)
        let solid = |q: DVec3| BLOCKS.get(self.world.block(self.world.block_at(q))).is_some_and(|d| d.solid && !d.soft);
        // (every world with ground: a moon's ice is found by the same look)
        let ground = !title && self.world.bodies.get(cf).is_some_and(|b| !b.gas);
        if ground && (self.ambience.scan.busy() || t - self.ambience.near_at >= 1.0 || t < self.ambience.near_at) {
            if !self.ambience.scan.busy() {
                self.ambience.near_at = t;
            }
            let t0 = Instant::now();
            let w = &self.world;
            let cell = |q: DVec3| {
                let b = w.block_at(q);
                let id = w.block(b);
                if crate::ambience::icy(id) {
                    crate::ambience::Cell::Ice
                } else if BLOCKS.get(id).is_some_and(|d| d.sound == "plant" || d.sound == "grass") {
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
                let depth = (body.first_air(body.rock_top(b.face, b.pos.x, b.pos.y, body.col_height(b.face, b.pos.x, b.pos.y))) - b.pos.z) as f64;
                let covered = (1..=24).any(|k| solid(p.pos + p.up * k as f64));
                self.ambience.cave = crate::ambience::cave(depth, covered, room);
            }
            self.ambience.near_us = self.ambience.near_us.max(t0.elapsed().as_micros() as u32);
        }
        let wind = if title { 0.0 } else { audio::wind(over_air, self.me.vel.length(), blow) * air * crate::ambience::gust(t, blow as f32) * crate::ambience::shelter(room) };
        // (in a gas planet's air by how fast it goes by; its thunder comes from below)
        let wind = deep.map_or(wind, |a| crate::deep::wind(&a, self.me.vel));
        if let Some((a, d)) = deep.and_then(|a| Some((a, self.world.rows[a.body].deep.as_ref()?))) {
            for far in self.deep.thunder(wt, d, a.over, a.rage) {
                let near = a.rage > 0.0 && far < 500.0;
                self.audio.play("thunder", None, (1.5 - far / 1500.0).clamp(0.2, 1.3) as f32 * if near { audio::far_roll(far) } else { 1.0 }, 1.0, false);
                if near {
                    self.audio.play("thunder.near", None, audio::close_strike(far), 1.0, false);
                }
            }
        }
        let wind = wind * self.ambience.gas;
        // a breeze most of the time, the recorded wind only when it blows hard (the developer, 2026-12-09)
        // the Weather sound setting: soft (the default, 2026-12-09) or strong, the wind and the rain half as loud again
        let loud = [1.0, 1.5][self.settings.at(S::WeatherSound).min(1)];
        let (breeze, wind) = audio::wind_mix((wind * loud).min(1.0));
        self.audio.hold("breeze", breeze);
        // (the great storm's own howl over it)
        let storm = deep.map_or(0.0, |a| (a.rage * a.share * if a.rage > 0.0 && (self.dives() || self.world.in_a_hull(p.pos)) { crate::deep::HULL } else { 1.0 }) as f32);
        self.audio.hold("wind.storm", storm);
        // the recorded wind a desert's in hot dry places (ADR 0447)
        let (wind, wind_dry) = crate::ambience::wind_dry(wind, if title { 0.0 } else { self.ambience.arid });
        self.audio.hold("wind", wind);
        // (and a whirlwind near)
        self.audio.hold("wind.dry", wind_dry.max(if title { 0.0 } else { 0.8 * self.fall.whirling() * air.max(0.3) }));
        // a fire near crackles, louder the nearer and the more of it (2026-11-28)
        self.audio.hold("fire", if title { 0.0 } else { self.burning.loud });
        // a river, a shore, lava, the eye under water, leaves in the wind and a cave's air (ADR 0447); none in a vacuum
        let under = !title && self.world.water_surface(p.pos).is_some();
        let near = if !ground { crate::ambience::Near::default() } else { self.ambience.near };
        let [flow, calm, lava, underwater] = crate::ambience::beds(&near, under);
        self.audio.hold("water.flow", flow * air);
        let fall = self.falls.near.filter(|_| !title && !under && cf == 0).map_or(0.0, |(off, high)| crate::ambience::waterfall(off, high, air));
        self.audio.hold("water.fall", fall);
        self.audio.hold("water.calm", calm * air);
        self.audio.hold("lava", lava * air);
        self.audio.hold("underwater", underwater);
        self.audio.hold("sea.drone", if under { self.deep_hum(p.pos) } else { 0.0 });
        // ship engines near (ADR 0635)
        // (the ear hears it fall off slower than the shake it gives the view)
        self.audio.hold("ship.engine", if title { 0.0 } else { self.liftoff.roar.powf(0.6) * air.max(hull) });
        // (and the air round one that comes in fast, `entry`: through its hull too)
        self.audio.hold("ship.entry", if title { 0.0 } else { self.liftoff.entry * air.max(hull) });
        self.audio.hold("rover.drive", if title { 0.0 } else { self.rover_hum(p.pos, air) });
        // the robots and drones in the air, a windmill's rotor, an airship's propellers, each kind from where most of it is
        let mut fliers = crate::models::Hall::default();
        if !title {
            self.robots.heard(&self.world, p.pos, &mut fliers);
            self.drones_heard(p.pos, &mut fliers);
            self.rotors_heard(p.pos, Instant::now(), &mut fliers);
            // (and what rides: boats, carts on rails, a lift's car with someone in it)
            self.boats_heard(p.pos, &mut fliers);
            self.carts_heard(p.pos, Instant::now(), &mut fliers);
            self.models.tethers.heard(cf, p.pos, &mut fliers);
            let cars = self.models.lifted.iter().map(|(b, over)| {
                let c = self.world.block_centre(*b);
                c + phys::up(&self.world, c) * *over as f64
            });
            winches(&mut self.ambience.lifts, cars, Instant::now());
            for w in self.ambience.lifts.iter().filter(|w| w.runs(Instant::now())) {
                fliers.add_at(LIFT, w.at - p.pos, LIFT_M, 1.0);
            }
        }
        let (fliers, own) = (fliers.heard(&[]), if title { 0.0 } else { self.own_jets() });
        for row in [crate::robots::FLY, crate::drone::FLY, crate::rigid::MILL, crate::rigid::PROPELLER, crate::rovers::BOAT, crate::carts::ROLL, LIFT, crate::tethers::CLIMB] {
            let (g, way) = fliers.iter().find(|f| f.0 == row).map_or((0.0, DVec3::ZERO), |f| (f.1 * self.audio.carry, f.2));
            // (one's own jets are heard through the frame, where there is no air too, and from no side; what one rides, through its seat)
            let own = match row {
                _ if title => 0.0,
                crate::drone::FLY => own,
                crate::rovers::BOAT => 0.5 * self.boat_pace(),
                crate::carts::ROLL => 0.5 * self.rides().map_or(0.0, |s| s.rolls(Instant::now())),
                LIFT if self.seat.is_some_and(|(s, _)| self.ambience.lifts.iter().any(|w| w.runs(Instant::now()) && w.at.distance(s) < 1.0)) => 0.5,
                crate::tethers::CLIMB => 0.5 * self.models.tethers.ride,
                _ => 0.0,
            };
            self.audio.hold_from(row, g.max(own), if own > g { DVec3::ZERO } else { way });
        }
        self.audio.hold("airship.burner", if title { 0.0 } else { self.blaze * air });
        self.audio.hold("rustle", if under { 0.0 } else { crate::ambience::rustle(near.plants, blow as f32, air) * crate::ambience::shelter(room) });
        let cave = if title || cf != 0 { 0.0 } else { self.ambience.cave * air };
        self.audio.hold("cave", cave);
        if let Some(at) = self.ambience.drip(cave, dt, p.pos, p.up, p.fwd, &solid) {
            let at = self.drop_seen(at);
            self.audio.play("cave.drip", Some(at), 1.0, 1.0, false);
        }
        // Birds by day, crickets on warm nights (ADR 0268); none for the dead, spectators or underwater heads.
        let live = !title && cf == 0 && self.dead.is_none() && !self.spectator && self.world.water_surface(p.pos).is_none();
        if live && t - self.ambience.felt_at >= 1.0 {
            self.ambience.felt_at = t;
            let feet = self.me.pos - phys::up(&self.world, self.me.pos) * 0.25;
            let grows = |q: DVec3| Some(self.world.block(self.world.block_at(q))).filter(|&b| b != AIR).and_then(|b| BLOCKS.get(b)).map(|d| d.sound == "grass" || d.sound == "plant");
            let growing = grows(feet) == Some(true) || crate::ambience::green(p.pos, p.up, p.fwd, &grows);
            self.ambience.feel(growing);
        }
        let life = if live { self.ambience.life } else { 0.0 };
        let birds = crate::ambience::birds(day, self.ambience.morning(day), here.temp, here.rain, life, air, room);
        if let Some(at) = self.ambience.bird(birds, dt, p.pos, p.up, p.fwd) {
            self.audio.play("bird", Some(at), 1.0, 1.0, false);
        }
        let crickets = crate::ambience::crickets(day, here.temp, here.rain, life, air, room);
        self.audio.hold("crickets", crickets * crate::ambience::chorus(t));
        // (one near by sings alone now and then, each its own note and pace: bugs/2026-12-26_15-02-03)
        if let Some(at) = self.ambience.far(Far::Cricket, 1.4 * crickets, dt, p.pos, p.up, p.fwd, (5.0, 20.0), -1.2) {
            self.audio.play("cricket", Some(at), 1.0, 1.0, false);
        }
        if !title {
            self.living(dt, p, crate::living::Mood { life, blow: blow as f64, night: 2.0 * crickets });
        }
        let owls = crate::ambience::owls(day, here.temp, here.rain, life, air, room);
        if let Some(at) = self.ambience.far(Far::Owl, owls, dt, p.pos, p.up, p.fwd, (25.0, 60.0), 6.0) {
            self.audio.play("owl", Some(at), 1.0, 1.0, false);
        }
        self.places(dt, p, cf, title, day, air, near.ice, cave);
        // the monolith hums, and never stops (docs/design/lore.md)
        let off = if title || cf != 0 { f64::INFINITY } else { self.world.monolith_off(p.pos) };
        self.audio.hold("monolith.hum", crate::ambience::monolith(off, day, air));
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
        // (Titan's methane patters softer: slow drops)
        let methane = if title || self.settings.at(S::Rain) == 0 { 0.0 } else { 0.45 * engine::methane::rain(&self.world, p.pos) as f32 * air };
        let acid = if title || self.settings.at(S::Rain) == 0 || self.world.bodies.get(cf).is_none_or(|b| b.over_top(p.pos) > engine::acidrain::FALLS) { 0.0 } else { 0.8 * engine::acidrain::hard(&self.world, cf, wt) as f32 };
        let rains = if rain_on { wet } else { methane.max(acid) };
        self.audio.hold("rain", rains * open);
        self.audio.hold("rain.in", rains * (1.0 - open) * 0.7);
        // hail rattles, out in it and on a roof (ADR 0633)
        let hail = if rain_on && cf == 0 { engine::weather::hail(here.rain, here.temp, wt) * air * cloud_k } else { 0.0 };
        // (and in a gas planet's great storm)
        self.audio.hold("hail", (hail * (0.35 + 0.65 * open)).max(0.8 * storm));
        let flash = if title || cf != 0 { 0.0 } else { self.fall.storm(wt, &mut self.audio) };
        let (menu_music, world_music) = music_voices(title, self.onscreen, self.args.0.contains_key("acts"));
        self.audio.hold("music.menu", if menu_music { 1.0 } else { 0.0 });
        // (until the server says where the player is, they stand at Terra's start: no place yet)
        let place = (world_music && self.spawned).then(|| audio::music::Place::of(&self.world, p.pos));
        self.audio.music(place);
        Heard { title, here, blow, t, wet, flash }
    }
}
