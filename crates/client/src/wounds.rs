//! Where the wounds on the hurt sit ([draft], after ADR 0229 and 0348): each blow leaves one, on the painted skin where it landed. It is found once,
//! by a ray through the body as it stood at that moment, and kept in the part's own space, so it goes along with the part. The server tells only how
//! hurt one is; which way the blow came is this client's own to know (its click, another player's stand) or a guess.
use engine::models::{Bx, Model};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

/// The most wounds one shows: more hurt than that puts the new one in the oldest's place.
pub const WOUNDS: u32 = 6;
/// The wound models (data/models), smallest first, and the pixels of the skin each covers: a voxel of theirs is a pixel of the body it lies on.
pub const KINDS: [(&str, [u32; 2]); 3] = [("wound nick", [3, 3]), ("wound cut", [4, 5]), ("wound", [6, 6])];
/// How far a wound stands out of the skin, in its pixels, and how much more each later one, so that two that meet don't flicker.
const PROUD: f32 = 0.12;
const PROUDER: f32 = 0.02;

/// How many wounds one `hurt` (`net::hurt_share`) may show: one at any hurt, `WOUNDS` at death.
pub fn wounds(hurt: u8) -> u32 {
    (hurt as u32 * WOUNDS).div_ceil(255)
}

/// A blow: from where, and which way (any length), in the space the body is drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    pub from: Vec3,
    pub way: Vec3,
}

/// Whose wounds: an animal or a player's figure, alive or as the body it left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Whose {
    pub dead: bool,
    pub figure: bool,
    pub id: u32,
}

/// One wound: the part it is on, its frame from the wound model's voxels to the part's, and its kind (`KINDS`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub part: usize,
    pub frame: Mat4,
    pub kind: usize,
}

/// A body as it is drawn: its model and that one's name, its frame, and its parts' frames in it.
#[derive(Clone, Copy)]
pub struct Drawn<'a> {
    pub name: &'a str,
    pub m: &'a Model,
    pub whole: Mat4,
    pub pose: &'a [Mat4],
}

#[derive(Default)]
struct Body {
    /// The model its wounds were found on: put on or take off a coat, and they are looked for again (`Body::fit`).
    model: String,
    spots: Vec<Spot>,
    /// How hurt it was when last seen, and how many wounds it has had.
    hurt: u8,
    had: u32,
    /// How hurt it was after its last blow, and its wounds then: they go by this as it heals.
    peak: (u8, usize),
    /// A body's seconds since its death, to tell an earlier death of the same one.
    t: f32,
    /// When it was last told of (`Wounds::keep`), in seconds.
    seen: f64,
}

/// How long the wounds are kept of one not told of: an animal struck dead is gone from the herd some frames before the word of its death comes; a
/// player's figure is not drawn while they are far off, or while this player looks out of its own eyes.
const GONE_S: f64 = 1.0;
const UNSEEN_S: f64 = 300.0;

#[derive(Default)]
pub struct Wounds(BTreeMap<Whose, Body>);

impl Wounds {
    /// The wounds of one living: more hurt than it was, and `blow` (or a guess) leaves one more; healing takes the oldest first.
    pub fn living(&mut self, who: Whose, d: Drawn, hurt: u8, blow: Option<Blow>) -> &[Spot] {
        let b = self.0.entry(who).or_default();
        b.fit(d);
        if hurt > b.hurt {
            b.strike(who.id, d, wounds(hurt) - wounds(b.hurt), blow);
            b.peak = (hurt, b.spots.len());
        } else if hurt < b.hurt {
            let left = (b.peak.1 * hurt as usize).div_ceil(b.peak.0.max(1) as usize);
            b.spots.drain(..b.spots.len().saturating_sub(left));
        }
        b.hurt = hurt;
        &b.spots
    }

    /// The wounds of the body one left, `t` seconds dead: those it had alive, which it takes along, and the one that killed it.
    pub fn dead(&mut self, who: Whose, d: Drawn, t: f32, blow: Option<Blow>) -> &[Spot] {
        if self.0.get(&who).is_none_or(|b| t < b.t) {
            let mut b = self.0.remove(&Whose { dead: false, ..who }).unwrap_or_default();
            b.fit(d);
            b.strike(who.id, d, WOUNDS - wounds(b.hurt), blow);
            self.0.insert(who, b);
        }
        let b = self.0.get_mut(&who).unwrap();
        b.t = t;
        &b.spots
    }

    /// Forgets the healed and the gone, `now` in seconds: `hurt` tells whether one still is, none of one not told of (`GONE_S`, `UNSEEN_S`).
    pub fn keep(&mut self, now: f64, hurt: impl Fn(Whose) -> Option<bool>) {
        self.0.retain(|&w, b| match hurt(w) {
            Some(h) => {
                b.seen = now;
                h
            }
            None => !w.dead && now - b.seen < if w.figure { UNSEEN_S } else { GONE_S },
        });
    }
}

impl Body {
    /// Its wounds moved onto the skin of the model it is drawn as now, if that is another: straight in, or straight out, from where they were.
    fn fit(&mut self, d: Drawn) {
        if self.model == d.name {
            return;
        }
        self.model = d.name.to_string();
        self.spots = std::mem::take(&mut self.spots)
            .into_iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let f = d.whole * *d.pose.get(s.part)? * s.frame;
                let [x, y] = KINDS[s.kind].1.map(|v| v as f32 * 0.5);
                let out = f.transform_vector3(Vec3::Z).normalize_or_zero();
                spot(d, Blow { from: f.transform_point3(Vec3::new(x, y, 1.0)) + out * 0.3, way: -out }, s.kind, PROUD + PROUDER * k as f32)
            })
            .collect();
    }

    /// Hurt by `steps` sixths of its health more: a blow leaves one wound, as big as it was hard; a fall, or what was not seen, a smaller one a step.
    fn strike(&mut self, id: u32, d: Drawn, steps: u32, blow: Option<Blow>) {
        match blow {
            Some(_) => self.wound(id, d, (steps as usize).min(KINDS.len() - 1), blow),
            None => (0..steps.max(1)).for_each(|_| self.wound(id, d, 1, None)),
        }
    }

    fn wound(&mut self, id: u32, d: Drawn, most: usize, blow: Option<Blow>) {
        let proud = PROUD + PROUDER * (self.had % WOUNDS) as f32;
        let spot = blow.and_then(|b| spot(d, b, most, proud)).or_else(|| (0..8).find_map(|k| spot(d, guess(d, id, self.had * 8 + k)?, most, proud)));
        self.had += 1;
        if let Some(s) = spot {
            if self.spots.len() == WOUNDS as usize {
                self.spots.remove(0);
            }
            self.spots.push(s);
        }
    }
}

/// The boxes of part `i` with their sizes in pixels and their frames to the part's voxels: its painted ones, or without a painting its voxels' own.
fn skin(m: &Model, i: usize) -> Vec<(Vec3, Mat4)> {
    let p = &m.parts[i];
    if p.boxes.is_empty() {
        let px = (engine::models::VOXEL / engine::models::PIXEL).round();
        return vec![(Vec3::from(p.size.map(|v| v as f32)) * px, Mat4::from_scale(Vec3::splat(1.0 / px)))];
    }
    // (a plane, a mane or a fin, is no skin)
    p.boxes.iter().filter(|b| b.size.iter().all(|&s| s > 0)).map(|b: &Bx| (Vec3::from(b.size.map(|v| v as f32)), b.frame())).collect()
}

/// The middle of its trunk (the part without a parent) in the space it is drawn in, and how far that reaches.
fn trunk(Drawn { m, whole, pose, .. }: Drawn) -> Option<(Vec3, f32)> {
    let i = m.parts.iter().position(|p| p.parent.is_empty())?;
    // (its biggest box: a trunk's middle is in its flesh, not between its horns)
    let (s, f) = skin(m, i).into_iter().max_by(|a, b| a.0.element_product().total_cmp(&b.0.element_product()))?;
    let f = whole * *pose.get(i)? * f;
    Some((f.transform_point3(s * 0.5), f.transform_vector3(s * 0.5).length()))
}

/// A blow for one hurt by nobody seen: level, from a side of its own for each `k`, somewhere at its trunk.
fn guess(d: Drawn, id: u32, k: u32) -> Option<Blow> {
    let (whole, (mid, r)) = (d.whole, trunk(d)?);
    let h = crate::models::mix(id, k as u64);
    let n = |s: u32| ((h >> s) & 0xffff) as f32 / 65535.0;
    let (x, y, z) = (whole.x_axis.truncate().normalize_or(Vec3::X), whole.y_axis.truncate().normalize_or(Vec3::Y), whole.z_axis.truncate().normalize_or(Vec3::Z));
    let a = n(0) * std::f32::consts::TAU;
    let from = mid + (x * a.cos() + z * a.sin() + y * 0.35) * (r * 4.0 + 1.0);
    let off = (x * (n(16) - 0.5) + y * (n(32) - 0.5) + z * (n(48) - 0.5)) * r;
    Some(Blow { from, way: mid + off - from })
}

/// Where `blow` lands on the body `d`: on the first skin it meets, the biggest wound up to kind `most` that lies there whole.
/// A blow that goes by is bent towards the trunk until it meets it (the hit is judged by a ball round the animal, `herds::ray_hit`).
pub fn spot(d: Drawn, blow: Blow, most: usize, proud: f32) -> Option<Spot> {
    let ((mid, _), Drawn { m, whole, pose, .. }) = (trunk(d)?, d);
    let boxes: Vec<(usize, Vec3, Mat4)> = (0..m.parts.len().min(pose.len())).flat_map(|i| skin(m, i).into_iter().map(move |(s, f)| (i, s, f))).collect();
    let frames: Vec<Mat4> = boxes.iter().map(|(i, _, f)| whole * pose[*i] * *f).collect();
    let to = (mid - blow.from).normalize_or_zero();
    let way = blow.way.normalize_or(to);
    let up = whole.y_axis.truncate();
    (0..=6).find_map(|k| {
        let way = way.lerp(to, k as f32 / 6.0);
        // (every skin on its way, the nearest first: one too narrow for a wound, an ear or a horn, lets it through)
        let mut met: Vec<(f32, usize, Vec3, Vec3)> = (0..boxes.len()).filter_map(|n| meets(blow.from, way, frames[n], boxes[n].1).map(|(t, p, out)| (t, n, p, out))).collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        met.into_iter().find_map(|(_, n, p, out)| {
            let (part, size, f) = boxes[n];
            // (the clamped wound's middle may have slid under another box: a smaller one slides less)
            let clear = |w: &Mat4, kind: usize| {
                let [x, y] = KINDS[kind].1;
                let q = frames[n].transform_point3(w.transform_point3(Vec3::new(x as f32 * 0.5, y as f32 * 0.5, 1.0)));
                (0..boxes.len()).filter(|&o| o != n).all(|o| {
                    let l = frames[o].inverse().transform_point3(q);
                    !(l.cmpgt(Vec3::splat(-0.05)).all() && l.cmplt(boxes[o].1 + 0.05).all())
                })
            };
            (0..=most).rev().find_map(|kind| laid(size, p, out, frames[n].inverse().transform_vector3(up), KINDS[kind].1, proud).filter(|w| clear(w, kind)).map(|w| Spot { part, frame: f * w, kind }))
        })
    })
}

/// Where a ray enters the box of `size` pixels at `frame` from outside: how far along `way`, the point in the box's pixels, the face's way out.
fn meets(from: Vec3, way: Vec3, frame: Mat4, size: Vec3) -> Option<(f32, Vec3, Vec3)> {
    // (a part shrunk to nothing isn't there)
    if frame.determinant().abs() < 1e-12 {
        return None;
    }
    let back = frame.inverse();
    let (o, d) = (back.transform_point3(from), back.transform_vector3(way));
    let (mut near, mut far, mut out) = (0.0f32, f32::MAX, Vec3::ZERO);
    for a in 0..3 {
        if d[a].abs() < 1e-9 {
            if o[a] < 0.0 || o[a] > size[a] {
                return None;
            }
            continue;
        }
        let (t0, t1) = (-o[a] / d[a], (size[a] - o[a]) / d[a]);
        if t0.min(t1) > near {
            near = t0.min(t1);
            out = Vec3::ZERO;
            out[a] = -d[a].signum();
        }
        far = far.min(t0.max(t1));
    }
    (near < far && out != Vec3::ZERO).then(|| (near, o + d * near, out))
}

/// The frame, from a wound model's voxels to a box's pixels, of one of `wide` pixels with its middle on `p`, a point of the box's face that looks
/// `out`: on the face's own pixels and slid to lie on it whole, or none where it is too narrow. It bleeds down by `up`, the body's.
fn laid(size: Vec3, p: Vec3, out: Vec3, up: Vec3, wide: [u32; 2], proud: f32) -> Option<Mat4> {
    // the face's axis nearest to upright
    let v = (0..3).filter(|&a| out[a] == 0.0).max_by(|&a, &b| up[a].abs().total_cmp(&up[b].abs()))?;
    let mut y = Vec3::ZERO;
    y[v] = if up[v] < 0.0 { -1.0 } else { 1.0 };
    let x = y.cross(out);
    let u = (0..3).find(|&a| x[a] != 0.0)?;
    let mut at = p;
    for (a, w, way) in [(u, wide[0] as f32, x), (v, wide[1] as f32, y)] {
        if w > size[a] {
            return None;
        }
        let lo = (p[a] - w * 0.5).round().clamp(0.0, size[a] - w);
        // (the model's corner is the far one where its axis runs back)
        at[a] = if way[a] > 0.0 { lo } else { lo + w };
    }
    // (its one voxel of depth is sunk but for `proud`)
    let at = at + out * (proud - 1.0);
    Some(Mat4::from_cols(x.extend(0.0), y.extend(0.0), out.extend(0.0), at.extend(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beast(name: &str) -> Model {
        let read = |f: &str| std::fs::read_to_string(format!("{}/../../data/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap().replace("\r\n", "\n");
        let p = engine::palette::Palette::parse(&read("palette.toml")).unwrap();
        Model::parse(&format!("{name}.toml"), &read(&format!("models/{name}.toml")), &p).unwrap()
    }
    const BEASTS: [&str; 12] = ["boar", "deer", "hare", "wolf", "goat", "bison", "fox", "camel", "tortoise", "crab", "duck", "ape"];
    const ONE: Whose = Whose { dead: false, figure: false, id: 7 };

    fn at<'a>(m: &'a Model, pose: &'a [Mat4]) -> Drawn<'a> {
        Drawn { name: "it", m, whole: Mat4::IDENTITY, pose }
    }

    /// The wound's corners and way out in the space the body is drawn in.
    fn seen(s: &Spot, pose: &[Mat4]) -> ([Vec3; 4], Vec3) {
        let f = pose[s.part] * s.frame;
        let [x, y] = KINDS[s.kind].1.map(|v| v as f32);
        ([(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)].map(|(x, y)| f.transform_point3(Vec3::new(x, y, 1.0))), f.transform_vector3(Vec3::Z).normalize())
    }
    /// How far `p` lies out of the nearest skin (less than nothing: inside one), in metres.
    fn off_skin(m: &Model, pose: &[Mat4], p: Vec3) -> f32 {
        (0..m.parts.len()).flat_map(|i| skin(m, i).into_iter().map(move |(s, f)| (i, s, f))).map(|(i, s, f)| {
            let f = pose[i] * f;
            let q = f.inverse().transform_point3(p);
            let d = (q - s * 0.5).abs() - s * 0.5;
            (d.max(Vec3::ZERO).length() + d.max_element().min(0.0)) * f.x_axis.length()
        }).fold(f32::MAX, f32::min)
    }

    /// The sizes the code lays the wounds by are their models' own.
    #[test]
    fn every_kind_has_its_model_at_its_size() {
        for (name, [x, y]) in KINDS {
            assert_eq!(beast(name).parts[0].size, [x, y, 1], "{name}");
        }
    }

    /// One wound at any hurt, `WOUNDS` at death, never fewer for more.
    #[test]
    fn more_hurt_may_show_more_wounds() {
        assert_eq!((wounds(0), wounds(1), wounds(255)), (0, 1, WOUNDS));
        assert!((0..255u8).all(|h| wounds(h) <= wounds(h + 1)));
    }

    /// Hit from eight sides, standing and mid-step, every kind of body has its wound on its painted skin: not in the air, not sunk, facing the one
    /// who struck, near the line of the blow, and bleeding downwards.
    #[test]
    fn a_wound_lies_on_the_skin_where_the_blow_landed() {
        for name in BEASTS {
            let m = beast(name);
            for t in [0.0, 0.3] {
                let pose = m.pose(Some("walk"), t);
                let (mid, r) = trunk(at(&m, &pose)).unwrap();
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    let from = mid + Vec3::new(a.cos() * 2.5, 1.0, a.sin() * 2.5);
                    let way = (mid + Vec3::Y * r * 0.2 - from).normalize();
                    let s = spot(at(&m, &pose), Blow { from, way }, 2, PROUD).unwrap_or_else(|| panic!("{name} from side {k}: no wound"));
                    let (at, out) = seen(&s, &pose);
                    let at_mid = (at[0] + at[2]) * 0.5;
                    let off = off_skin(&m, &pose, at_mid);
                    assert!(off > 0.0 && off < 0.01, "{name} from side {k}: {off} m off the skin");
                    assert!(out.dot(way) < 0.0, "{name} from side {k}: on its far side");
                    let by = (at_mid - from).cross(way).length();
                    assert!(by < 0.2, "{name} from side {k}: {by} m beside the blow");
                    assert!((at[3] - at[0]).y >= -1e-4, "{name} from side {k}: bleeds upwards");
                    assert!(s.frame.determinant() > 0.0, "{name}: inside out");
                }
            }
        }
    }

    /// A blow that goes by the painted body, inside the ball it is judged by, still wounds it.
    #[test]
    fn a_blow_that_goes_by_is_bent_to_the_body() {
        let m = beast("deer");
        let pose = m.pose(None, 0.0);
        let (mid, _) = trunk(at(&m, &pose)).unwrap();
        let from = mid + Vec3::X * 2.0;
        assert!(spot(at(&m, &pose), Blow { from, way: Vec3::new(-1.0, 0.45, 0.0) }, 2, PROUD).is_some());
    }

    /// A wound stays in its place on its part as others come and while it walks; a blow at a leg goes along with the leg.
    #[test]
    fn a_wound_stays_put_and_goes_along_with_its_part() {
        let m = beast("deer");
        let rest = m.pose(None, 0.0);
        let leg = (0..m.parts.len()).filter(|&i| m.parts[i].name.contains("leg") && !skin(&m, i).is_empty()).max_by(|&a, &b| rest[a].w_axis.x.total_cmp(&rest[b].w_axis.x)).unwrap();
        let (s, f) = skin(&m, leg)[0];
        let hit = (rest[leg] * f).transform_point3(s * 0.5);
        let mut w = Wounds::default();
        let first = w.living(ONE, at(&m, &rest), 60, Some(Blow { from: hit + Vec3::X * 2.0, way: -Vec3::X })).to_vec();
        assert_eq!((first.len(), first[0].part), (1, leg));
        let step = m.pose(Some("walk"), 0.2);
        let more = w.living(ONE, at(&m, &step), 120, None).to_vec();
        assert_eq!((more.len(), more[0]), (2, first[0]));
        // the same hurt told again is no new blow
        assert_eq!(w.living(ONE, at(&m, &step), 120, None), &more[..]);
        // the body it leaves keeps them, with the one that killed it
        let last = Blow { from: hit + Vec3::new(-2.0, 1.0, 0.0), way: Vec3::new(1.0, -0.2, 0.0) };
        let dead = w.dead(Whose { dead: true, ..ONE }, at(&m, &rest), 0.0, Some(last)).to_vec();
        assert_eq!((dead.len(), &dead[..2]), (3, &more[..]));
        assert_eq!(w.dead(Whose { dead: true, ..ONE }, at(&m, &rest), 0.5, None), &dead[..]);
        // and it took them along: the next life starts without
        assert!(w.living(ONE, at(&m, &rest), 0, None).is_empty());
    }

    /// Fists on a bison, less than a sixth of its health each: each leaves its own wound, and none goes until it heals, the oldest first.
    #[test]
    fn small_blows_leave_a_wound_each() {
        let m = beast("bison");
        let pose = m.pose(None, 0.0);
        let mut w = Wounds::default();
        let one = w.living(ONE, at(&m, &pose), 11, guess(at(&m, &pose), 7, 0)).to_vec();
        w.living(ONE, at(&m, &pose), 22, guess(at(&m, &pose), 7, 1));
        let three = w.living(ONE, at(&m, &pose), 32, guess(at(&m, &pose), 7, 2)).to_vec();
        assert_eq!((three.len(), three[0]), (3, one[0]));
        assert_eq!(w.living(ONE, at(&m, &pose), 31, None).len(), 3);
        assert_eq!(w.living(ONE, at(&m, &pose), 20, None), &three[1..]);
        assert_eq!(w.living(ONE, at(&m, &pose), 1, None), &three[2..]);
        assert!(w.living(ONE, at(&m, &pose), 0, None).is_empty());
    }

    /// An animal struck dead leaves the herd before its death is told: its wounds wait for the body. The healed and the long gone are forgotten.
    #[test]
    fn wounds_wait_for_the_body() {
        let m = beast("boar");
        let pose = m.pose(None, 0.0);
        let mut w = Wounds::default();
        let had = w.living(ONE, at(&m, &pose), 100, None).to_vec();
        w.keep(5.0, |_| Some(true));
        w.keep(5.3, |_| None);
        assert_eq!(&w.dead(Whose { dead: true, ..ONE }, at(&m, &pose), 0.0, guess(at(&m, &pose), 7, 3))[..had.len()], &had[..]);
        w.living(ONE, at(&m, &pose), 100, None);
        w.keep(6.0, |w| Some(!w.dead));
        assert_eq!(w.0.len(), 1);
        w.keep(8.0, |_| None);
        assert!(w.0.is_empty());
    }

    /// A coat put on or taken off (a model with a shell round the first one's boxes) takes the wounds along onto the new skin.
    #[test]
    fn wounds_go_onto_the_skin_of_another_look() {
        let m = beast("ape");
        let mut coat = m.clone();
        for b in coat.parts.iter_mut().flat_map(|p| &mut p.boxes) {
            b.at = b.at.map(|v| v - 1.0);
            b.size = b.size.map(|v| v + 2);
        }
        let pose = m.pose(None, 0.0);
        let mut w = Wounds::default();
        w.living(ONE, Drawn { name: "coat", ..at(&coat, &pose) }, 100, None);
        for s in w.living(ONE, at(&m, &pose), 100, None) {
            let (c, _) = seen(s, &pose);
            let off = off_skin(&m, &pose, (c[0] + c[2]) * 0.5);
            assert!(off > 0.0 && off < 0.01, "{off} m off");
        }
        assert!(!w.living(ONE, at(&m, &pose), 100, None).is_empty());
    }

    /// Twenty small blows leave `WOUNDS` wounds at most, and a harder blow a bigger one.
    #[test]
    fn wounds_are_counted_and_as_big_as_the_blow() {
        let m = beast("bison");
        let pose = m.pose(None, 0.0);
        let mut w = Wounds::default();
        for k in 1..=20u8 {
            w.living(ONE, at(&m, &pose), k * 12, None);
        }
        assert_eq!(w.living(ONE, at(&m, &pose), 240, None).len(), WOUNDS as usize);
        // a fall leaves a few at once
        assert_eq!(Wounds::default().living(ONE, at(&m, &pose), 120, None).len(), 3);
        let blow = guess(at(&m, &pose), 7, 0);
        let size = |hurt| Wounds::default().living(ONE, at(&m, &pose), hurt, blow)[0].kind;
        assert!(size(20) < size(200), "{} {}", size(20), size(200));
    }
}
