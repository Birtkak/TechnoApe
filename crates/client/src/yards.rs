//! Client: the shipyard round a berth as it is drawn (ADR 0616, `engine::tether::yard`): what stands still of it (`engine::yardframe`: jointed arms along both sides, the keel,
//! walks and rails between them, gangways folded back, a control tower beside its porch, a hub on the elevator's tower with braces to the first arms and
//! solar wings behind), and cranes that go to and fro over it. All of it stands clear of the berth, and of what is built round it but for thin struts.
use crate::tethers::Shown;
use engine::tether::{Yard, YARD_PORCH};
use engine::yardframe::{self, BIG};
use glam::DVec3;

const CRANE: &str = "yard crane";
const TROLLEY: &str = "yard trolley";
/// One crane a this much of berth, m; how long one takes to and fro along it, s, and its trolley across; how far the trolley goes, m.
const CRANE_M: f64 = 90.0;
const ALONG_S: f64 = 140.0;
const ACROSS_S: f64 = 47.0;
const REACH: f64 = 13.0;

/// What there is to draw of the yard `y` on `body`, whose berth is `long` m, `t` seconds on.
pub fn shown(body: usize, y: &Yard, long: f64, t: f64) -> Vec<Shown> {
    let across = y.up.cross(y.along);
    let put = |name, at: DVec3, way: DVec3, stretch: f64| -> Shown { (name, body, at, way * BIG * stretch, y.up * BIG, way.cross(y.up) * BIG) };
    let mut v: Vec<Shown> = yardframe::parts(y, long).iter().map(|p| put(p.model, p.at, p.way, p.long)).collect();
    let from = YARD_PORCH as f64;
    // (each has its own stretch of the rails, and they never meet)
    let cranes = (long / CRANE_M).round().max(1.0);
    for k in 0..cranes as usize {
        let (a, b) = (from + long / cranes * k as f64 + 7.0, from + long / cranes * (k + 1) as f64 - 7.0);
        let wave = |s: f64| 0.5 - 0.5 * (std::f64::consts::TAU * (t / s + 0.3 + 0.37 * k as f64)).cos();
        let x = a + (b - a) * wave(ALONG_S);
        v.push(put(CRANE, y.middle + y.along * x, across, 1.0));
        v.push(put(TROLLEY, y.middle + y.along * x + across * (REACH * (2.0 * wave(ACROSS_S) - 1.0)), across, 1.0));
    }
    v
}

/// The yard's middle, as far as being near it goes.
pub fn heart(y: &Yard, long: f64) -> DVec3 {
    y.middle + y.along * (YARD_PORCH as f64 + long / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::yardframe::BAY_M;

    const RIB: &str = "yard rib";
    const BAY: &str = "yard bay";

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
