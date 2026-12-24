//! The moving parts of the dials (ADR 0615, `engine::dials`), on a wall and aboard: a needle turned to its number, a ball kept level, and on a nav
//! table the globe of the world it is bound for. The server tells the numbers (`World::told_dials`); how a ship leans is seen here, each frame.
use engine::dials::{self, Kind};
use engine::models::Model;
use engine::world::{Block, World};
use glam::{DVec3, IVec3, Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// How far round the needle turns, from lower left over the top to lower right, degrees.
const SWEEP: f32 = 270.0;
/// How fast a needle goes to a new number: this share of the way a second.
const EASE: f32 = 4.0;
/// A nav table's globes: a part each, named by its world after this.
const GLOBE: &str = "globe ";

/// The moons that share a globe, by its name: at a few pixels they look alike.
const LIKE: [(&str, &[&str]); 2] = [
    ("ice moon", &["europa", "ganymede", "mimas", "enceladus", "tethys", "dione", "rhea", "iapetus", "miranda", "ariel", "umbriel", "titania", "oberon", "triton", "charon"]),
    ("small rock", &["amalthea", "hyperion", "phoebe", "puck", "proteus", "nereid", "ceres", "phobos", "deimos"]),
];

/// What a dial shows this frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shows {
    /// Which dial (its needle's own place in `Needles`) and how far round, 0 to 1.
    Needle(u64, f32),
    /// The turn that keeps the ball level, in the model's frame.
    Ball(Quat),
    /// The globe of this world.
    Globe(String),
}

/// Where each needle in view stands, eased to its number.
#[derive(Default)]
pub(crate) struct Needles(HashMap<u64, (f32, bool)>);

impl Needles {
    /// The needle of `s` a step of `dt` on.
    pub fn ease(&mut self, s: Shows, dt: f32) -> Shows {
        let Shows::Needle(key, to) = s else { return s };
        let n = self.0.entry(key).or_insert((to, true));
        *n = (n.0 + (to - n.0) * (dt * EASE).min(1.0), true);
        Shows::Needle(key, n.0)
    }

    /// Those not drawn since the last call forgotten.
    pub fn tidy(&mut self) {
        self.0.retain(|_, n| std::mem::take(&mut n.1));
    }
}

/// The globe that stands for the world `name` (lower case): its own, or the one it shares.
fn looks(name: &str) -> &str {
    LIKE.iter().find(|l| l.1.contains(&name)).map_or(name, |l| l.0)
}

/// The name of the part of the globe of `to`, a `ship::Goal`'s code.
fn globe(w: &World, to: f32) -> String {
    let name = engine::ship::Goal::of(to as u16).body().map_or(if matches!(engine::ship::Goal::of(to as u16), engine::ship::Goal::Host(_)) { "big ship" } else { "station" }, |b| w.rows.get(b as usize).map_or("", |r| r.name.as_str()));
    looks(&name.to_lowercase()).to_string()
}

fn key(of: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

/// What block `m`, a dial standing in cell `b`, shows; None: it is no dial.
pub(crate) fn wall(w: &World, b: Block, m: u16) -> Option<Shows> {
    let k = dials::of(m)?;
    let v = w.told_dials.walls.get(&b).map(|v| v.0);
    Some(match k {
        Kind::Level => Shows::Ball(Quat::IDENTITY),
        Kind::Globe => Shows::Globe(globe(w, v.unwrap_or(b.body as f32))),
        _ => Shows::Needle(key(b), v.map_or(0.0, |v| dials::share(k, v))),
    })
}

/// What block `m`, a dial in cell `c` of rigid body `id`, shows: `up` is the way up and `axes` the model's x, y and z there.
pub(crate) fn aboard(w: &World, id: u32, c: IVec3, m: u16, up: DVec3, axes: [DVec3; 3]) -> Option<Shows> {
    let k = dials::of(m)?;
    let v = w.told_dials.ships.get(&id).and_then(|r| r.number(k));
    Some(match k {
        Kind::Level => Shows::Ball(Quat::from_rotation_arc(Vec3::Y, DVec3::from_array(axes.map(|a| a.dot(up))).as_vec3().normalize_or(Vec3::Y))),
        Kind::Globe => Shows::Globe(v.map_or(String::new(), |v| globe(w, v))),
        _ => Shows::Needle(key((id, c)), v.map_or(0.0, |v| dials::share(k, v))),
    })
}

/// The parts of dial `m` posed as it shows; a globe not shown is drawn as nothing (`Mat4::ZERO`).
pub(crate) fn pose(m: &Model, poses: &mut [Mat4], s: &Shows) {
    for (i, p) in m.parts.iter().enumerate() {
        let turn = match s {
            Shows::Needle(_, share) if p.name == crate::models::NEEDLE => Mat4::from_rotation_z((SWEEP * (share - 0.5)).to_radians()),
            Shows::Ball(q) if p.name == "ball" => Mat4::from_quat(*q),
            Shows::Globe(to) if p.name.strip_prefix(GLOBE).is_some_and(|n| n != to) => {
                poses[i] = Mat4::ZERO;
                continue;
            }
            _ => continue,
        };
        let c = Vec3::from(p.pivot);
        poses[i] = poses[i] * Mat4::from_translation(c) * turn * Mat4::from_translation(-c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::blocks::BLOCKS;
    use engine::dials::Reading;

    fn model(name: &str) -> Model {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let text = std::fs::read_to_string(format!("../../data/models/{name}.toml")).unwrap();
        engine::models::parse_life(name, &text, &pal, &|_| true, &|_| true).unwrap().0
    }

    /// Where the needle's tip (straight up from its middle in the model) points, seen from the front: right and up.
    fn tip(name: &str, share: f32) -> (f32, f32) {
        let m = model(name);
        let mut p = m.pose(None, 0.0);
        pose(&m, &mut p, &Shows::Needle(0, share));
        let i = m.parts.iter().position(|q| q.name == crate::models::NEEDLE).unwrap_or_else(|| panic!("{name} has a needle"));
        let d = p[i].transform_vector3(Vec3::Y).normalize();
        // (the front is the model's -z: its right is -x)
        (-d.x, d.y)
    }

    #[test]
    fn a_needle_goes_clockwise_from_lower_left_to_lower_right() {
        for name in ["gauge", "height dial", "speed dial", "air dial"] {
            let (a, b, c) = (tip(name, 0.0), tip(name, 0.5), tip(name, 1.0));
            assert!(a.0 < -0.5 && a.1 < -0.5, "{name} empty: {a:?}");
            assert!(b.0.abs() < 0.01 && b.1 > 0.99, "{name} half: {b:?}");
            assert!(c.0 > 0.5 && c.1 < -0.5, "{name} full: {c:?}");
        }
    }

    /// A ship that leans, whichever way: the ball's top still points up.
    #[test]
    fn the_ball_stays_level_as_the_ship_leans() {
        let (w, m) = (World::new(768, 256, 1), model("horizon ball"));
        let up = DVec3::new(0.3, -0.5, 0.8).normalize();
        for q in [glam::DQuat::IDENTITY, glam::DQuat::from_rotation_x(0.6), glam::DQuat::from_euler(glam::EulerRot::XYZ, 0.4, -1.1, 2.0)] {
            let axes = [q * DVec3::X, q * DVec3::Y, q * DVec3::Z];
            let s = aboard(&w, 7, IVec3::ZERO, BLOCKS.id("horizon ball"), up, axes).unwrap();
            let mut p = m.pose(None, 0.0);
            pose(&m, &mut p, &s);
            let i = m.parts.iter().position(|p| p.name == "ball").unwrap();
            let t = p[i].transform_vector3(Vec3::Y).normalize().as_dvec3();
            assert!((axes[0] * t.x + axes[1] * t.y + axes[2] * t.z).dot(up) > 0.999, "{q:?}");
        }
    }

    /// Every world there is and the station have a globe, and only that one is drawn.
    #[test]
    fn a_nav_table_shows_the_one_globe_of_where_it_goes() {
        let (mut w, m) = (World::new(768, 256, 1), model("nav table"));
        let id = BLOCKS.id("nav table");
        for (k, row) in engine::bodies::BODIES.iter().enumerate() {
            assert!(m.parts.iter().any(|p| p.name == format!("{GLOBE}{}", looks(&row.name.to_lowercase()))), "{} ({k}) has a globe", row.name);
        }
        w.told_dials.ships.insert(7, Reading { to: Some(engine::ship::STATION), ..Default::default() });
        let s = aboard(&w, 7, IVec3::ZERO, id, DVec3::Y, [DVec3::X, DVec3::Y, DVec3::Z]).unwrap();
        assert_eq!(s, Shows::Globe("station".into()));
        let mut p = m.pose(None, 0.0);
        pose(&m, &mut p, &s);
        let seen: Vec<&str> = m.parts.iter().zip(&p).filter(|(_, x)| **x != Mat4::ZERO).map(|(q, _)| q.name.as_str()).collect();
        assert_eq!(seen, ["body", "globe station"]);
    }

    #[test]
    fn a_needle_eases_and_one_out_of_view_is_forgotten() {
        let mut n = Needles::default();
        assert_eq!(n.ease(Shows::Needle(1, 0.2), 0.02), Shows::Needle(1, 0.2), "new: at its number at once");
        let Shows::Needle(_, at) = n.ease(Shows::Needle(1, 1.0), 0.05) else { panic!() };
        assert!(at > 0.2 && at < 0.5, "{at}");
        n.tidy();
        n.tidy();
        assert!(n.0.is_empty());
    }
}
