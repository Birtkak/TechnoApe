//! Health and hunger (ADR 0040, docs/design/survival.md): the server's, per survival player, 0 to `MAX`
//! points each (ten segments of the HUD, a half segment a point). Health falls with an impact: the speed a
//! body loses when it hits something solid, in any direction, whatever the pull. Hunger falls with the
//! player's own physics steps, faster walking and with every block dug. Full hunger heals, empty hunger
//! hurts, to death (ADR 0210: food exists). The client only draws what the server sends.
use crate::notice::{Notice, Tone};
use crate::phys::{self, Input};
use glam::DVec3;
use serde::{Deserialize, Serialize};

pub const MAX: u8 = 20;
/// The impact scale, m of a fall on Terra: a hit at SAFE_FALL's speed costs nothing, each metre more costs a point.
/// Points = v^2 / (2 G) - SAFE_FALL, rounded, with `phys::G`: 10.8 m/s is free, 30 m/s (a 23 m fall) kills from full.
pub const SAFE_FALL: f64 = 3.0;
/// Hunger lost per physics step standing: the whole of it in a game day and a half (was one day; the developer,
/// 2026-11-29: "make food and water last a bit longer").
pub const DRAIN: f64 = MAX as f64 / (crate::sky::DAY * 1.5 / phys::DT);
/// Walking drains this many times as fast; a block dug costs DIG points.
pub const WALK_DRAIN: f64 = 2.0;
pub const DIG: f64 = 0.05;
/// Sprinting (ADR 0118) drains this many times the walk's drain, and stops at SPRINT_FLOOR hunger or less.
pub const SPRINT_DRAIN: f64 = 3.0;
pub const SPRINT_FLOOR: f64 = 6.0;
/// Above this hunger health comes back, a point every REGEN steps (8 s); at none it goes, a point every
/// STARVE steps (10 s), down to 1.
pub const FED: f64 = 14.0;
pub const REGEN: u32 = (8.0 / phys::DT) as u32;
pub const STARVE: u32 = (10.0 / phys::DT) as u32;
/// Out of breath, a point of health goes every CHOKE steps (a second), to death (ADR 0079, needs.md "Breath").
pub const CHOKE: u32 = (1.0 / phys::DT) as u32;
/// Steps between points of health the liquid metal sea takes from feet in it (draft the metal sea): 0.1 s.
pub const BURN: u32 = 6;
/// Steps between points of health a burning cell takes from feet in or on it (fire that spreads, ADR 0286): 0.3 s.
pub const FIRE_BURN: u32 = 3 * BURN;
/// Breath comes back from none to full in this many seconds of air (needs.md).
pub const BREATHE_S: f64 = 2.0;

/// Why the head cannot breathe (needs.md "Breath"): buried to the eyes (ADR 0079), under water, or above the
/// air (`world::AIR_TOP_M` over a body with air, so anywhere on Luna). One breath and one choke rule for all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choke {
    Buried,
    Water,
    Space,
}

impl Choke {
    /// How long the breath lasts, seconds: buried, a mouth full of sand, ADR 0079's 10 s; else needs.md's 30.
    pub fn lasts(self) -> f64 {
        match self {
            Choke::Buried => 10.0,
            Choke::Water | Choke::Space => 30.0,
        }
    }
    /// The death it gives, for the death screen and the chat.
    pub fn death(self, name: &str) -> String {
        match self {
            Choke::Buried => format!("{name} was buried"),
            Choke::Water => format!("{name} drowned"),
            Choke::Space => format!("{name} ran out of air"),
        }
    }
}

/// How the air stands for an ape breathing it (ADR 0334): fine, hard on it (a point every `HARD_S`), deadly (a point
/// every `DEADLY_S`). The map's colours are these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Fine,
    Hard,
    Deadly,
}

/// What the air at the eye does to an ape, each its own harm on its own clock, so they add up (naked on Luna: the
/// vacuum, the breath held, the cold at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Harm {
    /// Under the Armstrong limit (`ARMSTRONG`): the body's fluids boil at body heat.
    Vacuum,
    /// Over `CRUSH_HARD` Pa: barotrauma.
    Crush,
    /// Too little oxygen in what it breathes (hypoxia).
    LowO2,
    /// Too much (oxygen toxicity).
    HighO2,
    Co2,
    /// Nitrogen narcosis.
    Narcosis,
    /// A fire's smoke (`gas::SMOKE`, its soot and the carbon monoxide it stands for) over `SMOKE_HARD` kg/m3.
    Smoke,
    /// Air so hot and heavy that it burns the skin (`scald`).
    Scald,
    /// Air enough, and no oxygen at all in it (Jupiter's, Venus's).
    NoO2,
}
pub const HARMS: usize = 9;

impl Harm {
    /// The death it gives, for the death screen and the chat.
    pub fn death(self, name: &str) -> String {
        match self {
            Harm::Vacuum => format!("{name} boiled in the vacuum"),
            Harm::Crush => format!("{name} was crushed by the pressure"),
            Harm::LowO2 => format!("{name} suffocated in thin air"),
            Harm::HighO2 => format!("{name} was poisoned by oxygen"),
            Harm::Co2 => format!("{name} choked on carbon dioxide"),
            Harm::Narcosis => format!("{name} drifted off in a nitrogen stupor"),
            Harm::Smoke => format!("{name} choked on smoke"),
            Harm::Scald => format!("{name} was cooked by the air"),
            Harm::NoO2 => format!("{name} suffocated: no oxygen in that air"),
        }
    }

    /// What the player it begins to hurt in air of `pa` is told: what is the matter, and what to do.
    pub fn says(self, l: Level, pa: f64) -> (&'static str, &'static str) {
        match self {
            // (little oxygen in air as heavy as home's: a fire or a crowd used it up)
            Harm::LowO2 if pa > 70e3 => ("The air here is used up", "Go outside, or let fresh air in"),
            Harm::Vacuum => ("There is no air here", "Get inside, or put on a space suit"),
            Harm::Crush => ("The pressure crushes you", "Get back up, or wear a suit that holds it"),
            Harm::LowO2 if l == Level::Deadly => ("The air is too thin to live in", "Go lower, or put on a space suit"),
            Harm::LowO2 => ("The air is thin: hard to breathe", "Go lower, or put on a space suit"),
            Harm::NoO2 => ("There is no oxygen in this air", "Put on a space suit, or get inside"),
            Harm::HighO2 => ("Too much oxygen in this air", "Go outside, or put on a space suit"),
            Harm::Co2 => ("Stale air: you are choking", "Go outside, or open the room and let air in"),
            Harm::Narcosis => ("The heavy air makes you drowsy", "Go higher up, or put on a space suit"),
            Harm::Smoke => ("Smoke: you are choking", "Get out, then open the roof over the fire"),
            Harm::Scald => ("The air burns your skin", "Get out of it, or wear a hard suit"),
        }
    }
}

/// A point of health every this many seconds for a hard harm, and for a deadly one.
pub const HARD_S: f64 = 20.0;
pub const DEADLY_S: f64 = 1.0;
/// Below this pressure a body's fluids boil at body heat (the Armstrong limit), Pa.
pub const ARMSTRONG: f64 = 6.3e3;
/// Over this the air presses hard (ears, lungs), and over the next it crushes, Pa.
pub const CRUSH_HARD: f64 = 500e3;
pub const CRUSH_DEADLY: f64 = 2e6;
/// Smoke over this is hard on the lungs, and over the next deadly in a minute, kg/m3: wood smoke's carbon monoxide
/// (about a tenth of its smoke by mass in a room short of air) at some 1,600 ppm and 6,400 ppm.
pub const SMOKE_HARD: f64 = 2e-3;
pub const SMOKE_DEADLY: f64 = 8e-3;

/// The heat still air lays on bare skin, W/m2, over which it burns within minutes, and within seconds (second-degree
/// burns: some 2.5 kW/m2 for minutes, 8 for 10 s; Stoll and Chianta 1969).
pub const SCALD_HARD: f64 = 2500.0;
pub const SCALD_DEADLY: f64 = 8000.0;

/// How air at `t` C and `rho` kg/m3 burns the skin: free convection's 10 W/m2/K in Terra's air, growing with the root of its
/// density (Grashof's number to the quarter), over skin at 45 C. Air by a fire hardly does; Venus's, 460 C and 65 kg/m3, lays on 30 kW/m2.
pub fn scald(t: f64, rho: f64) -> Option<Level> {
    let q = 10.0 * (rho.max(0.0) / 1.2).sqrt() * (t - 45.0);
    if q > SCALD_DEADLY { Some(Level::Deadly) } else if q > SCALD_HARD { Some(Level::Hard) } else { None }
}

/// The harms a worn suit keeps off its wearer once it is breathed from (`suit_step`): all of them, but a pressure over what
/// its joints hold, which gets in through them, and, then or without a cooler running, air that scalds.
pub fn suit_keeps(s: &crate::items::Suit, payload: u64, pa: f64, harms: &mut Vec<(Harm, Level)>) {
    let cooled = s.cooler > 0.0 && crate::items::suit_left(s, payload).1 > 0.0;
    harms.retain(|h| h.0 == Harm::Crush && pa > s.holds || h.0 == Harm::Scald && (!cooled || pa > s.holds));
}

/// How gas `gas` (`gas::SPECIES` order) at partial pressure `pp` Pa stands; None: no effect. Oxygen under 16 kPa
/// starves (under 10 faints and dies), over 50 kPa poisons over days, over 160 in minutes; carbon dioxide over 0.5 kPa
/// is hard, from 4 kPa deadly; nitrogen over 300 kPa is narcotic.
pub fn gas_level(gas: usize, pp: f64) -> Option<Level> {
    use crate::gas::{CO2, N2, O2};
    Some(match gas {
        O2 if !(10e3..160e3).contains(&pp) => Level::Deadly,
        O2 if !(16e3..50e3).contains(&pp) => Level::Hard,
        CO2 if pp >= 4e3 => Level::Deadly,
        CO2 if pp >= 0.5e3 => Level::Hard,
        O2 | CO2 => Level::Fine,
        N2 if pp > 300e3 => Level::Hard,
        _ => return None,
    })
}

/// Every harm the air at `pa` Pa of mix `mix` (by moles) with `smoke` kg/m3 of smoke does, past fine; `breathing`: false while the breath is held
/// (`Choke`), when no oxygen comes in, too much or too little, and no gas but by its pressure.
pub fn harms(pa: f64, mix: [f64; 4], smoke: f64, breathing: bool) -> Vec<(Harm, Level)> {
    use crate::gas::{CO2, N2, O2};
    let mut out = Vec::new();
    if pa < ARMSTRONG {
        out.push((Harm::Vacuum, Level::Deadly));
    }
    if pa > CRUSH_HARD {
        out.push((Harm::Crush, if pa > CRUSH_DEADLY { Level::Deadly } else { Level::Hard }));
    }
    if breathing {
        let o2 = pa * mix[O2];
        for (harm, gas) in [(if o2 < 16e3 { Harm::LowO2 } else { Harm::HighO2 }, O2), (Harm::Co2, CO2), (Harm::Narcosis, N2)] {
            match gas_level(gas, pa * mix[gas]) {
                Some(l) if l > Level::Fine => out.push((if harm == Harm::LowO2 && mix[O2] <= 0.0 && pa >= ARMSTRONG { Harm::NoO2 } else { harm }, l)),
                _ => {}
            }
        }
        if smoke > SMOKE_HARD {
            out.push((Harm::Smoke, if smoke > SMOKE_DEADLY { Level::Deadly } else { Level::Hard }));
        }
    }
    out
}

/// The clocks of the air's harms, by `Harm`: steps felt since each last cost a point, kept while it is away so a harm
/// that comes and goes (a head bobbing at the water) costs no more than one that stays; and the air at the eye as last
/// read (`seen`, Pa, mix and smoke kg/m3) with the steps since (`age`): the server reads it once a second (not saved).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AirClock {
    pub clocks: [u32; HARMS],
    pub seen: (f64, [f64; 4], f64),
    /// How its heat burns the skin (`scald`), read with it.
    pub hot: Option<Level>,
    pub age: u32,
    /// How bad each harm was when its player was last told (`worse`), and the steps since it was that bad.
    pub told: [Option<Level>; HARMS],
    pub past: [u32; HARMS],
}

/// A harm gone or milder this long, s, is told again when it comes back: air round a mark does not repeat its card.
const TOLD_S: f64 = 30.0;

impl AirClock {
    /// The harm to tell a player of, whose air has just grown bad or worse: health alone went down, unexplained. Once a step. The worst of those
    /// new, and none while a worse one goes on: they count as told with it.
    pub fn worse(&mut self, harms: &[(Harm, Level)]) -> Option<(Harm, Level)> {
        let worst = harms.iter().map(|h| h.1).max();
        let mut new = None;
        for k in 0..HARMS {
            let now = harms.iter().find(|h| h.0 as usize == k).copied();
            let level = now.map(|h| h.1);
            if level >= self.told[k] {
                if level > self.told[k] && new.is_none() && level == worst {
                    new = now;
                }
                (self.told[k], self.past[k]) = (level, 0);
            } else {
                self.past[k] += 1;
                if self.past[k] as f64 * phys::DT >= TOLD_S {
                    (self.told[k], self.past[k]) = (level, 0);
                }
            }
        }
        new
    }
}

/// What a body is told of itself before it dies of it: hunger, cold, heat, a suit running empty, radiation. Each once as it comes and once as it
/// turns deadly, and again only after it was well past it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Unwell {
    hunger: u8,
    cold: u8,
    hot: u8,
    air: u8,
    battery: u8,
    rays: u8,
}

/// How a body stands (`Unwell::told`): hunger points, core C, the share left of the air and of the battery of the suit worn (each None while the body
/// does not live from it: what was told stands), the dose, mSv, and whether the air about it has none or no oxygen, so that no fire helps.
#[derive(Clone, Copy, Debug)]
pub struct State {
    pub hunger: f64,
    pub core: f64,
    pub air: Option<f64>,
    pub battery: Option<f64>,
    pub msv: f64,
    pub fireless: bool,
}

/// The core under which a body is told it grows cold, and over which hot, C: a degree or so before harm.
const COLD_TOLD: f64 = 35.8;
const HOT_TOLD: f64 = 39.0;

impl Unwell {
    pub fn told(&mut self, s: &State) -> Vec<Notice> {
        // (how bad `v` is, bad when small: 0 to 2; it is better again only `gap` past a mark)
        let low = |was: u8, v: f64, marks: [f64; 2], gap: f64| {
            let past = |k: usize| v <= marks[k] + if was as usize > k { gap } else { 0.0 };
            if past(1) { 2 } else if past(0) { 1 } else { 0 }
        };
        let mut out = Vec::new();
        let mut step = |was: &mut u8, now: u8, about: &str, says: [(&str, &str); 2]| {
            if now > *was {
                let (title, todo) = says[now as usize - 1];
                out.push(Notice::new(if now == 2 { Tone::Bad } else { Tone::Care }, about, title, todo));
            }
            *was = now;
        };
        let hunger = low(self.hunger, s.hunger, [SPRINT_FLOOR, 0.0], 1.0);
        step(&mut self.hunger, hunger, "hunger", [("You are hungry", "Right click with food in hand. Until then you cannot sprint"), ("You are starving", "Right click with food in hand now, or you die")]);
        let cold = low(self.cold, s.core, [COLD_TOLD, HYPO], 0.5);
        // (on another world: a fire goes out there, and clothes don't do)
        let says = if s.fireless {
            [("You are getting cold", "Get inside, or into a suit with a charged battery"), ("You are freezing", "Get inside or into a charged suit now, or you die")]
        } else {
            [("You are getting cold", "Stand right by a fire, go indoors or wear warmer clothes"), ("You are freezing", "Get to a fire or indoors now, or you die")]
        };
        step(&mut self.cold, cold, "cold", says);
        let hot = low(self.hot, -s.core, [-HOT_TOLD, -STROKE], 0.5);
        let shade = if s.fireless { "Find shade, get inside or wear a suit that cools" } else { "Find shade or water, and stay away from fire" };
        step(&mut self.hot, hot, "cold", [("You are getting too hot", shade), ("Heat stroke", "Get out of the heat now, or you die")]);
        let air = s.air.map_or(self.air, |v| low(self.air, v, [0.25, 0.08], 0.05));
        step(&mut self.air, air, "suit", [("A quarter of your air is left", "Right-click with an oxygen tank to fill the suit"), ("Your air is almost gone", "Fill it from an oxygen tank or get inside now")]);
        let battery = s.battery.map_or(self.battery, |v| low(self.battery, v, [0.25, 0.001], 0.05));
        step(&mut self.battery, battery, "battery", [("Your suit's battery runs low", "Turn back: empty, it no longer warms or cools you"), ("Your suit's battery is empty", "Get inside, and fill it at a charging bench")]);
        let p = &*crate::radiation::RAD;
        let rays = low(self.rays, -s.msv, [-0.7 * p.sick_msv, -p.sick_msv], 0.1 * p.sick_msv);
        step(&mut self.rays, rays, "rays", [("Radiation builds up in you", "Get under 2 m of rock, and stay there for days"), ("You have radiation sickness", "Stay under 2 m of rock until it fades")]);
        out
    }
}

/// The breath (needs.md): 0 to MAX points like the other needs, and the steps since none last cost a point. It
/// is the server's per player, saved beside its needs (`Save::taken`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Breath {
    pub left: f64,
    pub clock: u32,
}

impl Default for Breath {
    fn default() -> Breath {
        Breath { left: MAX as f64, clock: 0 }
    }
}

impl Breath {
    /// What the HUD shows, whole points (a point started counts); the bar shows while it is under MAX.
    pub fn shown(&self) -> u8 {
        self.left.ceil() as u8
    }
}
/// Core body temperature (ADR 0296, docs/design/needs.md): C, per player and not saved (a load starts it at `CORE`, as
/// the breath does). The felt temperature at the eye (`World::felt`) pulls it: outside `COMFORT` an unclothed ape
/// drifts by `CHILL` or `HEAT` a second for each degree out, and the body pulls it back to `CORE` at `BACK` of the gap,
/// so it settles where they balance (felt 0 C: about 35.4, -10 C: 33.8, 40 C: 39.6, 45 C: 40.9); 37 is the bare band's
/// middle. Under `HYPO` or over `STROKE` health goes a point every `EXPOSE` steps, to death.
pub const CORE: f64 = 37.0;
pub const COMFORT: (f64, f64) = (10.0, 30.0);
pub const CHILL: f64 = 8e-4;
pub const HEAT: f64 = 1.3e-3;
pub const BACK: f64 = 0.005;
pub const HYPO: f64 = 35.0;
pub const STROKE: f64 = 40.0;
pub const EXPOSE: u32 = (5.0 / phys::DT) as u32;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Core {
    pub c: f64,
    /// Steps since the cold or the heat last cost a point.
    pub clock: u32,
}

impl Default for Core {
    fn default() -> Core {
        Core { c: CORE, clock: 0 }
    }
}

impl Core {
    /// The core's change a second at felt temperature `felt` C, in clothes of `warmth` C (`items::warmth`: the
    /// band's cold end that much lower, ADR 0298).
    pub fn rate(&self, felt: f64, warmth: f64) -> f64 {
        let cold = COMFORT.0 - warmth;
        let out = if felt < cold { -CHILL * (cold - felt) } else if felt > COMFORT.1 { HEAT * (felt - COMFORT.1) } else { 0.0 };
        out + BACK * (CORE - self.c)
    }
    /// What the HUD shows: tenths of a degree.
    pub fn shown(&self) -> i16 {
        (self.c * 10.0).round() as i16
    }
}

/// What a suit's cooler holds its wearer under, C.
pub const SUIT_COOL: f64 = 28.0;

/// The power suit `s`'s heater draws at felt temperature `felt` C, W: its `heater` W a kelvin under its `warm`, and its
/// `cooler` one over `SUIT_COOL` (the hook a radiation or a power system reads).
pub fn suit_power_draw(s: &crate::items::Suit, felt: f64) -> f64 {
    s.heater * (s.warm - felt).max(0.0) + s.cooler * (felt - SUIT_COOL).max(0.0)
}

/// One step of `dt` s of a worn suit `s` of payload `payload` (`items::suit_left`): with the head where it cannot
/// breathe (`choking`) the ape breathes from the tank while it has air, `clog` times as fast (1, or a dust storm's in its filters,
/// `duststorm::Row::clogs`; a sealed suit's always 1); the heater draws the battery at the felt
/// temperature and, while it has charge, holds the body at `warm` or over (with a cooler, at `cool` or under). Returns the new payload, whether it breathed from
/// the tank, and the felt temperature the core takes (`Vitals::expose`): the cold bites again once the battery is flat.
pub fn suit_step(s: &crate::items::Suit, payload: u64, choking: bool, felt: Option<f64>, clog: f64, dt: f64) -> (u64, bool, Option<f64>) {
    let (mut air, mut charge) = crate::items::suit_left(s, payload);
    let breathes = choking && air > 0.0;
    if breathes {
        air -= dt * if s.sealed { 1.0 } else { clog };
    }
    let felt = felt.map(|f| {
        if charge <= 0.0 {
            return f;
        }
        charge -= suit_power_draw(s, f) * dt;
        // without a cooler the heat comes through over its warm
        let f = f.max(s.warm);
        if s.cooler > 0.0 { f.min(SUIT_COOL.max(s.warm)) } else { f }
    });
    (crate::items::suit_payload(s, air, charge), breathes, felt)
}

/// The fastest impact that costs nothing, m/s.
pub fn safe_speed() -> f64 {
    (2.0 * phys::G * SAFE_FALL).sqrt()
}

/// The points an impact at `speed` m/s costs.
pub fn impact_damage(speed: f64) -> u8 {
    impact_past(speed, SAFE_FALL)
}

/// The same for one who falls `safe` m unhurt (`boosts::Boosts::safe_fall`).
pub fn impact_past(speed: f64, safe: f64) -> u8 {
    (speed * speed / (2.0 * phys::G) - safe).round().clamp(0.0, u8::MAX as f64) as u8
}

/// One physics step's impact, from its two ends: `was` the motion the step began with (m/s, what the step before
/// returned), `before` and `after` the player. Returns the motion it ends with and the speed lost to something solid (0
/// if nothing stopped it): the part of the velocity into what didn't move is stopped; the impact is the difference to
/// what it came in with. Pressing against a wall loses nothing.
pub fn impact(was: DVec3, before: &phys::Player, after: &phys::Player, dt: f64) -> (DVec3, f64) {
    let d = after.pos - before.pos;
    let free = before.vel * dt;
    // a teleport, or a change of frame that tells the place in other axes: further than its own motion takes it. A fall
    // the floor stops part way moves less than its free step, at any speed, and is a hit
    if (d - free).length() > 3.0 && d.length() > free.length() + 1.0 {
        return (after.vel, 0.0);
    }
    let left = after.vel * dt - d;
    let landed = after.on_ground && !before.on_ground;
    // (far from the origin, open space at 1e10 m, the place's own rounding is more than that: a few parts a substep)
    let rounding = after.pos.length() * f64::EPSILON * (4.0 + 12.0 * d.length());
    if left.length() < rounding.max(1e-6) && !landed {
        return (after.vel, 0.0);
    }
    // (only the loss along what stopped it: turning round on the floor, which the floor's contact makes a
    // stopped step too, is no impact)
    let n = left.normalize_or_zero();
    let now = after.vel - n * after.vel.dot(n).max(0.0);
    // (a landing the physics settled without anything left over: what was lost along the body's up; the
    // walk changing way in the same step is no part of it)
    let along = if n != DVec3::ZERO { n } else { after.up };
    (now, if along == DVec3::ZERO { (was - now).length() } else { (was - now).dot(along).abs() })
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "OnDisk", into = "OnDisk")]
pub struct Vitals {
    pub health: u8,
    pub hunger: f64,
    /// Steps since health last came back or went with hunger.
    pub clock: u32,
    /// How the player died, while it is dead (health 0); a respawn clears it.
    pub dead: Option<String>,
}

/// `Vitals` as saves of 17 on keep them (postcard keeps no names, only the layout): with thirst and the steps it had
/// been empty, which went with thirst itself (the developer, 2026-11-30: one need, hunger). Read and ignored;
/// written full, so a build from before reads a new save as unharmed.
#[derive(Serialize, Deserialize, Clone)]
struct OnDisk {
    health: u8,
    hunger: f64,
    clock: u32,
    dead: Option<String>,
    thirst: f64,
    dry: u32,
}

impl From<OnDisk> for Vitals {
    fn from(v: OnDisk) -> Vitals {
        Vitals { health: v.health, hunger: v.hunger, clock: v.clock, dead: v.dead }
    }
}

impl From<Vitals> for OnDisk {
    fn from(v: Vitals) -> OnDisk {
        OnDisk { health: v.health, hunger: v.hunger, clock: v.clock, dead: v.dead, thirst: MAX as f64, dry: 0 }
    }
}

impl Default for Vitals {
    fn default() -> Vitals {
        Vitals { health: MAX, hunger: MAX as f64, clock: 0, dead: None }
    }
}

impl Vitals {
    /// One physics step of a living survival player: hunger drains (twice as fast `walking`), then health
    /// comes back or goes with it.
    pub fn step(&mut self, walking: bool) -> bool {
        self.drain(if walking { WALK_DRAIN } else { 1.0 }, || "starved".into())
    }

    /// One step at `rate` times the standing drain (`step`'s, or `rate`'s).
    /// Empty hunger takes health to death by `cause` (ADR 0210: there is food now). True when that killed.
    pub fn drain(&mut self, rate: f64, cause: impl FnOnce() -> String) -> bool {
        self.drain_healing(rate, 1.0, cause)
    }

    /// The same with health coming back `heals` times as fast (`boosts::Boosts::healing`).
    pub fn drain_healing(&mut self, rate: f64, heals: f64, cause: impl FnOnce() -> String) -> bool {
        if self.dead.is_some() {
            return false;
        }
        self.hunger = drained(self.hunger, rate);
        let (every, heal) = match (self.hunger > FED, self.hunger <= 0.0) {
            (true, _) if self.health < MAX => ((REGEN as f64 / heals) as u32, true),
            (_, true) => (STARVE, false),
            _ => {
                self.clock = 0;
                return false;
            }
        };
        self.clock += 1;
        if self.clock < every {
            return false;
        }
        self.clock = 0;
        if heal {
            self.health += 1;
            return false;
        }
        self.hurt(1, cause)
    }

    /// One food eaten that `feeds` hunger points (ADR 0210), to full at most.
    pub fn eat(&mut self, feeds: u8) {
        if self.dead.is_none() {
            self.hunger = (self.hunger + feeds as f64).min(MAX as f64);
        }
    }

    /// Hunger enough to sprint (ADR 0118): over SPRINT_FLOOR (`gate` asks it of every step).
    pub fn can_sprint(hunger: f64) -> bool {
        hunger > SPRINT_FLOOR
    }

    /// `n` blocks dug.
    pub fn dug(&mut self, n: usize) {
        if self.dead.is_none() {
            self.hunger = (self.hunger - DIG * n as f64).max(0.0);
        }
    }

    /// Takes `n` points; true when that killed, with `cause` as how.
    pub fn hurt(&mut self, n: u8, cause: impl FnOnce() -> String) -> bool {
        if self.dead.is_some() || n == 0 {
            return false;
        }
        self.health = self.health.saturating_sub(n);
        if self.health == 0 {
            self.dead = Some(cause());
        }
        self.dead.is_some()
    }

    /// One step of breath `b` with the head in what it `under` cannot breathe, or in air (None). Under, the
    /// breath lasts `Choke::lasts`, then a point of health goes every `CHOKE`, to the death `Choke::death` of
    /// `name` gives; in air it comes back in `BREATHE_S`. True when that killed.
    pub fn smother(&mut self, b: &mut Breath, under: Option<Choke>, name: &str) -> bool {
        self.smother_slowly(b, under, 1.0, name)
    }

    /// The same with a breath that lasts `times` as long (`boosts::Boosts::breath`).
    pub fn smother_slowly(&mut self, b: &mut Breath, under: Option<Choke>, times: f64, name: &str) -> bool {
        let Some(c) = under else {
            b.left = (b.left + MAX as f64 / (BREATHE_S / phys::DT)).min(MAX as f64);
            b.clock = 0;
            return false;
        };
        b.left -= MAX as f64 / (c.lasts() * times / phys::DT);
        // (a hair over none is none: the last step of a breath lands there to within rounding)
        if b.left > 1e-9 {
            return false;
        }
        b.left = 0.0;
        let hit = b.clock.is_multiple_of(CHOKE);
        b.clock += 1;
        hit && self.hurt(1, || c.death(name))
    }

    /// One step of the air's harms (`harms`): each on its own clock a point every `HARD_S` or `DEADLY_S` felt, the first
    /// a whole period in, all to the death of the worst (the first of these, as `AirClock::worse` tells it: on Venus the pressure,
    /// whichever clock struck last); a harm away keeps its count. True when that killed.
    pub fn breathe_air(&mut self, k: &mut AirClock, harms: &[(Harm, Level)], name: &str) -> bool {
        let mut died = false;
        let worst = harms.iter().min_by_key(|h| (std::cmp::Reverse(h.1), h.0 as usize)).map(|h| h.0);
        for h in 0..HARMS {
            let Some(&(harm, level)) = harms.iter().find(|x| x.0 as usize == h) else { continue };
            let every = (((if level == Level::Deadly { DEADLY_S } else { HARD_S }) / phys::DT).round() as u32).max(1);
            k.clocks[h] += 1;
            if k.clocks[h] >= every {
                k.clocks[h] = 0;
                died |= self.hurt(1, || worst.unwrap_or(harm).death(name));
            }
        }
        died
    }

    /// One step of core temperature `k` at felt `felt` C (None: not yet worked out, it holds); out of `HYPO`..`STROKE`
    /// a point of health every `EXPOSE` steps, to death by the cold or heat of `name`. True when that killed.
    pub fn expose(&mut self, k: &mut Core, felt: Option<f64>, warmth: f64, name: &str) -> bool {
        let Some(felt) = felt.filter(|_| self.dead.is_none()) else { return false };
        k.c = (k.c + k.rate(felt, warmth) * phys::DT).clamp(20.0, 45.0);
        let cause = if k.c < HYPO {
            "froze to death"
        } else if k.c > STROKE {
            "died of heat stroke"
        } else {
            k.clock = 0;
            return false;
        };
        k.clock += 1;
        k.clock >= EXPOSE && {
            k.clock = 0;
            self.hurt(1, || format!("{name} {cause}"))
        }
    }

    /// One step of radiation dose `d` at `rate` mSv/s (`radiation`): it builds and fades; from `sick_msv` a point of
    /// health every `sick_s`, from `deadly_msv` every `deadly_s`, to death by radiation sickness. True when that killed.
    pub fn irradiate(&mut self, d: &mut crate::radiation::Dose, rate: f64, name: &str) -> bool {
        if self.dead.is_some() {
            return false;
        }
        d.step(rate, phys::DT);
        let p = &*crate::radiation::RAD;
        let every = if d.msv >= p.deadly_msv {
            p.deadly_s
        } else if d.msv >= p.sick_msv {
            p.sick_s
        } else {
            d.clock = 0;
            return false;
        };
        d.clock += 1;
        d.clock as f64 * phys::DT >= every && {
            d.clock = 0;
            self.hurt(1, || format!("{name} died of radiation sickness"))
        }
    }

    /// What the HUD shows: health, and hunger in whole points (a point started counts).
    pub fn shown(&self) -> (u8, u8) {
        (self.health, self.hunger.ceil() as u8)
    }
}

/// Hunger after one step at `rate` times the standing drain: the server's `Vitals::drain`, and the client's
/// prediction of it across the steps the server has not answered (ADR 0118).
pub fn drained(hunger: f64, rate: f64) -> f64 {
    (hunger - DRAIN * rate).max(0.0)
}

/// The drain of one step with `inp` that `sprinted` (what `phys::step` returned): a sprint's, a walk's or
/// standing's.
pub fn rate(inp: &Input, sprinted: bool) -> f64 {
    if sprinted {
        WALK_DRAIN * SPRINT_DRAIN
    } else if inp.mv != [0.0, 0.0] {
        WALK_DRAIN
    } else {
        1.0
    }
}

/// The input a step takes at this hunger (ADR 0118): the sprint bit only over the floor, or in creative. The
/// server asks it of each step at the hunger it has then; the client of each step it predicts, at the hunger
/// it predicts from the server's last word (`ToClient::You`), so both refuse the same step.
pub fn gate(inp: Input, hunger: f64, creative: bool) -> Input {
    Input { sprint: inp.sprint && (creative || Vitals::can_sprint(hunger)), ..inp }
}

/// A dead player's input: the look stays, nothing moves it. The server steps a dead player with this and
/// so does its client, so the two stay together.
pub fn still(inp: Input) -> Input {
    Input { mv: [0.0, 0.0], jump: false, fly: 0.0, down: false, turn: 0.0, tilt: 0.0, roll: 0.0, fwd: [0.0; 3], sprint: false, jet: false, wings: 0.0, hook: None, haste: 0.0, ..inp }
}

/// A sleeping place (needs.md "What death costs"): a bed of leaves with a fire in one of the 26 cells round it, where
/// the ape fits: the two cells over it empty, its box where it wakes in no block, and its eye out of the water. The
/// fire is a torch or cooking fire (ADR 0251), lit or not (a burnt-out hearth keeps the home). A bed (data/blocks.toml)
/// is one with no fire beside it. shortcut: only the bed's own face is looked at.
pub fn sleeping_place(w: &crate::world::World, bed: crate::world::Block) -> bool {
    let is = |b: crate::world::Block, f: fn(&str) -> bool| crate::blocks::BLOCKS.get(w.block(b)).is_some_and(|d| f(&d.name));
    let over = |k: i32| crate::world::Block { pos: bed.pos + glam::IVec3::Z * k, ..bed };
    let feet = wake_at(w, bed);
    let eye = feet + (feet - w.block_centre(bed)).normalize() * phys::EYE;
    let made = crate::blocks::BLOCKS.get(w.block(bed)).is_some_and(|d| d.lie);
    (made || is(bed, |n| n.ends_with(" leaves")))
        && (1..=2).all(|k| w.block(over(k)) == crate::blocks::AIR)
        && !phys::blocked(w, feet)
        && w.water_surface(eye).is_none()
        && (made || (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| glam::IVec3::new(x, y, z)))).any(|d| d != glam::IVec3::ZERO && is(crate::world::Block { pos: bed.pos + d, ..bed }, |n| n == "torch" || n == "coal torch" || n == "campfire")))
}

/// Where an ape wakes on its bed: its feet just over the bed's top, in the cell over it.
pub fn wake_at(w: &crate::world::World, bed: crate::world::Block) -> DVec3 {
    let (top, mid) = (w.block_centre(crate::world::Block { pos: bed.pos + glam::IVec3::Z, ..bed }), w.block_centre(bed));
    top + (mid - top) * 0.45
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    #[test]
    fn terras_air_is_fine_and_the_limits_are_where_an_ape_breathes() {
        use crate::gas::{CO2, N2, O2};
        let terra = crate::bodies::BODIES[0].gases.unwrap();
        assert!(harms(terra.pa, terra.mix, 0.0, true).is_empty());
        assert_eq!(gas_level(O2, 0.2095 * 101325.0), Some(Level::Fine));
        assert_eq!((gas_level(O2, 12e3), gas_level(O2, 8e3), gas_level(O2, 80e3), gas_level(O2, 200e3)), (Some(Level::Hard), Some(Level::Deadly), Some(Level::Hard), Some(Level::Deadly)));
        assert_eq!((gas_level(CO2, 40.0), gas_level(CO2, 1e3), gas_level(CO2, 5e3)), (Some(Level::Fine), Some(Level::Hard), Some(Level::Deadly)));
        assert_eq!((gas_level(N2, 79e3), gas_level(N2, 400e3), gas_level(2, 1e6)), (None, Some(Level::Hard), None));
    }

    #[test]
    fn mars_thin_air_does_three_harms_and_a_held_breath_only_the_vacuums() {
        let mars = crate::bodies::BODIES.iter().find(|r| r.name == "Mars").unwrap().gases.unwrap();
        let h = harms(mars.pa, mars.mix, 0.0, true);
        assert_eq!(h, [(Harm::Vacuum, Level::Deadly), (Harm::LowO2, Level::Deadly), (Harm::Co2, Level::Hard)]);
        // Luna's none, the breath held: the vacuum alone (the breath has its own rule, `smother`)
        assert_eq!(harms(0.0, [0.0; 4], 0.0, false), [(Harm::Vacuum, Level::Deadly)]);
        // a deep shaft's 3 MPa of Terra's air: crushed, the oxygen and the nitrogen each harm too
        let deep = harms(3e6, crate::bodies::BODIES[0].gases.unwrap().mix, 0.0, true);
        // a smoky room: hard, then deadly; not while the breath is held
        let mix = crate::bodies::BODIES[0].gases.unwrap().mix;
        assert_eq!((harms(101325.0, mix, 4e-3, true), harms(101325.0, mix, 1e-2, true), harms(101325.0, mix, 1e-2, false)), (vec![(Harm::Smoke, Level::Hard)], vec![(Harm::Smoke, Level::Deadly)], vec![]));
        assert_eq!(Harm::Smoke.death("ape"), "ape choked on smoke");
        assert!(deep.contains(&(Harm::Crush, Level::Deadly)) && deep.contains(&(Harm::HighO2, Level::Deadly)) && deep.contains(&(Harm::Narcosis, Level::Hard)), "{deep:?}");
    }

    /// The death names what the card named, whatever the health it began with: the pressure on Venus, not the lack of oxygen.
    #[test]
    fn a_death_in_bad_air_names_the_worst_of_it() {
        let air = crate::bodies::BODIES.iter().find(|r| r.name == "Venus").unwrap().gases.unwrap();
        let venus = [harms(air.pa, air.mix, 0.0, true), vec![(Harm::Scald, Level::Deadly)]].concat();
        let told = AirClock::default().worse(&venus).unwrap().0;
        assert_eq!(told, Harm::Crush);
        for lost in 0..6 {
            let (mut v, mut k) = (Vitals::default(), AirClock::default());
            v.hurt(lost, || unreachable!());
            while !v.breathe_air(&mut k, &venus, "ape") {}
            assert_eq!(v.dead.as_deref(), Some(told.death("ape").as_str()), "{lost} points down");
        }
    }

    #[test]
    fn the_airs_harms_add_up() {
        let mars = crate::bodies::BODIES.iter().find(|r| r.name == "Mars").unwrap().gases.unwrap();
        let steps = |h: &[(Harm, Level)]| {
            let (mut v, mut k) = (Vitals::default(), AirClock::default());
            let mut n = 0;
            while !v.breathe_air(&mut k, h, "ape") {
                n += 1;
                assert!(n < 100_000, "it kills");
            }
            (n as f64 * phys::DT, v.dead.unwrap())
        };
        // one deadly harm: a point a second, the first a second in, 20 points
        let (t, why) = steps(&[(Harm::Vacuum, Level::Deadly)]);
        assert!((t - (20.0 - phys::DT)).abs() < 0.01 && why == "ape boiled in the vacuum", "{t} {why}");
        // Mars's three: twice as fast and a bit
        let (t2, _) = steps(&harms(mars.pa, mars.mix, 0.0, true));
        assert!(t2 < 10.0 && t2 > 8.0, "{t2}");
        // a hard harm alone takes 20 s a point
        let (t3, why3) = steps(&[(Harm::Co2, Level::Hard)]);
        assert!((t3 - (20.0 * HARD_S - phys::DT)).abs() < 0.01 && why3 == "ape choked on carbon dioxide", "{t3}");
        // a hard harm that comes and goes every other step costs no more than one that stays: a point per 20 s felt
        let (mut v, mut k) = (Vitals::default(), AirClock::default());
        let co2 = [(Harm::Co2, Level::Hard)];
        for s in 0..(4.0 * HARD_S / phys::DT) as usize {
            v.breathe_air(&mut k, if s % 2 == 0 { &co2 } else { &[] }, "ape");
        }
        assert_eq!(v.health, MAX - 2, "two points in 40 s felt of 80");
    }

    #[test]
    fn bad_air_is_told_once_as_it_comes_and_once_as_it_turns_deadly() {
        let (thin, dead, stale) = ((Harm::LowO2, Level::Hard), (Harm::LowO2, Level::Deadly), (Harm::Co2, Level::Hard));
        let mut k = AirClock::default();
        let told: Vec<Option<Harm>> = [&[][..], &[thin], &[thin], &[dead], &[dead, stale], &[thin, stale], &[], &[thin]].iter().map(|h| k.worse(h).map(|w| w.0)).collect();
        assert_eq!(told, [None, Some(Harm::LowO2), None, Some(Harm::LowO2), None, None, None, None], "a milder one does not hide the deadly, and one that flickers is not told again");
        for _ in 0..(TOLD_S / phys::DT) as usize + 1 {
            assert_eq!(k.worse(&[]), None);
        }
        assert_eq!(k.worse(&[thin]), Some(thin), "gone for long, it is news again");
        assert_eq!(AirClock::default().worse(&[stale, dead]).unwrap().0, Harm::LowO2, "the worst of two that come at once");
    }

    #[test]
    fn a_body_is_told_what_it_lacks_before_it_dies_of_it() {
        let well = State { hunger: 20.0, core: CORE, air: Some(1.0), battery: Some(1.0), msv: 0.0, fireless: false };
        let mut u = Unwell::default();
        assert!(u.told(&well).is_empty());
        let mut titles = |s: State| u.told(&s).into_iter().map(|n| n.title).collect::<Vec<_>>();
        assert_eq!(titles(State { hunger: 6.0, ..well }), ["You are hungry"]);
        assert!(titles(State { hunger: 5.0, ..well }).is_empty(), "said once");
        assert_eq!(titles(State { hunger: 0.0, ..well }), ["You are starving"]);
        assert!(titles(State { hunger: 5.0, ..well }).is_empty());
        assert_eq!(titles(State { hunger: 0.0, ..well }), ["You are starving"], "a bite, and starving again");
        assert!(titles(well).is_empty());
        assert_eq!(titles(State { hunger: 6.0, ..well }), ["You are hungry"], "and again the next time");
        assert_eq!(titles(State { core: 35.7, ..well }), ["You are getting cold"]);
        assert!(titles(State { core: 36.0, ..well }).is_empty() && titles(State { core: 35.7, ..well }).is_empty(), "round the mark it is quiet");
        assert_eq!(titles(State { core: HYPO - 0.1, ..well }), ["You are freezing"]);
        assert_eq!(titles(State { core: STROKE + 0.1, ..well }), ["Heat stroke"]);
        assert_eq!(titles(State { air: Some(0.2), ..well }), ["A quarter of your air is left"]);
        assert_eq!(titles(State { air: Some(0.05), battery: Some(0.2), ..well }), ["Your air is almost gone", "Your suit's battery runs low"]);
        assert!(titles(State { air: None, battery: None, ..well }).is_empty(), "not living from it");
        assert!(titles(State { air: Some(0.05), battery: Some(0.2), ..well }).is_empty(), "and that is no news after");
        assert_eq!(titles(State { msv: crate::radiation::RAD.sick_msv, ..well }), ["You have radiation sickness"]);
    }

    /// Where nothing burns (Luna, Titan) nobody is sent to a fire, to their clothes or to water.
    #[test]
    fn on_a_world_without_oxygen_the_cold_and_the_heat_name_no_fire() {
        for core in [35.0, HYPO - 0.1, HOT_TOLD + 0.1] {
            let todo = |fireless| Unwell::default().told(&State { hunger: 20.0, core, air: None, battery: None, msv: 0.0, fireless })[0].todo.clone();
            assert!(todo(false).contains("fire"), "{}", todo(false));
            assert!(["fire", "clothes", "water"].iter().all(|w| !todo(true).contains(w)) && todo(true).contains("suit"), "{}", todo(true));
        }
    }

    /// A card's words fit it (`notice::TITLE`, `notice::TODO`).
    #[test]
    fn what_a_body_is_told_fits_a_card() {
        use crate::notice::{TITLE, TODO};
        let fits = |t: &str, d: &str| assert!(t.chars().count() <= TITLE && d.chars().count() <= TODO, "{t} / {d}");
        for h in [Harm::Vacuum, Harm::Crush, Harm::LowO2, Harm::HighO2, Harm::Co2, Harm::Narcosis, Harm::Smoke, Harm::Scald, Harm::NoO2] {
            [(Level::Hard, 1e4), (Level::Deadly, 1e4), (Level::Hard, 1e5)].map(|(l, pa)| h.says(l, pa)).iter().for_each(|w| fits(w.0, w.1));
        }
        for (k, fireless) in [(0.0, false), (1.0, false), (0.0, true), (1.0, true)] {
            let bad = |a: f64, b: f64| a + (b - a) * k;
            for core in [bad(COLD_TOLD, HYPO), bad(HOT_TOLD, STROKE)] {
                let s = State { hunger: bad(SPRINT_FLOOR, 0.0), core, air: Some(bad(0.25, 0.0)), battery: Some(bad(0.25, 0.0)), msv: crate::radiation::RAD.sick_msv * bad(0.7, 1.0), fireless };
                let v = Unwell::default().told(&s);
                assert_eq!(v.len(), 5, "{v:?}");
                v.iter().for_each(|n| fits(&n.title, &n.todo));
            }
        }
    }

    /// Radiation (`radiation`): under `sick_msv` no harm; over it a point each `sick_s`, over `deadly_msv` each
    /// `deadly_s`, to its own death.
    #[test]
    fn a_dose_past_its_thresholds_hurts_to_death() {
        let p = &*crate::radiation::RAD;
        let hurt = |msv: f64, secs: f64| {
            let (mut v, mut d) = (Vitals::default(), crate::radiation::Dose { msv, clock: 0 });
            for _ in 0..(secs / phys::DT).round() as usize {
                v.irradiate(&mut d, 0.0, "ape");
            }
            v
        };
        assert_eq!(hurt(p.sick_msv * 0.9, 60.0).health, MAX);
        assert_eq!(hurt(p.sick_msv * 1.1, 2.0 * p.sick_s + 0.5).health, MAX - 2);
        let dead = hurt(p.deadly_msv * 1.1, 21.0 * p.deadly_s);
        assert_eq!((dead.health, dead.dead.as_deref()), (0, Some("ape died of radiation sickness")));
    }

    #[test]
    fn the_core_settles_where_the_cold_and_the_body_balance_and_hurts_past_hypothermia() {
        let settle = |felt: f64| {
            let (mut v, mut k) = (Vitals::default(), Core::default());
            for _ in 0..(1200.0 / phys::DT) as usize {
                v.expose(&mut k, Some(felt), 0.0, "ape");
            }
            (k.c, v)
        };
        // in the band it holds 37
        assert!((settle(25.0).0 - CORE).abs() < 1e-9);
        // a frosty night settles cold but harmless; deep frost goes under HYPO and kills
        let (c10, v10) = settle(0.0);
        assert!(c10 > HYPO && c10 < 36.5, "{c10}");
        assert!((c10 - (CORE - CHILL * 10.0 / BACK)).abs() < 0.01, "{c10}");
        assert_eq!(v10.health, MAX);
        let (c0, v0) = settle(-10.0);
        assert!(c0 < HYPO, "{c0}");
        assert_eq!(v0.dead.as_deref(), Some("ape froze to death"));
        // and too hot, heat stroke kills
        let (c50, v50) = settle(50.0);
        assert!(c50 > STROKE, "{c50}");
        assert_eq!(v50.dead.as_deref(), Some("ape died of heat stroke"));
        // it moves slowly: a minute at -10 C takes off a degree or so
        let (mut v, mut k) = (Vitals::default(), Core::default());
        for _ in 0..(60.0 / phys::DT) as usize {
            v.expose(&mut k, Some(-10.0), 0.0, "ape");
        }
        assert!(k.c < CORE - 0.5 && k.c > CORE - 1.5, "{}", k.c);
        // a felt not yet known holds it
        let was = k.c;
        v.expose(&mut k, None, 0.0, "ape");
        assert_eq!(k.c, was);
        // clothes of 10 C at -10 C felt: as bare at 0 C
        let bare = Core { c: 36.0, clock: 0 };
        assert!((bare.rate(-10.0, 10.0) - bare.rate(0.0, 0.0)).abs() < 1e-12);
    }


    #[test]
    fn a_bed_of_leaves_beside_a_fire_is_a_sleeping_place() {
        use crate::blocks::BLOCKS;
        let mut w = World::new(256, 32, 1);
        let bed = w.air_over_ground(0, glam::DVec3::Y);
        let at = |d: glam::IVec3| crate::world::Block { pos: bed.pos + d, ..bed };
        let (leaves, torch, stone) = (BLOCKS.id("oak leaves"), BLOCKS.id("torch"), BLOCKS.id("stone"));
        w.set_block(bed, leaves);
        assert!(!sleeping_place(&w, bed), "leaves alone are no sleeping place");
        w.set_block(at(glam::IVec3::new(1, 1, 0)), torch);
        assert!(sleeping_place(&w, bed), "a torch beside it (corner too)");
        w.set_block(at(glam::IVec3::new(1, 1, 0)), BLOCKS.id("campfire"));
        assert!(sleeping_place(&w, bed), "a cooking fire beside it (ADR 0251)");
        w.set_block(at(glam::IVec3::new(1, 1, 0)), torch);
        w.set_block(bed, stone);
        assert!(!sleeping_place(&w, bed), "stone is no bed");
        w.set_block(bed, leaves);
        w.set_block(at(glam::IVec3::new(1, 1, 0)), crate::blocks::AIR);
        w.set_block(at(glam::IVec3::new(2, 0, 0)), torch);
        assert!(!sleeping_place(&w, bed), "a torch two cells off is not beside it");
        // the review: the ape must fit on it. A torch on top (beside the bed, but where the body goes), a block
        // placed on it, and a bed under water are no sleeping place
        w.set_block(at(glam::IVec3::new(2, 0, 0)), crate::blocks::AIR);
        let top = at(glam::IVec3::Z);
        w.set_block(top, torch);
        assert!(!sleeping_place(&w, bed), "a torch on top");
        w.set_block(top, crate::blocks::AIR);
        w.set_block(at(glam::IVec3::new(1, 0, 0)), torch);
        assert!(sleeping_place(&w, bed));
        w.set_block(at(glam::IVec3::new(0, 0, 2)), stone);
        assert!(!sleeping_place(&w, bed), "a block over it, where the head goes");
        w.set_block(at(glam::IVec3::new(0, 0, 2)), crate::blocks::AIR);
        let b = &w.bodies[0];
        let sea = b.layer_r(b.sea.unwrap());
        let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); glam::DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
        let wet = w.air_over_ground(0, d);
        let wet = crate::world::Block { pos: wet.pos - glam::IVec3::Z, ..wet };
        w.set_block(wet, leaves);
        w.set_block(crate::world::Block { pos: wet.pos + glam::IVec3::X, ..wet }, torch);
        assert!(!sleeping_place(&w, wet), "a bed under water");
        // where the ape wakes: its feet on the bed's top, inside the cell over it
        let (feet, over) = (wake_at(&w, bed), w.block_centre(top));
        assert!(feet.distance(over) < 0.5 && feet.distance(w.block_centre(bed)) > 0.5 && w.block_at(feet) == top, "{feet:?}");
    }

    /// The speed a fall of `h` metres lands at under a pull of `g`.
    fn from(h: f64, g: f64) -> f64 {
        (2.0 * g * h).sqrt()
    }

    #[test]
    fn an_impact_costs_a_point_a_metre_of_terra_fall_past_three() {
        let t = |h: f64| impact_damage(from(h, phys::G));
        assert_eq!((impact_damage(0.0), t(1.2), t(3.0), impact_damage(safe_speed())), (0, 0, 0, 0));
        assert_eq!((t(4.0), t(8.0), t(13.0)), (1, 5, 10));
        assert_eq!(t(23.0), MAX, "about 23 m kills from full");
        assert!((impact_damage(30.0) as i32 - 20).abs() <= 1, "30 m/s kills: {}", impact_damage(30.0));
        assert_eq!(impact_damage(1e6), u8::MAX, "a hit at orbital speed saturates");
    }

    #[test]
    fn a_cliff_on_luna_lands_slowly_and_costs_little() {
        // Luna's pull is about a sixth of Terra's: a 20 m cliff lands at 8 m/s, a 13 m one at 6.5
        let luna = phys::G / 6.0;
        assert_eq!(impact_damage(from(13.0, luna)), 0);
        assert!(impact_damage(from(20.0, luna)) <= 1);
        assert!(impact_damage(from(60.0, luna)) < impact_damage(from(20.0, phys::G)));
    }

    /// A world, a player on its ground at the spawn and the way it faces there.
    fn ground() -> (World, phys::Player, DVec3) {
        let w = World::new(256, 32, 1);
        let at = w.bodies[0].spawn_point();
        let up = phys::up(&w, at);
        let fwd = phys::tangent(DVec3::X, up, DVec3::Z);
        (w, phys::Player::at(at, fwd), up)
    }

    /// Steps the player with `inp` for `n` steps, through `impact`; the largest impact seen and the last.
    fn run(w: &World, p: &mut phys::Player, inp: &Input, n: usize) -> (f64, f64) {
        let (mut was, mut most, mut last) = (p.vel, 0f64, 0.0);
        for _ in 0..n {
            let before = *p;
            phys::step(w, p, inp, phys::DT);
            let (now, hit) = impact(was, &before, p, phys::DT);
            (was, most, last) = (now, most.max(hit), hit);
        }
        (most, last)
    }

    /// The review: turning round in the step that lands is no part of the impact. Down at 6 m/s and
    /// forward at 4, landing with the walk reversed, is a hit of 6, not of the 10 the whole change is.
    #[test]
    fn turning_round_as_you_land_adds_nothing() {
        let (up, fwd) = (DVec3::Y, DVec3::X);
        let before = phys::Player { pos: DVec3::ZERO, vel: fwd * 4.0 - up * 6.0, fwd, on_ground: false, up, push: DVec3::ZERO, beside: None };
        let vel = fwd * -4.0;
        let after = phys::Player { pos: vel * phys::DT, vel, fwd, on_ground: true, up, push: DVec3::ZERO, beside: None };
        let (_, lost) = impact(before.vel, &before, &after, phys::DT);
        assert!((lost - 6.0).abs() < 1e-9, "{lost}");
    }

    /// The teleport guard is the step's departure from its own free motion, and a landing never travels further
    /// than that free step: a fall's last step stops it part way (or at the floor) and is a hit, whatever its speed.
    #[test]
    fn a_fast_fall_is_not_mistaken_for_a_teleport() {
        let up = DVec3::Y;
        for (speed, travelled) in [(300.0, 3.2), (390.0, 0.3), (390.0, 5.0)] {
            let before = phys::Player { pos: DVec3::ZERO, vel: -up * speed, fwd: DVec3::X, on_ground: false, up, push: DVec3::ZERO, beside: None };
            let after = phys::Player { pos: -up * travelled, vel: DVec3::ZERO, fwd: DVec3::X, on_ground: true, up, push: DVec3::ZERO, beside: None };
            let (_, lost) = impact(before.vel, &before, &after, phys::DT);
            assert!(lost > speed - 1.0, "{speed} m/s, stopped after {travelled} m: {lost}");
        }
    }

    /// A teleport, or a frame change whose origin moved, is no impact however fast the body was going: the guard
    /// must not read a handover's jump as a landing just because the free-motion residual is large.
    #[test]
    fn a_teleport_or_frame_change_is_no_impact() {
        let up = DVec3::Y;
        let b = phys::Player { pos: DVec3::ZERO, vel: DVec3::ZERO, fwd: DVec3::X, on_ground: false, up, push: DVec3::ZERO, beside: None };
        let a = phys::Player { pos: DVec3::X * 100.0, ..b };
        assert_eq!(impact(b.vel, &b, &a, phys::DT).1, 0.0, "at rest, moved 100 m");
        let b = phys::Player { pos: DVec3::ZERO, vel: DVec3::X * 500.0, fwd: DVec3::X, on_ground: false, up, push: DVec3::ZERO, beside: None };
        let a = phys::Player { pos: DVec3::X * 10_000.0, vel: -DVec3::X * 500.0, ..b };
        assert_eq!(impact(b.vel, &b, &a, phys::DT).1, 0.0, "500 m/s, the frame's origin 10 km on");
    }

    /// Falling free through open space, whose frame lies 1e10 m from the origin, is no impact at any speed: what the
    /// place's own rounding leaves of a step is not something hit (the cleanup's review, 2026-12-07).
    #[test]
    fn falling_through_space_hits_nothing() {
        let w = World::new(256, 32, 1);
        for speed in [20.0, 50.0, 150.0, 200.0, 400.0, 1000.0, 3000.0] {
            for dir in [DVec3::X, DVec3::new(1.0, 2.0, 3.0), DVec3::new(-3.0, 0.5, 1.0), DVec3::NEG_Z] {
                let mut p = phys::Player::at(crate::world::INERTIAL_AT + DVec3::new(3.1e6, 2.3e6, 4.7e6), DVec3::X);
                p.vel = dir.normalize() * speed;
                let (most, _) = run(&w, &mut p, &Input::default(), 20);
                assert!(!p.on_ground && most < 1e-3, "{speed} m/s along {dir}: hit at {most}");
            }
        }
    }

    #[test]
    fn a_fall_hits_at_the_speed_it_fell_with() {
        let (w, mut p, up) = ground();
        run(&w, &mut p, &Input::default(), 60);
        assert!(p.on_ground);
        let (stand, _) = run(&w, &mut p, &Input::default(), 60);
        assert!(stand < 0.5, "standing loses nothing: {stand}");
        p.pos += up * 13.0;
        let (most, _) = run(&w, &mut p, &Input::default(), 150);
        // (the pull is weaker up there, more so on this small test planet: ADR 0037; the landing lies
        // between what the pull at the top and the pull at the ground would give)
        let (lo, hi) = (from(13.0, phys::pull(&w, p.pos + up * 13.0).1), from(13.0, phys::pull(&w, p.pos).1));
        assert!(p.on_ground && most > lo - 0.5 && most < hi + 0.5, "{most} m/s, a 13 m fall lands at {lo} to {hi}");
        assert_eq!(impact_damage(most), impact_damage(hi).min(impact_damage(most)), "no more than the full pull's");
        assert!(impact_damage(most) >= 7 && impact_damage(most) <= 11, "{}", impact_damage(most));
    }

    #[test]
    fn a_sideways_hit_counts_as_much_as_a_fall() {
        // a wall two blocks ahead; flying straight at it at 30 m/s
        let (mut w, mut p, up) = ground();
        run(&w, &mut p, &Input::default(), 60);
        let fwd = p.fwd;
        let stone = crate::blocks::BLOCKS.id("stone");
        for (a, h) in [(2.5, 0.5), (2.5, 1.5), (2.5, 2.5), (3.5, 0.5), (3.5, 1.5), (3.5, 2.5)] {
            for s in [-1.0, 0.0, 1.0] {
                let b = w.block_at(p.pos + fwd * a + up * h + fwd.cross(up) * s);
                w.set_block(b, stone);
            }
        }
        p.pos += up * 0.6;
        let fly = Input { mv: [1.0, 0.0], fly: 30.0, ..Default::default() };
        let (most, last) = run(&w, &mut p, &fly, 30);
        assert!((most - 30.0).abs() < 1.0, "it hit the wall at {most} m/s");
        assert!(last < 0.5, "pressed against the wall it loses nothing: {last}");
        assert_eq!(impact_damage(most), impact_damage(from(30f64.powi(2) / (2.0 * phys::G), phys::G)));
        // walking into the same wall is not an impact worth a point
        let (walk, _) = run(&w, &mut p, &Input { mv: [-1.0, 0.0], ..Default::default() }, 30);
        let (back, _) = run(&w, &mut p, &Input { mv: [1.0, 0.0], ..Default::default() }, 60);
        assert!(walk.max(back) <= phys::WALK + 0.5 && impact_damage(walk.max(back)) == 0, "{walk} {back}");
    }

    #[test]
    fn eating_fills_hunger_to_full_and_not_when_dead() {
        let mut v = Vitals { hunger: 5.5, ..Default::default() };
        v.eat(3);
        assert_eq!(v.hunger, 8.5);
        v.eat(200);
        assert_eq!(v.hunger, MAX as f64, "never over full");
        let mut d = Vitals { hunger: 1.0, dead: Some("x".into()), ..Default::default() };
        d.eat(5);
        assert_eq!(d.hunger, 1.0, "the dead do not eat");
    }

    #[test]
    fn hunger_lasts_a_day_and_a_half_standing_and_three_quarters_walking() {
        let day = (crate::sky::DAY / phys::DT) as u32;
        let mut v = Vitals::default();
        for _ in 0..day * 3 / 4 {
            v.step(false);
        }
        assert!((v.hunger - 10.0).abs() < 1e-6, "{}", v.hunger);
        let mut w = Vitals::default();
        for _ in 0..day * 3 / 4 {
            w.step(true);
        }
        assert!(w.hunger.abs() < 1e-6, "{}", w.hunger);
        let mut d = Vitals::default();
        d.dug(20);
        assert!((d.hunger - 19.0).abs() < 1e-9 && d.shown().1 == 19);
        d.dug(10_000);
        assert_eq!(d.hunger, 0.0, "never below none");
    }

    #[test]
    fn full_hunger_heals_and_empty_hunger_hurts_down_to_one() {
        let mut v = Vitals { health: 10, ..Default::default() };
        for _ in 0..REGEN * 3 {
            v.step(false);
        }
        assert_eq!(v.health, 13, "a point every 8 s while fed");
        let mut v = Vitals { health: 5, hunger: FED - 0.5, ..Default::default() };
        for _ in 0..REGEN * 3 {
            v.step(false);
        }
        assert_eq!(v.health, 5, "no healing at 14 or less");
        let mut v = Vitals { health: 3, hunger: 0.0, ..Default::default() };
        for _ in 0..STARVE {
            v.step(false);
        }
        assert_eq!(v.health, 2, "a point every 10 s while starving");
        for _ in 0..STARVE * 10 {
            v.step(true);
        }
        assert_eq!((v.health, v.dead.clone()), (0, Some("starved".into())), "with food in the world, hunger kills (ADR 0210)");
        let mut v = Vitals::default();
        v.step(false);
        assert_eq!(v.health, MAX, "never over full");
    }

    /// Steps in `s` seconds.
    fn steps(s: f64) -> u32 {
        (s / phys::DT).round() as u32
    }

    /// needs.md "Breath", one rule for three causes: the breath lasts (10 s buried, ADR 0079; 30 s under water
    /// or above the air), then a point a second, to the cause's own death.
    #[test]
    fn each_cause_holds_its_breath_then_costs_a_point_a_second_to_its_own_death() {
        for (c, lasts, death) in [(Choke::Buried, 10.0, "ape was buried"), (Choke::Water, 30.0, "ape drowned"), (Choke::Space, 30.0, "ape ran out of air")] {
            let (mut v, mut b) = (Vitals::default(), Breath::default());
            for _ in 0..steps(lasts) - 1 {
                assert!(!v.smother(&mut b, Some(c), "ape"));
            }
            assert!(v.health == MAX && b.left > 0.0 && b.shown() == 1, "{c:?}: the breath held, its last point left: {b:?}");
            for _ in 0..1 + 3 * CHOKE {
                v.smother(&mut b, Some(c), "ape");
            }
            assert_eq!((v.health, b.shown()), (MAX - 4, 0), "{c:?}: then a point a second");
            let killed = (0..100 * CHOKE).any(|_| v.smother(&mut b, Some(c), "ape"));
            assert!(killed && v.dead.as_deref() == Some(death), "{c:?}: {:?}", v.dead);
        }
    }

    /// Air starts the count again: the breath comes back in 2 s (needs.md), and a whole breath is held anew.
    #[test]
    fn air_brings_the_breath_back_in_two_seconds_and_the_count_starts_again() {
        let (mut v, mut b) = (Vitals::default(), Breath::default());
        for _ in 0..steps(30.0) - 1 {
            v.smother(&mut b, Some(Choke::Water), "ape");
        }
        for _ in 0..steps(1.0) {
            v.smother(&mut b, None, "ape");
        }
        assert!((b.left - 10.0).abs() < 0.05, "half back in a second: {}", b.left);
        for _ in 0..steps(1.0) {
            v.smother(&mut b, None, "ape");
        }
        assert_eq!(b, Breath::default(), "full in two");
        for _ in 0..steps(30.0) - 1 {
            v.smother(&mut b, Some(Choke::Water), "ape");
        }
        assert_eq!(v.health, MAX, "a whole breath held again");
        // a breath cut short by air before it ran out: the choke's clock starts anew too
        let mut d = Breath::default();
        for _ in 0..steps(10.0) + CHOKE / 2 {
            v.smother(&mut d, Some(Choke::Buried), "ape");
        }
        v.smother(&mut d, None, "ape");
        assert_eq!(d.clock, 0);
    }

    #[test]
    fn health_at_none_is_death_with_its_cause() {
        let mut v = Vitals::default();
        assert!(!v.hurt(5, || "never".into()));
        assert_eq!((v.health, v.dead.clone()), (15, None));
        assert!(v.hurt(200, || "ape hit the ground at 30 m/s".into()));
        assert_eq!((v.health, v.dead.as_deref()), (0, Some("ape hit the ground at 30 m/s")));
        assert!(!v.hurt(3, || "again".into()), "the dead die once");
        assert_eq!(v.dead.as_deref(), Some("ape hit the ground at 30 m/s"));
        let h = v.hunger;
        v.step(true);
        assert_eq!((v.health, v.hunger), (0, h), "nothing drains a dead player");
    }

    /// Saves of 17 on keep thirst in the vitals' layout (the developer, 2026-11-30: thirst is gone): such bytes
    /// read as the vitals they hold, and the vitals write that layout again.
    #[test]
    fn vitals_keep_the_layout_with_thirst() {
        let old = OnDisk { health: 7, hunger: 3.5, clock: 11, dead: Some("ape starved".into()), thirst: 0.0, dry: 42 };
        let b = postcard::to_allocvec(&old).unwrap();
        let v: Vitals = postcard::from_bytes(&b).unwrap();
        assert_eq!(v, Vitals { health: 7, hunger: 3.5, clock: 11, dead: Some("ape starved".into()) });
        let again = postcard::to_allocvec(&v).unwrap();
        assert_eq!(again.len(), b.len(), "the same layout");
    }

    #[test]
    fn a_dead_player_s_input_moves_nothing() {
        let inp = Input { mv: [1.0, 0.5], haste: 0.0, jump: true, fly: 30.0, down: true, turn: 0.3, tilt: 0.1, roll: 0.1, fwd: [1.0, 0.0, 0.0], pitch: 0.4, t: 7.0, sprint: true, jet: true, wings: 9.0, hook: None };
        assert_eq!(still(inp), Input { pitch: 0.4, t: 7.0, ..Default::default() });
    }

    /// On the conformal grid (ADR 0131) a column near a cube corner is narrower than the ape: a block set beside the
    /// bed, level with its body, leaves it no room though the two cells over the bed are empty. It is no sleeping
    /// place then, so a respawn does not wake the ape inside that block.
    #[test]
    fn a_bed_on_a_narrow_column_walled_in_beside_is_no_sleeping_place() {
        let mut w = World::with_maps_warp(768, 64, 5, None, None, 1.0);
        let (leaves, torch, stone) = (crate::blocks::BLOCKS.id("oak leaves"), crate::blocks::BLOCKS.id("torch"), crate::blocks::BLOCKS.id("stone"));
        let b = w.bodies[0].clone();
        // the first dry column from a corner in whose cell the ape's box reaches into its neighbours
        let reaches = |w: &World, bed: crate::world::Block| phys::cells(w, wake_at(w, bed)).any(|c| (c.face, c.pos.x, c.pos.y) != (bed.face, bed.pos.x, bed.pos.y));
        let bed = (1..6)
            .flat_map(|i| (1..80).map(move |j| (i, j)))
            .map(|(i, j)| crate::world::Block { body: 0, face: 0, pos: glam::IVec3::new(i, j, b.first_air(b.col_height(0, i, j)) + 3) })
            .find(|&bed| reaches(&w, bed) && w.water_surface(w.block_centre(bed)).is_none())
            .expect("a narrow column near the corner");
        let at = |d: glam::IVec3| crate::world::Block { pos: bed.pos + d, ..bed };
        // a bed on a post in the open air, its fire under it
        w.set_block(bed, leaves);
        w.set_block(at(-glam::IVec3::Z), torch);
        assert!(sleeping_place(&w, bed) && !phys::blocked(&w, wake_at(&w, bed)), "in the open the ape fits");
        for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y] {
            w.set_block(at(d + glam::IVec3::Z), stone);
        }
        assert!((1..=2).all(|k| w.block(at(glam::IVec3::Z * k)) == crate::blocks::AIR) && phys::blocked(&w, wake_at(&w, bed)), "the cells over it empty, the ape inside the blocks beside");
        assert!(!sleeping_place(&w, bed), "no room for the ape: no sleeping place");
    }

    fn suit() -> (u16, crate::items::Suit) {
        let id = crate::items::ITEMS.named("space suit").expect("the space suit's row");
        (id, crate::items::ITEMS.get(id).unwrap().suit.expect("a suit"))
    }

    /// Out in a dust storm at its height a suit's air goes `clogs` times as fast; the storm suit's does not.
    #[test]
    fn a_dust_storm_clogs_a_suit_but_not_the_storm_suit() {
        let of = |n: &str| crate::items::ITEMS.get(crate::items::ITEMS.named(n).unwrap()).unwrap().suit.unwrap();
        let k = crate::duststorm::STORMS[0].clogs;
        for (n, want) in [("space suit", 10.0 * k), ("storm suit", 10.0)] {
            let s = of(n);
            let used = s.air_s - crate::items::suit_left(&s, suit_step(&s, 0, true, None, k, 10.0).0).0;
            assert!((used - want).abs() < 0.01, "{n}: {used} s of {want}");
        }
        assert!(of("storm suit").air_s > of("space suit").air_s);
    }

    /// Luna's suit: out of air the ape breathes from the tank, which drains in its `air_s` (20 minutes) and not while
    /// there is air; an oxygen tank in hand fills it again (`items::refill`), the tank keeping what it gave.
    #[test]
    fn the_suits_tank_drains_out_of_air_and_refills_from_an_oxygen_tank() {
        let (id, s) = suit();
        assert_eq!(s.air_s, 1200.0, "the taste default: 20 minutes");
        let mut p = 0;
        for _ in 0..(600.0 / phys::DT) as u32 {
            let (q, breathes, _) = suit_step(&s, p, true, None, 1.0, phys::DT);
            assert!(breathes);
            p = q;
        }
        let half = crate::items::suit_left(&s, p).0;
        assert!((half - 600.0).abs() < 0.5, "half the tank after 10 minutes: {half} s");
        let (q, breathes, _) = suit_step(&s, p, false, None, 1.0, phys::DT);
        assert!(!breathes && q == p, "in air the tank keeps");
        for _ in 0..(700.0 / phys::DT) as u32 {
            p = suit_step(&s, p, true, None, 1.0, phys::DT).0;
        }
        assert_eq!(crate::items::suit_left(&s, p).0, 0.0);
        assert!(!suit_step(&s, p, true, None, 1.0, phys::DT).1, "empty: the breath is held again (`Choke::Space`)");
        // filled from an oxygen tank in hand
        let tank = crate::items::ITEMS.named("oxygen tank").unwrap();
        let mut slots = crate::items::ape();
        slots[crate::items::WEAR_AT + 1] = Some(crate::items::Stack { item: id, n: 1, payload: p });
        slots[0] = Some(crate::items::Stack::new(tank, 1));
        let (kg, dry) = crate::items::refill(&mut slots, 0).expect("it fills");
        assert!((kg - s.air_kg).abs() < 1e-6 && !dry);
        assert!((crate::items::suit_left(&s, slots[crate::items::WEAR_AT + 1].unwrap().payload).0 - s.air_s).abs() < 1e-3, "full");
        assert_eq!(slots[0].unwrap().payload, (s.air_kg * 1000.0).round() as u64, "the tank's grams drawn");
        assert!(crate::items::refill(&mut slots, 0).is_none(), "a full suit takes no more");
    }

    /// The heater draws the battery by the cold: at Luna's night (-180 C felt) it lasts its Luna hour (1200 s), in
    /// milder cold longer, over `warm` not at all; while charged the core feels `warm`, flat the cold bites.
    #[test]
    fn the_suits_battery_drains_faster_in_the_cold() {
        let (_, s) = suit();
        let last = |felt: f64| {
            let (mut p, mut t) = (0u64, 0.0f64);
            while crate::items::suit_left(&s, p).1 > 0.0 && t < 1e5 {
                let (q, _, f) = suit_step(&s, p, false, Some(felt), 1.0, 1.0);
                assert_eq!(f, Some(s.warm), "charged, it holds the body at warm");
                (p, t) = (q, t + 1.0);
            }
            (t, p)
        };
        let (night, p) = last(-180.0);
        let (dusk, _) = last(-20.0);
        assert!((night - 1200.0).abs() <= 1.0, "a Luna night hour: {night} s");
        assert!(dusk > 4.0 * night, "milder cold, longer: {dusk} s");
        assert_eq!(suit_power_draw(&s, 25.0), 0.0);
        assert_eq!(suit_step(&s, p, false, Some(-180.0), 1.0, 1.0).2, Some(-180.0), "flat: the cold bites");
        // a charging bench: back to full, and no more
        let id = crate::items::ITEMS.named("space suit").unwrap();
        let mut worn = crate::items::Stack { item: id, n: 1, payload: p };
        assert!((crate::items::charge(&mut worn, 1e9) - s.battery_j).abs() < 1.0);
        assert_eq!(crate::items::charge(&mut worn, 1.0), 0.0);
    }

    /// Every suit takes Luna's noon (112 C felt) for as long as the space suit takes her night, some 20 minutes, and flat the heat comes
    /// through; on Mercury's (346 C) the mirror suit outlasts all of them that have no helium to burn.
    #[test]
    fn every_suit_stands_lunas_noon() {
        let lasts = |s: &crate::items::Suit, felt: f64| {
            let (mut p, mut t) = (0, 0.0);
            while crate::items::suit_left(s, p).1 > 0.0 && t < 1e5 {
                let (q, _, f) = suit_step(s, p, false, Some(felt), 1.0, 1.0);
                assert_eq!(f, Some(SUIT_COOL));
                (p, t) = (q, t + 1.0);
            }
            assert_eq!(suit_step(s, p, false, Some(felt), 1.0, 1.0).2, Some(felt), "flat: the heat comes through");
            t / 60.0
        };
        let row = |n: &str| crate::items::ITEMS.get(crate::items::ITEMS.named(n).unwrap()).unwrap().suit.unwrap();
        for n in ["space suit", "storm suit", "belt suit", "lunar armour", "hard suit", "mirror suit"] {
            assert!(lasts(&row(n), 112.0) >= 19.0, "{n}: {} min", lasts(&row(n), 112.0));
        }
        let mirror = lasts(&row("mirror suit"), 346.0);
        for n in ["space suit", "storm suit", "belt suit"] {
            assert!(lasts(&row(n), 346.0) < 0.8 * mirror, "{n} on Mercury: {} min, the mirror suit {mirror}", lasts(&row(n), 346.0));
        }
    }

    /// The mirror suit ([draft]) holds the body at `SUIT_COOL` through Mercury's noon for a quarter of an hour, and warm through her
    /// night for longer; flat, the heat comes through.
    #[test]
    fn the_mirror_suit_cools_while_its_battery_lasts() {
        let s = crate::items::ITEMS.get(crate::items::ITEMS.named("mirror suit").unwrap()).unwrap().suit.unwrap();
        let lasts = |felt: f64| {
            let (mut p, mut t) = (0, 0.0);
            while crate::items::suit_left(&s, p).1 > 0.0 && t < 1e5 {
                let (q, _, f) = suit_step(&s, p, false, Some(felt), 1.0, 1.0);
                assert!((s.warm..=SUIT_COOL).contains(&f.unwrap()), "{f:?}");
                (p, t) = (q, t + 1.0);
            }
            (t / 60.0, p)
        };
        let ((noon, flat), (night, _)) = (lasts(346.0), lasts(-184.0));
        assert!((12.0..18.0).contains(&noon) && night > 2.0 * noon, "noon {noon} min, night {night} min");
        assert_eq!(suit_step(&s, flat, false, Some(346.0), 1.0, 1.0).2, Some(346.0));
        assert_eq!(suit_power_draw(&s, 23.0), 0.0);
    }
}
