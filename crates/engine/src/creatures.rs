//! Creatures (docs/design/studio-tools.md "Fauna", ADR 0053): `data/creatures.toml`, one `[[creature]]` row per
//! kind: its model, its body plan, its speeds, which of the model's parts are its legs, arms, head, tail and
//! wings, its sounds and its gait numbers. `walk` and `idle` make ordinary model clips from those, so a walk is
//! never keyed by hand. No GPU and no world: the Studio, the client's stand runs and later the server's creatures
//! call the same code. Nothing spawns creatures yet.
use crate::same::Same;
use crate::models::{Clip, Ease, Event, Key, Model};
use serde::{Deserialize, Serialize};

/// The body plans: how the legs (and wings) move against each other.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Plan {
    /// Two legs in opposite phase, the arms against the legs.
    #[default]
    Biped,
    /// Four legs (front left, front right, back left, back right) in diagonal pairs.
    Quadruped,
    /// Two legs as a biped's, two wings beating with the step.
    Bird,
    /// No legs: a snake's wave down its spine, from the head to the tail fin.
    Fish,
    /// Six legs (front left, front right, middle left, middle right, back left, back right) as two tripods:
    /// front and back of one side with the middle of the other.
    Hexapod,
    /// No legs: a wave runs down the model's longest chain of parts (`spine`), each turning on the one before.
    Snake,
}

impl Plan {
    pub const ALL: [(Plan, &'static str); 6] = [(Plan::Biped, "biped"), (Plan::Quadruped, "quadruped"), (Plan::Bird, "bird"), (Plan::Fish, "fish"), (Plan::Hexapod, "hexapod"), (Plan::Snake, "snake")];
    /// How many legs the plan takes.
    pub fn legs(self) -> usize {
        match self {
            Plan::Biped | Plan::Bird => 2,
            Plan::Quadruped => 4,
            Plan::Hexapod => 6,
            Plan::Fish | Plan::Snake => 0,
        }
    }
    pub fn name(self) -> &'static str {
        Plan::ALL.iter().find(|p| p.0 == self).unwrap().1
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Creature {
    pub name: String,
    /// A model of `data/models/`, by its file's name.
    pub model: String,
    pub plan: Plan,
    /// How large the model is drawn, about its cell's floor centre.
    pub scale: f32,
    /// Metres a second.
    pub walk_speed: f32,
    pub run_speed: f32,
    /// Metres a foot moves in one step.
    pub step: f32,
    /// Part names: a biped's left then right; a quadruped's front left, front right, back left, back right.
    #[serde(default)]
    pub legs: Vec<String>,
    /// Left then right, swinging against the legs; none or two.
    #[serde(default)]
    pub arms: Vec<String>,
    /// The part under each leg that folds at its knee (a shin, its parent the leg), in the legs' order; none, or one
    /// a leg. It folds while its leg swings forward, further at a run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knees: Vec<String>,
    /// The part under each arm that bends at its elbow (a forearm), in the arms' order; none, or one an arm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elbows: Vec<String>,
    /// How the arms hang at rest, degrees: the upper arm ahead of straight down, out from the body, and the elbow bent
    /// (0: straight, and the walk bends it as before). The walk swings about this.
    #[serde(default, skip_serializing_if = "none")]
    pub arm_ahead: f32,
    #[serde(default, skip_serializing_if = "none")]
    pub arm_out: f32,
    #[serde(default, skip_serializing_if = "none")]
    pub elbow_bend: f32,
    /// How far the arms swing in the walk, of how far the legs do.
    #[serde(default = "arm_swing", skip_serializing_if = "is_arm_swing")]
    pub arm_swing: f32,
    /// How far the body leans ahead over its hips, standing and walking, degrees; its legs stay upright, its head level.
    #[serde(default, skip_serializing_if = "none")]
    pub lean: f32,
    /// How much further it leans at its run, degrees.
    #[serde(default, skip_serializing_if = "none")]
    pub run_lean: f32,
    /// How far the shoulders turn against the legs in a stride, degrees.
    #[serde(default, skip_serializing_if = "none")]
    pub twist: f32,
    /// How far the body rolls over the foot it stands on, degrees.
    #[serde(default, skip_serializing_if = "none")]
    pub roll: f32,
    /// "" for none.
    #[serde(default)]
    pub head: String,
    #[serde(default)]
    pub tail: String,
    /// Left then right; none or two.
    #[serde(default)]
    pub wings: Vec<String>,
    /// Rows of `data/sounds.toml`; "" for none.
    #[serde(default)]
    pub step_sound: String,
    #[serde(default)]
    pub voice: String,
    /// Degrees a leg swings each way from hanging straight, at walking speed.
    pub swing: f32,
    /// Voxels the body dips at the end of each stride (twice a cycle).
    pub bob: f32,
    /// Degrees the head turns each way.
    pub sway: f32,
    /// Degrees the tail turns each way.
    pub wag: f32,
    /// Points of health a live one has (ADR 0211); 0: it cannot be hurt.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub health: u8,
    /// Pieces of raw meat one leaves, killed.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub meat: u8,
    /// Health points a hurt one's bite takes from the player it charges; 0: hurt, it flees.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bite: u8,
    /// A hunter (ADR 0402, the wolf): at night it charges a player this near, metres, with no fire by them; hurt, its whole
    /// pack charges. 0: it never begins.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hunts: u8,
    /// What `meat` is a piece of (a row of data/items.toml); "" for raw meat (fish, the developer, 2026-11-29).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub meat_item: String,
    /// It lives under water and swims there (`herds::swim_spot`), never walks: a fish.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub swims: bool,
    /// It takes wing (`herds`, "Birds"): scared, and now and then for a few seconds. Its `wings` lie folded on the ground
    /// and spread in the clip `fly`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flies: bool,
    /// It sits on deep water as on land and paddles there: a duck, a gull.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub floats: bool,
    /// It goes in hops, its legs all together, its body this many voxels up in each: a frog. 0: it steps.
    #[serde(default, skip_serializing_if = "none")]
    pub hop: f32,
    /// Wing beats a second in the air.
    #[serde(default, skip_serializing_if = "none")]
    pub beat: f32,
}

/// A row without ADR 0211's numbers is written without them, so a saved file keeps its bytes.
fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn none(v: &f32) -> bool {
    *v == 0.0
}
fn arm_swing() -> f32 {
    0.8
}
fn is_arm_swing(v: &f32) -> bool {
    *v == arm_swing()
}

/// Every number's range, for the checks and the Studio's sliders: (name, min, max, unit, group).
pub const RANGES: [(&str, f32, f32, &str, &str); 18] = [
    ("scale", 0.25, 4.0, "x", "Body"),
    ("walk_speed", 0.1, 10.0, "m/s", "Body"),
    ("run_speed", 0.1, 25.0, "m/s", "Body"),
    ("step", 0.05, 3.0, "m", "Body"),
    ("swing", 0.0, 90.0, "deg", "Gait"),
    ("bob", 0.0, 4.0, "voxels", "Gait"),
    ("sway", 0.0, 45.0, "deg", "Gait"),
    ("wag", 0.0, 90.0, "deg", "Gait"),
    ("arm_ahead", -45.0, 90.0, "deg", "Arms"),
    ("arm_out", 0.0, 45.0, "deg", "Arms"),
    ("elbow_bend", 0.0, 120.0, "deg", "Arms"),
    ("arm_swing", 0.0, 2.0, "x", "Arms"),
    ("lean", 0.0, 40.0, "deg", "Body"),
    ("run_lean", 0.0, 40.0, "deg", "Body"),
    ("twist", 0.0, 30.0, "deg", "Body"),
    ("roll", 0.0, 20.0, "deg", "Body"),
    ("hop", 0.0, 8.0, "voxels", "Gait"),
    ("beat", 0.0, 12.0, "/s", "Gait"),
];

/// Keys a cycle of the walk has (and one more, the first again, so it loops without a jump).
const KEYS: usize = 16;

impl Creature {
    pub fn get(&self, name: &str) -> f32 {
        match name {
            "scale" => self.scale,
            "walk_speed" => self.walk_speed,
            "run_speed" => self.run_speed,
            "step" => self.step,
            "swing" => self.swing,
            "bob" => self.bob,
            "sway" => self.sway,
            "wag" => self.wag,
            "arm_ahead" => self.arm_ahead,
            "arm_out" => self.arm_out,
            "elbow_bend" => self.elbow_bend,
            "arm_swing" => self.arm_swing,
            "lean" => self.lean,
            "run_lean" => self.run_lean,
            "twist" => self.twist,
            "roll" => self.roll,
            "hop" => self.hop,
            "beat" => self.beat,
            _ => 0.0,
        }
    }
    pub fn set(&mut self, name: &str, v: f32) {
        match name {
            "scale" => self.scale = v,
            "walk_speed" => self.walk_speed = v,
            "run_speed" => self.run_speed = v,
            "step" => self.step = v,
            "swing" => self.swing = v,
            "bob" => self.bob = v,
            "sway" => self.sway = v,
            "wag" => self.wag = v,
            "arm_ahead" => self.arm_ahead = v,
            "arm_out" => self.arm_out = v,
            "elbow_bend" => self.elbow_bend = v,
            "arm_swing" => self.arm_swing = v,
            "lean" => self.lean = v,
            "run_lean" => self.run_lean = v,
            "twist" => self.twist = v,
            "roll" => self.roll = v,
            "hop" => self.hop = v,
            "beat" => self.beat = v,
            _ => {}
        }
    }

    /// The row checked against its model and the sounds that exist; the refusal says why.
    pub fn check(&self, model: Option<&Model>, sound: &dyn Fn(&str) -> bool) -> Result<(), String> {
        for (n, lo, hi, _, _) in RANGES {
            let v = self.get(n);
            if !(lo..=hi).contains(&v) {
                return Err(format!("{n} = {v} is outside {lo}..{hi}"));
            }
        }
        if self.flies && (self.wings.len() != 2 || self.beat <= 0.0) {
            return Err("one that flies has two wings and a beat over 0".into());
        }
        if self.run_speed < self.walk_speed {
            return Err(format!("run_speed {} is below walk_speed {}", self.run_speed, self.walk_speed));
        }
        let m = model.ok_or(format!("no model '{}' in data/models", self.model))?;
        if self.legs.len() != self.plan.legs() {
            return Err(format!("a {} has {} legs, the row names {}", self.plan.name(), self.plan.legs(), self.legs.len()));
        }
        for (what, list) in [("arms", &self.arms), ("wings", &self.wings)] {
            if !matches!(list.len(), 0 | 2) {
                return Err(format!("{what}: none or two, the row names {}", list.len()));
            }
        }
        for (what, list, of, n) in [("knees", &self.knees, "legs", self.legs.len()), ("elbows", &self.elbows, "arms", self.arms.len())] {
            if !list.is_empty() && list.len() != n {
                return Err(format!("{what}: none or one for each of the {n} {of}, the row names {}", list.len()));
            }
        }
        let parts = self.legs.iter().chain(&self.arms).chain(&self.knees).chain(&self.elbows).chain(&self.wings).chain([&self.head, &self.tail]).filter(|p| !p.is_empty());
        for p in parts {
            if !m.parts.iter().any(|q| &q.name == p) {
                return Err(format!("model '{}' has no part '{p}'", self.model));
            }
        }
        if !self.meat_item.is_empty() && crate::items::ITEMS.now().named(&self.meat_item).is_none() {
            return Err(format!("meat_item: no item '{}' in data/items.toml", self.meat_item));
        }
        for s in [&self.step_sound, &self.voice] {
            if !s.is_empty() && !sound(s) {
                return Err(format!("no sound '{s}' in data/sounds.toml"));
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    creature: Vec<Creature>,
}

/// Reads and checks `data/creatures.toml`: `model` gives a model by name, `sound` says which sounds exist. A
/// refusal names `file`, the row and why.
pub fn parse(file: &str, text: &str, model: &dyn Fn(&str) -> Option<Model>, sound: &dyn Fn(&str) -> bool) -> Result<Vec<Creature>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("{file}: {e}"))?;
    for (i, c) in f.creature.iter().enumerate() {
        if f.creature[..i].iter().any(|d| d.name == c.name) {
            return Err(format!("{file}: creature '{}' is named twice", c.name));
        }
        c.check(model(&c.model).as_ref(), sound).map_err(|e| format!("{file}: creature '{}': {e}", c.name))?;
    }
    Ok(f.creature)
}

/// The rows unchecked against models and sounds (the server, which loads neither: ADR 0083).
pub fn rows(text: &str) -> Result<Vec<Creature>, String> {
    Ok(toml::from_str::<File>(text).map_err(|e| format!("data/creatures.toml: {e}"))?.creature)
}

/// The file's text of these rows (parse it again to check it).
pub fn write(rows: &[Creature]) -> String {
    let text = toml::to_string(&File { creature: rows.to_vec() }).expect("creatures always serialise");
    // each number as its f32 prints (1.2, not 1.2000000476837158), so a saved row reads as it was typed; a whole
    // number (health, ADR 0211) stays whole
    let line = |l: &str| match l.split_once(" = ").filter(|(_, v)| v.contains('.')).and_then(|(k, v)| Some((k, v.parse::<f32>().ok()?))) {
        Some((k, v)) => format!("{k} = {v:?}\n"),
        None => format!("{l}\n"),
    };
    text.lines().map(line).collect()
}

/// One row as `[[creature]]` text, for rewriting just that row of the file.
pub fn write_row(c: &Creature) -> String {
    write(std::slice::from_ref(c))
}

/// The first root part: the body that bobs.
fn body(m: &Model) -> Option<&str> {
    m.parts.iter().find(|p| p.parent.is_empty()).map(|p| p.name.as_str())
}

/// The walk at `speed` m/s as a looping clip named "walk": one cycle is two steps, so it lasts 2 x `step_at` / speed
/// and the feet keep pace with the ground. Under 1 cm/s (or not a number), or a step not over 0, gives the idle; over
/// run_speed's top (25 m/s) walks at that. The row need not be checked: legs not matching the plan do not swing.
pub fn walk(m: &Model, c: &Creature, speed: f32) -> Clip {
    let Some(length) = cycle(c, speed) else { return idle(m, c) };
    let speed = speed.min(25.0);
    // a faster gait swings wider, a slower one narrower (at walking speed: the row's swing), as its step grows, so
    // the feet sweep the ground they cover
    let amp = c.swing * (step_at(c, speed) / c.step).clamp(0.3, 1.6);
    // (part, phase in cycles, turn axis 0..3, amplitude, sign)
    let mut swings: Vec<(&str, f32, usize, f32)> = Vec::new();
    let legs: Vec<&str> = c.legs.iter().map(String::as_str).collect();
    match c.plan {
        _ if legs.len() != c.plan.legs() => {}
        Plan::Biped | Plan::Bird => {
            swings.extend([(legs[0], 0.0, 0, amp), (legs[1], 0.5, 0, amp)]);
        }
        Plan::Quadruped => {
            // the diagonal pairs: front left with back right, front right with back left
            swings.extend([(legs[0], 0.0, 0, amp), (legs[3], 0.0, 0, amp), (legs[1], 0.5, 0, amp), (legs[2], 0.5, 0, amp)]);
        }
        Plan::Hexapod => {
            // two tripods: front and back of one side with the middle of the other
            swings.extend([0, 3, 4].map(|i| (legs[i], 0.0, 0, amp)));
            swings.extend([1, 2, 5].map(|i| (legs[i], 0.5, 0, amp)));
        }
        Plan::Fish | Plan::Snake => {}
    }
    // a snake: each part of its spine turns on the one before, a third of a cycle behind it, so a wave runs down
    let chain = if matches!(c.plan, Plan::Snake | Plan::Fish) { spine(m) } else { Vec::new() };
    let wave_parts: Vec<(&str, f32)> = chain.iter().skip(1).enumerate().map(|(k, p)| (*p, -(k as f32) / 3.0)).collect();
    if c.hop > 0.0 {
        // a hopper's legs push off and reach together
        swings.iter_mut().for_each(|s| s.1 = 0.0);
    }
    if c.wings.len() == 2 && !c.flies {
        // the wings beat about the body's length, mirrored, twice a cycle
        // (at two beats a cycle, half a beat is a quarter cycle: 0.5 would put both wings in step)
        swings.extend([(c.wings[0].as_str(), 0.0, 2, amp * 0.5), (c.wings[1].as_str(), 0.25, 2, amp * 0.5)]);
    }
    // a knee folds as its leg swings forward, an elbow stays bent: each further the longer the stride (at walking
    // speed 35 and 20 degrees, about a person's; a run's knee to 80)
    let reach = (step_at(c, speed) / c.step).clamp(1.0, 2.3);
    let knees: Vec<(&str, f32)> = match c.plan {
        Plan::Biped | Plan::Bird if c.knees.len() == 2 && legs.len() == 2 => vec![(c.knees[0].as_str(), 0.0), (c.knees[1].as_str(), 0.5)],
        Plan::Quadruped if c.knees.len() == 4 && legs.len() == 4 => vec![(c.knees[0].as_str(), 0.0), (c.knees[3].as_str(), 0.0), (c.knees[1].as_str(), 0.5), (c.knees[2].as_str(), 0.5)],
        _ => Vec::new(),
    };
    let fold = 35.0 * reach;
    // (an ape's arms hang bent: its elbow a little more at a run, and gives less)
    let (elbow, give) = if c.elbow_bend > 0.0 { (-c.elbow_bend * (1.0 + 0.15 * (reach - 1.0)), 0.15) } else { (-20.0 * reach, 0.4) };
    // past a walk (from sqrt 2 times the walking speed, about where legged animals change gait: Froude 0.5 against a
    // walk's 0.25) a run: in the air between footfalls, so the body is highest there and lowest as a leg passes under
    let runs = c.walk_speed > 0.0 && speed > std::f32::consts::SQRT_2 * c.walk_speed;
    let mut key = Vec::new();
    for i in 0..=KEYS {
        let f = i as f32 / KEYS as f32;
        let t = f * length;
        let wave = |phase: f32, beats: f32| ((f + phase) * beats * std::f32::consts::TAU).sin_same();
        let turn = |part: &str, axis: usize, deg: f32, key: &mut Vec<Key>| {
            let mut r = [0.0; 3];
            r[axis] = deg;
            key.push(Key { part: part.into(), t, shift: [0.0; 3], turn: r, ease: Ease::Linear });
        };
        let own = body_turn(c, if runs { 1.0 } else { 0.0 }, f);
        for &(p, phase, axis, a) in &swings {
            let beats = if axis == 2 { 2.0 } else { 1.0 };
            if own == [0.0; 3] {
                turn(p, axis, a * wave(phase, beats), &mut key);
            } else {
                // (hung from a body that leans and turns, a leg swings as from one that does not)
                let mut r = own.map(|v| -v);
                r[axis] += a * wave(phase, beats);
                key.push(Key { part: p.into(), t, shift: [0.0; 3], turn: r, ease: Ease::Linear });
            }
        }
        for (k, p) in c.arms.iter().enumerate().filter(|_| c.arms.len() == 2) {
            // against its own side's leg
            let mut r = arm_rest(c, k);
            r[0] += amp * c.arm_swing * wave([0.5, 0.0][k], 1.0);
            key.push(Key { part: p.clone(), t, shift: [0.0; 3], turn: r, ease: Ease::Linear });
        }
        // the leg's turn is a sin(cycle + phase), its foot swinging forward while that falls: a cos under 0
        for &(p, phase) in &knees {
            let k = (-((f + phase) * std::f32::consts::TAU).cos_same()).max(0.0);
            turn(p, 0, fold * k * k, &mut key);
        }
        if c.elbows.len() == 2 && c.arms.len() == 2 {
            for (p, phase) in [(c.elbows[0].as_str(), 0.5), (c.elbows[1].as_str(), 0.0)] {
                // bent the most as its arm swings forward
                turn(p, 0, elbow * (1.0 + give * (-((f + phase) * std::f32::consts::TAU).cos_same()).max(0.0)), &mut key);
            }
        }
        for &(p, phase) in &wave_parts {
            turn(p, 1, amp.min(c.swing) * wave(phase, 1.0), &mut key);
        }
        // the head and the tail of a snake are its spine's: the wave has them
        let free = |p: &String| !p.is_empty() && !chain.contains(&p.as_str());
        if free(&c.head) {
            key.push(Key { part: c.head.clone(), t, shift: [0.0; 3], turn: [-own[0], c.sway * wave(0.25, 1.0) - own[1], -own[2]], ease: Ease::Linear });
        }
        if free(&c.tail) {
            turn(&c.tail, 1, c.wag * wave(0.75, 1.0), &mut key);
        }
        // the body lowest where the legs reach furthest (a quarter and three quarters in), so the feet stay down
        if let Some(b) = body(m).filter(|b| !swings.iter().any(|s| s.0 == *b) && c.plan != Plan::Snake) {
            let wave = 0.5 * (1.0 - (f * 2.0 * std::f32::consts::TAU).cos_same());
            // (a hop: up while the legs go forward, down on its feet for the rest of the cycle)
            let up = (-(f * std::f32::consts::TAU).cos_same()).max(0.0);
            let dip = if c.hop > 0.0 { c.hop * up } else if runs { c.bob * 1.5 * wave } else { -c.bob * wave };
            key.push(Key { part: b.into(), t, shift: [0.0, dip, 0.0], turn: own, ease: Ease::Linear });
        }
    }
    snap(&mut key, length);
    Clip { name: "walk".into(), length, looping: true, key }
}

/// How the body turns at `f` of a stride, degrees: ahead by its lean, its shoulders against the legs, over the foot it stands on.
fn body_turn(c: &Creature, run: f32, f: f32) -> [f32; 3] {
    let a = f * std::f32::consts::TAU;
    [c.lean + c.run_lean * run, -c.twist * a.sin_same(), -c.roll * a.cos_same()]
}

/// How arm `k` (0 left, 1 right) hangs at rest, its turn in degrees.
fn arm_rest(c: &Creature, k: usize) -> [f32; 3] {
    [-c.arm_ahead, 0.0, if k == 0 { c.arm_out } else { -c.arm_out }]
}

/// The arms at rest at `t`, for a clip that does not move them: none for a row whose arms hang straight.
fn hang_arms(c: &Creature, t: f32, key: &mut Vec<Key>) {
    if c.arms.len() != 2 || [c.arm_ahead, c.arm_out, c.elbow_bend] == [0.0; 3] {
        return;
    }
    let mut put = |part: &String, turn: [f32; 3]| key.push(Key { part: part.clone(), t, shift: [0.0; 3], turn, ease: Ease::Linear });
    c.arms.iter().enumerate().for_each(|(k, p)| put(p, arm_rest(c, k)));
    c.elbows.iter().filter(|_| c.elbow_bend > 0.0).for_each(|p| put(p, [-c.elbow_bend, 0.0, 0.0]));
}

/// The walk's footfalls at `speed` (as `walk` makes it) as clip events playing the row's step sound: one a step,
/// where the legs reach furthest and the body is lowest (a quarter and three quarters into the cycle; a
/// quadruped's diagonal pair lands as one). None for the idle, a plan without legs or no step sound.
pub fn steps(c: &Creature, speed: f32) -> Vec<Event> {
    match cycle(c, speed) {
        Some(length) if !c.step_sound.is_empty() && c.plan.legs() > 0 && c.legs.len() == c.plan.legs() => [0.25, 0.75].map(|f| Event { t: f * length, sound: Some(c.step_sound.clone()), ..Event::default() }).into(),
        _ => Vec::new(),
    }
}

/// A step's length at `speed`, m: the row's `step` at its walking speed, longer the faster as legged animals'
/// are (Alexander's dynamic similarity, stride about 2.3 h (v^2 / g h)^0.3: for one leg and one gravity, as speed to
/// the 0.6), so a run takes longer strides rather than only quicker ones (the developer, 2026-11-27: the walk and the
/// run "too quick"; a player's ape at 4.3 m/s took 9.6 steps a second, now 4.2).
fn step_at(c: &Creature, speed: f32) -> f32 {
    if c.walk_speed > 0.0 { c.step * (speed / c.walk_speed).powf_same(0.6) } else { c.step }
}

/// A walk cycle's length at `speed`, None for the idle (see `walk`): two steps over the ground they cover.
fn cycle(c: &Creature, speed: f32) -> Option<f32> {
    let speed = speed.min(25.0);
    (speed >= 0.01 && c.step > 0.0).then(|| 2.0 * step_at(c, speed) / speed)
}

/// The clips a creature has beside its walk and idle, made from its row as they are.
pub const ACTS: [&str; 4] = ["turn", "eat", "hurt", "fly"];

/// How far a flier's wings beat each way, degrees.
const BEAT: f32 = 38.0;

/// One of [`ACTS`] by name (any other: the idle). `turn`: stepping on the spot at walking pace, smaller swing, no dip.
/// `eat`: head down and nodding (the body, for one without a head), over 1.6 s, going round. `hurt`: a flinch of 0.35
/// s, body up and back, head thrown back, ending at rest; it does not go round. `fly`: the wings, folded along the body at
/// rest, spread out sideways and beating `beat` times a second, the legs drawn back (the idle, for one without wings).
pub fn act(m: &Model, c: &Creature, name: &str) -> Clip {
    let tau = std::f32::consts::TAU;
    let body = body(m).filter(|b| !c.legs.iter().any(|l| l == b));
    let part = |head: bool| if head && !c.head.is_empty() { Some(c.head.as_str()) } else { body };
    let mut key = Vec::new();
    let (length, looping) = match name {
        "turn" => {
            let mut w = walk(m, &Creature { swing: c.swing * 0.4, bob: 0.0, sway: 0.0, ..c.clone() }, c.walk_speed);
            w.name = "turn".into();
            return w;
        }
        "eat" => {
            for i in 0..=KEYS {
                let f = i as f32 / KEYS as f32;
                hang_arms(c, f * 1.6, &mut key);
                // down for the whole clip but its ends, three nods while down
                let down = (1.0 - (f * tau).cos_same()) * 0.5;
                if let Some(p) = part(true) {
                    key.push(Key { part: p.into(), t: f * 1.6, shift: [0.0; 3], turn: [down * (35.0 + 8.0 * (f * 3.0 * tau).sin_same()), 0.0, 0.0], ease: Ease::Linear });
                }
            }
            (1.6, true)
        }
        "hurt" => {
            for (f, a) in [(0.0, 0.0), (0.25, 1.0), (0.6, 0.35), (1.0, 0.0)] {
                hang_arms(c, f * 0.35, &mut key);
                // (its legs upright under a body that leans)
                c.legs.iter().filter(|_| c.lean > 0.0).for_each(|l| key.push(Key { part: l.clone(), t: f * 0.35, shift: [0.0; 3], turn: [-c.lean, 0.0, 0.0], ease: Ease::Smooth }));
                if let Some(p) = body {
                    key.push(Key { part: p.into(), t: f * 0.35, shift: [0.0, a * 0.6, -a * 0.8], turn: [c.lean, 0.0, 0.0], ease: Ease::Smooth });
                }
                // a head that is the body (a snake's first part) has its key already
                if !c.head.is_empty() && Some(c.head.as_str()) != body {
                    key.push(Key { part: c.head.clone(), t: f * 0.35, shift: [0.0; 3], turn: [-a * 25.0 - c.lean, 0.0, 0.0], ease: Ease::Smooth });
                }
            }
            (0.35, false)
        }
        "fly" if c.wings.len() == 2 && c.beat > 0.0 => {
            let length = 1.0 / c.beat;
            for i in 0..=KEYS {
                let f = i as f32 / KEYS as f32;
                let up = (f * tau).cos_same();
                let mut put = |part: &str, shift: [f32; 3], turn: [f32; 3]| key.push(Key { part: part.into(), t: f * length, shift, turn, ease: Ease::Linear });
                // a folded wing points back, its height up its side: laid flat about x, then swung out about z
                for (w, side) in c.wings.iter().zip([-1.0, 1.0]) {
                    put(w, [0.0; 3], [90.0, 0.0, side * (90.0 - 8.0 - BEAT * up)]);
                }
                c.legs.iter().for_each(|l| put(l, [0.0; 3], [70.0, 0.0, 0.0]));
                // the body rides up on the downstroke
                if let Some(p) = body {
                    put(p, [0.0, -0.25 * (f * tau).sin_same(), 0.0], [0.0; 3]);
                }
            }
            (length, true)
        }
        "fly" => return Clip { name: "fly".into(), ..idle(m, c) },
        _ => return idle(m, c),
    };
    snap(&mut key, length);
    Clip { name: name.into(), length, looping, key }
}

/// Off the ground: a biped's knees drawn up, one further than the other, its arms out for balance. One pose, breathing.
pub fn air(m: &Model, c: &Creature) -> Clip {
    let mut clip = Clip { name: "air".into(), ..idle(m, c) };
    if c.plan != Plan::Biped || c.legs.len() != 2 {
        return clip;
    }
    clip.key.retain(|k| [&c.legs, &c.knees, &c.arms].iter().all(|l| !l.contains(&k.part)));
    for (i, (up, fold)) in [(34.0, 52.0), (14.0, 40.0)].into_iter().enumerate() {
        if let Some(p) = c.arms.get(i) {
            let [x, y, z] = arm_rest(c, i);
            clip.key.push(Key { part: p.clone(), t: 0.0, shift: [0.0; 3], turn: [x - 14.0, y, z + [16.0, -16.0][i]], ease: Ease::Linear });
        }
        let mut put = |part: Option<&String>, deg: f32| clip.key.extend(part.map(|p| Key { part: p.clone(), t: 0.0, shift: [0.0; 3], turn: [deg, 0.0, 0.0], ease: Ease::Linear }));
        put(c.legs.get(i), -up - c.lean);
        put(c.knees.get(i), fold);
    }
    clip
}

/// A snake's spine: the longest chain of parts from a root down, each the child of the one before (the first
/// such chain in the file's order when two are as long).
fn spine(m: &Model) -> Vec<&str> {
    let depth = |mut i: usize| {
        let mut chain = vec![m.parts[i].name.as_str()];
        // a parent comes before its child in a checked model; the count ends a file that loops
        while let Some(p) = m.parts.iter().position(|q| q.name == m.parts[i].parent).filter(|_| !m.parts[i].parent.is_empty() && chain.len() <= m.parts.len()) {
            chain.push(m.parts[p].name.as_str());
            i = p;
        }
        chain.reverse();
        chain
    };
    (0..m.parts.len()).map(depth).fold(Vec::new(), |best, c| if c.len() > best.len() { c } else { best })
}

/// Standing: the body breathes, the head looks about and the tail moves a little, over 3 s; the legs rest.
pub fn idle(m: &Model, c: &Creature) -> Clip {
    let length = 3.0;
    let mut key = Vec::new();
    for i in 0..=KEYS {
        let f = i as f32 / KEYS as f32;
        let t = f * length;
        let wave = |phase: f32| ((f + phase) * std::f32::consts::TAU).sin_same();
        hang_arms(c, t, &mut key);
        // (the weight goes from foot to foot, the chest up with a breath)
        let own = [c.lean - 0.12 * c.lean * wave(0.75), 0.0, c.roll * 0.3 * wave(0.0)];
        if own != [0.0; 3] {
            c.legs.iter().for_each(|l| key.push(Key { part: l.clone(), t, shift: [0.0; 3], turn: own.map(|v| -v), ease: Ease::Linear }));
        }
        if !c.head.is_empty() {
            key.push(Key { part: c.head.clone(), t, shift: [0.0; 3], turn: [-own[0], c.sway * 0.4 * wave(0.0), -own[2]], ease: Ease::Linear });
        }
        if !c.tail.is_empty() {
            key.push(Key { part: c.tail.clone(), t, shift: [0.0; 3], turn: [0.0, c.wag * 0.3 * wave(0.5), 0.0], ease: Ease::Linear });
        }
        if let Some(b) = body(m).filter(|b| !c.legs.iter().any(|l| l == b)) {
            let breathe = c.bob * 0.15 * (1.0 - (f * std::f32::consts::TAU).cos_same());
            key.push(Key { part: b.into(), t, shift: [0.0, breathe, 0.0], turn: own, ease: Ease::Linear });
        }
    }
    snap(&mut key, length);
    Clip { name: "idle".into(), length, looping: true, key }
}

/// The last keys' times exactly the length (f32 sums can land a hair past it, which the model's check refuses).
fn snap(key: &mut [Key], length: f32) {
    for k in key {
        k.t = k.t.min(length);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::sample;
    use crate::palette::Palette;
    use glam::Vec3;

    fn palette() -> Palette {
        Palette::parse("[[colour]]\nname = \"stone\"\nrgb = \"#808080\"\n").unwrap()
    }

    fn part(name: &str, parent: &str) -> String {
        format!("[[part]]\nname = \"{name}\"\nparent = \"{parent}\"\nat = [0, 0, 0]\npivot = [0, 1, 0]\nbox = [1, 1, 1]\nvoxels = \"a\"\n\n")
    }

    fn model(parts: &[(&str, &str)]) -> Model {
        let text = format!("colours = [\"stone\"]\n\n{}", parts.iter().map(|(n, p)| part(n, p)).collect::<String>());
        Model::parse("test.toml", &text, &palette()).unwrap()
    }

    fn boar() -> Model {
        model(&[("body", ""), ("head", "body"), ("fl", "body"), ("fr", "body"), ("bl", "body"), ("br", "body"), ("tail", "body")])
    }

    fn row(plan: &str, legs: &str, extra: &str) -> String {
        format!(
            "[[creature]]\nname = \"boar\"\nmodel = \"boar\"\nplan = \"{plan}\"\nscale = 1.0\nwalk_speed = 1.2\nrun_speed = 4.0\nstep = 0.4\nlegs = [{legs}]\n{extra}step_sound = \"step.dirt\"\nvoice = \"\"\nswing = 30.0\nbob = 0.5\nsway = 10.0\nwag = 20.0\n"
        )
    }
    const FOUR: &str = "\"fl\", \"fr\", \"bl\", \"br\"";

    fn read(text: &str) -> Result<Vec<Creature>, String> {
        parse("data/creatures.toml", text, &|n| (n == "boar").then(boar), &|s| s == "step.dirt")
    }

    #[test]
    fn a_row_reads_and_writes_byte_exact() {
        let rows = read(&row("quadruped", FOUR, "head = \"head\"\ntail = \"tail\"\n")).unwrap();
        assert_eq!(rows[0].plan, Plan::Quadruped);
        assert_eq!(rows[0].legs.len(), 4);
        let w = write(&rows);
        // numbers as a person writes them, not an f32 widened to f64's digits
        assert!(w.contains("walk_speed = 1.2\n") && w.contains("bob = 0.5\n"), "{w}");
        assert_eq!(read(&w).unwrap(), rows);
        assert_eq!(write(&read(&w).unwrap()), w);
    }

    #[test]
    fn refusals_name_the_row_and_why() {
        let e = read(&row("quadruped", FOUR, "").replace("model = \"boar\"", "model = \"pig\"")).unwrap_err();
        assert!(e.contains("creature 'boar'") && e.contains("no model 'pig'"), "{e}");
        let e = read(&row("quadruped", "\"fl\", \"fr\", \"bl\", \"hoof\"", "")).unwrap_err();
        assert!(e.contains("no part 'hoof'"), "{e}");
        let e = read(&row("quadruped", FOUR, "").replace("swing = 30.0", "swing = 200.0")).unwrap_err();
        assert!(e.contains("swing = 200 is outside 0..90"), "{e}");
        let e = read(&row("biped", FOUR, "")).unwrap_err();
        assert!(e.contains("a biped has 2 legs"), "{e}");
        let e = read(&row("quadruped", FOUR, "").replace("step.dirt", "step.moon")).unwrap_err();
        assert!(e.contains("no sound 'step.moon'"), "{e}");
        let e = read(&row("quadruped", FOUR, "").replace("run_speed = 4.0", "run_speed = 1.0")).unwrap_err();
        assert!(e.contains("below walk_speed"), "{e}");
    }

    fn quad() -> (Model, Creature) {
        (boar(), read(&row("quadruped", FOUR, "head = \"head\"\ntail = \"tail\"\n")).unwrap().remove(0))
    }

    /// The cycle keeps pace with the ground, steps longer the faster it goes (Alexander's dynamic similarity, stride as
    /// speed to the 0.6): at four times walking speed, steps 4^0.6 = 2.3 times as long, so 1.7 times as many a second,
    /// not 4 (the developer, 2026-11-27).
    #[test]
    fn the_cycle_keeps_pace_with_the_ground() {
        let (m, c) = quad();
        for speed in [0.5, 1.2, 4.8] {
            let w = walk(&m, &c, speed);
            let step = c.step * (speed / c.walk_speed).powf(0.6);
            assert!((w.length - 2.0 * step / speed).abs() < 1e-5, "{} at {speed}, steps of {step} m", w.length);
            assert!(w.looping);
        }
        let (slow, fast) = (walk(&m, &c, c.walk_speed).length, walk(&m, &c, 4.0 * c.walk_speed).length);
        assert!((slow / fast - 4.0f32.powf(0.4)).abs() < 1e-4, "four times as fast: {:.2} times the steps a second", slow / fast);
    }

    /// An ape with knees and elbows (the developer, 2026-11-27: "knees and new shapes"): two-part legs and arms.
    fn kneed() -> (Model, Creature) {
        let m = model(&[("body", ""), ("head", "body"), ("arm_l", "body"), ("fore_l", "arm_l"), ("arm_r", "body"), ("fore_r", "arm_r"), ("leg_l", "body"), ("shin_l", "leg_l"), ("leg_r", "body"), ("shin_r", "leg_r")]);
        let text = row("biped", "\"leg_l\", \"leg_r\"", "arms = [\"arm_l\", \"arm_r\"]
knees = [\"shin_l\", \"shin_r\"]
elbows = [\"fore_l\", \"fore_r\"]
head = \"head\"
");
        let c = parse("c.toml", &text, &|_| Some(m.clone()), &|_| true).unwrap().remove(0);
        (m, c)
    }

    /// A knee folds only while its leg swings forward (its foot lifted to pass under the body), never the wrong way,
    /// and further at a run; an elbow stays bent, more at a run. A positive turn about x swings a part's foot back.
    #[test]
    fn a_knee_folds_while_its_leg_swings_forward() {
        let (m, c) = kneed();
        let mut most = [0.0f32; 2];
        for (k, speed) in [c.walk_speed, 4.0 * c.walk_speed].into_iter().enumerate() {
            let w = walk(&m, &c, speed);
            let n = 64;
            for i in 0..n {
                let (t0, t1) = (i as f32 / n as f32 * w.length, (i as f32 + 0.5) / n as f32 * w.length);
                for (leg, shin) in [("leg_l", "shin_l"), ("leg_r", "shin_r")] {
                    let knee = sample(&w, shin, t0).1.x;
                    assert!(knee >= -1e-3, "{shin} bent the wrong way: {knee} at {t0}");
                    let forward = sample(&w, leg, t1).1.x < sample(&w, leg, t0).1.x;
                    if knee > 5.0 {
                        assert!(forward, "{shin} folded {knee} deg while its leg swung back at {t0}");
                    }
                    most[k] = most[k].max(knee);
                }
                for fore in ["fore_l", "fore_r"] {
                    assert!(sample(&w, fore, t0).1.x < -5.0, "{fore} hangs straight at {t0}");
                }
            }
        }
        assert!(most[0] > 25.0 && most[1] > most[0] * 1.5, "the knees fold {most:?} (walk, run)");
    }

    /// A walk dips the body where the legs reach furthest (the feet down); past a walk (from the square root of 2
    /// times the walking speed, where legged animals change to a run) the body rises there instead, in the air
    /// between footfalls, and is lowest as a leg passes under it.
    #[test]
    fn a_run_rises_between_footfalls_where_a_walk_dips() {
        let (m, c) = kneed();
        let y = |speed: f32, f: f32| {
            let w = walk(&m, &c, speed);
            sample(&w, "body", f * w.length).0.y
        };
        let walk_at = c.walk_speed;
        assert!(y(walk_at, 0.25) < y(walk_at, 0.0) - 0.1, "a walk dips at the footfall");
        let run = 3.0 * c.walk_speed;
        assert!(y(run, 0.25) > y(run, 0.0) + 0.1, "a run rises between footfalls: {} at a quarter, {} at none", y(run, 0.25), y(run, 0.0));
    }

    /// Knees and elbows: none, or one for each leg and each arm, each a part of the model.
    #[test]
    fn knees_and_elbows_match_the_legs_and_arms() {
        let (m, c) = kneed();
        assert!(c.check(Some(&m), &|_| true).is_ok());
        let one = Creature { knees: vec!["shin_l".into()], ..c.clone() };
        assert!(one.check(Some(&m), &|_| true).unwrap_err().contains("knees"));
        let gone = Creature { elbows: vec!["fore_l".into(), "wrist".into()], ..c.clone() };
        assert!(gone.check(Some(&m), &|_| true).unwrap_err().contains("no part 'wrist'"));
        let plain = Creature { knees: Vec::new(), elbows: Vec::new(), ..c };
        assert!(!write_row(&plain).contains("knees") && !write_row(&plain).contains("elbows"), "a row without them writes the bytes it did");
    }

    #[test]
    fn diagonal_pairs_swing_together_and_against_the_others() {
        let (m, c) = quad();
        let w = walk(&m, &c, 1.2);
        let mut moved = 0.0f32;
        for i in 0..40 {
            let t = i as f32 / 40.0 * w.length;
            let x = |p: &str| sample(&w, p, t).1.x;
            assert!((x("fl") - x("br")).abs() < 1e-4, "front left and back right together at {t}");
            assert!((x("fl") + x("fr")).abs() < 1e-4, "front left against front right at {t}");
            assert!((x("bl") + x("br")).abs() < 1e-4, "back left against back right at {t}");
            moved = moved.max(x("fl").abs());
        }
        assert!(moved > 20.0, "the legs swing ({moved} deg)");
    }

    #[test]
    fn a_hexapods_legs_walk_as_two_tripods() {
        let m = model(&[("body", ""), ("l1", "body"), ("r1", "body"), ("l2", "body"), ("r2", "body"), ("l3", "body"), ("r3", "body")]);
        let six = "\"l1\", \"r1\", \"l2\", \"r2\", \"l3\", \"r3\"";
        let read = |legs: &str| parse("c.toml", &row("hexapod", legs, ""), &|_| Some(m.clone()), &|_| true);
        assert!(read("\"l1\", \"r1\"").unwrap_err().contains("a hexapod has 6 legs"));
        let c = read(six).unwrap().remove(0);
        let w = walk(&m, &c, 1.2);
        let mut moved = 0.0f32;
        for i in 0..40 {
            let t = i as f32 / 40.0 * w.length;
            let x = |p: &str| sample(&w, p, t).1.x;
            assert!((x("l1") - x("r2")).abs() < 1e-4 && (x("l1") - x("l3")).abs() < 1e-4, "one tripod together at {t}");
            assert!((x("r1") - x("l2")).abs() < 1e-4 && (x("r1") - x("r3")).abs() < 1e-4, "the other together at {t}");
            assert!((x("l1") + x("r1")).abs() < 1e-4, "the tripods against each other at {t}");
            moved = moved.max(x("l1").abs());
        }
        assert!(moved > 20.0, "the legs swing ({moved} deg)");
        assert_eq!(steps(&c, 1.2).len(), 2, "a footfall a tripod");
    }

    #[test]
    fn a_snakes_wave_runs_down_its_longest_chain_of_parts() {
        let m = model(&[("s0", ""), ("tongue", "s0"), ("s1", "s0"), ("s2", "s1"), ("s3", "s2")]);
        let c = parse("c.toml", &row("snake", "", ""), &|_| Some(m.clone()), &|_| true).unwrap().remove(0);
        let w = walk(&m, &c, 1.2);
        assert!((w.length - 2.0 * c.step / 1.2).abs() < 1e-6 && w.looping);
        let y = |p: &str, f: f32| sample(&w, p, f * w.length).1.y;
        let (mut most, mut apart) = ([0.0f32; 3], 0.0f32);
        for i in 0..=40 {
            let f = i as f32 / 40.0;
            for (k, p) in ["s1", "s2", "s3"].iter().enumerate() {
                most[k] = most[k].max(y(p, f).abs());
            }
            apart = apart.max((y("s1", f) - y("s3", f)).abs());
            assert_eq!((y("tongue", f), y("s0", f)), (0.0, 0.0), "only the chain below its first part bends");
        }
        assert!(most.iter().all(|a| *a > 10.0 && *a <= c.swing + 1e-3), "each joint bends, never past the swing: {most:?}");
        assert!(apart > 10.0, "the joints are not in step: a wave, not a wag ({apart} deg)");
        for p in ["s1", "s2", "s3"] {
            assert!((y(p, 0.0) - y(p, 1.0)).abs() < 1e-3, "{p} goes round without a jump");
        }
        let mut m2 = m.clone();
        m2.clips.push(w);
        Model::parse("t.toml", &m2.write(), &palette()).unwrap();
    }

    #[test]
    fn the_acts_are_clips_of_their_name_that_the_model_takes() {
        let (mut m, c) = quad();
        for name in ACTS {
            let clip = act(&m, &c, name);
            assert_eq!(clip.name, name);
            let moved = clip.key.iter().map(|k| Vec3::from(k.turn).length().max(Vec3::from(k.shift).length())).fold(0.0f32, f32::max);
            assert!(moved > 0.5, "{name} moves something ({moved})");
            for p in ["body", "head", "fl", "tail"] {
                let (a, b) = (sample(&clip, p, 0.0), sample(&clip, p, clip.length));
                assert!((a.0 - b.0).length() < 1e-3 && (a.1 - b.1).length() < 1e-3, "{name}: {p} ends where it began");
            }
            m.clips.push(clip);
        }
        let again = Model::parse("t.toml", &m.write(), &palette()).unwrap();
        let by = |n: &str| again.clips.iter().find(|c| c.name == n).unwrap();
        assert!(!by("hurt").looping && by("hurt").length < 0.6, "a flinch is short and ends");
        assert!(by("eat").looping && sample(by("eat"), "head", by("eat").length * 0.5).1.x.abs() > 15.0, "eating, the head is down");
        assert!(sample(by("hurt"), "body", 0.0).0.length() < 1e-4 && sample(by("hurt"), "body", by("hurt").length).0.length() < 1e-4, "hurt starts and ends at rest");
        let (t, w) = (by("turn"), walk(&m, &c, c.walk_speed));
        let top = |c: &Clip| (0..32).map(|i| sample(c, "fl", i as f32 / 32.0 * c.length).1.x.abs()).fold(0.0f32, f32::max);
        assert!(top(t) > 5.0 && top(t) < top(&w) * 0.6, "turning, the legs step smaller than walking");
        // a head that is the body itself (a snake's first part) flinches as one part: one key a moment
        let one = act(&m, &Creature { head: "body".into(), ..c.clone() }, "hurt");
        assert!(one.key.iter().enumerate().all(|(i, k)| !one.key[..i].iter().any(|j| j.part == k.part && j.t == k.t)), "two keys for a part at one time");
        // a creature with no head eats with its body
        let headless = Creature { head: String::new(), ..c.clone() };
        assert!(act(&m, &headless, "eat").key.iter().all(|k| k.part == "body"));
    }

    /// F9, 2026-12-23: "hold their arms a little bit less on the ground and a bit curved in front of them [...] everything
    /// swings around a lot".
    #[test]
    fn the_players_ape_keeps_its_hands_up_and_before_it() {
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let c = rows(include_str!("../../../data/creatures.toml")).unwrap().remove(0);
        for look in ["ape", "ape chimp brown", "ape gorilla black", "ape orangutan ginger", "ape mandrill blue"] {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
            let mut m = Model::parse(look, &std::fs::read_to_string(dir.join(format!("{look}.toml"))).unwrap(), &pal).unwrap();
            let v = crate::phys::WALK as f32;
            let mut clips = [idle(&m, &c), walk(&m, &c, v), walk(&m, &c, v * crate::phys::SPRINT as f32)];
            clips[2].name = "run".into();
            m.clips = clips.to_vec();
            // the hand's end under the elbow, its middle; metres of the model
            let hand = |clip: Option<&str>, t: f32| {
                let i = m.parts.iter().position(|p| p.name == "fore_r").unwrap();
                m.pose(clip, t)[i].transform_point3(glam::Vec3::new(m.parts[i].size[0] as f32 * 0.5, 0.0, m.parts[i].size[2] as f32 * 0.5))
            };
            let straight = hand(None, 0.0);
            for k in &m.clips {
                let at: Vec<glam::Vec3> = (0..=32).map(|i| hand(Some(&k.name), k.length * i as f32 / 32.0)).collect();
                let (lo, hi) = at.iter().fold((glam::Vec3::MAX, glam::Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                assert!(lo.y > straight.y + 0.06, "{look} {}: the hand {} m over where a straight arm's is", k.name, lo.y - straight.y);
                assert!(lo.z > straight.z, "{look} {}: never behind it: {} {}", k.name, lo.z, straight.z);
                assert!(hi.z - lo.z < 0.36, "{look} {}: it swings {} m", k.name, hi.z - lo.z);
            }
        }
    }

    /// "the arm placement on the models look weird" (the developer, 2026-12-23): the shoulder sits in the body's side, the
    /// upper arm hangs down along it and the forearm bends ahead, not outward; every look, standing, walking and running.
    #[test]
    fn the_players_apes_arms_hang_along_the_body() {
        let pal = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let c = rows(include_str!("../../../data/creatures.toml")).unwrap().remove(0);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models");
        let mut looks: Vec<String> = std::fs::read_dir(&dir).unwrap().filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".toml").map(str::to_string)).filter(|n| n == "ape" || n.starts_with("ape ")).collect();
        looks.sort();
        assert_eq!(looks.len(), 21);
        for look in looks {
            let mut m = Model::parse(&look, &std::fs::read_to_string(dir.join(format!("{look}.toml"))).unwrap(), &pal).unwrap();
            let v = crate::phys::WALK as f32;
            let mut clips = [idle(&m, &c), walk(&m, &c, v), walk(&m, &c, v * crate::phys::SPRINT as f32)];
            clips[2].name = "run".into();
            m.clips = clips.to_vec();
            let part = |n: &str| m.parts.iter().position(|p| p.name == n).unwrap();
            let rest = m.pose(None, 0.0);
            // how far a part's level boxes reach to the sides, metres
            let sides = |i: usize| m.parts[i].boxes.iter().filter(|b| b.turn[1] == 0.0 && b.turn[2] == 0.0).map(|b| [0.0, b.size[0] as f32].map(|x| (rest[i] * b.frame()).transform_point3(glam::Vec3::X * x).x)).fold([f32::MAX, f32::MIN], |a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            let trunk = sides(part("body"));
            assert!(sides(part("arm_l"))[0] < trunk[1] && sides(part("arm_r"))[1] > trunk[0], "{look}: a gap at the shoulder");
            for k in &m.clips {
                for t in (0..=16).map(|i| k.length * i as f32 / 16.0) {
                    let pose = m.pose(Some(&k.name), t);
                    // (as the body stands: it rolls and turns in a stride, its arms with it)
                    let body = pose[part("body")].inverse();
                    for (arm, fore) in [("arm_l", "fore_l"), ("arm_r", "fore_r")] {
                        let down = |i: usize| -(body * pose[i]).y_axis.truncate().normalize();
                        let (a, f) = (down(part(arm)), down(part(fore)));
                        assert!(a.x.abs() < 0.07, "{look} {}: the {arm} stands out sideways, {a}", k.name);
                        assert!(f.x.abs() < 0.07 && f.z > a.z + 0.3, "{look} {}: the {fore} bends ahead, {f}", k.name);
                    }
                }
            }
        }
    }

    /// A leaning, rolling body leaves its feet and its gaze be: the legs swing as under one that does not, the head stays level, and
    /// the shoulders turn against the legs.
    #[test]
    fn a_leaning_body_keeps_its_legs_and_head_upright() {
        let m = model(&[("body", ""), ("head", "body"), ("arm_l", "body"), ("arm_r", "body"), ("leg_l", "body"), ("leg_r", "body")]);
        let text = row("biped", "\"leg_l\", \"leg_r\"", "arms = [\"arm_l\", \"arm_r\"]\nhead = \"head\"\n").replace("model = \"boar\"", "model = \"ape\"").replace("sway = 10.0", "sway = 0.0");
        let plain = parse("c.toml", &text, &|n| (n == "ape").then(|| m.clone()), &|_| true).unwrap().remove(0);
        let c = Creature { lean: 9.0, run_lean: 9.0, twist: 9.0, roll: 5.0, ..plain.clone() };
        let turned = |clip: Clip, p: &str, t: f32| {
            let mut n = m.clone();
            n.clips = vec![clip];
            n.pose(Some(&n.clips[0].name), t)[m.parts.iter().position(|q| q.name == p).unwrap()].to_scale_rotation_translation().1
        };
        for v in [1.2, 3.5] {
            let (a, b) = (walk(&m, &plain, v), walk(&m, &c, v));
            for t in (0..16).map(|i| a.length * i as f32 / 16.0) {
                for p in ["leg_l", "leg_r", "head"] {
                    let off = turned(a.clone(), p, t).angle_between(turned(b.clone(), p, t)).to_degrees();
                    assert!(off < 3.5, "{p} at {v} m/s: {off} degrees off");
                }
            }
            let lean = sample(&b, "body", 0.0).1.x;
            assert_eq!(lean, if v > 2.0 { 18.0 } else { 9.0 });
            // a quarter in, the left leg is back: the left shoulder comes ahead
            let quarter = b.length / 4.0;
            assert!(sample(&b, "leg_l", quarter).1.x > 0.0 && sample(&b, "body", quarter).1.y < -8.0);
        }
        // off the ground the knees come up, by a body that leans or not
        assert!(sample(&air(&m, &c), "leg_l", 0.0).1.x < -30.0 && sample(&air(&m, &c), "arm_l", 0.0).1.z > 10.0);
    }

    #[test]
    fn a_bipeds_legs_are_opposite_and_its_arms_against_them() {
        let m = model(&[("body", ""), ("head", "body"), ("arm_l", "body"), ("arm_r", "body"), ("leg_l", "body"), ("leg_r", "body")]);
        let text = row("biped", "\"leg_l\", \"leg_r\"", "arms = [\"arm_l\", \"arm_r\"]\nhead = \"head\"\n").replace("model = \"boar\"", "model = \"ape\"");
        let c = parse("c.toml", &text, &|n| (n == "ape").then(|| m.clone()), &|_| true).unwrap().remove(0);
        let w = walk(&m, &c, 1.0);
        for i in 0..20 {
            let t = i as f32 / 20.0 * w.length;
            let x = |p: &str| sample(&w, p, t).1.x;
            assert!((x("leg_l") + x("leg_r")).abs() < 1e-4);
            assert!(x("leg_l") * x("arm_l") <= 1e-6, "the left arm swings against the left leg");
        }
        assert!(sample(&w, "leg_l", w.length / 4.0).1.x.abs() > 15.0, "the legs swing");
    }

    #[test]
    fn the_clip_loops_without_a_jump_and_the_model_takes_it() {
        let (mut m, c) = quad();
        // (1.5 m/s: a walk; from sqrt 2 times its 1.2 a run, which rises)
        for clip in [walk(&m, &c, 1.5), idle(&m, &c)] {
            for p in ["body", "head", "fl", "fr", "bl", "br", "tail"] {
                let (a, b) = (sample(&clip, p, 0.0), sample(&clip, p, clip.length));
                assert!((a.0 - b.0).length() < 1e-3 && (a.1 - b.1).length() < 1e-3, "{} of {p}: {a:?} then {b:?}", clip.name);
            }
            m.clips.push(clip);
        }
        // the model's own reader takes the clips (every key on a part, inside the length)
        let p = palette();
        let again = Model::parse("t.toml", &m.write(), &p).unwrap();
        assert_eq!(again.clips.len(), 2);
        // the body dips, never rises, in the walk
        let w = &again.clips[0];
        let low = (0..32).map(|i| sample(w, "body", i as f32 / 32.0 * w.length).0.y).fold(0.0f32, f32::min);
        assert!(low < -0.4 && (0..32).all(|i| sample(w, "body", i as f32 / 32.0 * w.length).0.y <= 1e-6));
    }

    #[test]
    fn a_birds_wings_beat_mirrored() {
        let m = model(&[("body", ""), ("leg_l", "body"), ("leg_r", "body"), ("wing_l", "body"), ("wing_r", "body")]);
        let text = row("bird", "\"leg_l\", \"leg_r\"", "wings = [\"wing_l\", \"wing_r\"]\n").replace("model = \"boar\"", "model = \"bird\"");
        let c = parse("c.toml", &text, &|n| (n == "bird").then(|| m.clone()), &|_| true).unwrap().remove(0);
        let w = walk(&m, &c, 1.0);
        let mut most = 0.0f32;
        for i in 0..20 {
            let t = i as f32 / 20.0 * w.length;
            let z = |p: &str| sample(&w, p, t).1.z;
            // the same turn about the body's length on both would roll the bird, not flap it
            assert!((z("wing_l") + z("wing_r")).abs() < 1e-4, "at {t}: {} and {}", z("wing_l"), z("wing_r"));
            most = most.max(z("wing_l").abs());
        }
        assert!(most > 5.0, "the wings beat ({most} deg)");
    }

    #[test]
    fn a_missing_optional_part_is_fine_and_the_walk_is_the_same_each_time() {
        let (m, mut c) = quad();
        (c.head, c.tail) = (String::new(), String::new());
        c.check(Some(&m), &|_| true).unwrap();
        let w = walk(&m, &c, 1.0);
        assert!(w.key.iter().all(|k| k.part != "head" && k.part != "tail"));
        assert_eq!(w, walk(&m, &c, 1.0));
        assert_eq!(walk(&m, &c, 0.0).name, "idle");
    }

    #[test]
    fn an_unchecked_row_or_a_wild_speed_never_panics_or_gives_nan() {
        // the Studio walks the row being edited: the plan switched to four legs while it still names two
        let (m, mut c) = quad();
        c.legs.truncate(2);
        let w = walk(&m, &c, 1.0);
        assert!(w.length.is_finite() && w.length > 0.0);
        // `creature=boar:inf`, `:nan`, a hair over 0, or a step edited to 0: a clip of finite, positive length
        let (m, mut c) = quad();
        for speed in [f32::INFINITY, f32::NAN, 1e-45, 1e9] {
            let w = walk(&m, &c, speed);
            assert!(w.length.is_finite() && w.length > 0.0 && w.key.iter().all(|k| k.t.is_finite()), "{speed}: {}", w.length);
        }
        c.step = 0.0;
        let w = walk(&m, &c, 1.0);
        assert!(w.length.is_finite() && w.length > 0.0, "step 0: {}", w.length);
    }

    #[test]
    fn the_footfalls_fall_where_the_feet_are_down() {
        let m2 = model(&[("body", ""), ("leg_l", "body"), ("leg_r", "body")]);
        let text = row("biped", "\"leg_l\", \"leg_r\"", "").replace("model = \"boar\"", "model = \"ape\"");
        let biped = (m2.clone(), parse("c.toml", &text, &|n| (n == "ape").then(|| m2.clone()), &|_| true).unwrap().remove(0));
        for (m, c) in [quad(), biped] {
            let w = walk(&m, &c, 1.0);
            let ev = steps(&c, 1.0);
            assert_eq!(ev.len(), 2, "{:?}: one a step, two a cycle", c.plan);
            let reach = |p: &str| (0..64).map(|i| sample(&w, p, i as f32 / 64.0 * w.length).1.x.abs()).fold(0.0f32, f32::max);
            for e in &ev {
                assert_eq!(e.sound.as_deref(), Some("step.dirt"));
                assert!((0.0..w.length).contains(&e.t));
                assert!((sample(&w, "body", e.t).0.y + c.bob).abs() < 1e-3, "{:?}: the body lowest at {}", c.plan, e.t);
                for l in &c.legs {
                    assert!((sample(&w, l, e.t).1.x.abs() - reach(l)).abs() < 1e-2, "{:?}: {l} at full reach at {}", c.plan, e.t);
                }
            }
        }
        let (_, mut c) = quad();
        assert!(steps(&c, 0.0).is_empty(), "standing: no steps");
        c.step_sound.clear();
        assert!(steps(&c, 1.0).is_empty(), "no step sound: no events");
    }

    /// The shipped rows and their models.
    fn shipped(name: &str) -> (Model, Creature) {
        let p = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let c = rows(include_str!("../../../data/creatures.toml")).unwrap().into_iter().find(|c| c.name == name).unwrap();
        let m = Model::parse(name, &std::fs::read_to_string(format!("../../data/models/{}.toml", c.model)).unwrap(), &p).unwrap();
        (m, c)
    }

    /// The birds (2026-12-23): on the ground the wings do not move; in the air each points out to its own side and beats,
    /// both up and down together.
    #[test]
    fn a_birds_wings_are_folded_on_the_ground_and_spread_in_the_air() {
        for name in ["gull", "duck", "robin", "parrot", "heron"] {
            let (mut m, c) = shipped(name);
            assert!(walk(&m, &c, c.walk_speed).key.iter().all(|k| !c.wings.contains(&k.part)), "{name}: folded as it walks");
            m.clips = vec![act(&m, &c, "fly")];
            let length = m.clips[0].length;
            // the tip of each wing from its shoulder, metres, at a time
            let tip = |t: f32, w: usize| {
                let i = m.parts.iter().position(|p| p.name == c.wings[w]).unwrap();
                let (part, pose) = (&m.parts[i], m.pose(Some("fly"), t));
                let b = &part.boxes[0];
                let at = Vec3::from(b.at) + Vec3::new(b.size[0] as f32 * 0.5, b.size[1] as f32 * 0.5, 0.0);
                pose[i].transform_point3(at / 4.0) - pose[i].transform_point3(Vec3::from(part.pivot))
            };
            for (w, side) in [(0, 1.0), (1, -1.0)] {
                let (up, down) = (tip(0.0, w), tip(length * 0.5, w));
                assert!(up.x * side > 0.1 && down.x * side > 0.1, "{name}: wing {w} out to its side: {up}, {down}");
                assert!(up.y > 0.1 && down.y < -0.05, "{name}: wing {w} beats: {up}, {down}");
            }
            assert!((tip(0.0, 0).y - tip(0.0, 1).y).abs() < 0.01, "{name}: both together");
        }
        let (_, gull) = shipped("gull");
        let e = Creature { beat: 0.0, ..gull }.check(Some(&shipped("gull").0), &|_| true).unwrap_err();
        assert!(e.contains("beat"), "{e}");
    }

    /// A frog's body is up by its `hop` once a cycle, never under its stand, and its legs swing together.
    #[test]
    fn a_hopper_leaves_the_ground_on_all_its_legs() {
        let (m, c) = shipped("frog");
        let clip = walk(&m, &c, c.walk_speed);
        let ys: Vec<f32> = (0..=64).map(|i| sample(&clip, "body", clip.length * i as f32 / 64.0).0.y).collect();
        assert!(ys.iter().all(|y| *y >= 0.0) && ys.iter().fold(0.0f32, |a, b| a.max(*b)) > c.hop * 0.9, "{ys:?}");
        assert!(ys.iter().filter(|y| **y < 0.01).count() >= 30, "half of it on its feet");
        for t in [0.1, 0.3, 0.6] {
            let turns: Vec<f32> = c.legs.iter().map(|l| sample(&clip, l, clip.length * t).1.x).collect();
            assert!(turns.iter().all(|x| (x - turns[0]).abs() < 1e-3), "{turns:?}");
        }
    }

    #[test]
    fn the_shipped_creatures_read() {
        let p = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let model = |n: &str| std::fs::read_to_string(format!("../../data/models/{n}.toml")).ok().and_then(|t| Model::parse(n, &t, &p).ok());
        let rows = parse("data/creatures.toml", include_str!("../../../data/creatures.toml"), &model, &|_| true).unwrap();
        assert!(rows.iter().any(|c| c.plan == Plan::Quadruped) && rows.iter().any(|c| c.plan == Plan::Biped));
    }

    /// ADR 0116: every shipped creature is painted boxes: each part its row moves (legs, arms, head, tail) carries
    /// boxes, the model's painting reads and holds every box, and the ape's `arm_r` (the bare arm, ADR 0115) too.
    #[test]
    fn the_shipped_creatures_are_painted_on_every_part_they_move() {
        let p = Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let model = |n: &str| std::fs::read_to_string(format!("../../data/models/{n}.toml")).ok().and_then(|t| Model::parse(n, &t, &p).ok());
        let rows = parse("data/creatures.toml", include_str!("../../../data/creatures.toml"), &model, &|_| true).unwrap();
        for c in &rows {
            let m = model(&c.model).unwrap();
            let png = std::fs::read(format!("../../data/models/{}.png", c.model)).unwrap_or_else(|_| panic!("{}: no painting", c.model));
            let paint = crate::models::painting(&png, &p).unwrap();
            m.check_painting(&paint).unwrap();
            let named = c.legs.iter().chain(&c.arms).chain([&c.head, &c.tail]).filter(|n| !n.is_empty());
            for n in named.chain(spine(&m).iter().map(|s| s.to_string()).collect::<Vec<_>>().iter()) {
                let part = m.parts.iter().find(|q| &q.name == n).unwrap();
                assert!(!part.boxes.is_empty(), "{}: part '{n}' has no painted boxes", c.model);
                assert!(part.cells.iter().all(|&v| v == 0), "{}: part '{n}' still has voxels", c.model);
            }
        }
        let ape = model("ape").unwrap();
        let boxes = |n: &str| ape.parts.iter().find(|q| q.name == n).map_or(0, |q| q.boxes.len());
        assert!(boxes("arm_r") >= 1 && boxes("fore_r") >= 3, "the bare arm: an upper arm, and a forearm with a hand and fingers (ADR 0253)");
    }
}
