//! The shipyard's frame round its berth (ADR 0616, ADR 0659): where its arms, bays, gangways, tower, hub, braces and wings stand, which the client
//! draws, and the same painted boxes as walls and floors for whoever walks there. Boots and gloves hold to it: over or on it down is the
//! yard's floor, and one who walks into a part climbs it.
//! shortcut: only players meet it; ships, things let go and the cranes that go to and fro pass through, and no block is kept out of it.
use crate::models::Bx;
use crate::tether::{self, Hung, Tether, Yard, RULES, YARD_OFF, YARD_PORCH, YARD_WIDE};
use crate::world::{Block, World};
use glam::{DMat3, DVec3};
use std::sync::LazyLock;

/// How many metres one of the models' own is drawn, and a pixel of their paintings.
pub const BIG: f64 = 4.0;
const PX: f64 = BIG / 32.0;
/// About how far apart the arms stand, m, and how long the bay's model is.
const APART: f64 = 32.0;
pub const BAY_M: f64 = 16.0;
/// How far out an arm's knee is from the berth's middle, m, and the tower's middle.
const KNEE: f64 = 36.0;
const ASIDE: f64 = 52.0;
/// The elevator's own tower where it goes past the yard: half its width, and how far under and over the yard's floor it is solid, m.
const MAST: f64 = 1.3;
const MAST_M: f64 = 150.0;
/// Down is the yard's floor for one with a part of it this far under the feet, m.
const HOLDS: f64 = 4.0;

/// The yard's whole width, blocks: here so that its arms are held to stand outside it.
const _: () = assert!(KNEE as i32 > YARD_WIDE / 2 + 7);

/// The parts' models, by name.
const MODELS: [(&str, &str); 7] = [
    ("yard rib", include_str!("../../../data/models/yard rib.toml")),
    ("yard bay", include_str!("../../../data/models/yard bay.toml")),
    ("yard gangway", include_str!("../../../data/models/yard gangway.toml")),
    ("yard tower", include_str!("../../../data/models/yard tower.toml")),
    ("yard hub", include_str!("../../../data/models/yard hub.toml")),
    ("yard brace", include_str!("../../../data/models/yard brace.toml")),
    ("yard wing", include_str!("../../../data/models/yard wing.toml")),
];
const RIB: usize = 0;
const BAY: usize = 1;
const GANGWAY: usize = 2;
const TOWER: usize = 3;
const HUB: usize = 4;
const BRACE: usize = 5;
const WING: usize = 6;

/// A part that stands: its model's name, the middle of its model's floor, the way its own x goes, and how much longer than its model it is that way.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub model: &'static str,
    pub at: DVec3,
    pub way: DVec3,
    pub long: f64,
    k: usize,
}

/// Every part that stands still of yard `y`, whose berth is `long` m.
pub fn parts(y: &Yard, long: f64) -> Vec<Part> {
    let across = y.up.cross(y.along);
    // a model on the yard: `x` m along it and `out` m over from the berth's middle, its own x that way
    let put = |k: usize, x: f64, out: f64, way: DVec3, long: f64| Part { model: MODELS[k].0, at: y.middle + y.along * x + across * out, way, long, k };
    let from = YARD_PORCH as f64;
    let n = (long / APART).round().max(1.0);
    let mut v = Vec::new();
    for k in 0..=n as usize {
        let x = from + k as f64 * long / n;
        for way in [across, -across] {
            v.push(put(RIB, x, 0.0, way, 1.0));
            if k % 2 == 1 {
                v.push(put(GANGWAY, x, 0.0, way, 1.0));
            }
        }
    }
    let bays = n * (APART / BAY_M);
    v.extend((0..bays as usize).map(|k| put(BAY, from + (k as f64 + 0.5) * long / bays, 0.0, y.along, long / bays / BAY_M)));
    // (its walk goes to the yard)
    v.push(put(TOWER, from, ASIDE, across, 1.0));
    v.push(put(HUB, -YARD_OFF, 0.0, y.along, 1.0));
    for side in [1.0, -1.0] {
        let arm = DVec3::new(from + YARD_OFF, side * KNEE, 0.0).normalize();
        v.push(put(BRACE, -YARD_OFF, 0.0, y.along * arm.x + across * arm.y, 1.0));
        let wing = DVec3::new(-0.72, side * 0.69, 0.0).normalize();
        v.push(put(WING, -YARD_OFF, 0.0, y.along * wing.x + across * wing.y, 1.0));
    }
    v
}

/// A solid box, turned any way: its middle, its half sides as vectors and their lengths, and how far its corners are from the middle.
#[derive(Clone, Copy, Debug)]
struct Slab {
    mid: DVec3,
    axes: [DVec3; 3],
    half: [f64; 3],
    r: f64,
}

/// The painted boxes of each model, in metres from the middle of its floor.
static SLABS: LazyLock<Vec<Vec<Slab>>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        part: Vec<Painted>,
    }
    #[derive(serde::Deserialize)]
    struct Painted {
        #[serde(default)]
        boxes: Vec<Bx>,
    }
    let slab = |b: &Bx| {
        let size = b.size.map(|v| v as f64 * PX);
        let mid = DVec3::from(b.at.map(f64::from)) * PX + DVec3::from(size) * 0.5 - DVec3::new(BIG * 0.5, 0.0, BIG * 0.5);
        let [x, y, z] = b.turn.map(|d| (d as f64).to_radians());
        let turn = crate::same::turn(DVec3::Z, z) * crate::same::turn(DVec3::Y, y) * crate::same::turn(DVec3::X, x);
        Slab { mid, axes: [DVec3::X, DVec3::Y, DVec3::Z].map(|a| turn * a), half: size.map(|s| (s * 0.5).max(0.01)), r: 0.0 }
    };
    MODELS.iter().map(|(name, text)| toml::from_str::<File>(text).unwrap_or_else(|e| panic!("data/models/{name}.toml: {e}")).part.iter().flat_map(|p| p.boxes.iter().map(slab)).collect()).collect()
});

impl Slab {
    /// Placed by `m`, whose first side may be longer than 1 (a bay's, along its own boxes' length or level across it).
    fn placed(&self, at: DVec3, m: DMat3) -> Slab {
        let mut s = Slab { mid: at + m * self.mid, ..*self };
        for k in 0..3 {
            let a = m * self.axes[k];
            s.half[k] = self.half[k] * a.length();
            s.axes[k] = a.normalize();
        }
        s.r = DVec3::from(s.half).length();
        s
    }

    /// Whether a player's box, its middle at `p`, half `h` high along `up` and half `w` wide, overlaps it (separating axes; shortcut: not those between two
    /// edges, so it is at most a hand too wide at a turned one's corner).
    fn meets(&self, p: DVec3, up: DVec3, sides: [DVec3; 2], w: f64, h: f64) -> bool {
        let d = p - self.mid;
        let mine = |n: DVec3| w * (n.dot(sides[0]).abs() + n.dot(sides[1]).abs()) + h * n.dot(up).abs();
        let its = |n: DVec3| (0..3).map(|k| self.half[k] * n.dot(self.axes[k]).abs()).sum::<f64>();
        (0..3).all(|k| d.dot(self.axes[k]).abs() < self.half[k] + mine(self.axes[k])) && d.dot(up).abs() < h + its(up) && sides.iter().all(|s| d.dot(*s).abs() < w + its(*s))
    }
}

/// One yard's: which it is, its up, the ball all of it is in, and its parts' boxes, each part with its own ball.
#[derive(Clone, Debug)]
struct Frame {
    of: (Block, i32),
    /// A point in its porch's plates: the body that has it is the yard, every other a ship.
    porch: DVec3,
    up: DVec3,
    ball: (DVec3, f64),
    parts: Vec<((DVec3, f64), Vec<Slab>)>,
}

/// The ball round `slabs`.
fn ball(slabs: &[Slab]) -> (DVec3, f64) {
    let reach = |s: &Slab| (0..3).fold(DVec3::ZERO, |v, k| v + (s.axes[k] * s.half[k]).abs());
    let (lo, hi) = slabs.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), s| (a.min(s.mid - reach(s)), b.max(s.mid + reach(s))));
    let mid = (lo + hi) * 0.5;
    (mid, slabs.iter().map(|s| s.mid.distance(mid) + s.r).fold(0.0, f64::max))
}

fn porch(y: &Yard) -> DVec3 {
    y.middle + y.along * (YARD_PORCH as f64 * 0.5) - y.up * 0.5
}

impl Frame {
    fn new(of: (Block, i32), y: &Yard) -> Frame {
        let mut all: Vec<Vec<Slab>> = parts(y, of.1 as f64).iter().map(|p| {
            // (the model's z as the client draws it: x by up)
            let m = DMat3::from_cols(p.way * p.long, y.up, p.way.cross(y.up));
            SLABS[p.k].iter().map(|s| s.placed(p.at, m)).collect()
        }).collect();
        let mast = Slab { mid: DVec3::ZERO, axes: [DVec3::X, DVec3::Y, DVec3::Z], half: [MAST, MAST_M, MAST], r: 0.0 };
        all.push(vec![mast.placed(y.middle - y.along * YARD_OFF, DMat3::from_cols(y.along, y.up, y.along.cross(y.up)))]);
        let parts: Vec<_> = all.into_iter().map(|s| (ball(&s), s)).collect();
        // (the tall thin tower apart, the ball is the yard's)
        let far = parts.iter().map(|p| p.0 .0.distance(y.middle) + p.0 .1).fold(0.0, f64::max);
        Frame { of, porch: porch(y), up: y.up, ball: (y.middle, far), parts }
    }
}

/// The frames of all yards that hang: the server's from its elevators, a client's as `ToClient::Tethers` tells them.
#[derive(Clone, Debug, Default)]
pub struct Frames(Vec<Frame>);

impl Frames {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a box `w` wide whose floor's middle is at `pos` and that goes `high` m up from there meets a part, and that yard's up.
    fn met(&self, pos: DVec3, w: f64, high: f64) -> Option<DVec3> {
        self.0.iter().filter(|f| f.ball.0.distance_squared(pos) < (f.ball.1 + high + w) * (f.ball.1 + high + w)).find(|f| {
            let (h, w) = (high * 0.5, w * 0.5);
            let (mid, r) = (pos + f.up * h, h + w * 1.5);
            let a = f.up.any_orthonormal_vector();
            let sides = [a, f.up.cross(a)];
            let near = |b: DVec3, br: f64| b.distance_squared(mid) < (br + r) * (br + r);
            f.parts.iter().filter(|p| near(p.0 .0, p.0 .1)).any(|p| p.1.iter().any(|s| near(s.mid, s.r) && s.meets(mid, f.up, sides, w, h)))
        }).map(|f| f.up)
    }

    /// Whether a player with its feet at `pos` is in a part.
    pub fn hits(&self, pos: DVec3) -> bool {
        // (a hair in on every side: what stands on it is not in it)
        !self.0.is_empty() && self.met(pos, crate::phys::WIDTH - 2e-3, crate::phys::HEIGHT).is_some()
    }

    /// The up of the yard whose frame is under the feet at `pos`, or beside whoever is there: its floor is down.
    pub fn holds(&self, pos: DVec3) -> Option<DVec3> {
        if self.0.is_empty() {
            return None;
        }
        // (and a hand over the head: whoever goes back under an edge to get round it)
        self.met(pos, crate::phys::WIDTH + 0.6, crate::phys::HEIGHT + 0.25).or_else(|| self.0.iter().find_map(|f| self.met(pos - f.up * HOLDS, crate::phys::WIDTH, HOLDS)))
    }

    /// Whether one at `pos` who looks along `fwd` (level) has a part before the hands or over the head to climb by.
    pub fn climbs(&self, pos: DVec3, fwd: DVec3, up: DVec3) -> bool {
        !self.0.is_empty() && (self.hits(pos + fwd * 0.2) || self.hits(pos + fwd * 0.2 + up * 0.2))
    }
}

impl World {
    /// Whether a player with its feet at `pos` is in a yard's frame. One aboard a ship never is: the ship passes through the frame and takes them along.
    pub fn in_frame(&self, pos: DVec3) -> bool {
        self.frames.hits(pos) && !self.on_ship(pos)
    }

    /// Whether `pos` is aboard a body that is no yard.
    pub fn on_ship(&self, pos: DVec3) -> bool {
        self.rigid.deck(pos).is_some_and(|b| !self.is_yard(b))
    }

    /// Whether `b` is the body of a yard that hangs in its frame.
    pub fn is_yard(&self, b: &crate::rigid::Rigid) -> bool {
        self.frames.0.iter().any(|f| { let l = b.to_local(f.porch); l.cmpge(DVec3::ZERO).all() && l.cmplt(b.dims.as_dvec3()).all() })
    }

    /// The yards that hang now: only what changed is made anew.
    pub fn set_frames(&mut self, hung: &[Hung]) {
        let now: Vec<(Block, i32)> = hung.iter().filter(|h| h.fits() && (h.at.body as usize) < self.bodies.len()).map(|h| (h.at, RULES.stages[h.stage as usize - 1].yard)).collect();
        let frames = now.into_iter().filter_map(|of| {
            let t = Tether::of(self, of.0.body as usize).ok()?;
            let y = tether::yard(self, of.0, t.balance);
            // (its place too: an anchor taken apart hangs its yard elsewhere)
            let same = self.frames.0.iter().find(|f| f.of == of && f.porch.distance_squared(porch(&y)) < 1e-6);
            Some(same.cloned().unwrap_or_else(|| Frame::new(of, &y)))
        }).collect();
        self.frames = Frames(frames);
    }
}
