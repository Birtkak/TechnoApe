//! Caves by rock (W4, ADR 0063; `docs/design/worldgen.md`, "Caves follow rock"): water-cut systems that
//! wander along the water table through limestone and come out where a valley cuts down to it, and lava tubes
//! a few metres under rift basalt; from generation 3 the karst of `data/caves.toml` in their place
//! (0161-karst-caves). Made from the map and the seed when a planet loads, on the server and every
//! client alike, as balls of air (`world::Cave`) that the readers ask through `Body::col_caves`.
use crate::same::Same;
use crate::rock::{Caves, Rock, ROCKS};
use crate::world::{Body, Reach, Cave, FxMap, SEA_DEPTH};
use glam::DVec3;
use serde::Deserialize;

use std::sync::LazyLock;

mod hollows;

/// Candidate start every this many columns in each direction: some three limestone systems a square kilometre of basin.
const SPACING: i32 = 384;
/// Caves keep this far from a face's seam (a ball is cut there, `col_caves`), columns. Nothing keeps off the spawn (the developer,
/// 2026-12-18: every cave is random).
const SEAM: f64 = 12.0;
/// Balls on ground lower than this over sea are not made: no cave opens under the sea (`Solid::generated`).
const DRY: f64 = 3.0;
/// A kind's cave shorter than this many balls is not made.
const MIN_RUN: usize = 40;
/// A sea cave's (`sea_cave`), metres.
const SEA_RUN: usize = 8;

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How a kind runs (`data/caves.toml`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Tube,
    Fissure,
    Karst,
    Sea,
    /// A hillside cave (ADR 0237): a level passage into the foot of a steep face inland.
    Hill,
    /// A joint cave (ADR 0460): a walk-in ramp from open ground down to a winding passage with chambers.
    Joint,
    /// The halls of a sea under ice (`bake::crusts::sea_under`): wide, all at one depth, running into each other, full.
    Under,
    /// A trench under those halls: a drop out of the floor of one, at its foot two ledges, and past them a chasm.
    Abyss,
    /// The other worlds' (`hollows`): a wide lava tube with fallen stretches, a crack in ice or rock, halls in a row, a net of passages.
    Flow,
    Crack,
    Vault,
    Maze,
}

impl Shape {
    /// Whether it is one of `hollows`'.
    fn drawn(self) -> bool {
        matches!(self, Shape::Flow | Shape::Crack | Shape::Vault | Shape::Maze)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKind {
    name: String,
    shape: Shape,
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    provinces: Vec<String>,
    #[serde(default)]
    bodies: Vec<String>,
    depth: [f64; 2],
    spacing: i32,
    chance: f64,
    width: [f64; 2],
    height: [f64; 2],
    length: [f64; 2],
    generations: Option<[u8; 2]>,
    skylight: Option<f64>,
    trench: Option<f64>,
    branch: Option<f64>,
    slope: Option<f64>,
    open: Option<f64>,
    hall: Option<[f64; 2]>,
    hall_height: Option<[f64; 2]>,
    sinkhole: Option<[f64; 2]>,
    shaft: Option<[f64; 2]>,
    lake: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KindsFile {
    kind: Vec<RawKind>,
}

/// A cave kind (a row of `data/caves.toml`): the rocks (block ids) and provinces it is cut in, its depth window
/// under the ground, how many, and its shape's numbers, metres. A tube's fields are 0 on a fissure, `open` on a tube.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub name: String,
    pub shape: Shape,
    pub hosts: Vec<u16>,
    pub provinces: Vec<u8>,
    pub depth: [f64; 2],
    pub spacing: i32,
    pub chance: f64,
    pub width: [f64; 2],
    pub height: [f64; 2],
    pub length: [f64; 2],
    /// The worlds' generations it is made in (`Body::gen`), [least, most].
    pub generations: [u8; 2],
    pub skylight: f64,
    pub trench: f64,
    pub branch: f64,
    pub slope: f64,
    pub open: f64,
    /// A karst's: its halls' width and height, its sinkholes' bowl width and its shafts' width, [least, most]
    /// metres (0 on the other shapes).
    pub hall: [f64; 2],
    pub hall_height: [f64; 2],
    pub sinkhole: [f64; 2],
    pub shaft: [f64; 2],
    /// The share of level-0 footprints over it that look for a place for a lake (`world::pools`).
    pub lake: f64,
    /// The `data/bodies.toml` rows it is made on: the one its provinces are of (`rock::Province::body`), or those it names itself.
    pub bodies: Vec<usize>,
}

impl Kind {
    /// Whether it is cut anywhere on its bodies, whatever the rock.
    fn whole(&self) -> bool {
        self.provinces.is_empty()
    }
}

pub struct Kinds {
    pub kinds: Vec<Kind>,
}

impl Kinds {
    /// Reads and checks the file.
    pub fn parse(text: &str) -> Result<Kinds, String> {
        let f: KindsFile = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut kinds = Vec::new();
        for k in f.kind {
            let name = &k.name;
            // a host is a rock some province of data/rocks.toml is made of
            let mut hosts = Vec::new();
            for h in &k.hosts {
                let id = ROCKS.provinces.iter().flat_map(|p| &p.layers).map(|l| l.0).find(|&b| crate::blocks::BLOCKS.get(b).is_some_and(|d| &d.name == h)).ok_or(format!("kind '{name}': no rock '{h}' in data/rocks.toml"))?;
                hosts.push(id);
            }
            let mut provinces = Vec::new();
            for p in &k.provinces {
                provinces.push(crate::bake::rock::NAMES.iter().position(|n| n == p).ok_or(format!("kind '{name}': no province '{p}' (data/rocks.toml)"))? as u8);
            }
            let whole = !k.bodies.is_empty();
            if whole && !(k.shape.drawn() && hosts.is_empty() && provinces.is_empty()) {
                return Err(format!("kind '{name}': only a flow, crack, vault or maze names bodies, and then no hosts and no provinces"));
            }
            if !whole && (hosts.is_empty() || provinces.is_empty()) {
                return Err(format!("kind '{name}': at least one host and one province"));
            }
            let mut bodies = Vec::new();
            for b in &k.bodies {
                bodies.push(crate::bodies::BODIES.iter().position(|r| &r.name == b).ok_or(format!("kind '{name}': no body '{b}' (data/bodies.toml)"))?);
            }
            if let Some(&p) = provinces.first() {
                let body = ROCKS.provinces[p as usize].body;
                if provinces.iter().any(|&p| ROCKS.provinces[p as usize].body != body) {
                    return Err(format!("kind '{name}': its provinces are one body's"));
                }
                bodies.push(body);
            }
            let range = |what: &str, v: [f64; 2], lo: f64, hi: f64| if lo <= v[0] && v[0] <= v[1] && v[1] <= hi { Ok(()) } else { Err(format!("kind '{name}': {what} {v:?}: least <= most, within {lo}..{hi}")) };
            range("depth", k.depth, 0.0, crate::world::DEEP)?;
            range("width", k.width, 0.5, if k.shape == Shape::Abyss { 130.0 } else if k.shape == Shape::Under { 60.0 } else if k.shape == Shape::Flow { 32.0 } else { 20.0 })?;
            range("height", k.height, 1.0, k.depth[1] - k.depth[0])?;
            // a cave of fewer than MIN_RUN balls is not made: a tube's are a metre apart, a fissure's half a metre
            let least = match k.shape {
                Shape::Tube => MIN_RUN as f64,
                Shape::Sea | Shape::Hill => SEA_RUN as f64,
                _ => MIN_RUN as f64 * 0.5,
            };
            range(&format!("length (at least {least} m)"), k.length, least, 5000.0)?;
            if !(24..=4096).contains(&k.spacing) || !(0.0..=1.0).contains(&k.chance) {
                return Err(format!("kind '{name}': spacing 24..4096 columns, chance 0..1"));
            }
            let tube = [k.skylight, k.trench, k.branch, k.slope];
            let karst = [k.hall, k.hall_height, k.sinkhole, k.shaft];
            if k.shape != Shape::Karst && !k.shape.drawn() && karst.iter().any(|v| v.is_some()) {
                return Err(format!("kind '{name}': hall, hall_height, sinkhole and shaft are only a karst's"));
            }
            let (mut hall, mut hall_height, mut sinkhole, mut shaft) = ([0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]);
            let (skylight, trench, branch, slope, open) = match k.shape {
                Shape::Tube => {
                    let [Some(s), Some(t), Some(b), Some(l)] = tube else { return Err(format!("kind '{name}': a tube has skylight, trench, branch and slope")) };
                    if k.open.is_some() || !(20.0..=2000.0).contains(&s) || !(0.0..=1.0).contains(&t) || !(0.0..=5.0).contains(&b) || !(0.0..=0.5).contains(&l) {
                        return Err(format!("kind '{name}': no open on a tube; skylight 20..2000 m, trench 0..1, branch 0..5 a 100 m, slope 0..0.5"));
                    }
                    (s, t, b, l, 0.0)
                }
                Shape::Fissure => {
                    if tube.iter().any(|v| v.is_some()) {
                        return Err(format!("kind '{name}': skylight, trench, branch and slope are only a tube's"));
                    }
                    let o = k.open.ok_or(format!("kind '{name}': a fissure has open"))?;
                    if !(0.0..=1.0).contains(&o) || k.width[1] > 2.0 {
                        return Err(format!("kind '{name}': open 0..1, a fissure at most 2 m wide"));
                    }
                    (0.0, 0.0, 0.0, 0.0, o)
                }
                Shape::Karst => {
                    let ([Some(s), None, Some(b), None], [Some(h), Some(hh), Some(sk), Some(sh)], None) = (tube, karst, k.open) else {
                        return Err(format!("kind '{name}': a karst has skylight (metres between sinkholes), branch, hall, hall_height, sinkhole and shaft, and no trench, slope or open"));
                    };
                    if !(20.0..=2000.0).contains(&s) || !(0.0..=5.0).contains(&b) {
                        return Err(format!("kind '{name}': skylight 20..2000 m, branch 0..5 a 100 m"));
                    }
                    range("hall", h, 6.0, 40.0)?;
                    range("hall_height", hh, 3.0, 20.0)?;
                    range("sinkhole", sk, 8.0, 40.0)?;
                    range("shaft", sh, 2.0, 8.0)?;
                    (hall, hall_height, sinkhole, shaft) = (h, hh, sk, sh);
                    (s, 0.0, b, 0.0, 0.0)
                }
                Shape::Flow | Shape::Crack | Shape::Vault | Shape::Maze => {
                    let halls = k.shape != Shape::Flow;
                    if k.trench.is_some() || k.branch.is_some() || k.sinkhole.is_some() || k.slope.is_some() != (k.shape == Shape::Maze) || k.hall.is_some() != halls || k.hall_height.is_some() != halls || k.open.is_some() != halls || k.shaft.is_some() != matches!(k.shape, Shape::Vault | Shape::Maze) || k.skylight.is_some() != (k.shape != Shape::Vault) {
                        return Err(format!("kind '{name}': a flow has skylight; a crack skylight, open, hall and hall_height; a vault open, hall, hall_height and shaft; a maze all these and slope"));
                    }
                    let (s, l, o) = (k.skylight.unwrap_or(0.0), k.slope.unwrap_or(0.0), k.open.unwrap_or(0.0));
                    if k.skylight.is_some() && !(8.0..=2000.0).contains(&s) || !(0.0..=8.0).contains(&l) || !(0.0..=1.0).contains(&o) {
                        return Err(format!("kind '{name}': skylight 8..2000 m, slope 0..8 m, open 0..1"));
                    }
                    if halls {
                        range("hall", k.hall.unwrap(), 4.0, 50.0)?;
                        range("hall_height", k.hall_height.unwrap(), 3.0, 30.0)?;
                    }
                    if let Some(v) = k.shaft {
                        range("shaft", v, 2.0, 20.0)?;
                    }
                    (hall, hall_height, shaft) = (k.hall.unwrap_or_default(), k.hall_height.unwrap_or_default(), k.shaft.unwrap_or_default());
                    (s, 0.0, 0.0, l, o)
                }
                Shape::Sea | Shape::Hill | Shape::Joint | Shape::Under | Shape::Abyss => {
                    if tube.iter().any(|v| v.is_some()) || k.open.is_some() {
                        let what = match k.shape {
                            Shape::Sea => "a sea cave",
                            Shape::Joint => "a joint cave",
                            Shape::Under => "a sea under ice",
                            Shape::Abyss => "a trench",
                            _ => "a hillside cave",
                        };
                        return Err(format!("kind '{name}': {what} has no skylight, trench, branch, slope or open"));
                    }
                    (0.0, 0.0, 0.0, 0.0, 0.0)
                }
            };
            let generations = k.generations.unwrap_or([1, u8::MAX]);
            if generations[0] < 1 || generations[0] > generations[1] {
                return Err(format!("kind '{name}': generations {generations:?}: least 1 or more, least <= most"));
            }
            let lake = k.lake.unwrap_or(0.0);
            if !(0.0..=1.0).contains(&lake) {
                return Err(format!("kind '{name}': lake 0..1"));
            }
            kinds.push(Kind { name: k.name, shape: k.shape, hosts, provinces, depth: k.depth, spacing: k.spacing, chance: k.chance, width: k.width, height: k.height, length: k.length, generations, skylight, trench, branch, slope, open, hall, hall_height, sinkhole, shaft, lake, bodies });
        }
        // (`Cave::kind` is a byte, its last a plain ball's)
        if kinds.len() > Cave::BALL as usize {
            return Err(format!("{} kinds: at most {}", kinds.len(), Cave::BALL));
        }
        Ok(Kinds { kinds })
    }
}

pub static CAVES: LazyLock<Kinds> = LazyLock::new(|| Kinds::parse(include_str!("../../../data/caves.toml")).unwrap_or_else(|e| panic!("data/caves.toml: {e}")));

/// One cave as made: its axis (column i, column j, floor radius for a tube, middle's for a fissure), stretches open to
/// the sky (index ranges: skylight, trench, open slot), and its balls, which `make` puts in the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
    pub kind: u8,
    pub face: u8,
    pub axis: Vec<DVec3>,
    pub openings: Vec<(usize, usize)>,
    pub balls: Vec<Cave>,
    /// A karst's halls: indices into `balls`.
    pub halls: Vec<usize>,
    /// Its hillside mouths (generation 18, `mouths`): each the point (i, j, floor radius) where its side passage
    /// comes out of the ground, and that side passage's balls (indices into `balls`).
    pub mouths: Vec<(DVec3, std::ops::Range<usize>)>,
}

/// The caves of `data/caves.toml`'s kinds on a planet with the mantle, in a fixed order: kind, face, start.
pub fn systems(b: &Body, seed: u64) -> Vec<System> {
    systems_of(b, seed, &CAVES.kinds)
}

/// `systems` of these kinds.
pub fn systems_of(b: &Body, seed: u64, kinds: &[Kind]) -> Vec<System> {
    if !cavernous(b) {
        return Vec::new();
    }
    use rayon::prelude::*;
    // each kind's faces walked side by side: a face's walk reads only its own probe and systems (a system's number
    // in `axes` and a fork's parent are its place in the list, compared only with its own face's), so their lists
    // one after the other, kind by kind, are the one walk's, to the bit (`systems_of_slow`, the test's reference)
    let walks: Vec<(usize, u8)> = kinds.iter().enumerate().filter(|(_, kind)| walked(b, kind)).flat_map(|(k, _)| (0..6u8).map(move |f| (k, f))).collect();
    // Hillside and sea-cave starts, most of the work, are asked by bands of rows first; neighbours only end passages
    // sooner (`crowds`), so starts making none there make none; the face's walk then asks only the rest.
    let split = |k: usize| matches!(kinds[k].shape, Shape::Hill | Shape::Sea);
    let rows = |k: usize| b.n / kinds[k].spacing;
    // (walk, its band's first row; None: the whole walk) the whole walks, the longest pieces, before the bands
    let mut jobs: Vec<(usize, Option<i32>)> = (0..walks.len()).filter(|&w| !split(walks[w].0)).map(|w| (w, None)).collect();
    jobs.sort_by_key(|&(w, _)| kinds[walks[w].0].spacing);
    jobs.extend((0..walks.len()).filter(|&w| split(walks[w].0)).flat_map(|w| (0..rows(walks[w].0)).step_by(BAND_ROWS as usize).map(move |r| (w, Some(r)))));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    // (the walks run on the pool, which cannot see this thread's sink: they take it and the bar's window here)
    let sink = crate::bake::sink();
    let (wa, wb) = crate::bake::window_now();
    let total = jobs.len().max(1) as f32;
    let laps = std::env::var_os("WORLD_LAPS").is_some();
    let bounds = start_bounds(b, kinds);
    let lists: Vec<std::sync::Mutex<Vec<System>>> = walks.iter().map(|_| Default::default()).collect();
    let starts: Vec<std::sync::Mutex<Vec<(i32, i32)>>> = walks.iter().map(|_| Default::default()).collect();
    (0..rayon::current_num_threads().min(jobs.len())).into_par_iter().for_each(|_| loop {
        let Some(&(w, band)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { break };
        let (k, face) = walks[w];
        let t = std::time::Instant::now();
        if let Some(r) = band {
            let mut probe = Probe::new(b, face, bounds.as_ref(), false);
            let (mut found, mut made) = (Vec::new(), Vec::new());
            for cy in r..(r + BAND_ROWS).min(rows(k)) {
                for cx in 0..rows(k) {
                    walk_start(&mut probe, seed, k, &kinds[k], cx, cy, &mut made);
                    if !made.is_empty() {
                        found.push((cy, cx));
                        made.clear();
                        probe.forget(0);
                    }
                }
            }
            starts[w].lock().unwrap().extend(found);
        } else {
            walk_face(b, seed, k, &kinds[k], face, bounds.as_ref(), false, &mut lists[w].lock().unwrap());
            if laps {
                eprintln!("[world]   the caves' walk {} face {face}: {:.2} s", kinds[k].name, t.elapsed().as_secs_f64());
            }
        }
        // the load's bar: the walks are most of a body's work, so it moves as each one ends
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if let Some(p) = &sink {
            let f = 0.05 + 0.9 * n as f32 / total;
            p.set("the caves", wa + (wb - wa) * f);
        }
    });
    starts.into_par_iter().enumerate().filter(|&(w, _)| split(walks[w].0)).for_each(|(w, s)| {
        let ((k, face), mut s) = (walks[w], s.into_inner().unwrap());
        s.sort_unstable();
        let mut probe = Probe::new(b, face, bounds.as_ref(), false);
        let mut out = lists[w].lock().unwrap();
        s.into_iter().for_each(|(cy, cx)| walk_start(&mut probe, seed, k, &kinds[k], cx, cy, &mut out));
    });
    apart(lists.into_iter().flat_map(|l| l.into_inner().unwrap()).collect(), kinds)
}

/// The ground's bounds for `Probe::refuses`, where a kind that asks them is walked.
fn start_bounds(b: &Body, kinds: &[Kind]) -> Option<Reach> {
    let asked = kinds.iter().any(|k| matches!(k.shape, Shape::Hill | Shape::Sea) && walked(b, k));
    asked.then(|| b.reach(HILL_REACH.max(SEA_REACH) as f64, STEEP as f64)).flatten()
}

/// `systems_of` as it was walked before, one face after the other into one list.
#[cfg(test)]
pub(crate) fn systems_of_slow(b: &Body, seed: u64, kinds: &[Kind]) -> Vec<System> {
    if !cavernous(b) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (k, kind) in kinds.iter().enumerate().filter(|(_, kind)| walked(b, kind)) {
        for face in 0..6u8 {
            walk_face(b, seed, k, kind, face, None, true, &mut out);
        }
    }
    apart(out, kinds)
}

/// Whether a body can have caves at all: it has rock by province, or a kind names it.
pub fn cavernous(b: &Body) -> bool {
    b.rock_field() || CAVES.kinds.iter().any(|k| k.whole() && walked(b, k))
}

/// Whether a kind is made on this body: (a kind's index seeds it: a row made in other generations keeps its place
/// in the file); each kind on its own body, and a karst, cut down to the water table, only where there is water (a sea).
pub fn walked(b: &Body, kind: &Kind) -> bool {
    let here = if kind.whole() { b.map().is_some() && kind.bodies.iter().any(|&r| crate::bodies::BODIES[r].name == b.name) } else { b.rock_field() && kind.bodies[0] == b.rock_body() };
    (kind.generations[0]..=kind.generations[1]).contains(&b.gen) && here && !(matches!(kind.shape, Shape::Karst | Shape::Sea) && b.sea.is_none())
}

/// Kind k's systems on one face, after `out`'s; `slow` checks a ball as before (`Probe::fits_slow`, the tests').
#[allow(clippy::too_many_arguments)]
fn walk_face(b: &Body, seed: u64, k: usize, kind: &Kind, face: u8, bounds: Option<&Reach>, slow: bool, out: &mut Vec<System>) {
    let mut probe = Probe::new(b, face, bounds, slow);
    if kind.shape.drawn() {
        probe.vents = vents_on(b, face);
    }
    for cy in 0..b.n / kind.spacing {
        for cx in 0..b.n / kind.spacing {
            walk_start(&mut probe, seed, k, kind, cx, cy, out);
        }
    }
}

/// Rows of starts a band of `systems_of` holds.
const BAND_ROWS: i32 = 8;

/// The walk from one start, the one of its kind's square (cx, cy) on the probe's face.
fn walk_start(probe: &mut Probe, seed: u64, k: usize, kind: &Kind, cx: i32, cy: i32, out: &mut Vec<System>) {
    let (face, s) = (probe.face, kind.spacing);
    // (the first sixteen kinds are told apart by the top four bits; the later ones by a number of their own too)
    let more = (k as u64 >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut rng = Rng(seed ^ more ^ 0xca5e_4b1d ^ (k as u64) << 60 ^ (face as u64) << 52 ^ (cx as u64) << 26 ^ cy as u64);
    let (i, j) = ((cx * s) as f64 + rng.f() * s as f64, (cy * s) as f64 + rng.f() * s as f64);
    if rng.f() >= kind.chance || probe.off(i, j, 0.0) || probe.refuses(kind.shape, i, j, kind.height[0]) {
        return;
    }
    // (a tube and a karst start in their provinces; a fissure looks for a border first, a joint cave for high ground)
    if !matches!(kind.shape, Shape::Fissure | Shape::Joint) && !kind.whole() && !kind.provinces.contains(&probe.rock(i as i32, j as i32).province) {
        return;
    }
    match kind.shape {
        Shape::Tube => round_tube(probe, kind, k as u8, &mut rng, i, j, None, 2, out),
        Shape::Fissure => fissure(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Karst => karst(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Sea => sea_cave(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Hill => hill_cave(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Joint => joint_cave(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Under => sea_under(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Abyss => abyss(probe, kind, k as u8, &mut rng, i, j, out),
        Shape::Flow | Shape::Crack | Shape::Vault | Shape::Maze => hollows::make(probe, kind, k as u8, &mut rng, i, j, out),
    }
    // a column's rock and ground are asked again only near the next start
    if probe.cols.len() > 1 << 16 {
        probe.cols.clear();
        probe.tables.clear();
    }
}

/// What a walk has asked of a column so far: each part is made when it is first asked.
#[derive(Clone, Copy, Default)]
struct Col {
    rock: Option<Rock>,
    ground: Option<f64>,
    wet: Option<bool>,
}

/// A face's columns as a kind's walk asks them: rock and ground, kept while it walks.
struct Probe<'a> {
    b: &'a Body,
    face: u8,
    cols: FxMap<(i32, i32), Col>,
    /// What the ground may do near a start (`refuses`); None where the body has no such bounds, or in the tests' walk.
    bounds: Option<&'a Reach>,
    /// The round tubes made on the face so far (generation 2): their axes' points (i, j, radius, the system's
    /// index in the output) by `AXES` x `AXES` columns, which a later tube keeps off (`crowds`).
    axes: FxMap<(i32, i32), Vec<(f64, f64, f64, usize)>>,
    /// The largest radius in `axes`: how far `crowds` must look.
    widest: f64,
    /// The water table's radius under a column's middle (`water_table`), as a karst asks it.
    tables: FxMap<(i32, i32), f64>,
    /// The next karst passage's number in `axes`, and the highest kept there.
    next: usize,
    kept: Option<usize>,
    /// The radius of the lakes that lie in all of the ground under one level (`bake::crusts::lakes`), and the face's vents (`vents_on`):
    /// asked by `hollows` alone.
    shore: Option<f64>,
    vents: Vec<(f64, f64, f64)>,
    /// The columns the walk has dug so far, floor and roof layer: `hollows` keeps a later system off an earlier one's.
    dug: FxMap<(i32, i32), (i32, i32)>,
    /// Check a ball cell by cell as before (`fits_slow`): the tests' reference walk.
    slow: bool,
}

/// Where on `face` a geyser or a volcano of the body breaks out, in columns, and how far round it nothing is dug: a volcano's
/// foot holds its own hollows alone (`Body::with_map` drops any other).
fn vents_on(b: &Body, face: u8) -> Vec<(f64, f64, f64)> {
    let Some(map) = b.map() else { return Vec::new() };
    let all = crate::geysers::of_map(map).into_iter().map(|j| j.mouth).chain(crate::vents::of(map, b.gen).into_iter().map(|v| v.dir));
    let feet = b.craters().iter().filter(|c| c.face == face).map(|c| (c.at.0, c.at.1, hollows::VENT.max(c.v.radius as f64 + 4.0)));
    all.map(|d| b.locate(d)).filter(|q| q.0 == face as usize).map(|q| (q.1, q.2, hollows::VENT)).chain(feet).collect()
}

/// The cells of `Probe::axes`, columns.
const AXES: f64 = 8.0;
/// Rock left between two round tubes' walls at least, metres: a tube that comes nearer another ends.
const WALL: f64 = 3.0;
/// A branch is let near the tube it leaves for its first this many metres.
const FORK: usize = 25;
/// A round tube follows the flank: the ground's slope read this many columns either side (a gully's is not).
const FLANK: f64 = 16.0;
/// A round tube looks for water this far ahead, metres.
const AHEAD: f64 = 10.0;

/// Hillside mouths (generation 18, ADR 0223): a passage opens where the ground beside it (or ahead of an end) falls
/// under its floor plus `MOUTH_OPEN` of its height within `MOUTH_REACH` metres, no more than `MOUTH_DROP` under its
/// floor, on a steep face (`MOUTH_LIP` back toward the passage, where the ground stands a block over its roof);
/// stations `MOUTH_EVERY` metres apart, mouths `MOUTH_APART` apart, at most `MOUTHS` a passage.
const MOUTH_REACH: usize = 40;
const MOUTH_EVERY: usize = 10;
const MOUTH_APART: usize = 60;
const MOUTHS: usize = 2;
const MOUTH_OPEN: f64 = 0.5;
const MOUTH_LIP: f64 = 4.0;
pub(crate) const MOUTH_DROP: f64 = 3.0;

/// Soil band's thickness at level 0, metres: `generated_under` and `generate` lay the biome's ground there, not rock.
const BAND: f64 = 4.0;

impl<'a> Probe<'a> {
    fn new(b: &'a Body, face: u8, bounds: Option<&'a Reach>, slow: bool) -> Probe<'a> {
        Probe { b, face, cols: FxMap::default(), bounds, axes: FxMap::default(), widest: 0.0, tables: FxMap::default(), next: 0, kept: None, shore: b.map().and_then(|m| crate::bake::crusts::lakes(m.version)).map(|l| b.radius + l.1), vents: Vec::new(), dug: FxMap::default(), slow }
    }
    /// Column (i, j)'s rock, ground radius, and whether generated water stands over its ground.
    fn col(&mut self, i: i32, j: i32) -> (Rock, f64, bool) {
        (self.rock(i, j), self.ground(i, j), self.flooded(i, j))
    }
    fn rock(&mut self, i: i32, j: i32) -> Rock {
        let (b, f) = (self.b, self.face);
        // (`Body::col_rock` without its look at the tiles made, which every walk's thread would wait for)
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        *self.cols.entry((i, j)).or_default().rock.get_or_insert_with(|| b.rock_at(f as usize, x, y, b.dir(f as usize, x, y)))
    }
    fn ground(&mut self, i: i32, j: i32) -> f64 {
        let (b, f, o) = (self.b, self.face as usize, self.bounds);
        *self.cols.entry((i, j)).or_default().ground.get_or_insert_with(|| b.ground_by(o, f, i as f64 + 0.5, j as f64 + 0.5))
    }
    /// Whether generated water stands over the ground of column (i, j): its height made only where the ground's bounds
    /// leave it open.
    fn flooded(&mut self, i: i32, j: i32) -> bool {
        let (b, f, o) = (self.b, self.face, self.bounds);
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        let c = self.cols.entry((i, j)).or_default();
        if let Some(w) = c.wet {
            return w;
        }
        let wet = b.rest_water_at(f, i, j).is_some_and(|w| match (b.layer_r(w.0), c.ground) {
            (top, Some(g)) => top > g,
            (top, None) => !b.ground_reaches(o, f as usize, x, y, top),
        });
        c.wet = Some(wet);
        wet
    }
    /// Whether no cave of this shape can come of a start at (i, j), its mouth at least `h0` high: what the walk looks
    /// for lies nowhere in its reach. (A hillside's: ground over the sea's margin, and a rise of the roof and a block in
    /// 10 m; a sea cave's: the sea, and ground over its roof.)
    fn refuses(&self, shape: Shape, i: f64, j: f64, h0: f64) -> bool {
        let Some((lo, hi, rise)) = self.bounds.map(|o| o.at(self.b, self.face as usize, i, j)) else { return false };
        match shape {
            Shape::Hill => rise < h0 + 1.0 || self.b.sea.is_some() && hi < DRY + h0,
            Shape::Sea => lo >= 0.0 || hi < FLOOR_OVER_SEA + h0 + 1.0,
            _ => false,
        }
    }
    /// Too near a face's seam (a ball is cut there, `col_caves`; the slope is read 4 columns out).
    fn off(&self, i: f64, j: f64, r: f64) -> bool {
        let (n, m) = (self.b.n as f64, SEAM + r + 4.0);
        i < m || j < m || i > n - m || j > n - m
    }
    /// Water stands over the ground of column (i, j): the sea, a lake or a river would flood an opening there.
    fn wet(&mut self, i: f64, j: f64) -> bool {
        self.flooded(i.floor() as i32, j.floor() as i32)
    }
    /// Whether ball c may be cut: each cell it hollows must be a host of the kind (rock by `Body::rock` under the soil
    /// band) in a column of its provinces, with no generated water over that column or the eight round it. An `opening`
    /// may also cut the soil band where it breaks the ground. Asked column by column (`fits_slow`, to the bit).
    fn fits(&mut self, c: &Cave, kind: &Kind, opening: bool) -> bool {
        self.fits_with(c, kind, opening, false)
    }
    /// `fits` for a mouth's side passage (`lip`): it may cut the soil band in every column, as a cave's mouth in a
    /// hillside has ground over its lip.
    fn fits_with(&mut self, c: &Cave, kind: &Kind, opening: bool, lip: bool) -> bool {
        #[cfg(test)]
        if self.slow {
            return self.fits_slow(c, kind, opening, lip);
        }
        let b = self.b;
        let r = c.r.ceil() as i32 + 1;
        let (ci, cj) = (c.at.x.floor() as i32, c.at.y.floor() as i32);
        for (i, j) in (ci - r..=ci + r).flat_map(|i| (cj - r..=cj + r).map(move |j| (i, j))) {
            let Some((lo, hi)) = c.span(i, j) else { continue };
            let ground = self.ground(i, j);
            // (`cells_with`'s cells: the span's layers under the ground)
            let n = (lo..hi).take_while(|&z| b.layer_r(z as f64 + 0.5) < ground).count() as i32;
            if n == 0 {
                continue;
            }
            let rock = self.rock(i, j);
            if !kind.provinces.contains(&rock.province) || self.drains(i, j, lo, kind) {
                return false;
            }
            let table = if kind.shape == Shape::Karst { self.table(i, j) } else { f64::NEG_INFINITY };
            let mouth = hi as f64 > b.layer_of(ground);
            for z in lo..lo + n {
                let r = b.layer_r(z as f64 + 0.5);
                // a karst is dry: nothing of it under the water table (0161-karst-caves)
                if r < table {
                    return false;
                }
                let ok = if ground - r < BAND { lip || opening && mouth } else { kind.hosts.contains(&b.rock(rock, r as f32, 0)) };
                if !ok {
                    return false;
                }
            }
        }
        true
    }
    /// Whether a cave cut in column (i, j) from layer `lo` up would drain generated water over its ground or the eight
    /// round it: any water, but for a sea cave only water whose surface stands over `lo`.
    fn drains(&mut self, i: i32, j: i32, lo: i32, kind: &Kind) -> bool {
        let (b, f) = (self.b, self.face);
        (-1..=1).any(|a| (-1..=1).any(|d| self.flooded(i + a, j + d) && (kind.shape != Shape::Sea || b.rest_water_at(f, i + a, j + d).is_some_and(|w| w.0 > lo as f64))))
    }
    /// `fits` cell by cell, as it was.
    #[cfg(test)]
    fn fits_slow(&mut self, c: &Cave, kind: &Kind, opening: bool, lip: bool) -> bool {
        let b = self.b;
        for (i, j, z) in cells_with(b, c, |i, j| self.col(i, j).1) {
            let (rock, ground, _) = self.col(i, j);
            if !kind.provinces.contains(&rock.province) || self.drains(i, j, z, kind) {
                return false;
            }
            let r = b.layer_r(z as f64 + 0.5);
            // a karst is dry: nothing of it under the water table (0161-karst-caves)
            if kind.shape == Shape::Karst && r < self.table(i, j) {
                return false;
            }
            let ok = if ground - r < BAND { lip || opening && c.span(i, j).is_some_and(|(_, hi)| hi as f64 > b.layer_of(ground)) } else { kind.hosts.contains(&b.rock(rock, r as f32, 0)) };
            if !ok {
                return false;
            }
        }
        true
    }
    /// Whether somewhere 2 to `STEEP` m from (i, j) along (ux, uy) the ground stands at radius r or over it.
    fn steep(&self, i: f64, j: f64, ux: f64, uy: f64, r: f64) -> bool {
        // (the farthest first: uphill it is the likeliest)
        (2..=STEEP).rev().any(|d| self.reaches(i + d as f64 * ux, j + d as f64 * uy, r))
    }
    /// Whether the ground at (i, j) stands at radius r or over it.
    fn reaches(&self, i: f64, j: f64, r: f64) -> bool {
        self.b.ground_reaches(self.bounds, self.face as usize, i, j, r)
    }
    /// The ground's radius at (i, j) (`Body::ground_r`).
    fn r(&self, i: f64, j: f64) -> f64 {
        self.b.ground_by(self.bounds, self.face as usize, i, j)
    }
    /// The ground's slope at (i, j), metres a column, uphill.
    fn grad(&self, i: f64, j: f64) -> (f64, f64) {
        self.grad_over(i, j, 4.0)
    }
    /// `grad` read `d` columns either side.
    fn grad_over(&self, i: f64, j: f64, d: f64) -> (f64, f64) {
        let g = |a: f64, c: f64| self.r(i + a, j + c);
        ((g(d, 0.0) - g(-d, 0.0)) / (2.0 * d), (g(0.0, d) - g(0.0, -d)) / (2.0 * d))
    }
}

/// The radius a cave keeps `DRY` over: the sea's datum, or minus infinity on a body without a sea (no shore).
fn shore(b: &Body) -> f64 {
    if b.sea.is_some() { b.radius - SEA_DEPTH } else { f64::NEG_INFINITY }
}

fn lerp(rng: &mut Rng, v: [f64; 2]) -> f64 {
    v[0] + rng.f() * (v[1] - v[0])
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

impl Probe<'_> {
    /// Whether a round tube of radius r at (i, j) comes within `WALL` of another's wall (but the tube `except`).
    fn crowds(&self, i: f64, j: f64, r: f64, except: Option<usize>) -> bool {
        let (x, y) = ((i / AXES).floor() as i32, (j / AXES).floor() as i32);
        let n = ((r + self.widest + WALL) / AXES).ceil() as i32;
        (-n..=n).flat_map(|a| (-n..=n).map(move |c| (x + a, y + c))).filter_map(|c| self.axes.get(&c)).flatten().any(|&(pi, pj, pr, s)| Some(s) != except && (pi - i).hypot_same(pj - j) < r + pr + WALL)
    }
    /// The water table's radius under the middle of column (i, j).
    fn table(&mut self, i: i32, j: i32) -> f64 {
        let (b, f) = (self.b, self.face as usize);
        *self.tables.entry((i, j)).or_insert_with(|| b.radius - SEA_DEPTH + water_table(b, f, i as f64 + 0.5, j as f64 + 0.5))
    }
    /// Lets go of the karst passages numbered `first` and on (a system that was not made).
    fn forget(&mut self, first: usize) {
        if self.kept.is_none_or(|k| k < first) {
            return;
        }
        self.axes.values_mut().for_each(|v| v.retain(|x| x.3 < first));
    }
    /// Keeps system `s`'s axis (its points' radii `rs`) for the tubes after it.
    fn keep(&mut self, s: usize, axis: &[DVec3], rs: &[f64]) {
        for (q, &r) in axis.iter().zip(rs) {
            self.widest = self.widest.max(r);
            self.kept = self.kept.max(Some(s));
            self.axes.entry(((q.x / AXES).floor() as i32, (q.y / AXES).floor() as i32)).or_default().push((q.x, q.y, r, s));
        }
    }
    /// Whether column (i, j) is a host of the kind at m metres under its ground, in one of its provinces.
    fn host(&mut self, i: f64, j: f64, m: f64, kind: &Kind) -> bool {
        let (rock, ground, wet) = self.col(i.floor() as i32, j.floor() as i32);
        !wet && kind.provinces.contains(&rock.province) && kind.hosts.contains(&self.b.rock(rock, (ground - m) as f32, 0))
    }
}

/// Lava tube of a generation-2 world (ADR 0160-generation-number-and-arc-basalt): one round passage, width drawn per
/// tube and waving slowly, its lower third filled flat (a ball cut a third of its radius under the middle), a few
/// metres under ground. A start climbs the basalt's slope first, then runs downhill as `tube` does, winding, and ends
/// within `WALL` of another round tube; a branch (`fork`: parent and floor) bends off and may come near its parent for
/// `FORK` metres. Each skylight is at least 2.3 m across its radius (a 3 x 3 of columns at least).
#[allow(clippy::too_many_arguments)]
fn round_tube(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, fork: Option<(usize, f64, f64, f64)>, branches: u32, out: &mut Vec<System>) {
    let (b, face, sea) = (p.b, p.face, shore(p.b));
    let w0 = lerp(rng, kind.width);
    let roof = kind.depth[0] + rng.f() * (kind.depth[1] - kind.depth[0] - kind.height[1]).clamp(0.0, 1.5);
    let len = lerp(rng, kind.length) as usize;
    let (phase, wave) = (rng.f() * std::f64::consts::TAU, rng.f() * std::f64::consts::TAU);
    let width = |s: usize| (w0 * (1.0 + 0.12 * (s as f64 / 41.0 + wave).sin_same())).clamp(kind.width[0], kind.width[1]);
    let mid = roof + w0 / 3.0;
    let (mut a, mut floor) = match fork {
        Some((_, a, f, _)) => (a, Some(f)),
        None => {
            // up the slope while the ground there and round it (a width out each way, the tube's walls) is the
            // host at the tube's depth: the flow's high end, short of its edge
            let inside = |p: &mut Probe, i: f64, j: f64| [(0.0, 0.0), (w0, 0.0), (-w0, 0.0), (0.0, w0), (0.0, -w0)].iter().all(|&(a, c)| p.host(i + a, j + c, mid, kind));
            if !inside(p, i, j) {
                return;
            }
            for _ in 0..400 {
                let (gx, gy) = p.grad_over(i, j, FLANK);
                let g = gx.hypot_same(gy);
                if g < 2.0 * kind.slope || p.off(i, j, w0) {
                    break;
                }
                let (ni, nj) = (i + gx / g, j + gy / g);
                if !inside(p, ni, nj) {
                    break;
                }
                (i, j) = (ni, nj);
            }
            let (gx, gy) = p.grad_over(i, j, FLANK);
            ((-gy).atan2_same(-gx), None)
        }
    };
    let except = fork.map(|f| f.0);
    let (mut axis, mut balls, mut rs, mut forks) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for step in 0..len {
        let w = width(step);
        let r = w / 2.0;
        let hgt = w * 2.0 / 3.0;
        if p.off(i, j, r) || p.crowds(i, j, r, except.filter(|_| step < FORK)) {
            break;
        }
        let ground = p.r(i, j);
        if ground - sea < DRY + r || p.wet(i, j) {
            break;
        }
        let (gx, gy) = p.grad_over(i, j, FLANK);
        if gx.hypot_same(gy) < kind.slope {
            break;
        }
        let f = floor.map_or(ground - roof - hgt, |f: f64| f.min(ground - roof - hgt));
        if ground - f > kind.depth[1] {
            break;
        }
        // round: the ball's middle a third of its radius over the floor, so its lower third is filled
        let c = Cave { face, at: DVec3::new(i, j, b.layer_of(f) + r / 3.0), r, h: r, floor: r / 3.0, kind: k };
        if !p.fits(&c, kind, false) {
            break;
        }
        floor = Some(f);
        axis.push(DVec3::new(i, j, f));
        balls.push(c);
        rs.push(r);
        if branches > 0 && step > FORK && rng.f() < kind.branch / 100.0 {
            let side = if rng.f() < 0.5 { 1.0 } else { -1.0 };
            forks.push((axis.len() - 1, a + side * (0.6 + rng.f() * 0.4), side));
        }
        // downhill, winding a little; a branch bends on off to its side over its first 80 m
        let mut wind = 0.25 * (step as f64 / 23.0 + phase).sin_same() + fork.map_or(0.0, |f| f.3 * 0.5 * (1.0 - step as f64 / 80.0).max(0.0));
        // and round water ahead (a river in the valley, a lake): towards the drier side, as a flow is held off
        // by the ground a valley's stream later cut
        let wet_at = |p: &mut Probe, t: f64| p.wet(i + AHEAD * (a + t).cos_same(), j + AHEAD * (a + t).sin_same());
        if wet_at(p, 0.0) {
            wind += match (wet_at(p, -0.6), wet_at(p, 0.6)) {
                (false, true) => -0.6,
                (true, false) => 0.6,
                _ => 0.0,
            };
        }
        a += wrap((-gy).atan2_same(-gx) + wind - a).clamp(-0.1, 0.1);
        (i, j) = (i + a.cos_same(), j + a.sin_same());
    }
    if axis.len() < MIN_RUN {
        return;
    }
    // the skylights, as `tube`'s
    let n = axis.len();
    let mut at = kind.skylight * (0.3 + 0.5 * rng.f());
    let mut tries = Vec::new();
    while at < n as f64 - 4.0 {
        tries.push(at as usize);
        at += kind.skylight * (0.7 + 0.6 * rng.f());
    }
    if tries.is_empty() {
        tries.push(n / 2);
    }
    let mut openings = Vec::new();
    for s in tries {
        let trench = rng.f() < kind.trench;
        let e = (s + if trench { 20.0 + rng.f() * 30.0 } else { 3.0 + rng.f() * 2.0 } as usize).min(n - 1);
        let mut shaft = Vec::new();
        for (q, c) in axis[s..=e].iter().zip(&balls[s..=e]) {
            let zg = b.layer_of(p.r(q.x, q.y)) + 1.0;
            let zc = c.at.z;
            shaft.push(Cave { face, at: DVec3::new(q.x, q.y, zg), r: (c.r * if trench { 0.9 } else { 0.8 }).max(2.3), h: 1.6 * (zg - zc), floor: zg - zc, kind: k });
        }
        if axis[s..=e].iter().any(|q| p.wet(q.x, q.y)) || !shaft.iter().all(|c| p.fits(c, kind, true)) {
            continue;
        }
        // the roof that fell: a heap under the opening, its foot the tube's radius and 3 m out
        let m = (rs[s] + 3.0).ceil() as usize;
        for (q, c) in balls.iter_mut().enumerate().take((e + m).min(n - 1) + 1).skip(s.saturating_sub(m)) {
            let out_by = s.saturating_sub(q).max(q.saturating_sub(e)) as f64;
            c.floor -= 0.45 * (c.r * 4.0 / 3.0) * (1.0 - out_by / m as f64).max(0.0);
        }
        balls.extend(shaft);
        openings.push((s, e));
    }
    let mut ms = Vec::new();
    // round: its height over the floor is the radius and a third of it
    for (_, m, side) in mouths(p, kind, &axis, &rs, 4.0 / 3.0, None, |i, j, f, r| Cave { face, at: DVec3::new(i, j, b.layer_of(f) + r / 3.0), r, h: r, floor: r / 3.0, kind: k }) {
        ms.push((m, balls.len()..balls.len() + side.len()));
        balls.extend(side);
    }
    if openings.is_empty() && ms.is_empty() {
        return;
    }
    let me = out.len();
    p.keep(me, &axis, &rs);
    for m in &ms {
        let side = &balls[m.1.clone()];
        p.keep(me, &side.iter().map(|c| c.at).collect::<Vec<_>>(), &side.iter().map(|c| c.r).collect::<Vec<_>>());
    }
    out.push(System { kind: k, face, axis: axis.clone(), openings, balls, halls: Vec::new(), mouths: ms });
    for (q, heading, side) in forks {
        round_tube(p, kind, k, rng, axis[q].x, axis[q].y, Some((me, heading, axis[q].z, side)), branches - 1, out);
    }
}

/// Fissure near (i, j) (deep-world.md 4): starts on the nearest border between provinces within 24 columns and follows
/// it half a metre a step, a narrow tall slot whose height waves; over open stretches its top breaks the ground. A ball
/// in a rock that is no host is left out, so a fissure comes in pieces where soft rock meets it; ends where the border
/// is lost, near the sea or a seam.
fn fissure(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, out: &mut Vec<System>) {
    let (b, face, sea) = (p.b, p.face, shore(p.b));
    let map = b.map().unwrap();
    let s = map.m as f64 / b.n as f64;
    let province = |i: f64, j: f64| {
        let (x, y) = b.map_xy(s, i, j);
        map.rock(face as usize, x, y)
    };
    let p0 = province(i, j);
    let Some((t, a0)) = (0..8).filter_map(|d| {
        let a = d as f64 * std::f64::consts::FRAC_PI_4;
        (1..=24).find(|&t| province(i + t as f64 * a.cos_same(), j + t as f64 * a.sin_same()) != p0).map(|t| (t, a))
    }).min_by_key(|x| x.0) else { return };
    (i, j) = (i + (t as f64 - 0.5) * a0.cos_same(), j + (t as f64 - 0.5) * a0.sin_same());
    let mut a = a0 + if rng.f() < 0.5 { 1.0 } else { -1.0 } * std::f64::consts::FRAC_PI_2;
    let r = (lerp(rng, kind.width) / 2.0).max(0.6);
    let (tall, top0) = (lerp(rng, kind.height), kind.depth[0] + rng.f() * 3.0);
    let len = lerp(rng, kind.length);
    let open = (rng.f() < kind.open).then(|| {
        let s0 = rng.f() * len * 0.6;
        (s0, s0 + 10.0 + rng.f() * 30.0)
    });
    let (ph, ph2) = (rng.f() * std::f64::consts::TAU, rng.f() * std::f64::consts::TAU);
    let (mut axis, mut balls, mut openings) = (Vec::new(), Vec::new(), Vec::<(usize, usize)>::new());
    for step in 0..(len * 2.0) as usize {
        let d = step as f64 * 0.5;
        if p.off(i, j, r) {
            break;
        }
        let ground = p.r(i, j);
        if ground - sea < DRY {
            break;
        }
        if step % 2 == 0 {
            // the border across the heading, nearest first: step towards it, turn a little with it
            let (nx, ny) = ((a + std::f64::consts::FRAC_PI_2).cos_same(), (a + std::f64::consts::FRAC_PI_2).sin_same());
            let at = |t: i32| province(i + t as f64 * nx, j + t as f64 * ny);
            let Some(c) = (0..=10).flat_map(|t| [t, -t - 1]).find(|&t| at(t) != at(t + 1)).map(|t| t as f64 + 0.5) else { break };
            (i, j) = (i + nx * c.clamp(-0.5, 0.5), j + ny * c.clamp(-0.5, 0.5));
            a += (c * 0.03).clamp(-0.06, 0.06) + 0.02 * (d / 17.0 + ph).sin_same();
        }
        // open over its open stretch (ramping up and down over 5 m), where no water stands
        let up = open.map_or(0.0, |(s0, s1)| ((d - s0).min(s1 - d) / 5.0).clamp(0.0, 1.0));
        let up = if up > 0.0 && p.wet(i, j) { 0.0 } else { up };
        let top = top0 + (-2.0 - top0) * up;
        // (a metre to spare over the least height: a slot's cells are whole layers)
        let foot = (top.max(0.0) + (tall * (0.8 + 0.2 * (d / 41.0 + ph2).sin_same())).max(kind.height[0] + 1.0)).min(kind.depth[1]);
        let mid = ground - (top + foot) / 2.0;
        let c = Cave { face, at: DVec3::new(i, j, b.layer_of(mid)), r, h: (foot - top) / 2.0, floor: (foot - top) / 2.0, kind: k };
        if p.fits(&c, kind, top < 0.0) {
            axis.push(DVec3::new(i, j, mid));
            balls.push(c);
            if top < 0.0 {
                let q = axis.len() - 1;
                match openings.last_mut() {
                    Some(o) if o.1 + 1 == q => o.1 = q,
                    _ => openings.push((q, q)),
                }
            }
        }
        (i, j) = (i + 0.5 * a.cos_same(), j + 0.5 * a.sin_same());
    }
    if balls.len() >= MIN_RUN {
        out.push(System { kind: k, face, axis, openings, balls, halls: Vec::new(), mouths: Vec::new() });
    }
}

/// Most a karst passage's floor moves a metre along it, metres: near-level, as a gallery cut at the water table is.
const KARST_STEP: f64 = 0.08;
/// A karst passage's floor lies this far over the water table where it can (it follows the table down at
/// `KARST_STEP`, and is never under it).
const LIFT: f64 = 0.3;
/// Halls along a karst passage lie at least this many metres apart.
const HALLS: usize = 80;
/// The most a karst floor steps up or down between neighbouring columns, layers: what a player climbs.
pub const STEP: i32 = 1;

/// A passage's hillside mouths (generation 18, ADR 0223): axis (i, j, floor radius), station radii and heights,
/// `ball(i, j, floor, r)` makes balls. From stations `MOUTH_EVERY` apart and its ends, the ground is read metre by
/// metre up to `MOUTH_REACH`: the nearest place under floor plus `MOUTH_OPEN` of height (not past `MOUTH_DROP`) is a
/// mouth, reached by a level side passage. None toward water, a seam, a bad fit, or within `WALL` of another passage
/// (`except` its own). Each: station, mouth point, side passage balls.
fn mouths(p: &mut Probe, kind: &Kind, axis: &[DVec3], rs: &[f64], height: f64, except: Option<usize>, ball: impl Fn(f64, f64, f64, f64) -> Cave) -> Vec<(usize, DVec3, Vec<Cave>)> {
    let (_b, n) = (p.b, axis.len());
    let mut out: Vec<(usize, DVec3, Vec<Cave>)> = Vec::new();
    for s in (0..n).step_by(MOUTH_EVERY).chain(((n - 1) % MOUTH_EVERY != 0).then_some(n - 1)) {
        if out.len() >= MOUTHS {
            break;
        }
        if out.last().is_some_and(|m| s < m.0 + MOUTH_APART) {
            continue;
        }
        let (q, r) = (axis[s], rs[s]);
        let (a, c) = (axis[s.saturating_sub(2)], axis[(s + 2).min(n - 1)]);
        let h = (c.y - a.y).atan2_same(c.x - a.x);
        let half = std::f64::consts::FRAC_PI_2;
        let mut dirs = vec![h + half, h - half];
        if s == 0 {
            dirs.push(h + std::f64::consts::PI);
        }
        if s == n - 1 {
            dirs.push(h);
        }
        let mut best: Option<(usize, f64, f64)> = None;
        for t in dirs {
            let (dx, dy) = (t.cos_same(), t.sin_same());
            for d in 1..=MOUTH_REACH {
                let (x, y) = (q.x + dx * d as f64, q.y + dy * d as f64);
                if best.is_some_and(|m| d >= m.0) || p.off(x, y, r) || p.wet(x, y) {
                    break;
                }
                let g = p.r(x, y);
                if g < q.z + MOUTH_OPEN * height * r {
                    // a steep face: `MOUTH_LIP` back toward the passage the ground stands a block over its roof, so
                    // the mouth is an arch in the slope, not a trench cut down a gentle one
                    let lip = (d as f64 - MOUTH_LIP).max(0.0);
                    if g > q.z - MOUTH_DROP && p.r(q.x + dx * lip, q.y + dy * lip) >= q.z + height * r + 1.0 {
                        best = Some((d, dx, dy));
                    }
                    break;
                }
            }
        }
        let Some((d, dx, dy)) = best else { continue };
        let side: Vec<Cave> = (1..=d + 1).map(|t| ball(q.x + dx * t as f64, q.y + dy * t as f64, q.z, r)).collect();
        // it keeps its wall from other passages as they do (its own passage aside), and later ones keep from it
        if side.iter().all(|c| !p.crowds(c.at.x, c.at.y, c.r, except) && p.fits_with(c, kind, true, true)) {
            out.push((s, DVec3::new(q.x + dx * d as f64, q.y + dy * d as f64, q.z), side));
        }
    }
    out
}

/// A sea cave looks for the sea down the slope from its start, up to this many metres, `SEA_STEP` a step; a start
/// whose ground stands over `SEA_HIGH` metres over the sea is too far inland to look.
const SEA_REACH: usize = 48;
const SEA_STEP: f64 = 1.0;
const SEA_HIGH: f64 = 40.0;
/// Its mouth: its passage from where it first cuts into the ground and this many metres on, which may cut the soil
/// band (the arch's lip).
const SEA_LIP: usize = 5;
/// A sea cave's floor over the mean sea, m: a metre, what it was first cut at (ADR 0067), kept so the caves of
/// every generation stand as they did.
const FLOOR_OVER_SEA: f64 = 1.0;

/// Sea cave near (i, j) (generation 19, ADR 0225): from the start down the slope to the sea; if the ground a few metres
/// back stands over its roof and a block (a cliff, not a beach), a level passage runs from the water's edge into it,
/// its floor `FLOOR_OVER_SEA` over the sea (cut at the waterline), narrowing to half its mouth's width and height,
/// heading wandering. Ends where less than `depth[0]` of ground stands over its roof, where the host or province ends,
/// at water, near a seam or the spawn, or within `WALL` of another cave. May cut beside the sea (`Probe::drains`); its
/// mouth is where it first cuts the ground. shortcut: no waves in it; a swell washes in once the sea has waves.
fn sea_cave(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, out: &mut Vec<System>) {
    let (_b, _face, sea) = (p.b, p.face as usize, shore(p.b));
    let (w0, h0) = (lerp(rng, kind.width), lerp(rng, kind.height));
    let len = lerp(rng, kind.length) as usize;
    let phase = rng.f() * std::f64::consts::TAU;
    if p.refuses(Shape::Sea, i, j, h0) || p.r(i, j) > sea + SEA_HIGH {
        return;
    }
    let mut shore = false;
    for _ in 0..(SEA_REACH as f64 / SEA_STEP) as usize {
        if p.off(i, j, w0) {
            return;
        }
        if p.wet(i, j) {
            // the sea's, not a river's or a lake's over the sea
            shore = p.r(i, j) < sea;
            break;
        }
        let (gx, gy) = p.grad(i, j);
        let g = gx.hypot_same(gy);
        if g < 1e-3 {
            return;
        }
        (i, j) = (i - SEA_STEP * gx / g, j - SEA_STEP * gy / g);
    }
    if !shore {
        return;
    }
    let (gx, gy) = p.grad(i, j);
    let a0 = gy.atan2_same(gx);
    let f = sea + FLOOR_OVER_SEA;
    // a cliff: somewhere 2 to `STEEP` m up the slope the ground stands a block over the mouth's roof
    if !p.steep(i, j, a0.cos_same(), a0.sin_same(), f + h0 + 1.0) {
        return;
    }
    into_cliff(p, kind, k, i, j, a0, f, (w0, h0, len, phase), out);
}

/// Level passage from (i, j) on heading a0 into a cliff or hillside, floor at radius f (`sea_cave`, `hill_cave`):
/// `shape` gives mouth size, length and winding phase; `SEA_LIP` metres past the mouth may cut the soil band; it ends
/// where less than `depth[0]` of ground stands over its roof.
#[allow(clippy::too_many_arguments)]
fn into_cliff(p: &mut Probe, kind: &Kind, k: u8, mut i: f64, mut j: f64, a0: f64, f: f64, shape: (f64, f64, usize, f64), out: &mut Vec<System>) {
    let (b, _face, (w0, h0, len, phase)) = (p.b, p.face as usize, shape);
    // its middle 0.4 of its height over the floor, filled under it: flat at the floor, its roof `h` over it
    let pf = p.face;
    let ball = |i: f64, j: f64, w: f64, h: f64| Cave { face: pf, at: DVec3::new(i, j, b.layer_of(f) + 0.4 * h), r: w / 2.0, h: 0.6 * h, floor: 0.4 * h, kind: k };
    // (the fewest steps past its mouth it is made with, and how many of its balls are known to fit)
    let (least, mut fit) = (SEA_RUN.max(SEA_LIP + 3), 0);
    let (mut axis, mut balls, mut rs, mut mouth) = (Vec::new(), Vec::new(), Vec::new(), None);
    for s in 0..len + 12 {
        // (narrowing from its mouth on)
        let t = (mouth.map_or(0, |m| axis.len() - m) as f64 / len as f64).min(1.0);
        let (w, h) = (w0 * (1.0 - 0.5 * t), h0 * (1.0 - 0.5 * t));
        if p.off(i, j, w / 2.0) || p.crowds(i, j, w / 2.0, None) {
            break;
        }
        let ground = p.r(i, j);
        // (the water's edge: on to where it meets the ground, at most a few metres)
        if mouth.is_none() && ground >= f {
            mouth = Some(axis.len());
        }
        let lip = mouth.is_none_or(|m| axis.len() < m + SEA_LIP);
        if mouth.is_none() && s >= 12 || mouth.is_some() && axis.len() >= len || mouth.is_some() && p.wet(i, j) || !lip && ground < f + h + kind.depth[0] {
            break;
        }
        axis.push(DVec3::new(i, j, f));
        balls.push(ball(i, j, w, h));
        rs.push(w / 2.0);
        // what each ball would hollow is asked once the passage is long enough to be made: most end before, under too
        // little ground
        if p.slow || mouth.is_some_and(|m| axis.len() >= m + least) {
            let bad = (fit..balls.len()).find(|&q| !p.fits_with(&balls[q], kind, false, mouth.is_none_or(|m| q < m + SEA_LIP)));
            fit = balls.len();
            if let Some(q) = bad {
                axis.truncate(q);
                balls.truncate(q);
                rs.truncate(q);
                break;
            }
        }
        let a = a0 + 0.4 * (s as f64 / 11.0 + phase).sin_same();
        (i, j) = (i + a.cos_same(), j + a.sin_same());
    }
    let Some(m) = mouth else { return };
    if axis.len() < m + least {
        return;
    }
    let me = out.len();
    p.keep(me, &axis, &rs);
    out.push(System { kind: k, face: p.face, mouths: vec![(axis[m], 0..m + SEA_LIP)], axis, openings: Vec::new(), balls, halls: Vec::new() });
}

/// A hillside cave looks for the foot of a steep face down the slope from its start, up to this many metres.
const HILL_REACH: usize = 48;
/// How far up the slope from a cave's foot the ground must stand over its roof, metres.
const STEEP: i32 = 10;

/// Hillside cave near (i, j) (generation 20, ADR 0237): where a slope has cut a steep face into rock water dissolves
/// (limestone, marble: karst) or that is jointed (basalt, sandstone, granite), water and frost hollow a cave into the
/// face's foot. From the start down the slope a metre a step, up to `HILL_REACH`, to the foot: the ground 2 to 10 m up
/// stands a block over the roof, and 2 m on down lies less than `MOUTH_DROP` under the foot. A level passage runs into
/// the face (`into_cliff`), floor half a metre under the foot's ground. None on the shore, at water or a seam.
fn hill_cave(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, out: &mut Vec<System>) {
    let (_b, _face, sea) = (p.b, p.face as usize, shore(p.b));
    let (w0, h0) = (lerp(rng, kind.width), lerp(rng, kind.height));
    let len = lerp(rng, kind.length) as usize;
    let phase = rng.f() * std::f64::consts::TAU;
    if p.refuses(Shape::Hill, i, j, h0) {
        return;
    }
    for _ in 0..HILL_REACH {
        // (the cheapest first; they all end it)
        if p.off(i, j, w0) {
            return;
        }
        let f = p.r(i, j);
        if f < sea + DRY + h0 || p.wet(i, j) {
            return;
        }
        let (gx, gy) = p.grad(i, j);
        let g = gx.hypot_same(gy);
        if g < 1e-3 {
            return;
        }
        let (ux, uy) = (gx / g, gy / g);
        if p.steep(i, j, ux, uy, f + h0 + 1.0) && p.r(i - 2.0 * ux, j - 2.0 * uy) > f - MOUTH_DROP {
            into_cliff(p, kind, k, i, j, uy.atan2_same(ux), f - 0.5, (w0, h0, len, phase), out);
            return;
        }
        (i, j) = (i - ux, j - uy);
    }
}

/// A joint cave's ramp falls this much a metre (a block every second step: one walks it) and has `RAMP_LONG` metres to get
/// its roof under the kind's least cover; its start is the first of `TRIES` places round its candidate where it can.
const RAMP: f64 = 0.5;
const RAMP_LONG: usize = 30;
const TRIES: usize = 12;
/// A joint cave's floor stays this far over the water table, metres (a column's lowest cell lies under half of one).
const OVER_TABLE: f64 = 1.0;
/// A joint cave whose main passage, ramp and all, is shorter than this many metres is not made.
const JOINT_RUN: usize = 60;
/// At most this many side passages leave a joint cave's chambers.
const SIDES: usize = 2;

/// Joint cave near (i, j) (ADR 0460, developer 2026-12-12: "still cannot find caves"): hard rock cracks along joints,
/// water widens them, and the roof falls in until the hollow reaches the surface. Mouth in open ground, so no steep
/// face needed: a ramp up the slope down to `depth[0]` of cover, then a winding passage falling toward its own depth
/// and swelling into chambers, some with side passages. Dry: floor stays `OVER_TABLE` over the water table
/// (`Body::table_at`), level or rising with it; starts where the table lies deep. Ends where host, province or cover
/// ends, at water, a seam, another joint cave or its own; shorter than `JOINT_RUN` it is not made.
fn joint_cave(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, i: f64, j: f64, out: &mut Vec<System>) {
    use std::f64::consts::TAU;
    let (b, pf, _face, sea) = (p.b, p.face, p.face as usize, shore(p.b));
    let (w0, h0, len, deep) = (lerp(rng, kind.width), lerp(rng, kind.height), lerp(rng, kind.length) as usize, lerp(rng, kind.depth));
    // the ground water's radius, the highest under a ball's middle and its rim
    let table = |i: f64, j: f64, r: f64| [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].iter().filter_map(|(x, y)| b.table_at(pf, (i + x).floor() as i32, (j + y).floor() as i32)).map(|t| b.layer_r(t)).fold(f64::NEG_INFINITY, f64::max);
    let mut from = None;
    for _ in 0..TRIES {
        let reach = kind.spacing as f64 * 0.5;
        let (i, j, any) = (i + (rng.f() * 2.0 - 1.0) * reach, j + (rng.f() * 2.0 - 1.0) * reach, rng.f() * TAU);
        if from.is_some() || p.off(i, j, w0) || p.wet(i, j) {
            continue;
        }
        let start = p.r(i, j);
        let (gx, gy) = p.grad_over(i, j, FLANK);
        let a0 = if gx.hypot_same(gy) > 0.02 { gy.atan2_same(gx) } else { any };
        // (the ramp's foot: covered, and over the ground water)
        let foot = (1..RAMP_LONG).map(|s| (s, start - s as f64 * RAMP)).find(|&(s, f)| p.r(i + s as f64 * a0.cos_same(), j + s as f64 * a0.sin_same()) - f - h0 >= kind.depth[0]);
        if start - sea > DRY && foot.is_some_and(|(s, f)| f > table(i + s as f64 * a0.cos_same(), j + s as f64 * a0.sin_same(), w0 / 2.0) + OVER_TABLE) {
            from = Some((i, j, start, a0));
        }
    }
    let Some((i, j, start, a0)) = from else { return };
    let ball = |i: f64, j: f64, f: f64, w: f64, h: f64| Cave { face: pf, at: DVec3::new(i, j, b.layer_of(f) + 0.4 * h), r: w / 2.0, h: 0.6 * h, floor: 0.4 * h, kind: k };
    let (mut axis, mut balls, mut rs, mut ramp, mut sides) = (Vec::<DVec3>::new(), Vec::new(), Vec::<f64>::new(), None, 0);
    let mut todo = vec![(i, j, start, a0, len)];
    while let Some((mut i, mut j, mut f, a0, len)) = todo.pop() {
        let (ph, ph2, fall, mut last) = (rng.f() * TAU, rng.f() * TAU, 0.1 + rng.f() * 0.25, 0);
        for s in 0..len {
            let ground = p.r(i, j);
            if ramp.is_none() && ground - f - h0 >= kind.depth[0] {
                ramp = Some(axis.len());
            }
            let lip = ramp.is_none();
            // (its own passages too, but for the last metres and those a side passage leaves by)
            let own = |r: f64| s >= FORK && axis[..axis.len() - FORK].iter().zip(&rs).any(|(q, o)| (q.x - i).hypot_same(q.y - j) < o + r + WALL);
            if p.off(i, j, w0) || p.wet(i, j) || ground - sea < DRY || lip && s >= RAMP_LONG || !lip && ground - f - h0 < kind.depth[0] || ground - f > kind.depth[1] {
                break;
            }
            // the chambers: a swell every 40 m or so, where the cover, the ground water and its neighbours allow
            let swell = if lip { 0.0 } else { (s as f64 / 6.5 + ph).sin_same().max(0.0).powi_same(3) };
            // (the mouth's hole wide and tall, so it is seen from a way off, narrowing down the ramp)
            let gape = if lip { (1.0 - s as f64 / 14.0).max(0.0) } else { 0.0 };
            let wide = [swell, 0.0].into_iter().map(|t| (t, ball(i, j, f, w0 * (1.0 + 1.2 * t + gape), h0 * (1.0 + 0.8 * t + gape)))).find(|(t, c)| {
                (*t == 0.0 || ground - f - 1.8 * h0 >= kind.depth[0]) && !own(c.r) && !p.crowds(i, j, c.r, None) && f >= table(i, j, c.r) + OVER_TABLE && p.fits_with(c, kind, false, lip)
            });
            let Some((swell, c)) = wide else { break };
            axis.push(DVec3::new(i, j, f));
            rs.push(c.r);
            balls.push(c);
            let a = a0 + if lip { 0.0 } else { 0.8 * ((s as f64 / 21.0 + ph2).sin_same() - ph2.sin_same()) + 0.3 * (s as f64 / 8.0).sin_same() };
            if swell > 0.9 && sides < SIDES && s > last + 30 && s + MIN_RUN < len {
                (sides, last) = (sides + 1, s);
                let side = if rng.f() < 0.5 { 1.2 } else { -1.2 };
                todo.push((i, j, f, a + side, (len - s) / 2));
            }
            (i, j) = (i + a.cos_same(), j + a.sin_same());
            // down toward its depth, never nearer the ground water under the next metres; up with it, a block in four
            let low = (p.r(i, j) - deep).max(table(i, j, w0 * 0.5 + 3.0) + OVER_TABLE + 0.2);
            f = if lip { f - RAMP } else { low.clamp(f - fall * (1.0 - swell), f + 0.25) };
        }
        if ramp.is_none() || axis.len() < JOINT_RUN {
            return;
        }
    }
    let Some(m) = ramp else { return };
    p.keep(out.len(), &axis, &rs);
    out.push(System { kind: k, face: pf, mouths: vec![(axis[0], 0..m)], axis, openings: Vec::new(), balls, halls: Vec::new() });
}

/// Water stands this far over the roofs of the halls of a sea under ice at least, m: they are full, and a shaft bored into
/// one lets the water up it.
const UNDER_ROOF: f64 = 3.0;
/// The halls of the sea under a shell of ice, from (i, j) on (Europa's; `bake::crusts::sea_under` its level): a winding row of
/// wide flat-floored domes, every row's roof and floor at much the same height, so where rows cross they are one sea with
/// pillars of ice and rock in it. A hall is left out where the ice over it is thinner than `depth[0]` or the rock is no host.
fn sea_under(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, out: &mut Vec<System>) {
    let b = p.b;
    let Some(level) = b.sea_under() else { return };
    let (mut a, len) = (rng.f() * std::f64::consts::TAU, lerp(rng, kind.length));
    let (mut axis, mut balls, mut gone) = (Vec::new(), Vec::new(), 0.0);
    while gone < len {
        let (r, ht) = (lerp(rng, kind.width) / 2.0, lerp(rng, kind.height));
        let f = level - UNDER_ROOF - ht;
        let c = Cave { face: p.face, at: DVec3::new(i, j, b.layer_of(f) + 1.0), r, h: ht - 1.0, floor: 1.0, kind: k };
        if p.off(i, j, r) {
            break;
        }
        let cover = |p: &mut Probe| (0..8).map(|n| n as f64 / 8.0 * std::f64::consts::TAU).map(|t| p.r(i + 0.6 * r * t.cos_same(), j + 0.6 * r * t.sin_same())).fold(p.r(i, j), f64::min) - f - ht;
        if cover(p) >= kind.depth[0] && p.r(i, j) - f <= kind.depth[1] && p.fits(&c, kind, false) {
            axis.push(DVec3::new(i, j, f));
            balls.push(c);
        }
        let step = 1.1 * r;
        a += (rng.f() - 0.5) * 1.2;
        (i, j, gone) = (i + step * a.cos_same(), j + step * a.sin_same(), gone + step);
    }
    if !balls.is_empty() {
        out.push(System { kind: k, face: p.face, axis, openings: Vec::new(), balls, mouths: Vec::new(), halls: Vec::new() });
    }
}

/// A trench under the halls of a sea under ice, from (i, j) on: a hall of its own, in its floor a drop `FALL` m deep, at its foot two
/// ledges, and past their edge the chasm: domes of the kind's width whose floors fall away 30 m and more at a time down to `depth[1]` m under
/// the sea's level (never the crust's last 6 m), all under one roof, so its walls, floor and roof are out of any lamp's reach. Where the rock is
/// no host it turns; one without two domes of chasm is not made.
fn abyss(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, out: &mut Vec<System>) {
    const FALL: f64 = 24.0;
    // the ledges' floors under the level, m, and how wide each is; a pearl shell grows on the second, for a titanium hull
    const LEDGES: [([f64; 2], f64); 2] = [([48.0, 54.0], 34.0), ([62.0, 74.0], 44.0)];
    let b = p.b;
    let Some(level) = b.sea_under() else { return };
    let dome = |face: u8, i: f64, j: f64, floor: f64, r: f64, high: f64| Cave { face, at: DVec3::new(i, j, b.layer_of(floor) + 1.0), r, h: high - 1.0, floor: 1.0, kind: k };
    let face = p.face;
    let hall = level - UNDER_ROOF - 16.0;
    let top = dome(face, i, j, hall, 17.0, 16.0);
    let cover = |p: &mut Probe, i: f64, j: f64| p.r(i, j) - (level - UNDER_ROOF) >= kind.depth[0];
    // (the drop's dome is cut off by the hall's floor, half its height up: 12 m across there)
    let drop = dome(face, i, j, hall - FALL, 13.0, FALL + 12.0);
    if p.off(i, j, 17.0) || !cover(p, i, j) || !p.fits(&top, kind, false) || !p.fits(&drop, kind, false) {
        return;
    }
    let (mut axis, mut balls) = (vec![DVec3::new(i, j, hall), DVec3::new(i, j, hall - FALL)], vec![top, drop]);
    let (mut a, len, deepest) = (rng.f() * std::f64::consts::TAU, lerp(rng, kind.length), (level - kind.depth[1]).max(b.layer_r(6.0)));
    let (mut gone, mut floor) = (0.0, hall - FALL);
    while gone < len {
        let ledge = LEDGES.get(balls.len() - 2);
        let (r, high, down) = match ledge {
            Some(&(under, wide)) => (wide / 2.0, 26.0, level - lerp(rng, under)),
            None => {
                let (r, high) = (lerp(rng, kind.width) / 2.0, lerp(rng, kind.height));
                // (at the bottom its floor lies uneven, up to 12 m)
                (r, high, (floor - 30.0 - 15.0 * rng.f()).max(deepest + 12.0 * rng.f()))
            }
        };
        // (its roof stays rock: only the drop leads up)
        // (under the one sea of a newer world it is open to it from above, and clear of a face's edge as wide as the grid makes it there)
        let one = b.gen >= crate::world::SHELL_SEA;
        let high = if one { hall - 5.0 - down } else { high.min(hall - 5.0 - down) };
        let wide = if one { 1.5 * r } else { r };
        // (a ledge is cut off by the chasm past its middle; the chasm's domes run into one)
        let step = if ledge.is_some() { 0.8 * r } else { 0.9 * r };
        let next = (0..8).map(|n| a + if n % 2 == 0 { 1.0 } else { -1.0 } * ((n + 1) / 2) as f64 * 0.7).find_map(|t| {
            let (x, y) = (i + step * t.cos_same(), j + step * t.sin_same());
            let c = dome(face, x, y, down, r, high);
            (!p.off(x, y, wide) && p.fits(&c, kind, false)).then_some((t, x, y, c))
        });
        let Some((t, x, y, c)) = next else { break };
        axis.push(DVec3::new(x, y, down));
        balls.push(c);
        (a, i, j, floor, gone) = (t + (rng.f() - 0.5) * 0.9, x, y, down, gone + step);
    }
    if balls.len() >= 2 + LEDGES.len() + 2 {
        out.push(System { kind: k, face, axis, openings: Vec::new(), balls, mouths: Vec::new(), halls: Vec::new() });
    }
}

/// Systems without joint caves that come within `WALL` of another kind's cave (a passage breaking into a tall fissure
/// or hall would end in an unclimbable drop); asked of the whole list in order.
fn apart(mut all: Vec<System>, kinds: &[Kind]) -> Vec<System> {
    let cell = |c: &Cave| (c.face, (c.at.x / 32.0).floor() as i32, (c.at.y / 32.0).floor() as i32);
    let joint = |s: &System| kinds[s.kind as usize].shape == Shape::Joint;
    if !all.iter().any(joint) {
        return all;
    }
    let mut near: FxMap<(u8, i32, i32), Vec<Cave>> = FxMap::default();
    for c in all.iter().filter(|s| !joint(s)).flat_map(|s| &s.balls) {
        near.entry(cell(c)).or_default().push(*c);
    }
    // (two balls that near lie in neighbouring cells: the widest are a hall's 15 m and a chamber's 7)
    let meets = |c: &Cave| {
        let (f, x, y) = cell(c);
        (-1..=1).flat_map(|a| (-1..=1).map(move |d| (f, x + a, y + d))).filter_map(|q| near.get(&q)).flatten().any(|o| {
            (o.at - c.at).truncate().length() < o.r + c.r + WALL && c.at.z - c.floor - WALL < o.at.z + o.h && o.at.z - o.floor - WALL < c.at.z + c.h
        })
    };
    all.retain(|s| !joint(s) || !s.balls.iter().any(meets));
    all
}

/// Dry karst system near (i, j) (generation 3, 0161-karst-caves): a main passage down the water table's slope (toward
/// the valley or coast it drains to), at or just over the table, near-level, with tributary branches up the slope and a
/// hall where one leaves. Ends where its limestone, depth window or dry ground ends, where its floor would fall under
/// the table, near water, a seam, or within `WALL` of another passage (a branch may come near its parent for `FORK`
/// metres). Sinkholes where limestone reaches the soil: a bowl and a shaft down to the passage. No sinkhole, no system
/// (nothing would lead in).
fn karst(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, i: f64, j: f64, out: &mut Vec<System>) {
    let first = p.next;
    let mut sys = System { kind: k, face: p.face, axis: Vec::new(), openings: Vec::new(), balls: Vec::new(), halls: Vec::new(), mouths: Vec::new() };
    let (w, hgt) = (lerp(rng, kind.width), lerp(rng, kind.height));
    let len = lerp(rng, kind.length) as usize;
    if !passage(p, kind, k, rng, i, j, None, len, 2, w, hgt, &mut sys) || sys.openings.is_empty() && sys.mouths.is_empty() {
        p.forget(first);
        return;
    }
    out.push(sys);
}

/// One passage of a karst system, put in `sys` if it is at least `MIN_RUN` metres long (and its sinkholes, its
/// halls and its branches after it); `fork` a branch's parent passage, heading, floor and side.
#[allow(clippy::too_many_arguments)]
fn passage(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, mut i: f64, mut j: f64, fork: Option<(usize, f64, f64, f64)>, len: usize, branches: u32, w: f64, hgt: f64, sys: &mut System) -> bool {
    let (b, face, sea) = (p.b, p.face, shore(p.b));
    let id = p.next;
    p.next += 1;
    // a round arch over a flat floor: the ball's lower quarter of the height cut flat
    let (r, hz, fl) = (w / 2.0, 0.75 * hgt, 0.25 * hgt);
    let phase = rng.f() * std::f64::consts::TAU;
    // along the slope's contour, one way or the other: the main passage leaning down it (toward where it drains),
    // a tributary up it
    let along = fork.map_or(if rng.f() < 0.5 { 1.0 } else { -1.0 }, |f| f.3);
    let lean = along * (std::f64::consts::FRAC_PI_2 + if fork.is_some() { 0.6 } else { -0.35 });
    let (mut a, mut floor) = match fork {
        Some((_, a, f, _)) => (a, Some(f)),
        None => {
            let (gx, gy) = p.grad_over(i, j, FLANK);
            ((-gy).atan2_same(-gx) + lean, None)
        }
    };
    // across the passage at (i, j) (its middle and a radius out four ways): the lowest ground and the highest
    // water table, the floor's height to keep over it
    let across = |p: &mut Probe, i: f64, j: f64| {
        [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].iter().fold((f64::MAX, f64::MIN), |(g, t), &(x, y)| {
            let (ci, cj) = ((i + x).floor() as i32, (j + y).floor() as i32);
            (g.min(p.col(ci, cj).1), t.max(p.table(ci, cj)))
        })
    };
    // where a passage can run: dry, of the kind's province, its host from its floor over the water table to over
    // its roof, the roof under the soil band with a metre and a half to spare
    let runs = |p: &mut Probe, i: f64, j: f64| {
        let (rock, _, wet) = p.col(i.floor() as i32, j.floor() as i32);
        let (ground, t) = across(p, i, j);
        let t = t + LIFT;
        !wet && kind.provinces.contains(&rock.province) && (hgt + BAND + 1.5..=kind.depth[1]).contains(&(ground - t)) && [t + 0.5, t + hgt + 0.5].iter().all(|&m| kind.hosts.contains(&b.rock(rock, m as f32, 0)))
    };
    // a start seeks the band of the slope where the passage can run: up it where the table lies too near the
    // ground, down it where the ground stands so high that the table lies over the limestone
    if fork.is_none() {
        for _ in 0..160 {
            if runs(p, i, j) {
                break;
            }
            let (rock, _, wet) = p.col(i.floor() as i32, j.floor() as i32);
            if wet || !kind.provinces.contains(&rock.province) {
                return false;
            }
            let (ground, t) = across(p, i, j);
            let (gx, gy) = p.grad_over(i, j, FLANK);
            let g = gx.hypot_same(gy).max(1e-9);
            let up = if ground - t - LIFT < hgt + BAND + 1.5 { 1.0 } else { -1.0 };
            (i, j) = (i + up * gx / g, j + up * gy / g);
        }
    }
    let (mut axis, mut balls, mut forks) = (Vec::new(), Vec::new(), Vec::new());
    for step in 0..len {
        if p.off(i, j, r) || p.crowds(i, j, r, fork.map(|f| f.0).filter(|_| step < FORK)) {
            break;
        }
        let ground = p.r(i, j);
        if ground - sea < DRY + hgt || p.wet(i, j) {
            break;
        }
        let (_, table) = across(p, i, j);
        let f = floor.map_or(table + LIFT, |f: f64| f + (table + LIFT - f).clamp(-KARST_STEP, KARST_STEP));
        if f < table || !(kind.depth[0]..=kind.depth[1]).contains(&(ground - f)) {
            break;
        }
        let c = Cave { face, at: DVec3::new(i, j, b.layer_of(f) + fl), r, h: hz, floor: fl, kind: k };
        if !p.fits(&c, kind, false) {
            break;
        }
        floor = Some(f);
        axis.push(DVec3::new(i, j, f));
        balls.push(c);
        if branches > 0 && step > FORK && rng.f() < kind.branch / 100.0 {
            forks.push((axis.len() - 1, if rng.f() < 0.5 { 1.0 } else { -1.0 }));
        }
        // along the contour with its lean, winding; where the limestone or the depth ends 8 m ahead, toward the
        // nearest heading where it goes on (the gallery keeps to the rock the water table lies in)
        let (gx, gy) = p.grad_over(i, j, FLANK);
        let want = (-gy).atan2_same(-gx) + lean + 0.35 * (step as f64 / 19.0 + phase).sin_same();
        let turn = [0.0, 0.5, -0.5, 1.0, -1.0, 1.5, -1.5].into_iter().find(|t| runs(p, i + 8.0 * (want + t).cos_same(), j + 8.0 * (want + t).sin_same())).unwrap_or(0.0);
        a += wrap(want + turn - a).clamp(-0.15, 0.15);
        (i, j) = (i + a.cos_same(), j + a.sin_same());
    }
    let n = axis.len();
    if n < MIN_RUN {
        return false;
    }
    p.keep(id, &axis, &vec![r; n]);
    let base = sys.axis.len();
    sys.axis.extend(&axis);
    sys.balls.extend(&balls);
    // the sinkholes: the first within a third of the spacing, then at least the spacing apart, where one fits
    let mut s = (kind.skylight * 0.3 * rng.f()) as usize;
    while s < n {
        if let Some(cs) = sinkhole(p, kind, k, rng, &balls[s], id) {
            sys.openings.push((base + s, base + s));
            sys.balls.extend(cs);
            s += (kind.skylight * (1.0 + 0.5 * rng.f())) as usize;
        } else {
            s += 3;
        }
    }
    for (_, m, side) in mouths(p, kind, &axis, &vec![r; n], hgt / r, Some(id), |i, j, f, r| Cave { face, at: DVec3::new(i, j, b.layer_of(f) + fl), r, h: hz, floor: fl, kind: k }) {
        p.keep(id, &side.iter().map(|c| c.at).collect::<Vec<_>>(), &side.iter().map(|c| c.r).collect::<Vec<_>>());
        sys.mouths.push((m, sys.balls.len()..sys.balls.len() + side.len()));
        sys.balls.extend(side);
    }
    // halls where the roof broke down: along the passage, where there is room under the ground and limestone
    // over the floor for the least hall (checked first in the middle column), `HALLS` metres apart at least
    let room = |p: &mut Probe, q: DVec3| {
        let (rock, ground, _) = p.col(q.x.floor() as i32, q.y.floor() as i32);
        ground - q.z >= kind.hall_height[0] + BAND + 0.5 && (0..kind.hall_height[0].ceil() as i32).all(|m| kind.hosts.contains(&b.rock(rock, (q.z + m as f64 + 0.5) as f32, 0)))
    };
    let mut s = HALLS / 3;
    while s + 10 < n {
        match room(p, axis[s]).then(|| hall(p, kind, k, rng, &axis, s, id)).flatten() {
            Some(h) => {
                p.keep(id, &[axis[s]], &[h.r]);
                sys.halls.push(sys.balls.len());
                sys.balls.push(h);
                s += HALLS;
            }
            None => s += 4,
        }
    }
    for (q, side) in forks {
        let back = axis[q] - axis[q.saturating_sub(2)];
        let heading = back.y.atan2_same(back.x) + std::f64::consts::PI + side * (0.6 + 0.4 * rng.f());
        if let Some(h) = room(p, axis[q]).then(|| hall(p, kind, k, rng, &axis, q, id)).flatten() {
            p.keep(id, &[axis[q]], &[h.r]);
            sys.halls.push(sys.balls.len());
            sys.balls.push(h);
        }
        let (w2, h2) = ((w * 0.85).max(kind.width[0]), (hgt * 0.9).max(kind.height[0]));
        passage(p, kind, k, rng, axis[q].x, axis[q].y, Some((id, heading, axis[q].z, side)), len / 2, branches - 1, w2, h2, sys);
    }
    true
}

/// A sinkhole over passage ball c, if one fits there: a bowl `sinkhole` wide at the ground (deeper where the ground
/// slopes, so that all of it is open) and a shaft `shaft` wide from it down to the passage.
fn sinkhole(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, c: &Cave, id: usize) -> Option<[Cave; 2]> {
    let (b, face) = (p.b, p.face);
    // (first, cheaply: the limestone reaches up to the soil band in the middle column, and it is dry)
    let (rock, ground, wet) = p.col(c.at.x.floor() as i32, c.at.y.floor() as i32);
    if wet || !kind.hosts.contains(&b.rock(rock, (ground - BAND - 0.5) as f32, 0)) {
        return None;
    }
    let wb = lerp(rng, kind.sinkhole);
    let rb = wb / 2.0 + 0.5;
    let ring = (0..16).map(|q| q as f64 * std::f64::consts::TAU / 16.0).flat_map(|t| [0.5, 1.0].map(|s| (s * rb * t.cos_same(), s * rb * t.sin_same())));
    let gs: Vec<f64> = std::iter::once((0.0, 0.0)).chain(ring).map(|(x, y)| p.r(c.at.x + x, c.at.y + y)).collect();
    let (lo, hi) = gs.iter().fold((f64::MAX, f64::MIN), |(l, h), &g| (l.min(g), h.max(g)));
    let depth = (wb / 4.0).max((hi - lo + 1.5) / 0.5);
    let bowl = Cave { face, at: DVec3::new(c.at.x, c.at.y, b.layer_of(hi) + 0.5), r: rb, h: depth, floor: depth, kind: k };
    let zg = b.layer_of(ground) + 1.0;
    let shaft = Cave { face, at: DVec3::new(c.at.x, c.at.y, zg), r: lerp(rng, kind.shaft) / 2.0, h: 1.6 * (zg - c.at.z), floor: zg - c.at.z, kind: k };
    // (a bowl and a shaft keep their wall from other passages as a passage does, and are kept for those after)
    if p.crowds(c.at.x, c.at.y, rb, Some(id)) || !p.fits(&bowl, kind, true) || !p.fits(&shaft, kind, true) {
        return None;
    }
    p.keep(id, &[c.at, c.at], &[rb, shaft.r]);
    Some([bowl, shaft])
}

/// Hall at passage point q (where branch `id` leaves): flat-floored, `hall` wide and `hall_height` high; a try shrinks
/// it 2 m and 1 m until the least, if it does not fit the limestone, clears other passages, or stands over `STEP`
/// layers off the floor (a climb of one block); none if even the least fails.
fn hall(p: &mut Probe, kind: &Kind, k: u8, rng: &mut Rng, axis: &[DVec3], at: usize, id: usize) -> Option<Cave> {
    let (b, face, q) = (p.b, p.face, axis[at]);
    let (mut wd, mut ht) = (lerp(rng, kind.hall), lerp(rng, kind.hall_height));
    // the lowest cell over a floor's radius (`Cave::span`'s rule for a flat-floored ball)
    let layer = |f: f64| (b.layer_of(f) - 0.5).ceil() as i32;
    loop {
        let r = wd / 2.0;
        // its floor flat at the passage's, or over the highest water table under it
        let f = [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)].iter().map(|&(x, y)| p.table((q.x + x).floor() as i32, (q.y + y).floor() as i32) + LIFT).fold(q.z, f64::max);
        // the passage's floors under it (a metre over its rim)
        let (lo, hi) = axis.iter().filter(|a| (a.truncate() - q.truncate()).length() <= r + 1.0).fold((i32::MAX, i32::MIN), |(l, h), a| (l.min(layer(a.z)), h.max(layer(a.z))));
        let c = Cave { face, at: DVec3::new(q.x, q.y, b.layer_of(f) + 1.0), r, h: ht - 1.0, floor: 1.0, kind: k };
        if layer(f) - lo <= STEP && hi - layer(f) <= STEP && !p.off(q.x, q.y, r) && !p.crowds(q.x, q.y, r, Some(id)) && p.fits(&c, kind, false) {
            return Some(c);
        }
        if wd <= kind.hall[0] && ht <= kind.hall_height[0] {
            return None;
        }
        (wd, ht) = ((wd - 2.0).max(kind.hall[0]), (ht - 1.0).max(kind.hall_height[0]));
    }
}

/// The cells (i, j, layer) under the generated ground that ball c hollows: `col_caves`'s rule.
pub fn cells(b: &Body, c: &Cave) -> Vec<(i32, i32, i32)> {
    cells_with(b, c, |i, j| b.col_height(c.face, i, j))
}

/// `cells`, the ground's radius of a column from `ground`.
fn cells_with(b: &Body, c: &Cave, mut ground: impl FnMut(i32, i32) -> f64) -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    let r = c.r.ceil() as i32 + 1;
    let (ci, cj) = (c.at.x.floor() as i32, c.at.y.floor() as i32);
    for (i, j) in (ci - r..=ci + r).flat_map(|i| (cj - r..=cj + r).map(move |j| (i, j))) {
        if let Some((lo, hi)) = c.span(i, j) {
            let g = ground(i, j);
            out.extend((lo..hi).take_while(|&z| b.layer_r(z as f64 + 0.5) < g).map(|z| (i, j, z)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each kind's face walks timed one by one on the 4 km planet (`systems_of` runs them side by side, so its
    /// load is the slowest's); by hand: cargo test -p engine --profile play --lib cave_walk_cost -- --ignored --nocapture.
    #[test]
    #[ignore]
    fn cave_walk_cost() {
        let w = crate::world::World::baked(6144, crate::bodies::moon_columns(6144), 1337);
        let b = &w.bodies[0];
        let seed = b.baked_seed().unwrap();
        let t = std::time::Instant::now();
        let all = systems(b, seed);
        println!("systems: {:.2} s, {} systems", t.elapsed().as_secs_f64(), all.len());
        let t = std::time::Instant::now();
        let bounds = start_bounds(b, &CAVES.kinds);
        println!("the ground's bounds: {:.3} s", t.elapsed().as_secs_f64());
        for (k, kind) in CAVES.kinds.iter().enumerate().filter(|(_, kind)| walked(b, kind)) {
            let ms: Vec<String> = (0..6u8).map(|f| {
                let (t, mut out) = (std::time::Instant::now(), Vec::new());
                walk_face(b, seed, k, kind, f, bounds.as_ref(), false, &mut out);
                format!("{:.0}", t.elapsed().as_secs_f64() * 1e3)
            }).collect();
            println!("{} ({:?}, spacing {}): faces {} ms", kind.name, kind.shape, kind.spacing, ms.join(" "));
        }
    }

    /// Cave systems of the real planets (`systems`: karst, tubes, fissures, sea and hillside caves; the 768 planet has
    /// no mantle, so none), pinned for `CACHE_VERSION`: Terra's and Luna's (a start every 24 columns). Terra's changed
    /// with map version 24 (ADR 0465: caves read the water table; cached by map hash, no new `CACHE_VERSION`), and
    /// again at `CACHE_VERSION` 6: no cave keeps off the spawn (developer, 2026-12-18), and with map version 25 (`crate::same`; an older world's caves
    /// are walked with the system's maths, so its kept ones hold and `CACHE_VERSION` stayed).
    #[test]
    fn a_planet_with_a_mantle_walks_the_caves_it_did() {
        let w = crate::world::World::baked(1536, crate::bodies::moon_columns(1536), 7);
        assert!(w.bodies[0].mantle > 0);
        let mut dense = CAVES.kinds.clone();
        // (the other worlds' drawn kinds, all after these, have tests of their own: `hollows`)
        dense.retain(|k| !k.shape.drawn());
        dense.iter_mut().for_each(|k| k.spacing = 24);
        let luna = &w.bodies[1];
        let balls: [Vec<Cave>; 2] = [make(&w.bodies[0], w.bodies[0].baked_seed().unwrap()), systems_of(luna, luna.baked_seed().unwrap(), &dense).into_iter().flat_map(|s| s.balls).collect()];
        assert!(balls.iter().all(|b| !b.is_empty()));
        let got = balls.map(|b| b.iter().fold(START, |h, c| crate::world::fnv(h, &[c.at.x, c.at.y, c.at.z, c.r, c.h, c.floor].map(f64::to_le_bytes).concat())));
        assert_eq!(got, [0x814c9c08afcc53f9, 0xa0cb91e1326efa2f], "{got:#x?}: the walk gives other caves than it did: bump CACHE_VERSION, then write these numbers here (the same on every system)");
    }

    /// A world from before `world::SAME_MATHS` keeps its caves to the bit: walked with the system's maths, on whatever thread
    /// they are made (a height 1e-5 m off sends one walk in some thousand another way).
    #[test]
    fn an_older_worlds_caves_are_walked_as_they_were() {
        use crate::world::{World, SAME_MATHS};
        for (gen, system) in [(SAME_MATHS - 1, true), (SAME_MATHS, false)] {
            let w = World::baked_warp(1536, crate::bodies::moon_columns(1536), 7, 0.0, gen);
            let b = &w.bodies[0];
            // (a volcano's hollows are its own, and take the walks' at its foot)
            let own: usize = b.craters().iter().map(|c| b.crater_caves(c).len()).sum();
            let made = |s: bool| -> std::collections::HashSet<[u64; 3]> {
                let make = || make(b, b.baked_seed().unwrap());
                let caves = if s { crate::same::system(make) } else { make() };
                caves.iter().map(|c| [c.at.x, c.at.y, c.h].map(f64::to_bits)).collect()
            };
            let other = |s: bool| {
                let made = made(s);
                b.caves.iter().filter(|c| !made.contains(&[c.at.x, c.at.y, c.h].map(f64::to_bits))).count()
            };
            assert_eq!(other(system), own, "generation {gen}: its caves are the walk's and its volcanoes'");
            assert!(other(!system) > own, "the two maths differ here, or this tests nothing");
        }
    }

    #[test]
    fn the_caves_cache_gives_back_what_the_walk_gave() {
        let w = crate::world::World::baked(768, crate::bodies::moon_columns(768), 9091);
        let b = &w.bodies[0];
        let seed = b.baked_seed().unwrap();
        let map_hash = b.map().unwrap().hash;
        let path = cache_file(b, seed, map_hash);
        let _ = std::fs::remove_file(&path);
        // an older build's caves of the same map, dropped when the new ones are kept; another map's stay
        let dir = path.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join(path.file_name().unwrap().to_str().unwrap().replace(&format!("-v{CACHE_VERSION}.bin"), "-v0.bin"));
        let other = dir.join(format!("caves-{seed}-{}-g{}-{:016x}-r0-v0.bin", b.n, b.gen, !map_hash));
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let fresh = make(b, seed);
        let is = fresh.iter().fold(START, |h, c| crate::world::fnv(h, &[c.at.x, c.at.y, c.at.z, c.r, c.h, c.floor].map(f64::to_le_bytes).concat()));
        assert_eq!(is, 0x5f51_9f10_fc4f_611e, "{is:#x}: the walk gives other caves than it did: bump CACHE_VERSION (a kept cache would hold the old ones), then write this number here");
        // the walk's caves kept, and the same ones read back
        let kept = make_cached(b, seed);
        assert!(path.exists(), "the walk's caves are kept beside the maps");
        assert!(!old.exists() && other.exists(), "the old rules' caves go, another map's stay");
        let _ = std::fs::remove_file(&other);
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let again = make_cached(b, seed);
        let after = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(before, after, "the second load reads the cache, it does not walk again");
        for got in [&kept, &again] {
            assert_eq!(got.len(), fresh.len(), "{} caves as walked", fresh.len());
            assert!(got.iter().zip(&fresh).all(|(a, b)| a.face == b.face && a.at == b.at && a.r == b.r && a.h == b.h && a.floor == b.floor && a.kind == b.kind), "the caves to the bit");
        }
        // a cache of another map (or a torn one) is walked past, not trusted
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[13] ^= 0xff;
        std::fs::write(&path, &bytes).unwrap();
        let rebuilt = make_cached(b, seed);
        assert_eq!(rebuilt.len(), fresh.len(), "a cache of another map is not read");
        let whole = std::fs::read(&path).unwrap();
        assert_eq!(whole.len(), HEADER + PER * fresh.len() + 8, "and is written anew");
        // one bit of a cave turned, the end torn off, or more behind it: none is read
        let mut bit = whole.clone();
        bit[HEADER + 5] ^= 1;
        for bad in [bit, whole[..whole.len() - 3].to_vec(), [&whole[..], &[0; 4]].concat()] {
            std::fs::write(&path, &bad).unwrap();
            assert!(read_cache(&path, b, map_hash).is_none(), "{} bytes of {}", bad.len(), whole.len());
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn two_widest_round_tubes_converging_keep_the_full_wall() {
        let b = Body::new(DVec3::ZERO, 256, 1);
        let mut p = Probe::new(&b, 0, None, false);
        let r = CAVES.kinds.iter().filter(|k| k.shape == Shape::Tube && k.generations[0] >= 2).map(|k| k.width[1]).fold(0.0, f64::max) / 2.0;
        assert!(r >= 3.5, "the widest round tube {r} m in radius");
        // tube 0 just under j = 0 (the bottom of a grid cell, the far side from tube 1); tube 1 comes in at 30
        // degrees, a tenth of a metre a step
        let axis: Vec<DVec3> = (0..200).map(|i| DVec3::new(i as f64 * 0.5, -0.05, 0.0)).collect();
        p.keep(0, &axis, &vec![r; axis.len()]);
        let mut t = 0.0;
        loop {
            let (i, j) = (60.0 - t * 0.866, 40.0 - t * 0.5);
            if p.crowds(i, j, r, Some(1)) {
                break;
            }
            let d = j + 0.05;
            assert!(d >= r + r + WALL - 0.11, "tube 1 not stopped at {d:.2} m from tube 0's axis (wall {:.2} m)", d - 2.0 * r);
            t += 0.1;
        }
    }

    #[test]
    fn the_caves_file_loads_and_a_broken_one_is_refused_and_says_why() {
        let k = &CAVES.kinds;
        use crate::world::{LANDMARKS, SHELL_SEA};
        // (the other worlds' come after all of these)
        assert!(k[13..].iter().all(|k| (k.shape.drawn() || k.shape == Shape::Abyss) && [[LANDMARKS, 255], [LANDMARKS, SHELL_SEA - 1], [SHELL_SEA, 255]].contains(&k.generations)));
        assert_eq!(k[..13].iter().map(|k| (k.name.as_str(), k.shape, k.generations)).collect::<Vec<_>>(), [("lava tube", Shape::Tube, [1, 1]), ("fissure", Shape::Fissure, [1, 255]), ("lava tube", Shape::Tube, [2, 255]), ("karst", Shape::Karst, [3, 255]), ("lunar lava tube", Shape::Tube, [4, 255]), ("sea cave", Shape::Sea, [19, 255]), ("karst cave", Shape::Hill, [20, 255]), ("lava cave", Shape::Hill, [20, 255]), ("rock shelter", Shape::Hill, [20, 255]), ("joint cave", Shape::Joint, [32, 255]), ("martian lava tube", Shape::Tube, [5, 255]), ("mercurian lava tube", Shape::Tube, [35, 255]), ("ice sea", Shape::Under, [1, SHELL_SEA - 1])]);
        // Luna's (0166-luna-ore-and-caves): her mare basalt, her body's; every other kind the home's
        let luna = crate::bodies::moon(&crate::bodies::BODIES).unwrap();
        assert_eq!((k[4].hosts.clone(), k[4].provinces.clone(), k[4].bodies[0]), (vec![crate::blocks::BLOCKS.id("mare basalt")], vec![crate::bake::rock::LUNA_MARE], luna));
        assert_eq!((k[10].bodies[0], k[10].provinces.clone()), (crate::bodies::find("mars").unwrap(), vec![crate::bake::rock::MARS_LAVA]));
        assert!(k.iter().enumerate().all(|(i, k)| i == 4 || i == 10 || ["mercurian lava tube", "ice sea", "ice sea trench", "ice sea chasm"].contains(&k.name.as_str()) || k.shape.drawn() || k.bodies == [0]));
        let skylit = include_str!("../../../data/caves.toml").replace("shape = \"sea\"", "shape = \"sea\"
skylight = 50.0");
        assert!(Kinds::parse(&skylit).err().unwrap().contains("a sea cave has no skylight"));
        let mixed = include_str!("../../../data/caves.toml").replace("provinces = [\"mare\"]", "provinces = [\"mare\", \"rift\"]");
        assert!(Kinds::parse(&mixed).err().unwrap().contains("one body's"));
        assert_eq!((k[3].hosts.clone(), k[3].provinces.clone()), (vec![crate::blocks::BLOCKS.id("limestone")], vec![crate::bake::rock::NAMES.iter().position(|n| *n == "basin").unwrap() as u8]));
        for t in [&k[0], &k[2]] {
            assert_eq!(t.hosts, [crate::blocks::BLOCKS.id("basalt")]);
            assert_eq!(t.provinces, [crate::bake::rock::RIFT, crate::bake::rock::ARC]);
        }
        let good = include_str!("../../../data/caves.toml").replace("\r\n", "\n");
        for (from, to, says) in [
            ("hosts = [\"basalt\"]", "hosts = [\"basalts\"]", "no rock 'basalts'"),
            ("hosts = [\"basalt\"]", "hosts = [\"dirt\"]", "no rock 'dirt'"),
            ("provinces = [\"rift\"", "provinces = [\"rifts\"", "no province 'rifts'"),
            ("depth = [4.5, 16.0]", "depth = [16.0, 4.5]", "depth"),
            ("depth = [4.5, 16.0]", "depth = [4.5, 400.0]", "depth"),
            ("width = [3.2, 8.5]", "width = [8.5, 3.2]", "width"),
            ("skylight = 200.0\n", "", "skylight"),
            ("open = 0.35\n", "open = 0.35\nskylight = 9.0\n", "only a tube"),
            ("length = [165.0, 760.0]", "length = [20.0, 760.0]", "at least 40"),
            ("generations = [1, 1]", "generations = [2, 1]", "generations"),
            ("generations = [1, 1]", "generations = [0, 1]", "generations"),
            ("hall = [10.0, 30.0]", "hall = [30.0, 10.0]", "hall"),
            ("hall = [10.0, 30.0]", "hall = [10.0, 90.0]", "hall"),
            ("shaft = [3.0, 5.0]\n", "", "a karst has"),
            ("shaft = [3.0, 5.0]\n", "shaft = [3.0, 5.0]\ntrench = 0.2\n", "no trench, slope or open"),
            ("sinkhole = [9.0, 18.0]", "sinkhole = [4.0, 18.0]", "sinkhole"),
            ("open = 0.35\n", "open = 0.35\nhall = [10.0, 20.0]\n", "only a karst's"),
        ] {
            let e = Kinds::parse(&good.replacen(from, to, 1)).err().unwrap_or_else(|| panic!("{from} -> {to} loads"));
            assert!(e.contains(says), "{from} -> {to}: {e}");
        }
        // the drawn kinds' own rows
        let whole = &good[good.find("[[kind]]\nname = \"sponge\"").unwrap()..];
        let whole = &whole[..whole[1..].find("[[kind]]").unwrap() + 1];
        for (from, to) in [("bodies = [\"Hyperion\"]", "bodies = [\"Hyperian\"]"), ("bodies = [\"Hyperion\"]", "")] {
            assert!(whole.contains(from) && Kinds::parse(&good.replacen(whole, &whole.replacen(from, to, 1), 1)).is_err(), "{to} loads");
        }
        // A cave's kind is a byte, `Cave::BALL` of it taken.
        let fissure = &good[good.find("[[kind]]\nname = \"fissure\"").unwrap()..];
        let fissure = &fissure[..fissure.find("\n#").unwrap() + 1];
        let many = good.clone() + &fissure.repeat(Cave::BALL as usize + 1 - CAVES.kinds.len());
        let e = Kinds::parse(&many).err().expect("too many kinds load");
        assert!(e.contains("at most 255"), "{e}");
        assert!(Kinds::parse(&(good.clone() + &fissure.repeat(Cave::BALL as usize - CAVES.kinds.len()))).is_ok(), "255 kinds are refused");
    }
}

/// How findable a body's caves are (ADR 0237): mouths away from sea per km2 of land (land every 8th column each way),
/// median mouth-to-mouth distance, and median from every 128th land column to its nearest mouth.
#[derive(Debug)]
pub struct MouthStats {
    pub land_km2: f64,
    pub inland: usize,
    pub per_km2: f64,
    pub gap_m: f64,
    pub reach_m: f64,
}

pub fn mouth_stats(b: &Body, sys: &[System]) -> MouthStats {
    let sea = b.radius - SEA_DEPTH;
    let land = |s: i32| (0..6u8).flat_map(move |f| (s / 2..b.n).step_by(s as usize).flat_map(move |i| (s / 2..b.n).step_by(s as usize).map(move |j| (f, i, j)))).filter(move |&(f, i, j)| b.col_height(f, i, j) > sea);
    let land_km2 = land(8).count() as f64 * 64.0 / 1e6;
    let ms: Vec<DVec3> = sys.iter().filter(|s| CAVES.kinds[s.kind as usize].shape != Shape::Sea).flat_map(|s| s.mouths.iter().map(|m| b.dir(s.face as usize, m.0.x, m.0.y))).collect();
    let nearest = |d: DVec3, skip: Option<usize>| ms.iter().enumerate().filter(|(k, _)| Some(*k) != skip).map(|(_, &m)| crate::same::angle(m, d)).fold(f64::INFINITY, f64::min) * b.radius;
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f64::INFINITY)
    };
    let gap_m = median(ms.iter().enumerate().map(|(k, &m)| nearest(m, Some(k))).collect());
    let reach_m = median(land(128).map(|(f, i, j)| nearest(b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), None)).collect());
    MouthStats { land_km2, inland: ms.len(), per_km2: ms.len() as f64 / land_km2.max(1e-9), gap_m, reach_m }
}

/// Every cave of a baked planet, in a fixed order.
pub fn make(b: &Body, seed: u64) -> Vec<Cave> {
    if !cavernous(b) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let n = b.n;
    let home = b.rock_body() == 0;
    // a planet with the mantle has the karst of data/caves.toml in the limestone instead
    // (0161-karst-caves); the tubes here are only a planet's without the mantle, so such a planet makes none here
    // (one without the mantle, a small one, has no kind of data/caves.toml and keeps both worms). These worms are
    // the home's provinces' (`rocks.toml` `caves`); another body has only the kinds of data/caves.toml.
    for face in (0..6).filter(|_| home && b.mantle == 0) {
        for cy in 0..n / SPACING {
            for cx in 0..n / SPACING {
                let mut rng = Rng(seed ^ 0xca5e ^ (face as u64) << 52 ^ (cx as u64) << 26 ^ cy as u64);
                let (i, j) = ((cx * SPACING) as f64 + rng.f() * SPACING as f64, (cy * SPACING) as f64 + rng.f() * SPACING as f64);
                let d = b.dir(face, i, j);
                let rock = b.rock_at(face, i, j, d);
                let Some(p) = ROCKS.provinces.get(rock.province as usize) else { continue };
                let worm = match p.caves {
                    Caves::Limestone if rng.f() < 0.5 => Worm::Limestone,
                    // a planet with the mantle has the lava tubes of data/caves.toml instead
                    Caves::Tubes if b.mantle == 0 && rng.f() < 0.7 => Worm::Tube,
                    _ => continue,
                };
                let a = rng.f() * std::f64::consts::TAU;
                let len = match worm {
                    Worm::Limestone => 50 + (rng.f() * 110.0) as usize,
                    Worm::Tube => 30 + (rng.f() * 80.0) as usize,
                };
                walk(b, &mut rng, worm, face, i, j, a, len, 2, &mut out);
            }
        }
    }
    // (the home's kinds come with its mantle; another body's need none)
    if b.mantle > 0 || !home {
        out.extend(systems(b, seed).into_iter().flat_map(|s| s.balls));
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Worm {
    Limestone,
    Tube,
}

/// The caves' cache's version: a walk's rule changed in code is a new number (the test
/// `the_caves_cache_gives_back_what_the_walk_gave` fails until it is; the data files' own text is hashed with it, so
/// a row changed there misses the cache without a bump).
pub const CACHE_VERSION: u32 = 6;

/// Caves of a baked body, read from the cache beside the maps if present, else walked and kept (the 8 km walk: 30 s of
/// load, measured 2026-12-06 at 250 s on the pool). A cache, not a format: any mismatch of map, generation, data or
/// code walks again.
pub fn make_cached(b: &Body, seed: u64) -> Vec<Cave> {
    if !cavernous(b) {
        return Vec::new();
    }
    let Some(map_hash) = b.map().map(|m| m.hash) else { return make(b, seed) };
    let path = cache_file(b, seed, map_hash);
    if let Some(caves) = read_cache(&path, b, map_hash) {
        return caves;
    }
    let caves = make(b, seed);
    write_cache(&path, b, map_hash, &caves);
    caves
}

/// Where a body's caves are kept (`saves/bakes`, beside the maps; a cache).
fn cache_file(b: &Body, seed: u64, map_hash: u64) -> std::path::PathBuf {
    std::path::PathBuf::from(crate::bake::DIR).join(format!("caves-{seed}-{}-g{}-{map_hash:016x}-r{:016x}-v{CACHE_VERSION}.bin", b.n, b.gen, rules_hash(b)))
}

const MAGIC: &[u8; 4] = b"TAVC";
/// magic, version, n, gen, the map's hash, the rules' hash, the count: `MAGIC.len() + 4 + 4 + 1 + 8 + 8 + 8`
const HEADER: usize = 4 + 4 + 4 + 1 + 8 + 8 + 8;
/// face, at, r, h, floor, kind
const PER: usize = 1 + 3 * 8 + 3 * 8 + 1;

/// `world::fnv`'s start.
const START: u64 = 0xcbf2_9ce4_8422_2325;

/// What the walk reads beside the map, hashed: the data files' text, the body's mantle, its spawn (which the biomes'
/// plants move, and no cave opens near), its grid's warp and `CACHE_VERSION`.
fn rules_hash(b: &Body) -> u64 {
    let text = [include_str!("../../../data/caves.toml"), include_str!("../../../data/rocks.toml"), include_str!("../../../data/bodies.toml")];
    let h = text.iter().fold(START, |h, s| crate::world::fnv(h, s.as_bytes()));
    let h = [b.spawn.x, b.spawn.y, b.spawn.z, b.warp].iter().fold(h, |h, v| crate::world::fnv(h, &v.to_le_bytes()));
    crate::world::fnv(crate::world::fnv(h, &b.mantle.to_le_bytes()), &CACHE_VERSION.to_le_bytes())
}

fn read_cache(path: &std::path::Path, b: &Body, map_hash: u64) -> Option<Vec<Cave>> {
    if std::env::var_os("NO_CAVE_CACHE").is_some() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < HEADER || &bytes[0..4] != MAGIC {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());
    if u32_at(4) != CACHE_VERSION || u32_at(8) != b.n as u32 || bytes[12] != b.gen || u64_at(13) != map_hash || u64_at(21) != rules_hash(b) {
        return None;
    }
    let count = u64_at(29);
    // whole and as written: its length, and the checksum at its end
    let end = bytes.len().saturating_sub(8);
    if count > 1 << 28 || end != HEADER + PER * count as usize || u64_at(end) != crate::world::fnv(START, &bytes[..end]) {
        return None;
    }
    let f64_at = |o: usize| f64::from_le_bytes(bytes[o..o + 8].try_into().unwrap());
    let mut out = Vec::with_capacity(count as usize);
    for k in 0..count as usize {
        let at = HEADER + k * PER;
        out.push(Cave {
            face: bytes[at],
            at: DVec3::new(f64_at(at + 1), f64_at(at + 9), f64_at(at + 17)),
            r: f64_at(at + 25),
            h: f64_at(at + 33),
            floor: f64_at(at + 41),
            kind: bytes[at + 49],
        });
    }
    Some(out)
}

/// Keeps the caves for the next load (a failed write is no error: the next load walks them again), and drops those
/// other rules or an older version made of the same map.
fn write_cache(path: &std::path::Path, b: &Body, map_hash: u64, caves: &[Cave]) {
    let mut out = Vec::with_capacity(HEADER + PER * caves.len() + 8);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    out.extend_from_slice(&(b.n as u32).to_le_bytes());
    out.push(b.gen);
    out.extend_from_slice(&map_hash.to_le_bytes());
    out.extend_from_slice(&rules_hash(b).to_le_bytes());
    out.extend_from_slice(&(caves.len() as u64).to_le_bytes());
    for c in caves {
        out.push(c.face);
        for v in [c.at.x, c.at.y, c.at.z, c.r, c.h, c.floor] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.push(c.kind);
    }
    out.extend_from_slice(&crate::world::fnv(START, &out).to_le_bytes());
    if std::fs::create_dir_all(crate::bake::DIR).is_err() {
        return;
    }
    let tmp = path.with_extension("bin.tmp");
    if std::fs::write(&tmp, &out).is_err() || std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    // (the name up to its rules' hash: the seed, the size, the generation and the map)
    let name = |p: &std::path::Path| p.file_name().and_then(|n| n.to_str()).map(str::to_string);
    let Some(map) = name(path).and_then(|n| Some(n[..n.rfind("-r")? + 2].to_string())) else { return };
    for e in std::fs::read_dir(crate::bake::DIR).into_iter().flatten().flatten() {
        if e.path() != path && e.path().extension().is_some_and(|x| x == "bin") && name(&e.path()).is_some_and(|n| n.starts_with(&map)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Water table at face point (i, j), metres over sea: ground height smoothed over 40 m, six tenths of it, and at least
/// 3 m under the ground there; no sea: minus infinity (dry all the way down).
pub fn water_table(b: &Body, face: usize, i: f64, j: f64) -> f64 {
    if b.sea.is_none() {
        return f64::NEG_INFINITY;
    }
    let over = |i: f64, j: f64| b.ground_r(face, i, j) - (b.radius - SEA_DEPTH);
    let smooth = [(0.0, 0.0), (40.0, 0.0), (-40.0, 0.0), (0.0, 40.0), (0.0, -40.0)].iter().map(|(a, c)| over(i + a, j + c)).sum::<f64>() / 5.0;
    (0.6 * smooth.max(0.0)).min(over(i, j) - 3.0)
}

/// One cave's balls from (i, j): a limestone system holds to the water table and ends where the limestone
/// does, a tube runs a few metres under the ground downhill; either ends near a seam or the sea.
#[allow(clippy::too_many_arguments)]
fn walk(b: &Body, rng: &mut Rng, worm: Worm, face: usize, mut i: f64, mut j: f64, mut a: f64, len: usize, branches: u32, out: &mut Vec<Cave>) {
    let (n, sea) = (b.n as f64, b.radius - SEA_DEPTH);
    let tube_depth = 3.0 + rng.f() * 3.0;
    let mut z = None::<f64>;
    for _ in 0..len {
        let r = match worm {
            Worm::Limestone if rng.f() < 0.06 => 3.5 + rng.f() * 2.0,
            Worm::Limestone => 1.6 + rng.f() * 1.8,
            Worm::Tube => 1.8 + rng.f() * 1.0,
        };
        if i < SEAM + r || j < SEAM + r || i > n - SEAM - r || j > n - SEAM - r {
            return;
        }
        let ground = b.ground_r(face, i, j);
        if ground - sea < DRY + r {
            return;
        }
        let want = match worm {
            Worm::Limestone => b.layer_of(sea + water_table(b, face, i, j)),
            // a skylight now and then: the tube's roof breaks the ground
            Worm::Tube if rng.f() < 0.03 => b.layer_of(ground - r * 0.5),
            Worm::Tube => b.layer_of(ground - tube_depth - r),
        };
        let zz = z.map_or(want, |z| z + (want - z).clamp(-0.5, 0.5));
        z = Some(zz);
        // still in the rock this cave is cut in
        let rock = b.rock_at(face, i, j, b.dir(face, i, j));
        let here = ROCKS.at(rock, b.layer_r(zz) as f32, 0);
        let fits = match worm {
            Worm::Limestone => here == crate::blocks::BLOCKS.id("limestone"),
            Worm::Tube => here == crate::blocks::BLOCKS.id("basalt"),
        };
        if !fits || zz - r < 1.0 {
            return;
        }
        out.push(Cave::ball(face as u8, DVec3::new(i, j, zz), r));
        if branches > 0 && rng.f() < 0.025 {
            let side = if rng.f() < 0.5 { 1.0 } else { -1.0 };
            let (turn, len) = (side * (0.8 + rng.f() * 0.8), 20 + (rng.f() * 40.0) as usize);
            walk(b, rng, worm, face, i, j, a + turn, len, branches - 1, out);
        }
        a += match worm {
            Worm::Limestone => (rng.f() - 0.5) * 0.7,
            // downhill, as lava ran
            Worm::Tube => {
                let slope = |da: f64| b.ground_r(face, i + 6.0 * (a + da).cos_same(), j + 6.0 * (a + da).sin_same());
                if slope(0.4) < slope(-0.4) { 0.15 } else { -0.15 }
            }
        };
        let step = 0.8 * r;
        (i, j) = (i + a.cos_same() * step, j + a.sin_same() * step);
    }
}
