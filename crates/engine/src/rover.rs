//! The rover (ADR 0627): an electric buggy for two, with a rack behind the seats, for the worlds too wide to walk. It runs on a battery, so
//! it needs no air; a panel on its roof fills that slowly in the sun and a rover charger fast, and an empty one still crawls, so nobody
//! is stranded. Its four wheels roll over a step of one block as over a ramp, and the ground holds it as hard as the pull there does: it slides
//! and hops farther on a moon. The driver's client drives it (`step`) and tells the server, which holds it to its speed and to the open
//! cells (`clear`, `server::rovers`). Other craft are rovers of another kind (`KINDS`): the same seats, crate, battery and orders, and a way to
//! move of their own (`dive`).
use crate::blocks::BLOCKS;
use crate::depths;
use crate::phys;
use crate::same::{self, Same};
use crate::world::{Block, World, BLOCK};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};

/// What sets one kind of craft apart from another.
pub struct Kind {
    /// The item, and the model it is drawn as.
    pub item: &'static str,
    /// Its name over the crosshair, and its crate's window.
    pub name: &'static str,
    /// The fastest it moves, m/s, and the metres a full battery takes it.
    pub fast: f64,
    pub range: f64,
    /// Where its two sit, the driver first: right of its middle, over its foot, ahead, m.
    pub seats: [[f64; 3]; 2],
    /// Half its width, its height and half its length to aim at, m, and how far back of its middle its crate starts.
    pub hull: [f64; 3],
    pub rack: f64,
    /// A step of `d` seconds: moves it, and gives the metres its motors drove it and how hard it struck something, m/s.
    pub step: fn(&World, &mut Drive, Stick, f64) -> (f64, f64),
    /// Where one put down at the cell middle `at` stands, its nose along `fwd`; None: no room or the wrong place.
    pub put: fn(&World, DVec3, DVec3) -> Option<Drive>,
    /// Whether its middle can go from one place to another (the server's look at its driver's word).
    pub clear: fn(&World, DVec3, DVec3) -> bool,
    /// It rolls on wheels: a fall is no driving, and going up needs ground near under it.
    pub rolls: bool,
    /// It is put down on the liquid looked at too.
    pub floats: bool,
    /// It is shut and has air for who sits in it; the depth its hull holds, m under the top of a sea under ice (`depths`; a gas planet's pressure
    /// is told in the same metres).
    pub hold: Option<f64>,
    /// Why there is no room for one.
    pub no_room: &'static str,
}

/// Every kind; a craft's kind is its place here on the wire, and its item's name in a save.
pub static KINDS: [Kind; 8] = [
    Kind {
        item: ITEM,
        name: "Rover",
        fast: FAST,
        range: RANGE,
        seats: SEATS,
        hull: [0.9, 1.95, 1.5],
        rack: -0.35,
        step,
        put: |w, at, fwd| {
            let up = phys::up(w, at);
            let d = Drive::at(w, at - up * 0.45, fwd);
            fits(w, d.pos, d.fwd).then_some(d)
        },
        clear,
        rolls: true,
        floats: false,
        hold: None,
        no_room: "It needs 3 by 2 free blocks",
    },
    diver("diving craft", "Diving craft", depths::STEEL_M),
    diver("titanium diving craft", "Titanium diving craft", depths::TITANIUM_M),
    diver("nacre diving craft", "Nacre diving craft", depths::NACRE_M),
    Kind {
        item: crate::boat::ITEM,
        name: "Boat",
        fast: crate::boat::FAST,
        range: crate::boat::RANGE,
        seats: crate::boat::SEATS,
        hull: [1.0, 1.7, 2.4],
        rack: -1.45,
        step: crate::boat::step,
        put: crate::boat::put,
        clear: crate::boat::clear,
        rolls: false,
        floats: true,
        hold: None,
        no_room: "Put a boat down on a sea or a lake, where five blocks by two are free",
    },
    diver("iridium diving craft", "Iridium diving craft", depths::IRIDIUM_M),
    diver("magnet diving craft", "Magnet diving craft", depths::MAGNET_M),
    diver("diamond diving craft", "Diamond diving craft", depths::DIAMOND_M),
];

/// A diving craft (`depths`), alike but for its hull.
const fn diver(item: &'static str, name: &'static str, hold: f64) -> Kind {
    Kind {
        item,
        name,
        fast: depths::FAST,
        range: depths::RANGE,
        seats: [[-0.36, 0.7, 0.15], [0.36, 0.7, 0.15]],
        hull: [depths::WIDE, depths::HIGH, depths::WIDE],
        rack: -0.7,
        step: depths::step,
        put: depths::put,
        clear: depths::clear,
        rolls: false,
        floats: true,
        hold: Some(hold),
        no_room: "It needs a hole of 3 by 3 blocks",
    }
}

/// The kind of craft `item` is.
pub fn kind_of(item: u16) -> Option<u8> {
    KINDS.iter().position(|k| crate::items::ITEMS.named(k.item) == Some(item)).map(|k| k as u8)
}

/// The item, and the model it is drawn as.
pub const ITEM: &str = "rover";
pub const CHARGER: &str = "rover charger";
/// The fastest it drives, ahead and back, m/s, and with an empty battery (taste defaults; a sprint is 6.5).
pub const FAST: f64 = 15.0;
pub const BACK: f64 = 5.0;
pub const CRAWL: f64 = 2.5;
/// Metres a full battery drives (taste default: a quarter of the way round Terra).
pub const RANGE: f64 = 12_000.0;
/// The share of a full battery an empty one needs before it drives as before.
pub const WAKES: f64 = 0.01;
/// Seconds a charger with power takes to fill an empty one, and the sun at its best at home.
pub const CHARGE_S: f64 = 90.0;
pub const SUN_S: f64 = 2400.0;
/// How near a charger a rover stands to be filled, m.
pub const PLUG: f64 = 5.0;
/// Half its wheelbase, half its track, a wheel's radius, and half its length and width, m.
pub const BASE: f64 = 1.0;
pub const TRACK: f64 = 0.75;
pub const WHEEL: f64 = 0.42;
pub const LONG: f64 = 1.5;
pub const WIDE: f64 = 0.85;
/// Where its two sit, the driver first, and the middle of its rack: right of its middle, over the ground, ahead, m.
pub const SEATS: [[f64; 3]; 2] = [[-0.42, 0.62, -0.12], [0.42, 0.62, -0.12]];
pub const RACK: [f64; 3] = [0.0, 0.95, -1.1];
/// A ledge up to this high is driven up; what is higher stops it, m.
const CLIMB: f64 = 1.25;
/// How steeply a wheel rises towards a ledge and how far before it that starts: a step of one block is a ramp of a metre and a quarter.
const RAMP: f64 = 0.8;
const NEAR: f64 = 1.25;
/// How far under a wheel ground is looked for, m.
const DROP: i32 = 4;
/// Speeding up, letting it roll and braking, and how hard the wheels hold sideways, m/s2 at a pull of `phys::G`.
const PUSH: f64 = 7.0;
pub const ROLL: f64 = 2.0;
const BRAKE: f64 = 14.0;
const HOLD: f64 = 22.0;
/// The front wheels' farthest turn, rad, and how fast they come to it, a second.
pub const LOCK: f64 = 0.6;
const STEER: f64 = 5.0;
/// The highest it hops off the top of a ledge, m: more would throw it about on blocks.
const HOP: f64 = 0.25;
/// The most of the speed at which a world's ground falls away under it that it drives at.
const HUGS: f64 = 0.7;
/// The fastest it falls, m/s.
const FALL: f64 = 60.0;
/// Its springs reach this far down after the ground, m.
const REACH: f64 = 0.12;
/// How far from its driver's last word the server lets it be, seconds of its best speed.
pub const SLACK_S: f64 = 1.5;

/// A rover on the move: its middle on the ground between the wheels, its motion, the level way it faces, its own up, how far its front
/// wheels are turned (rad, left), and whether its wheels touch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    pub pos: DVec3,
    pub vel: DVec3,
    pub fwd: DVec3,
    pub up: DVec3,
    pub steer: f64,
    pub on: bool,
}

/// What its driver's keys ask: ahead (back below 0), to the left, up (down below 0; a rover has none), the brake, and whether its battery is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stick {
    pub go: f64,
    pub left: f64,
    pub rise: f64,
    pub brake: bool,
    pub empty: bool,
}

/// What the players ask about a rover.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// Into its free seat, the driver's first.
    Ride(u32),
    /// Its rack opened (`rack` is the chest's cell).
    Open(u32),
    /// Taken up as an item, its rack empty and nobody in it.
    Take(u32),
    /// Out of it, or (the driver's word) where it is now, its lamps, and whether it is steered up.
    Leave,
    Drive { id: u32, at: Drive, lamp: bool, up: bool },
    /// In a gas planet the server moves it (`depths::fly`): what its driver's keys ask, ahead, to the left and up, percent, and its lamps.
    Steer { id: u32, go: i8, left: i8, rise: i8, lamp: bool },
    /// The one in hand let go into the gas ahead of who looks along `fwd`.
    Launch { fwd: DVec3 },
}

/// A rover as a client sees it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub id: u32,
    /// Which of `KINDS` it is.
    pub kind: u8,
    pub at: Drive,
    /// Who sits in `SEATS`, by player.
    pub seats: [Option<u32>; 2],
    /// Its battery, percent; whether something fills it; its lamps.
    pub battery: u8,
    /// It ran out, and crawls until `WAKES` of it is filled again.
    pub empty: bool,
    pub filling: bool,
    pub lamp: bool,
    /// Counts the times the server put it back: a driver takes `at` when it goes up.
    pub put: u8,
    /// How far its hull has given way under the water (`depths::strain`), percent.
    pub strain: u8,
    /// The flying ship it stands in, whose cells `at` is told in then.
    pub aboard: Option<u32>,
}

/// The cell the slots of rover `id`'s rack are kept under: far under any ground, so no block is ever there.
pub fn rack(id: u32) -> Block {
    Block { body: 0, face: 0, pos: IVec3::new(id as i32, 0, RACKS) }
}
const RACKS: i32 = -9000;

/// The first cell of liquid a look from `eye` along `fwd` meets within `reach` m, nothing solid before it: where a craft that floats is put down.
pub fn liquid_aimed(w: &World, eye: DVec3, fwd: DVec3, reach: f64) -> Option<Block> {
    let mut last = None;
    for k in 0..(reach / 0.1) as usize {
        let b = w.block_at(eye + fwd * (0.1 * k as f64));
        if last == Some(b) {
            continue;
        }
        last = Some(b);
        if solid(w, b) {
            return None;
        }
        if w.fluid_surface(w.block_centre(b)).is_some() {
            return Some(b);
        }
    }
    None
}

/// The rover whose rack cell `b` is: the very cell, since a client may name any.
pub fn of_rack(b: Block) -> Option<u32> {
    let id = b.pos.x as u32;
    (b == rack(id)).then_some(id)
}

impl Drive {
    pub fn at(w: &World, pos: DVec3, fwd: DVec3) -> Drive {
        let up = phys::up(w, pos);
        Drive { pos, vel: DVec3::ZERO, fwd: phys::tangent(fwd, up, DVec3::X), up, steer: 0.0, on: true }
    }

    /// Its right, its up and the way its nose points, square to one another.
    pub fn axes(&self) -> (DVec3, DVec3, DVec3) {
        let ahead = phys::tangent(self.fwd, self.up, self.fwd);
        (ahead.cross(self.up), self.up, ahead)
    }

    /// It, told in the cells of body `b` it stands in, as the world has it; and the other way.
    pub fn out_of(&self, b: &crate::rigid::Rigid) -> Drive {
        self.moved(b.to_world(self.pos), b.rot)
    }

    pub fn inside(&self, b: &crate::rigid::Rigid) -> Drive {
        self.moved(b.to_local(self.pos), b.rot.inverse())
    }

    /// It at `pos`, turned by `turn` and standing.
    pub fn moved(&self, pos: DVec3, turn: glam::DQuat) -> Drive {
        Drive { pos, vel: DVec3::ZERO, fwd: (turn * self.fwd).normalize(), up: (turn * self.up).normalize(), steer: self.steer, on: true }
    }

    /// The point `p` of it (right, up, ahead, m) in the world.
    pub fn point(&self, p: [f64; 3]) -> DVec3 {
        let (r, u, f) = self.axes();
        self.pos + r * p[0] + u * p[1] + f * p[2]
    }

    /// Whether the numbers are a rover's: a client's word is looked at before it is used.
    pub fn sound(&self) -> bool {
        self.pos.is_finite() && self.vel.is_finite() && self.vel.length() < 200.0 && self.steer.is_finite() && self.steer.abs() <= 1.0 && (self.up.length() - 1.0).abs() < 1e-3 && (self.fwd.length() - 1.0).abs() < 1e-3
    }

    /// Metres a second ahead (back below 0).
    pub fn speed(&self) -> f64 {
        self.vel.dot(self.axes().2)
    }
}

/// The height of the ground over the level of `p`, m: the top of the first solid cell from `CLIMB` over it down. None: a wall there. Nothing within
/// reach: that far down.
pub(crate) fn ground(w: &World, p: DVec3, up: DVec3) -> Option<f64> {
    let top = w.block_at(p + up * CLIMB);
    if solid(w, top) {
        return None;
    }
    let body = &w.bodies[top.body as usize];
    let r = (p - body.centre).length();
    for k in 1..=DROP {
        let b = Block { pos: top.pos - IVec3::Z * k, ..top };
        if b.pos.z < 0 || solid(w, b) {
            let m = w.block(b);
            // (a slab or a low block: as high as it stands)
            let high = w.cuts.boxes(m).and_then(|v| v.iter().map(|(at, size)| (at[1] + size[1]) as f64 / crate::cut::N as f64).reduce(f64::max));
            let high = high.or_else(|| BLOCKS.get(m).and_then(|d| d.low).map(|h| h / BLOCK)).unwrap_or(1.0);
            return Some(body.layer_r(b.pos.z as f64 + high) - r);
        }
    }
    Some(body.layer_r((top.pos.z - DROP) as f64) - r)
}

pub(crate) fn solid(w: &World, b: Block) -> bool {
    BLOCKS.solid(w.block(b))
}

/// How high the ground holds a wheel over `p`'s level: the ledges ahead and behind lift it before it is at them.
fn wheel(w: &World, p: DVec3, up: DVec3, fwd: DVec3) -> f64 {
    let under = ground(w, p, up).unwrap_or(0.0);
    [0.35, 0.65, 0.95, NEAR].iter().flat_map(|d| [*d, -*d]).filter_map(|d| ground(w, p + fwd * d, up).map(|h| h - RAMP * d.abs())).fold(under, f64::max)
}

/// How the ground holds a rover at `pos` facing `fwd`: the height of its middle over `pos`, and its slope ahead and to the right.
fn stands(w: &World, pos: DVec3, fwd: DVec3, up: DVec3, lie: (f64, f64)) -> (f64, f64, f64) {
    let right = fwd.cross(up);
    let at = |f: f64, r: f64| {
        let h = lie.0 * f * BASE + lie.1 * r * TRACK;
        wheel(w, pos + (fwd * f) * BASE + (right * r) * TRACK + up * h, up, fwd) + h
    };
    let h = [at(1.0, -1.0), at(1.0, 1.0), at(-1.0, -1.0), at(-1.0, 1.0)];
    // (a wheel over a hole hangs on its spring)
    let most = h.iter().copied().fold(f64::MIN, f64::max);
    let [a, b, c, d] = h.map(|h| h.max(most - 1.4));
    ((a + b + c + d) / 4.0, (a + b - c - d) / (4.0 * BASE), (b + d - a - c) / (4.0 * TRACK))
}

/// How many points of a rover at `pos` on a slope `lie` are in a block or in lava: none where it fits.
fn caught(w: &World, pos: DVec3, fwd: DVec3, up: DVec3, lie: (f64, f64)) -> usize {
    let right = fwd.cross(up);
    let mut n = 0;
    for f in [-1.0, 0.0, 1.0] {
        for r in [-1.0, 0.0, 1.0] {
            let p = pos + (fwd * f) * LONG + (right * r) * WIDE + up * (lie.0 * f * LONG + lie.1 * r * WIDE);
            n += [CLIMB + 0.05, 1.85].iter().filter(|h| solid(w, w.block_at(p + up * **h))).count();
        }
    }
    n + w.lava_at(pos + up * 0.3) as usize * 9 + w.lava_at(pos + fwd * LONG + up * 0.3) as usize * 9
}

/// The slope a rover of attitude `up` lies on, ahead and to the right.
fn lies(d: &Drive, up: DVec3) -> (f64, f64) {
    let flat = d.up.dot(up).max(0.3);
    (-d.up.dot(d.fwd) / flat, -d.up.dot(d.fwd.cross(up)) / flat)
}

/// Whether a rover fits at `pos` facing `fwd`.
pub fn fits(w: &World, pos: DVec3, fwd: DVec3) -> bool {
    let up = phys::up(w, pos);
    let (h, f, r) = stands(w, pos, fwd, up, (0.0, 0.0));
    caught(w, pos + up * h.max(0.0), fwd, up, (f, r)) == 0
}

/// Whether its middle can go from `from` to `to` through open cells (the server's look at its driver's word).
pub fn clear(w: &World, from: DVec3, to: DVec3) -> bool {
    let n = ((to - from).length() / 0.5).ceil().max(1.0) as usize;
    let open = |p: DVec3| !solid(w, w.block_at(p + phys::up(w, p) * 1.5));
    open(to) && (!open(from) || (1..n).all(|k| open(from.lerp(to, k as f64 / n as f64))))
}

/// Whether a rover at `d` has ground under it or under one of its wheels, near enough to hold it as it climbs: over a gap its wheels stand on
/// the edges alone. A wall beside it is none.
pub fn over_ground(w: &World, d: &Drive) -> bool {
    let up = phys::up(w, d.pos);
    let fwd = phys::tangent(d.fwd, up, d.fwd);
    let (right, far) = (fwd.cross(up), BASE + NEAR);
    let under = |f: f64, r: f64| ground(w, d.pos + fwd * f + right * r, up).is_some_and(|h| h > -2.4);
    under(0.0, 0.0) || [-far, -BASE, BASE, far].iter().any(|f| under(*f, -TRACK) || under(*f, TRACK))
}

/// The fastest a rover may still rise a tick on, off the ground at `pos`, that rose at `rise`: always slower, if by a fifth of its weight alone where
/// the ground curves away under it (it drives at `HUGS` at most).
pub fn may_rise(w: &World, pos: DVec3, rise: f64, dt: f64) -> f64 {
    (rise - 0.2 * phys::pull(w, pos).1 * dt).max(0.0)
}

/// The fastest it leaves the ground, m/s, driving at `side` m/s where the pull is `g`.
pub fn leaves_at(g: f64, side: f64) -> f64 {
    (2.0 * g * HOP).sqrt() + 0.1 * side.abs()
}

/// `d` seconds of driving: moves `r`, and gives the metres its motors drove it and how hard it struck something, m/s.
pub fn step(w: &World, r: &mut Drive, s: Stick, dt: f64) -> (f64, f64) {
    let (up, g) = phys::pull(w, r.pos);
    if g < 1e-3 || dt <= 0.0 {
        return (0.0, 0.0);
    }
    r.fwd = phys::tangent(r.fwd, up, r.fwd);
    let lie = lies(r, up);
    // what the wheels can do goes with the pull, but not all the way: a moon is slippery, not ice (taste default)
    let grip = (g / phys::G).sqrt().clamp(0.45, 1.0);
    let right = r.fwd.cross(up);
    let (mut v, mut side, mut rise) = (r.vel.dot(r.fwd), r.vel.dot(right), r.vel.dot(up));
    let want = s.left.clamp(-1.0, 1.0) * LOCK / (1.0 + (v.abs() / 9.0).powi_same(2));
    r.steer += (want - r.steer) * (1.0 - (-STEER * dt).exp_same());
    let go = if s.brake { 0.0 } else { s.go.clamp(-1.0, 1.0) };
    // deep water and a climb slow it
    let feet = (r.pos - w.bodies[w.block_at(r.pos).body as usize].centre).length();
    let deep = w.fluid_surface(r.pos + up * 0.3).map_or(0.0, |f| f.0 - feet);
    let most = if s.empty { CRAWL } else if go < 0.0 { BACK } else { FAST } * (1.0 - 0.5 * (lie.0 * v.signum()).clamp(0.0, 1.0)) * if deep > 0.6 { 0.25 } else { 1.0 };
    // (a small moon falls away under a fast one: Deimos would lose it for good at its best speed)
    let hugs = HUGS * (g * feet).sqrt();
    let mut drove = 0.0;
    let towards = |v: f64, to: f64, by: f64| v + (to - v).clamp(-by, by);
    if r.on {
        let to = (go * most).clamp(-hugs, hugs);
        v = if s.brake || go * v < -0.2 {
            towards(v, 0.0, BRAKE * grip * dt)
        } else if go == 0.0 {
            towards(v, 0.0, ROLL * dt)
        } else if v.abs() > to.abs() {
            towards(v, to, 2.0 * ROLL * dt)
        } else {
            drove = v.abs() * dt;
            towards(v, to, PUSH * grip * (1.15 - v.abs() / FAST) * dt)
        };
        side = towards(side, 0.0, HOLD * grip * if s.brake && v.abs() > 4.0 { 0.35 } else { 1.0 } * dt);
        // (standing it stands: no creep on a slope)
        if go == 0.0 && v.abs() < 0.05 {
            v = 0.0;
        }
    }
    // turned as its front wheels point, no harder than they hold; a little in the air
    let turn = v * r.steer.tan_same() / (2.0 * BASE);
    let hold = 0.8 * HOLD * grip / v.abs().max(1.0);
    let turn = turn.clamp(-hold, hold) * if r.on { 1.0 } else { 0.3 };
    let held = caught(w, r.pos, r.fwd, up, lie);
    let to = same::turn(up, turn * dt) * r.fwd;
    if turn != 0.0 && caught(w, r.pos, to, up, lie) <= held {
        r.fwd = to;
    }
    // (on the ground it goes on the way it went; the wheels turn that into the way it faces)
    let level = right.cross(up) * -v + right * side;
    let level = if r.on { r.fwd * v + r.fwd.cross(up) * side } else { level };
    // (a geyser under it throws it up and to the side, as an ape)
    let thrown = w.jet_at(r.pos).map_or(DVec3::ZERO, |(j, at)| j.throw(at, level + up * rise, w.time, dt) - level - up * rise);
    let level = level + thrown.reject_from(up);
    rise += thrown.dot(up);
    let lifted = thrown.dot(up) > g * dt;
    // (one with a block put over its middle gets out as it can)
    let inside = solid(w, w.block_at(r.pos + up * 1.5));
    let go_to = |d: DVec3| {
        let p = r.pos + d;
        let on = stands(w, p, r.fwd, up, lie);
        let over = p + up * on.0.clamp(0.0, 0.3);
        // (nor its middle into a wall because a corner comes out of another: the server takes no word of that)
        (caught(w, over, r.fwd, up, (on.1, on.2)) <= held && (inside || clear(w, r.pos, p) && clear(w, r.pos, over))).then_some((p, on))
    };
    let d = level * dt;
    let (pos, on, went) = match go_to(d) {
        Some((p, on)) => (p, on, level),
        None => {
            // along the wall it met: what is left along each of the grid's lines
            let (bi, face, g) = w.grid_at(r.pos);
            let b = &w.bodies[bi];
            let line = |i: f64, j: f64| (b.dir(face, g.x + i, g.y + j) - b.dir(face, g.x - i, g.y - j)).reject_from(up).normalize_or_zero();
            let slid = [line(0.5, 0.0), line(0.0, 0.5)].into_iter().filter_map(|x| go_to(x * d.dot(x)).map(|(p, on)| (p, on, x * level.dot(x)))).max_by(|a, b| a.2.length().total_cmp(&b.2.length()));
            slid.unwrap_or_else(|| (r.pos, stands(w, r.pos, r.fwd, up, lie), DVec3::ZERO))
        }
    };
    let struck = (level - went).length();
    // up and down: falling, held by the ground, or following it down as far as its springs reach
    rise = (rise - g * dt).max(-FALL);
    let (mut h, was) = (rise * dt, r.on);
    r.on = h <= on.0 || was && rise < 0.5 && !lifted && h - on.0 < REACH;
    if r.on {
        // (onto a ledge as fast as it drives at it, not at once)
        h = on.0.min(h.max(0.0) + (went.length() * 1.2 + 4.0) * dt);
        rise = (h / dt).clamp(0.0, (2.0 * g * HOP).sqrt());
    }
    // (no higher than there is room over its middle, and no deeper than a ridge between its wheels lets it: on that it lies)
    if !inside && !clear(w, pos, pos + up * h) {
        r.on |= h < 0.0;
        (h, rise) = (0.0, 0.0);
    }
    r.pos = pos + up * h;
    r.vel = went + up * rise;
    let lean = if r.on { (up - r.fwd * on.1 - r.fwd.cross(up) * on.2).normalize() } else { up };
    let ease = 1.0 - (-dt * if r.on { 9.0 } else { 0.6 }).exp_same();
    r.up = (r.up + (lean - r.up) * ease).normalize_or(up);
    (drove, struck)
}

/// How far each wheel hangs under where it stands at rest (up is over it), m: left and right ahead, left and right behind.
pub fn wheels(w: &World, d: &Drive) -> [f64; 4] {
    let (r, u, f) = d.axes();
    let up = phys::up(w, d.pos);
    [(1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (-1.0, 1.0)].map(|(a, b): (f64, f64)| {
        let h = if d.on { wheel(w, d.pos + f * a * BASE + r * b * TRACK, up, d.fwd) } else { -0.2 };
        (h * u.dot(up)).clamp(-0.22, 0.22)
    })
}

/// What the roof's panel gives a craft of kind `k` standing in the sun: metres of driving a second.
pub fn sunned(w: &World, d: &Drive, k: &Kind) -> f64 {
    let b = w.block_at(d.pos + d.up * 1.5);
    let (flux, high, seen) = crate::power::sunlight(w, b);
    if seen && high > 0.0 { k.range / SUN_S * (flux / crate::world::S0 * high).min(4.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::AIR;

    const DT: f64 = 1.0 / 60.0;

    /// A flat floor of stone laid over the ground of body `b`, `n` cells each way, open over it: the world, the cell in its middle over it.
    fn floor(b: usize, n: i32) -> (World, Block) {
        let mut w = World::new(256, 64, 7);
        let feet = w.bodies[b].spawn_point();
        let at = w.block_at(feet + phys::up(&w, feet) * 6.5);
        let stone = BLOCKS.id("stone");
        for x in -n..=n {
            for y in -n..=n {
                for z in -6..12 {
                    w.set_block(Block { pos: at.pos + IVec3::new(x, y, z), ..at }, if z < 0 { stone } else { AIR });
                }
            }
        }
        (w, at)
    }

    fn foot(w: &World, b: Block) -> DVec3 {
        let c = w.block_centre(b);
        c - phys::up(w, c) * 0.5
    }

    fn placed(w: &World, at: Block, to: IVec3) -> Drive {
        let p = foot(w, at);
        Drive::at(w, p, w.block_centre(Block { pos: at.pos + to, ..at }) - w.block_centre(at))
    }

    fn drive(w: &World, r: &mut Drive, s: Stick, secs: f64) -> (f64, f64) {
        (0..(secs / DT) as usize).fold((0.0, 0.0), |(d, h), _| {
            let (a, b) = step(w, r, s, DT);
            (d + a, f64::max(h, b))
        })
    }

    const GO: Stick = Stick { go: 1.0, left: 0.0, rise: 0.0, brake: false, empty: false };

    #[test]
    fn it_speeds_up_brakes_and_stands() {
        let (w, at) = floor(0, 24);
        let from = Block { pos: at.pos - IVec3::X * 20, ..at };
        let mut r = placed(&w, from, IVec3::X);
        let start = r.pos;
        drive(&w, &mut r, GO, 2.0);
        assert!((7.0..FAST).contains(&r.speed()), "{} m/s after 2 s", r.speed());
        assert!(r.on, "a flat floor holds it");
        let went = r.pos;
        drive(&w, &mut r, Stick { brake: true, ..Default::default() }, 1.5);
        assert!(r.speed().abs() < 1e-6 && (3.0..12.0).contains(&r.pos.distance(went)), "stood after {} m", r.pos.distance(went));
        let still = r.pos;
        drive(&w, &mut r, Stick::default(), 5.0);
        assert!(r.pos.distance(still) < 0.01 && r.pos.distance(start) > 10.0, "it stays");
        // an empty battery crawls, and so gets home
        drive(&w, &mut r, Stick { go: -1.0, empty: true, ..Default::default() }, 4.0);
        assert!((-CRAWL - 0.1..-CRAWL + 0.3).contains(&r.speed()), "{}", r.speed());
    }

    /// A block put over its middle does not hold it for good, and a roof stops its hop at once.
    #[test]
    fn a_block_over_it_lets_it_out_and_a_roof_ends_its_hop() {
        let (mut w, at) = floor(0, 16);
        let stone = BLOCKS.id("stone");
        let mut r = placed(&w, at, IVec3::X);
        let up = phys::up(&w, r.pos);
        let over = w.block_at(r.pos + up * 1.5);
        w.set_block(over, stone);
        let from = r.pos;
        drive(&w, &mut r, GO, 2.0);
        assert!(r.pos.distance(from) > 0.7, "{:.1} m, its rear stops under it", r.pos.distance(from));
        w.set_block(over, AIR);
        for (x, y) in (-6..=6).flat_map(|x| (-6..=6).map(move |y| (x, y))) {
            w.set_block(Block { pos: at.pos + IVec3::new(x, y, 3), ..at }, stone);
        }
        let mut r = placed(&w, at, IVec3::X);
        (r.vel, r.on, r.pos) = (up * 8.0, false, r.pos + up);
        let falls = (0..60).position(|_| {
            step(&w, &mut r, Stick::default(), DT);
            r.vel.dot(up) <= 0.0
        });
        assert!(falls.is_some_and(|n| n < 15), "{falls:?}");
    }

    #[test]
    fn it_climbs_a_block_and_a_wall_of_two_stops_it() {
        let (mut w, at) = floor(0, 24);
        let stone = BLOCKS.id("stone");
        let wall = |w: &mut World, x: i32, z: i32, m: u16| (-8..=8).for_each(|y| w.set_block(Block { pos: at.pos + IVec3::new(x, y, z), ..at }, m));
        // steps of one block, one after another
        for x in 6..=16 {
            for z in 0..=(x - 6).min(3) {
                wall(&mut w, x, z, stone);
            }
        }
        let from = Block { pos: at.pos - IVec3::X * 4, ..at };
        let mut r = placed(&w, from, IVec3::X);
        drive(&w, &mut r, GO, 2.6);
        let on = w.block_at(r.pos + r.up * 0.3);
        assert!(on.pos.z >= at.pos.z + 3, "up the stair: {} at x {}", on.pos.z - at.pos.z, on.pos.x - at.pos.x);
        // and a wall two high in its way
        let mut r = placed(&w, from, IVec3::NEG_X);
        for z in 0..2 {
            wall(&mut w, -14, z, stone);
        }
        let (_, struck) = drive(&w, &mut r, GO, 4.0);
        let nose = w.block_at(r.point([0.0, 0.5, LONG]));
        assert!(nose.pos.x - at.pos.x >= -14 && nose.pos.z == at.pos.z && struck > 3.0, "stopped by the wall at {:?}, {struck} m/s", nose.pos - at.pos);
        // it backs away from it
        let p = r.pos;
        drive(&w, &mut r, Stick { go: -1.0, ..Default::default() }, 1.0);
        assert!(r.pos.distance(p) > 1.5, "{}", r.pos.distance(p));
    }

    #[test]
    fn it_turns_the_way_it_is_steered() {
        let (w, at) = floor(0, 24);
        let mut r = placed(&w, at, IVec3::X);
        let (was, up) = (r.fwd, phys::up(&w, r.pos));
        drive(&w, &mut r, Stick { go: 0.4, left: 1.0, ..Default::default() }, 1.5);
        assert!(was.cross(r.fwd).dot(up) > 0.3, "to the left");
        let (was, _) = (r.fwd, drive(&w, &mut r, Stick { go: 0.4, left: -1.0, ..Default::default() }, 1.5));
        assert!(was.cross(r.fwd).dot(up) < -0.3, "and to the right");
    }

    /// Off a ledge on a moon it is longer in the air than at home, and lands on its wheels; braking there takes longer too.
    #[test]
    fn a_weak_pull_lets_it_fly_and_slide() {
        let air = |b: usize| {
            let (mut w, at) = floor(b, if b == 0 { 24 } else { 20 });
            let stone = BLOCKS.id("stone");
            for x in -18..=0 {
                for y in -4..=4 {
                    for z in 0..2 {
                        w.set_block(Block { pos: at.pos + IVec3::new(x, y, z), ..at }, stone);
                    }
                }
            }
            let from = Block { pos: at.pos + IVec3::new(-8, 0, 2), ..at };
            let mut r = placed(&w, from, IVec3::X);
            let mut up = 0;
            for k in 0..500 {
                step(&w, &mut r, if k < 200 { Stick { go: 0.4, ..Default::default() } } else { Stick { brake: true, ..Default::default() } }, DT);
                up += !r.on as usize;
            }
            let u = phys::up(&w, r.pos);
            assert!(r.on && r.up.dot(u) > 0.9, "on its wheels on body {b}: {} {:?}", r.up.dot(u), w.block_at(r.pos).pos - at.pos);
            up
        };
        let (home, moon) = (air(0), air(1));
        assert!(moon > home + 10, "{moon} steps in the air there, {home} at home");
    }

    #[test]
    fn a_rack_is_told_from_a_chest() {
        assert_eq!(of_rack(rack(7)), Some(7));
        assert_eq!(of_rack(Block { body: 0, face: 0, pos: IVec3::new(7, 0, 100) }), None);
        // (a client's word: nothing but that cell)
        for b in [Block { body: 60000, ..rack(7) }, Block { face: 3, ..rack(7) }, Block { pos: rack(7).pos + IVec3::Y, ..rack(7) }] {
            assert_eq!(of_rack(b), None, "{b:?}");
        }
        assert!(w_has_nothing_there());
    }

    /// Seen on Luna, 2026-12-23: the crate never opened, as the client dropped every message that named its cell.
    #[test]
    fn a_client_takes_word_of_a_rack() {
        let w = World::new(256, 64, 7);
        let slots = |at| crate::net::ToClient::Chest { at, slots: vec![None; crate::items::CHEST_SLOTS] };
        for id in [1, 7, 100_000] {
            assert!(crate::net::fits(&w, &crate::net::ToClient::Opened { at: rack(id), by: [0.0; 3], aboard: None }) && crate::net::fits(&w, &slots(rack(id))), "rover {id}");
        }
        let none = Block { body: 60000, ..rack(7) };
        assert!(!crate::net::fits(&w, &crate::net::ToClient::Opened { at: none, by: [0.0; 3], aboard: None }) && !crate::net::fits(&w, &slots(none)));
    }

    /// Asking the world for a rack's cell is no harm.
    fn w_has_nothing_there() -> bool {
        let w = World::new(256, 64, 7);
        [7, 100_000].iter().all(|id| BLOCKS.get(w.block(rack(*id))).is_none_or(|d| d.window.is_none() && d.sign.is_none()))
    }
}
