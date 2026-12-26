//! The one sea under a moon's shell of ice (Europa's, worlds of generation `SHELL_SEA` on): open water round the whole moon, from its roof of ice down to
//! a floor of rock. The hollow of a column is worked out from its direction when somebody asks, a footprint at a time: as
//! caves its 48 million columns would fill the memory. Every reader asks `Body::col_caves`, which gives it with the caves it runs into.
//!
//! - Under broken ground (`bake::europa` CHAOS and RAFT) it is shallow, `SHELF` m, warm and full of life: a suit or a steel hull gets there.
//! - Everywhere else it is `PLAIN` m deep, with mounts standing in it: for titanium. The chasms in its floor (data/caves.toml) go past every hull but nacre.
use super::*;
use crate::liquid::U;
use crate::same::Same;

/// The floor's depth under the sea's level, m: under broken ground, and everywhere else, least and most.
pub const SHELF: [f64; 2] = [18.0, 28.0];
pub const PLAIN: [f64; 2] = [30.0, 78.0];
/// The roof is this far under the level at least, so the water stands under pressure and comes up a shaft; and the keels of ice hang this much lower at most, m.
const ROOF: f64 = 3.0;
const KEELS: f64 = 9.0;
/// The columns between two places the shelf is asked at, and how far round each looks for broken ground: [metres, how many].
const NET: i32 = 8;
const ROUND: [(f64, usize); 3] = [(14.0, 6), (28.0, 8), (44.0, 10)];
/// Footprints a half of `Feet` keeps (some 16 KB each: 64 MB at most in all).
const KEPT: usize = 1 << 11;

type Foot = (u8, i32, i32);

/// The footprints made last: once `new` is full it becomes `old`, and what is asked for of the old goes over to the new; the rest is let go.
#[derive(Default)]
struct Feet {
    new: FxMap<Foot, Arc<CaveCols>>,
    old: FxMap<Foot, Arc<CaveCols>>,
}

impl Feet {
    /// Keeps `t`; what it lets go of, to be dropped after the lock.
    fn keep(&mut self, at: Foot, t: Arc<CaveCols>) -> FxMap<Foot, Arc<CaveCols>> {
        let gone = if self.new.len() >= KEPT { std::mem::replace(&mut self.old, std::mem::take(&mut self.new)) } else { Default::default() };
        self.new.insert(at, t);
        gone
    }
}

pub(crate) struct ShellSea {
    /// The sea's level, m from the middle, and the floor's hills, its roughness and the roof's keels.
    level: f64,
    hills: FastNoiseLite,
    rough: FastNoiseLite,
    keels: FastNoiseLite,
    feet: std::sync::RwLock<Feet>,
}

/// A column's hollow layers, [lo, hi) each, sorted and apart (`Body::col_caves`).
pub enum Spans<'a> {
    Kept(&'a [(i32, i32)]),
    Made(Arc<CaveCols>, u16),
}

impl std::ops::Deref for Spans<'_> {
    type Target = [(i32, i32)];
    fn deref(&self) -> &[(i32, i32)] {
        match self {
            Spans::Kept(s) => s,
            Spans::Made(t, k) => t.get(*k),
        }
    }
}

impl std::fmt::Debug for Spans<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl ShellSea {
    /// The sea of `b`, on its map; None: no sea, or a world that has it in halls (`caves::Shape::Under`).
    pub fn of(b: &Body) -> Option<ShellSea> {
        let level = b.sea_under().filter(|_| b.gen >= SHELL_SEA)?;
        let seed = b.map()?.seed;
        let noise = |salt: i32, width: f32, octaves: i32| {
            let mut f = FastNoiseLite::with_seed(seed ^ salt);
            f.set_noise_type(Some(NoiseType::OpenSimplex2));
            f.set_fractal_type(Some(FractalType::FBm));
            f.set_fractal_octaves(Some(octaves));
            f.set_frequency(Some(1.0 / width));
            f
        };
        Some(ShellSea { level, hills: noise(0x5ea1, 260.0, 2), rough: noise(0x5ea2, 34.0, 2), keels: noise(0x5ea3, 70.0, 2), feet: Default::default() })
    }

    /// The hollow of the column whose direction is `d`, `shelf` of it (0 to 1) under broken ground.
    fn span(&self, b: &Body, d: DVec3, shelf: f64) -> (i32, i32) {
        let p = (d * b.radius).as_vec3();
        let [hill, rough, keel] = [&self.hills, &self.rough, &self.keels].map(|n| n.get_noise_3d(p.x, p.y, p.z) as f64);
        // (the noise's ends are rare: most of the floor lies between 48 and 72 m, a mount here and there)
        let mount = 26.0 * smooth(0.38, 0.62, hill);
        let plain = (60.0 - 20.0 * hill - mount + 4.0 * rough).clamp(PLAIN[0], PLAIN[1]);
        let near = (22.5 - 4.0 * hill + 2.5 * rough).clamp(SHELF[0], SHELF[1]);
        let deep = plain + (near - plain) * shelf;
        let roof = ROOF + KEELS * smooth(0.05, 0.6, keel) * (1.0 - 0.8 * shelf);
        let lo = (b.layer_of(self.level - deep).round() as i32).max(6);
        (lo, (b.layer_of(self.level - roof).floor() as i32).max(lo))
    }

    /// The layers it can hollow anywhere, [lo, hi).
    pub fn reach(&self, b: &Body) -> (i32, i32) {
        (b.layer_of(self.level - PLAIN[1]).floor() as i32, b.layer_of(self.level - ROOF).ceil() as i32)
    }
}

impl Body {
    /// How much of the ground round direction `d` is broken, 0 to 1: a shelf lies under it where that is most of it.
    fn shelf(&self, d: DVec3) -> f64 {
        let Some(b) = self.baked.as_ref() else { return 0.0 };
        let s = b.map.m as f64 / self.n as f64;
        let broken = |d: DVec3| {
            let (f, i, j) = self.locate(d);
            let (x, y) = self.map_xy(s, i, j);
            matches!(b.map.biome(f, x, y), crate::bake::europa::CHAOS | crate::bake::europa::RAFT) as usize
        };
        let e = (if d.z.abs() > 0.9 { DVec3::X } else { DVec3::Z }).cross(d).normalize();
        let n = d.cross(e);
        let mut on = broken(d);
        for (far, many) in ROUND {
            let r = far / self.radius;
            on += (0..many).map(|k| k as f64 / many as f64 * std::f64::consts::TAU).map(|a| broken((d + (e * a.cos_same() + n * a.sin_same()) * r).normalize())).sum::<usize>();
        }
        smooth(0.4, 0.75, on as f64 / (1 + ROUND[0].1 + ROUND[1].1 + ROUND[2].1) as f64)
    }

    /// Footprint `at`'s hollows, its caves and the sea they run into, made and kept.
    fn sea_foot(&self, sea: &ShellSea, at: Foot) -> Arc<CaveCols> {
        let kept = {
            let m = sea.feet.read().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = m.new.get(&at) {
                return t.clone();
            }
            m.old.get(&at).cloned()
        };
        if let Some(t) = kept {
            let gone = sea.feet.write().unwrap_or_else(|e| e.into_inner()).keep(at, t.clone());
            drop(gone);
            return t;
        }
        // (made outside the lock: two threads may both, to the same end)
        let (face, x, y) = (at.0 as usize, at.1 * CS, at.2 * CS);
        const W: usize = (CS / NET) as usize + 1;
        let mut net = [0.0; W * W];
        for (k, v) in net.iter_mut().enumerate() {
            *v = self.shelf(self.dir(face, (x + (k % W) as i32 * NET) as f64, (y + (k / W) as i32 * NET) as f64));
        }
        let spans = (0..CS * CS).map(|k| {
            let (i, j) = (k % CS, k / CS);
            let (u, v) = ((i as f64 + 0.5) / NET as f64, (j as f64 + 0.5) / NET as f64);
            let (a, b) = (u as usize, v as usize);
            let (fu, fv) = (u - a as f64, v - b as f64);
            let at = |a: usize, b: usize| net[b * W + a];
            let shelf = (at(a, b) * (1.0 - fu) + at(a + 1, b) * fu) * (1.0 - fv) + (at(a, b + 1) * (1.0 - fu) + at(a + 1, b + 1) * fu) * fv;
            sea.span(self, self.dir(face, (x + i) as f64 + 0.5, (y + j) as f64 + 0.5), shelf)
        });
        let t = Arc::new(CaveCols::with(self.cave_cols.get(&at), spans));
        let gone = sea.feet.write().unwrap_or_else(|e| e.into_inner()).keep(at, t.clone());
        drop(gone);
        t
    }

    /// The hollow layers of column (face, i, j) of a body with such a sea; past the face's edge the next face's column, so no wall stands along a seam.
    pub(super) fn sea_col(&self, sea: &ShellSea, face: u8, i: i32, j: i32) -> Spans<'static> {
        let (f, i, j) = fold(face as usize, i, j, self.n);
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        Spans::Made(self.sea_foot(sea, (f as u8, x, y)), ((i - x * CS) + (j - y * CS) * CS) as u16)
    }

    /// The one sea's level as `liquid::Ground::shell_level` has it, units.
    pub(super) fn shell_level(&self) -> Option<i64> {
        Some((self.layer_of(self.shell_sea.as_ref()?.level) * U as f64) as i64)
    }

    /// Whether the one sea in column (face, i, j) meets the gap [lo, hi) units: any of its hollows, for under a chasm's overhang there are two.
    pub(super) fn shell_meets(&self, face: u8, i: i32, j: i32, lo: i64, hi: i64) -> bool {
        // (a hollow over the level is a dry crack)
        self.shell_level().is_some_and(|level| self.col_caves(face, i, j).iter().any(|s| s.1 as i64 * U <= level && s.0 as i64 * U < hi && lo < s.1 as i64 * U))
    }

    /// Whether a cave or the sea under the ice hollows any column of level-0 footprint (x, y) of `face`.
    pub fn hollow(&self, face: u8, x: i32, y: i32) -> bool {
        self.shell_sea.is_some() || self.cave_cols.contains_key(&(face, x, y))
    }

    /// `hollow` for the frame thread: of the sea's footprints only those a worker has made already (the mesh of the ground there asks them).
    pub fn hollow_made(&self, face: u8, x: i32, y: i32) -> bool {
        let Some(sea) = &self.shell_sea else { return self.hollow(face, x, y) };
        let m = sea.feet.read().unwrap_or_else(|e| e.into_inner());
        m.new.contains_key(&(face, x, y)) || m.old.contains_key(&(face, x, y))
    }

    /// Places on the broken ground of a moon with a sea under its ice, a direction each and `APART` m from one another at least, water under every
    /// one: where the sea is nearest, a shaft of three by three as wide as a diving craft. In the map's order; empty on any other body. Worked out once,
    /// a few tenths of a second: `World::loader` asks it off the tick.
    pub fn broken_ice(&self) -> &[DVec3] {
        self.thin.get_or_init(|| self.find_broken_ice())
    }

    fn find_broken_ice(&self) -> Vec<DVec3> {
        const APART: f64 = 120.0;
        let (Some(b), Some(_)) = (self.baked.as_ref(), self.sea_under()) else { return Vec::new() };
        let m = b.map.m as usize;
        let near = (APART / self.radius).cos_same();
        let mut out: Vec<DVec3> = Vec::new();
        for (c, _) in b.map.biome.iter().enumerate().filter(|(_, k)| **k == crate::bake::europa::CHAOS) {
            let at = |x: usize| (x as f64 + 0.5) * self.n as f64 / m as f64;
            let (face, (i, j)) = (c / (m * m), self.unwarp_col(at(c % m), at(c / m % m)));
            let d = self.dir(face, i, j);
            if out.iter().all(|o| o.dot(d) < near) && self.col_m(face, i, j) > 0.85 && self.shelf(d) >= 0.95 && !self.ground_water_col(face as u8, i as i32, j as i32).is_empty() && self.sea_floor(d).is_some_and(|m| m < 1.3 * SHELF[1]) {
                out.push(d);
            }
        }
        out
    }

    /// How deep the floor of the sea under the ice lies in direction `d`, m under its level: None without such a sea.
    pub fn sea_floor(&self, d: DVec3) -> Option<f64> {
        let level = self.sea_under()?;
        let (f, i, j) = self.locate(d);
        let lo = self.col_caves(f as u8, i.floor() as i32, j.floor() as i32).iter().map(|s| self.layer_r(s.0 as f64)).find(|r| *r < level)?;
        Some(level - lo)
    }
}
