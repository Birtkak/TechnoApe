//! What a long trip is spent with (`data/voyage.toml`; the server's part is crates/server/src/voyage.rs): how fast a ship's own time runs while
//! all aboard lie in sleeping pods, what the star telescope aboard makes out of the world ahead, and what a seat in a ship in flight is.
use crate::blocks::BLOCKS;
use crate::rigid::Rigid;
use crate::ship::Crossing;
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pods {
    pub trip_s: f64,
    pub most: f64,
    pub ramp_s: f64,
    pub wake_s: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Garden {
    pub faster: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sight {
    pub find_s: f64,
    pub far_blocks: f64,
    pub near_blocks: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scan {
    pub scan_s: f64,
    pub reach_m: f64,
    pub blocks: f64,
}

impl Scan {
    /// How far round its place a scan sees on a world of `radius`, m: of a small one no more than a piece.
    pub fn reach(&self, radius: f64) -> f64 {
        self.reach_m.min(0.5 * radius)
    }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Voyage {
    pub pods: Pods,
    pub garden: Garden,
    pub telescope: Sight,
    pub scan: Scan,
    pub boost: crate::boost::Boosts,
}

impl Voyage {
    pub fn parse(text: &str) -> Result<Voyage, String> {
        let v: Voyage = toml::from_str(text).map_err(|e| format!("data/voyage.toml: {e}"))?;
        let (p, t) = (&v.pods, &v.telescope);
        if [p.trip_s, p.ramp_s, p.wake_s, v.garden.faster, t.find_s, t.near_blocks, v.scan.scan_s, v.scan.reach_m, v.scan.blocks].iter().any(|x| !x.is_finite() || *x <= 0.0) {
            return Err("data/voyage.toml: every number is above 0".into());
        }
        if !(1.0..=1000.0).contains(&p.most) || !(t.far_blocks.is_finite() && t.far_blocks >= t.near_blocks) {
            return Err("data/voyage.toml: most in 1..=1000, far_blocks no less than near_blocks".into());
        }
        if let Some(w) = v.boost.wrong() {
            return Err(format!("data/voyage.toml: {w}"));
        }
        Ok(v)
    }
}

pub static VOYAGE: LazyLock<Voyage> = LazyLock::new(|| Voyage::parse(include_str!("../../../data/voyage.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The block that lets a crew sleep a trip away.
pub const POD: &str = "sleeping pod";
/// The one thing that sees the ores of the world ahead.
pub const TELESCOPE: &str = "star telescope";
pub static TELESCOPE_ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id(TELESCOPE));

/// Whether block `m` is a sleeping pod, either half and any way it is turned.
pub fn is_pod(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.lie && d.name.starts_with(POD))
}

/// How many times faster than the clock a ship on crossing `c` goes with its crew asleep; 1 near its end, or on the way to a station or down.
pub fn asleep(c: &Crossing) -> f64 {
    let p = &VOYAGE.pods;
    if c.from == c.to || c.all - c.gone <= p.wake_s {
        return 1.0;
    }
    (c.all / p.trip_s).clamp(1.0, p.most)
}

/// The pace a ship at `was` comes to in `dt` real seconds, `to` wanted: up over `ramp_s`, and down at once, for what wakes the crew must not
/// be gone by before they are up.
pub fn ramp(was: f64, to: f64, dt: f64) -> f64 {
    if to <= was { to } else { (was + (to - 1.0) * dt / VOYAGE.pods.ramp_s).min(to) }
}

/// How many blocks an ore body is at least, for the telescope of a ship on crossing `c` to make it out.
pub fn makes_out(c: &Crossing) -> f64 {
    let (t, k) = (&VOYAGE.telescope, (c.gone / c.all.max(1.0)).clamp(0.0, 1.0));
    t.far_blocks + (t.near_blocks - t.far_blocks) * k
}

/// A seat or bed in a ship in flight as its player is told of it (`net::ToClient::Berth`): the ship's body, where the feet are in its cells, the
/// cell itself, and for a bed the way from the head to the feet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Berth {
    pub body: u32,
    pub cell: [i32; 3],
    pub seat: [f64; 3],
    pub lie: Option<[f64; 3]>,
}

impl Berth {
    /// The seat or bed in cell `at` of body `b` ([`crate::phys::seat_at`] in a body's own cells); `flip`: whether the grid it left ran against
    /// them, as its turned blocks are named by the grid's. None where there is none.
    pub fn of(b: &Rigid, at: IVec3, flip: bool) -> Option<Berth> {
        let d = BLOCKS.get(b.cell(at)).filter(|d| d.seat)?;
        let way = |k: u8| {
            let t = crate::edit::TURNS[k as usize];
            IVec3::new(t[0], if flip { -t[1] } else { t[1] }, 0)
        };
        // (a bed of two cells is lain on from its head half; the foot's row names it)
        let two = d.above.is_some() || d.below.is_some();
        let head = if d.lie && d.above.is_some() { at + way(d.turn) } else { at };
        let lie = d.lie.then(|| if two { -way(d.turn).as_dvec3() } else { DVec3::X });
        let mid = head.as_dvec3() + DVec3::new(0.5, 0.5, d.seat_h.unwrap_or(crate::phys::SEAT_H));
        let seat = mid - lie.unwrap_or(DVec3::ZERO) * crate::phys::LIE_HEAD;
        Some(Berth { body: b.id, cell: at.to_array(), seat: seat.to_array(), lie: lie.map(|l| l.to_array()) })
    }

    pub fn fits(&self) -> bool {
        self.seat.iter().chain(self.lie.iter().flatten()).all(|x| x.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crossing(all: f64, gone: f64) -> Crossing {
        Crossing { from: 0, to: 1, off: DVec3::X * 9000.0, gone, all }
    }

    #[test]
    fn the_data_parses_and_its_ranges_hold() {
        let text = include_str!("../../../data/voyage.toml");
        assert!(Voyage::parse(text).is_ok());
        for (a, b) in [("trip_s = 30.0", "trip_s = 0.0"), ("most = 100.0", "most = 0.5"), ("faster = 2.0", "faster = nan"), ("far_blocks = 1500.0", "far_blocks = 4.0"), ("most = 6.0", "most = 0.5"), ("cool_s = 8.0", "cool_s = 4.0"), ("red = [0.62, 0.94]", "red = [0.62, 1.2]"), ("quiet_s = 45.0", "quiet_s = 5.0")] {
            assert!(text.contains(a) && Voyage::parse(&text.replace(a, b)).is_err(), "{b}");
        }
    }

    /// The crossings there are, five minutes to Luna and forty to Jupiter, are slept through in about half a minute, their end awake.
    #[test]
    fn a_trip_is_slept_through_in_half_a_minute() {
        for all in [225.0, 300.0, 1200.0, 2400.0] {
            let (mut c, mut pace, mut real) = (crossing(all, 1.0), 1.0, 0.0);
            while c.all - c.gone > VOYAGE.pods.wake_s {
                pace = ramp(pace, asleep(&c), 0.05);
                c.gone += pace * 0.05;
                real += 0.05;
            }
            println!("{all} s: asleep {real:.1} s, woken {:.1} s before the end", c.all - c.gone);
            assert!((15.0..40.0).contains(&real) && c.all - c.gone > VOYAGE.pods.wake_s - 6.0, "{all}: {real}");
            assert_eq!(ramp(pace, asleep(&c), 0.05), 1.0, "awake at once");
        }
        assert_eq!(asleep(&Crossing { to: 0, ..crossing(900.0, 1.0) }), 1.0, "not on the way to a station");
    }

    /// Nearer, smaller bodies are made out.
    #[test]
    fn the_telescope_sees_more_from_nearby() {
        let v: Vec<f64> = [0.0, 0.5, 1.0].iter().map(|k| makes_out(&crossing(1000.0, k * 1000.0))).collect();
        assert_eq!((v[0], v[2]), (VOYAGE.telescope.far_blocks, VOYAGE.telescope.near_blocks));
        assert!(v[0] > v[1] && v[1] > v[2]);
    }

    /// Every way a pod is turned one lies with the head on the pillow, whichever half was used, in a grid of either hand; a chair is sat on.
    #[test]
    fn a_pod_is_lain_in_from_its_head() {
        for turn in 0..4usize {
            for flip in [false, true] {
                let name = |h: &str| BLOCKS.id(&if turn == 0 { format!("sleeping pod {h}") } else { format!("sleeping pod {h} {turn}") });
                let t = crate::edit::TURNS[turn];
                let on = IVec3::new(t[0], if flip { -t[1] } else { t[1] }, 0);
                let foot = IVec3::new(1, 1, 0);
                let mut cells = vec![0u16; 9];
                let k = |c: IVec3| (c.x + c.y * 3) as usize;
                (cells[k(foot)], cells[k(foot + on)]) = (name("foot"), name("head"));
                let mut b = crate::rigid::Bodies::default();
                let id = b.spawn(IVec3::new(3, 3, 1), cells, DVec3::ZERO, glam::DQuat::IDENTITY, false);
                let b = b.get(id).unwrap();
                let (one, two) = (Berth::of(b, foot, flip).unwrap(), Berth::of(b, foot + on, flip).unwrap());
                assert_eq!((one.seat, one.lie), (two.seat, two.lie));
                let seat = DVec3::from_array(one.seat);
                assert_eq!(seat.floor().as_ivec3(), foot + on, "in the head's cell");
                let past = (seat - (foot + on).as_dvec3() - DVec3::new(0.5, 0.5, 0.0)).dot(on.as_dvec3());
                assert!((past - crate::phys::LIE_HEAD).abs() < 1e-9 && one.lie == Some((-on).as_dvec3().to_array()), "by the pillow");
                assert!(Berth::of(b, IVec3::ZERO, flip).is_none() && is_pod(name("foot")) && is_pod(name("head")));
            }
        }
        assert!(!is_pod(BLOCKS.id("bed foot")) && !is_pod(BLOCKS.id("chair")));
    }
}
