//! The crust of the giant's largest moon (Ganymede), half of it ancient and half of it torn and made new. Every landform is one
//! the real moon has, the relief exaggerated as Terra's is:
//! - `crust`: **dark ground**, old dirty ice in great blocks that stand a little high, cut by arcs of furrows from an impact older
//!   than anything else on it; between the blocks **lanes** of bright ice, each lane a comb of ridges and grooves side by side
//!   for kilometres, one lane's comb running into the next at an angle; some lanes smooth, flooded with slush;
//! - `impacts`: craters on all of it, thickest on the dark ground; the young ones splash bright rays; pale flat **scars** of the
//!   oldest, whose walls the ice let sink; one great basin;
//! - `ice`: frost caps that reach far down, where the moon's own magnetic field lets the giant's rays through to the ice.
use crate::same::Same;
use super::jovian::{by_area, noise, smooth, way, Patches, Stats, Work};
use super::luna;
use super::land::Rng;
use super::{Map, Stage};
use glam::DVec3;
use std::f64::consts::TAU;

/// Changes whenever this bake makes other ground or bytes.
pub const VERSION: u32 = 641;

/// The kinds of ground, as they follow `FIRST` in `data/biomes.toml`, each with its colour on the globe.
pub const FIRST: u8 = super::crusts::first(VERSION);
pub const DARK: u8 = FIRST;
pub const GROOVED: u8 = FIRST + 1;
pub const SMOOTH: u8 = FIRST + 2;
pub const RAYS: u8 = FIRST + 3;
pub const SCAR: u8 = FIRST + 4;
pub const FROST: u8 = FIRST + 5;
pub const KINDS: [(&str, [u8; 3]); 6] = [
    ("old dark ice ground", [98, 86, 74]),
    ("grooved ice", [164, 158, 150]),
    ("smooth ice lane", [180, 178, 172]),
    ("bright rayed ice", [230, 232, 234]),
    ("pale ice scar", [150, 136, 118]),
    ("polar frost cap", [206, 214, 224]),
];
/// Its rock provinces (`data/rocks.toml`), and the one under each kind.
pub const PROVINCES: [(&str, [f32; 3]); 2] = [("old dark ice", [110.0, 95.0, 80.0]), ("torn bright ice", [205.0, 210.0, 215.0])];
pub fn province(kind: usize) -> usize {
    !matches!(FIRST + kind as u8, DARK | SCAR) as usize
}
/// The ground's mean, C (the real one's 110 K).
pub const GROUND_C: f32 = -163.0;
/// The columns of the size these numbers are for (its row's at a 4 km Terra): a larger one has as many to the square metre.
const BASE: i32 = 2560;

/// The lanes' mean height over the datum, m, and how much higher the dark blocks stand.
const LANES: f64 = 28.0;
const DARKER: f64 = 11.0;
/// The patches the ground is cut into, and the share of them that is dark.
const PATCHES: usize = 210;
const DARK_SHARE: f64 = 0.42;
/// The great basin's radius over the moon's.
const BASIN: f64 = 0.16;

/// The bake of a list (`super::check`ed for a moon), its stages in order.
pub fn run(stages: &[Stage], seed: i32, n: i32, age: f64, _high: f64) -> (Map, Stats) {
    assert!(stages[0] == Stage::Crust && !stages.contains(&Stage::Volcanism), "a crust of ice: {stages:?}");
    let mut w = crust(seed, n);
    for st in &stages[1..] {
        match st {
            Stage::Impacts => impacts(&mut w, age),
            Stage::Ice => frost(&mut w),
            _ => unreachable!("not a stage of this moon: {st:?}"),
        }
    }
    w.finish(VERSION, FIRST, KINDS.len(), Vec::new())
}

/// One patch: dark, or a lane with its grooves' way, their spacing (m) and how deep they are (m, 0: smooth).
struct Patch {
    dark: bool,
    across: DVec3,
    wave: f64,
    deep: f64,
    phase: f64,
}

fn crust(seed: i32, n: i32) -> Work {
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x6761_6e79);
    // (two at least: a patch ends where another begins)
    let count = by_area(PATCHES, n, BASE).max(2);
    let cut = Patches::new(count, &mut rng);
    // the dark blocks lie together in a few regions, as the real ones do
    let region = luna::noise(seed, 0xc1, 1.6, 2);
    let mut by: Vec<(f64, usize)> = cut.c.iter().enumerate().map(|(k, &c)| (noise(&region, c), k)).collect();
    by.sort_by(|a, b| b.0.total_cmp(&a.0));
    let dark: std::collections::BTreeSet<usize> = by[..(count as f64 * DARK_SHARE) as usize].iter().map(|b| b.1).collect();
    let patches: Vec<Patch> = (0..count)
        .map(|k| {
            let c = cut.c[k];
            let (a, wave, deep, phase, luck) = (rng.range(0.0, TAU), rng.range(17.0, 34.0), rng.range(2.8, 6.0), rng.range(0.0, TAU), rng.f());
            Patch { dark: dark.contains(&k), across: way(c, a), wave, deep: if luck < 0.18 { 0.0 } else { deep }, phase }
        })
        .collect();
    let furrows = rng.dir();
    let (bend, broad, fine) = (luna::noise(seed, 0xc2, 1.0 / 210.0, 3), luna::noise(seed, 0xc3, 1.0 / 300.0, 2), luna::noise(seed, 0xc4, 1.0 / 45.0, 3));
    let r = n as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt();
    let mut w = Work::new(seed, n, 0x4761_6e79, |p| {
        // (the edges wander, in long bends with small ones on them)
        let off = |by: f64| 62.0 * noise(&broad, p + DVec3::splat(by)) + 20.0 * noise(&bend, p - DVec3::splat(by));
        let (k, inside) = cut.at((p + DVec3::new(off(0.0), off(3000.0), off(7000.0))).normalize());
        let (q, edge) = (&patches[k], inside * r);
        let base = LANES + 4.0 * noise(&broad, p);
        if q.dark {
            // old and rough, with furrows in arcs round a point far off
            let far = p.normalize().dot(furrows).clamp(-1.0, 1.0).acos_same() * r + 14.0 * noise(&bend, p * 1.7);
            let f = (far / 74.0 * TAU).cos_same();
            let furrow = -5.0 * smooth(0.62, 1.0, f);
            (base + DARKER * smooth(0.0, 22.0, edge) + 3.4 * noise(&fine, p) + furrow, DARK)
        } else if q.deep == 0.0 {
            (base - 2.5 * smooth(0.0, 14.0, edge) + 0.5 * noise(&fine, p), SMOOTH)
        } else {
            // two combs, the finer riding on the coarser; each ridge steeper on one side
            let u = (p.dot(q.across) + 7.0 * noise(&bend, p)) / q.wave * TAU + q.phase;
            let comb = 0.75 * (u + 0.45 * u.sin_same()).sin_same() + 0.25 * (2.7 * u).sin_same();
            (base + q.deep * comb * smooth(2.0, 12.0, edge) - 4.5 * smooth(6.0, 0.0, edge) + 0.5 * noise(&fine, p), GROOVED)
        }
    });
    for (k, q) in patches.iter().enumerate() {
        w.mark(if q.dark { DARK } else if q.deep > 0.0 { GROOVED } else { SMOOTH }, cut.c[k], 0.5 * (4.0 * std::f64::consts::PI / count as f64).sqrt() * r);
    }
    w
}

fn impacts(w: &mut Work, age: f64) {
    let r = w.r;
    let ragged = luna::noise(w.seed, 0xc5, 1.0 / 80.0, 3);
    // the scars: where craters stood that the ice has let go flat, pale discs with a faint ring
    for _ in 0..by_area(16, w.n, BASE) {
        let c = w.rng.dir();
        let size = w.rng.range(70.0, 150.0);
        let level = w.height(c);
        w.dab(c, 1.3 * size, |p, dist, h, kind| {
            let x = dist / (size * (1.0 + 0.15 * noise(&ragged, p)));
            if x < 1.15 {
                let t = 0.85 * smooth(1.0, 0.7, x);
                *h = (*h as f64 * (1.0 - t) + t * level + 2.2 * smooth(0.12, 0.0, (x - 1.0).abs())) as f32;
            }
            if x < 1.0 {
                *kind = SCAR;
            }
        });
        w.mark(SCAR, c, size);
    }
    // the great basin: a flat floor, a raised ring, broken ground round it
    let c = loop {
        let c = w.rng.dir();
        if c.z.abs() < 0.75 {
            break c;
        }
    };
    let size = BASIN * r;
    let level = LANES - 24.0;
    w.dab(c, 2.0 * size, |p, dist, h, kind| {
        let x = dist / size * (1.0 + 0.08 * noise(&ragged, p));
        let ring = 21.0 * smooth(0.86, 1.02, x) * smooth(1.45, 1.06, x) * (0.7 + 0.7 * noise(&ragged, p * 2.2)).max(0.0);
        let t = smooth(1.02, 0.78, x);
        *h = (*h as f64 * (1.0 - t) + t * (level + 1.2 * noise(&ragged, p * 2.0)) + ring) as f32;
        if x < 0.92 {
            *kind = SMOOTH;
        } else if x < 1.35 {
            *kind = RAYS;
        }
    });
    w.mark(RAYS, c, size);
    // the craters since: a lane is half as old as the dark ground, so half of those that would lie on one never fell
    w.craters(0.45 * age, 10.0, 0.06, |w, c, d, t| {
        if t < 0.97 || d < 20.0 {
            return;
        }
        let rays: Vec<(f64, f64)> = (0..10).map(|_| (w.rng.range(0.0, TAU), w.rng.f())).collect();
        let (e1, e2) = (way(c, 0.0), way(c, 0.25 * TAU));
        w.dab(c, 4.5 * d, |p, dist, _, kind| {
            let (x, v) = (dist / (0.5 * d), p / p.length() - c);
            let phi = v.dot(e2).atan2_same(v.dot(e1));
            let on = rays.iter().any(|&(a, len)| ((phi - a + 1.5 * TAU).rem_euclid(TAU) - 0.5 * TAU).abs() < 0.04 + 0.22 / x && x < 2.5 + 6.0 * len);
            if x < 1.5 || on {
                *kind = RAYS;
            }
        });
        w.mark(RAYS, c, 0.5 * d);
    });
}

/// The caps: from some 50 degrees up, thin and patchy at their edge, more of it in the hollows.
fn frost(w: &mut Work) {
    let patch = luna::noise(w.seed, 0xc6, 1.0 / 130.0, 3);
    let r = w.r;
    for c in 0..w.land.g.n() {
        let d = w.land.g.d(c as u32);
        let low = (LANES - w.land.h[c] as f64) / 60.0;
        if d.z.abs() + 0.22 * noise(&patch, d * r) + low > 0.80 {
            w.land.kind[c] = FROST;
        }
    }
}
