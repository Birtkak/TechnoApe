//! The star telescope's sight ([draft] the star telescope, items-and-crafting topic): where a line of sight from the eye
//! meets a body in the sky, as the renderer places it (`World::place`), and what that body's ground there is made of,
//! from its baked map: the rock province and the minerals that form in it (`data/minerals.toml`).
use crate::world::World;
use glam::DVec3;

/// Where the line from `eye` along unit `dir` (the eye's frame's coordinates) first meets body `b`'s sphere: a unit
/// direction from its centre in its own frame (its map's), None when it misses or `b` is the eye's own body.
pub fn body_hit(world: &World, eye: DVec3, dir: DVec3, b: usize) -> Option<DVec3> {
    if b == world.frame_at(eye) {
        return None;
    }
    hit(world, eye, dir, b, 0.0)
}

/// A sight this far beside a world counts as on its edge, radians: at the start of a trip it is a dot no hand could hold a sight on.
const BESIDE: f64 = 0.01;

/// [`body_hit`] with `BESIDE` to spare, also on the body whose frame the eye is in: a ship on its way there is in it long before its end.
pub fn ahead_hit(world: &World, eye: DVec3, dir: DVec3, b: usize) -> Option<DVec3> {
    hit(world, eye, dir, b, BESIDE)
}

/// Where on body `b` the line from `eye` along `dir` meets it, `spare` radians beside its edge the nearest it comes to it.
fn hit(world: &World, eye: DVec3, dir: DVec3, b: usize, spare: f64) -> Option<DVec3> {
    let f = world.frame_at(eye);
    if b >= world.bodies.len() {
        return None;
    }
    // its centre where the eye's frame has it, and the sphere of its radius met along the line
    let (rot, c) = world.place(b, f);
    let (o, r) = (eye - c, world.bodies[b].radius);
    let (half, near) = (o.dot(dir), o.length_squared() - r * r);
    let disc = half * half - near;
    // (past its edge the nearest the line comes to it)
    let t = -half - disc.max(0.0).sqrt();
    (t > 0.0 && (disc >= 0.0 || (o + dir * t).length() <= r + o.length() * spare)).then(|| (rot.inverse() * (o + dir * t)).normalize())
}

/// What a telescope names at rock province `k`: "kreep terrane: thorium, ...", the minerals that form in it on
/// body `b`, or the province alone.
pub fn province_text(k: u8, b: usize) -> String {
    let name = crate::bake::rock::NAMES.get(k as usize).copied().unwrap_or("unknown ground");
    let found: Vec<String> = crate::ore::MINERALS.kinds.iter().filter(|m| m.body == b && m.provinces.contains(&k)).map(|m| format!("{} ({})", m.name, m.gives)).collect();
    if found.is_empty() {
        name.to_string()
    } else {
        format!("{name}: {}", found.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From a ship the world ahead is met when the sight is a hair beside it, not when it is well off.
    #[test]
    fn a_sight_from_a_ship_need_not_be_exact() {
        let w = World::new(512, 32, 5);
        let eye = w.bodies[0].centre + DVec3::Z * (w.bodies[0].radius + 2.0);
        let (_, c) = w.place(1, 0);
        let (to, r) = ((c - eye).normalize(), w.bodies[1].radius / (c - eye).length());
        let off = |a: f64| ahead_hit(&w, eye, glam::DQuat::from_axis_angle(to.any_orthonormal_vector(), a) * to, 1);
        assert!(off(0.0).is_some() && off(r + 0.008).is_some_and(|d| (d.length() - 1.0).abs() < 1e-9));
        assert!(off(r + 0.02).is_none() && off(std::f64::consts::PI).is_none());
    }

    /// A sight aimed at Luna's middle meets her on the side facing the eye; one aimed beside her misses; the eye's
    /// own body is never "in the sky".
    #[test]
    fn a_sight_meets_luna_on_her_near_side() {
        let w = World::new(512, 32, 5);
        let luna = 1;
        let eye = w.bodies[0].centre + DVec3::Z * (w.bodies[0].radius + 2.0);
        let (rot, off) = w.place(luna, 0);
        let to = (off - eye).normalize();
        let d = body_hit(&w, eye, to, luna).expect("aimed at her middle");
        let toward_eye = (rot.inverse() * (eye - off)).normalize();
        assert!(d.angle_between(toward_eye) < 0.01, "{d} {toward_eye}");
        // a little off her middle: still her, and the point moves the same way
        let side = to.any_orthonormal_vector();
        let r = w.bodies[luna].radius / (off - eye).length();
        let d2 = body_hit(&w, eye, (to + side * r * 0.5).normalize(), luna).expect("half her radius off");
        assert!(d2.angle_between(d) > 0.3 && d2.angle_between(d) < 0.8, "{}", d2.angle_between(d));
        assert!(body_hit(&w, eye, (to + side * r * 1.5).normalize(), luna).is_none(), "beside her");
        assert!(body_hit(&w, eye, -to, luna).is_none(), "behind the eye");
        assert!(body_hit(&w, eye, -DVec3::Z, 0).is_none(), "the eye's own body");
    }

    /// The readout names the province and what forms in it there: the kreep terrane's minerals, the mare's.
    #[test]
    fn a_province_names_its_minerals() {
        let kreep = province_text(crate::bake::rock::LUNA_KREEP, 1);
        assert!(kreep.starts_with("kreep terrane: "), "{kreep}");
        assert!(province_text(crate::bake::rock::LUNA_MARE, 1).starts_with("mare: "));
        // a province with no minerals of that body's is named alone
        assert_eq!(province_text(crate::bake::rock::LUNA_KREEP, 7), "kreep terrane");
    }
}
