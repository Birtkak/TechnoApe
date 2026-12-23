//! Client: the shipyard round a berth as it is drawn (ADR 0616, `engine::tether::yard`): jointed arms along both sides, the keel, walks and rails
//! between them, gangways folded back, cranes that go to and fro over it, a control tower beside its porch, and a hub on the elevator's tower with
//! braces to the first arms and solar wings behind. All of it stands clear of the berth, and of what is built round it but for thin struts.
//! shortcut: none of it is solid, as the elevator's own tower is not; make it cells of the yard's body if players want to walk on it.
use crate::tethers::{Shown, BIG};
use engine::tether::{Yard, YARD_OFF, YARD_PORCH, YARD_WIDE};
use glam::DVec3;

const RIB: &str = "yard rib";
const BAY: &str = "yard bay";
const GANGWAY: &str = "yard gangway";
const CRANE: &str = "yard crane";
const TROLLEY: &str = "yard trolley";
const TOWER: &str = "yard tower";
const HUB: &str = "yard hub";
const BRACE: &str = "yard brace";
const WING: &str = "yard wing";
/// About how far apart the arms stand, m, and how long the bay's model is.
const APART: f64 = 32.0;
const BAY_M: f64 = 16.0;
/// How far out an arm's knee is from the berth's middle, m, and the tower's middle.
const KNEE: f64 = 36.0;
const ASIDE: f64 = 52.0;
/// One crane a this much of berth, m; how long one takes to and fro along it, s, and its trolley across; how far the trolley goes, m.
const CRANE_M: f64 = 90.0;
const ALONG_S: f64 = 140.0;
const ACROSS_S: f64 = 47.0;
const REACH: f64 = 13.0;

/// What there is to draw of the yard `y` on `body`, whose berth is `long` m, `t` seconds on.
pub fn shown(body: usize, y: &Yard, long: f64, t: f64) -> Vec<Shown> {
    let across = y.up.cross(y.along);
    // a model on the yard: `x` m along it and `out` m over from the berth's middle, its own x that way
    let put = |name, x: f64, out: f64, way: DVec3, stretch: f64| -> Shown { (name, body, y.middle + y.along * x + across * out, way * BIG * stretch, y.up * BIG, way.cross(y.up) * BIG) };
    let from = YARD_PORCH as f64;
    let n = (long / APART).round().max(1.0);
    let step = long / n;
    let mut v = Vec::new();
    for k in 0..=n as usize {
        let x = from + k as f64 * step;
        for way in [across, -across] {
            v.push(put(RIB, x, 0.0, way, 1.0));
            if k % 2 == 1 {
                v.push(put(GANGWAY, x, 0.0, way, 1.0));
            }
        }
    }
    let bays = n * (APART / BAY_M);
    v.extend((0..bays as usize).map(|k| put(BAY, from + (k as f64 + 0.5) * long / bays, 0.0, y.along, long / bays / BAY_M)));
    // (each has its own stretch of the rails, and they never meet)
    let cranes = (long / CRANE_M).round().max(1.0);
    for k in 0..cranes as usize {
        let (a, b) = (from + long / cranes * k as f64 + 7.0, from + long / cranes * (k + 1) as f64 - 7.0);
        let wave = |s: f64| 0.5 - 0.5 * (std::f64::consts::TAU * (t / s + 0.3 + 0.37 * k as f64)).cos();
        let x = a + (b - a) * wave(ALONG_S);
        v.push(put(CRANE, x, 0.0, across, 1.0));
        v.push(put(TROLLEY, x, REACH * (2.0 * wave(ACROSS_S) - 1.0), across, 1.0));
    }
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

/// The yard's middle, as far as being near it goes.
pub fn heart(y: &Yard, long: f64) -> DVec3 {
    y.middle + y.along * (YARD_PORCH as f64 + long / 2.0)
}

/// The yard's whole width, blocks: here so that its arms are held to stand outside it.
const _: () = assert!(KNEE as i32 > YARD_WIDE / 2 + 7);

#[cfg(test)]
mod tests {
    use super::*;

    /// At every stage the arms stand in pairs from the porch to the berth's end, the bays fill what is between them, and no crane leaves its rails.
    #[test]
    fn the_frame_is_as_long_as_the_berth_and_the_cranes_stay_on_it() {
        let y = Yard { middle: DVec3::ZERO, along: DVec3::X, up: DVec3::Z };
        for long in engine::tether::RULES.stages.iter().map(|s| s.yard as f64) {
            let (from, to) = (YARD_PORCH as f64, YARD_PORCH as f64 + long);
            for t in 0..300 {
                let v = shown(0, &y, long, t as f64);
                let xs = |n: &str| v.iter().filter(|s| s.0 == n).map(|s| s.2.x).collect::<Vec<_>>();
                let ribs = xs(RIB);
                assert!(ribs.len() >= 6 && ribs.len() % 2 == 0 && ribs.contains(&from) && ribs.iter().any(|x| (x - to).abs() < 1e-9));
                let filled: f64 = v.iter().filter(|s| s.0 == BAY).map(|s| s.3.length() / BIG * BAY_M).sum();
                assert!((filled - long).abs() < 1e-6);
                let cranes = xs(CRANE);
                assert!(cranes.iter().all(|x| (from + 5.0..to - 5.0).contains(x)) && cranes.windows(2).all(|w| w[1] - w[0] > 10.0), "{cranes:?}");
                assert_eq!(cranes, xs(TROLLEY));
                assert!(v.len() < 60, "{} pieces", v.len());
            }
        }
        // the same way round as a model is: x out, y up
        let v = shown(0, &y, 64.0, 0.0);
        assert!(v.iter().all(|s| s.3.cross(s.4).dot(s.5) > 0.0));
    }
}
