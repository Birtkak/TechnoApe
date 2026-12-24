//! Flying a ship by hand (ADR 0639; bugs/2026-12-23_20-22, "have manual fly but have direction automatic like retrograde"): its pilot turns the
//! ship itself and burns along its axis, as in KSP, or has its computer hold one of the directions of its flight. Its axis is its floor's up: the
//! way its engines push. Near the ground, or falling too fast to stop in time, the computer that flies it otherwise takes it back (`Flight::late`).
use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// What the computer keeps a ship's axis along while its pilot flies by hand. The order is the number keys'.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hold {
    /// As it is.
    #[default]
    Still,
    Prograde,
    Retrograde,
    RadialOut,
    RadialIn,
    Normal,
    Antinormal,
}

pub const HOLDS: [Hold; 7] = [Hold::Still, Hold::Prograde, Hold::Retrograde, Hold::RadialOut, Hold::RadialIn, Hold::Normal, Hold::Antinormal];

/// Under this speed there is no way it goes, m/s: the ship keeps as it is, or a burn against its way would swing it round at the end.
pub const SLOW: f64 = 1.0;
/// The share of its thrust the gentle key burns.
pub const GENTLE: f64 = 0.2;
/// Lower than this over the ground nobody flies by hand, m.
pub const FLOOR: f64 = 60.0;
/// The seconds a ship takes to come to the turn asked of it, and to stop it.
const EASE: f64 = 0.35;

impl Hold {
    /// The name players know from other games.
    pub fn name(self) -> &'static str {
        match self {
            Hold::Still => "Hold still",
            Hold::Prograde => "Prograde",
            Hold::Retrograde => "Retrograde",
            Hold::RadialOut => "Radial out",
            Hold::RadialIn => "Radial in",
            Hold::Normal => "Normal",
            Hold::Antinormal => "Antinormal",
        }
    }

    /// The way it holds of a ship going at `v` with `up` away from the body under it; None: as it is.
    pub fn way(self, v: DVec3, up: DVec3) -> Option<DVec3> {
        if v.length() < SLOW {
            return None;
        }
        let v = v.normalize();
        let normal = up.cross(v).try_normalize();
        match self {
            Hold::Still => None,
            Hold::Prograde => Some(v),
            Hold::Retrograde => Some(-v),
            Hold::RadialOut => normal.map(|n| v.cross(n)),
            Hold::RadialIn => normal.map(|n| -v.cross(n)),
            Hold::Normal => normal,
            Hold::Antinormal => normal.map(|n| -n),
        }
    }
}

/// What a pilot's hands ask of a ship flown by hand, -1 to 1: `pitch` its top over the way the cockpit looks, `yaw` over to its right, `roll`
/// round its axis to the right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hands {
    pub pitch: f64,
    pub yaw: f64,
    pub roll: f64,
}

/// Ship at `rot`, turning at `spin` (rad/s, in the world), `dt` seconds on: turned by the `hands`, or its axis to `want`, at most `most` rad/s. `nose`: the way
/// its cockpit looks, in its own cells.
pub fn turn(rot: DQuat, spin: &mut DVec3, hands: Hands, want: Option<DVec3>, nose: DVec3, most: f64, dt: f64) -> DQuat {
    let (axis, ahead) = (rot * DVec3::Z, rot * nose);
    let right = ahead.cross(axis);
    let mut ask = (axis.cross(ahead) * hands.pitch + axis.cross(right) * hands.yaw - axis * hands.roll).clamp_length_max(1.0) * most;
    if let Some(w) = want {
        // (straight behind it, over its nose: any way round is as long)
        let by = crate::same::angle(axis, w);
        let round = axis.cross(w).try_normalize().unwrap_or(axis.cross(ahead));
        // (as fast as still stops there)
        ask += round * (by / EASE * 0.5).min(most);
    }
    *spin += (ask - *spin) * (dt / EASE).min(1.0);
    let by = spin.length() * dt;
    let step = if by > 0.0 { crate::same::turn(spin.normalize(), by) } else { DQuat::IDENTITY };
    (step * rot).normalize()
}

/// The axes of a pilot's ball: right, up and out of it, to who looks along the axis of a ship at `rot` with the way the cockpit looks (`nose`) down.
pub fn ball(rot: DQuat, nose: DVec3) -> DMat3 {
    let (axis, ahead) = (rot * DVec3::Z, rot * nose);
    DMat3::from_cols(ahead.cross(axis), -ahead, axis)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six directions of a flight, as KSP names them: over the equator going east the normal is north.
    #[test]
    fn the_holds_are_the_directions_of_the_flight() {
        let (up, v) = (DVec3::X, DVec3::new(20.0, 100.0, 0.0));
        let way = |h: Hold| h.way(v, up).unwrap();
        assert_eq!((way(Hold::Prograde), way(Hold::Retrograde)), (v.normalize(), -v.normalize()));
        assert!((way(Hold::Normal) - DVec3::Z).length() < 1e-9 && way(Hold::Antinormal) == -way(Hold::Normal));
        assert!(way(Hold::RadialOut).dot(up) > 0.9 && way(Hold::RadialOut).dot(v).abs() < 1e-9 && way(Hold::RadialIn) == -way(Hold::RadialOut));
        assert_eq!(Hold::Still.way(v, up), None);
        assert_eq!(Hold::Prograde.way(DVec3::Y * 0.5, up), None, "too slow to have a way");
        assert_eq!(Hold::Normal.way(up * 30.0, up), None, "straight up there is no side");
    }

    /// W tips the top the way the cockpit looks, D to its right, E rolls to the right; let go it stops, and a hold comes to its way without
    /// swinging past, from straight behind too.
    #[test]
    fn a_ship_turns_by_hand_and_comes_to_its_hold() {
        let (nose, dt) = (DVec3::X, 0.05);
        let fly = |hands: Hands, want: Option<DVec3>, secs: f64, rot: DQuat| {
            let (mut rot, mut spin, mut past) = (rot, DVec3::ZERO, 0.0f64);
            let mut before = f64::MAX;
            for _ in 0..(secs / dt) as usize {
                rot = turn(rot, &mut spin, hands, want, nose, 0.5, dt);
                if let Some(w) = want {
                    let off = (rot * DVec3::Z).angle_between(w);
                    past = past.max(off - before);
                    before = off;
                }
            }
            (rot, spin, past)
        };
        let top = |h: Hands| fly(h, None, 1.0, DQuat::IDENTITY).0 * DVec3::Z;
        assert!(top(Hands { pitch: 1.0, ..Default::default() }).x > 0.2);
        assert!(top(Hands { yaw: 1.0, ..Default::default() }).y < -0.2, "facing x with z up, the right is -y");
        let rolled = fly(Hands { roll: 1.0, ..Default::default() }, None, 1.0, DQuat::IDENTITY).0;
        assert!((rolled * DVec3::Z - DVec3::Z).length() < 1e-6 && (rolled * nose).y < -0.2);
        let mut spin = DVec3::X * 0.5;
        let mut rot = DQuat::IDENTITY;
        for _ in 0..60 {
            rot = turn(rot, &mut spin, Hands::default(), None, nose, 0.5, dt);
        }
        assert!(spin.length() < 1e-3 && rot.angle_between(DQuat::IDENTITY) < 0.3);
        for want in [DVec3::X, -DVec3::Z, DVec3::new(0.3, -0.8, -0.2).normalize()] {
            let (rot, _, past) = fly(Hands::default(), Some(want), 12.0, DQuat::IDENTITY);
            assert!((rot * DVec3::Z).angle_between(want) < 0.01 && past < 0.01, "{want}: {past}");
        }
    }

    /// What is on the pilot's right is on the right of the ball, what the cockpit looks at is under its middle.
    #[test]
    fn the_ball_is_seen_as_the_keys_turn_the_ship() {
        let b = ball(DQuat::IDENTITY, DVec3::X).transpose();
        assert_eq!(b * DVec3::Z, DVec3::Z);
        assert_eq!((b * DVec3::X, b * -DVec3::Y), (-DVec3::Y, DVec3::X));
    }
}
