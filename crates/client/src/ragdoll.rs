//! A body's fall where it died (ADR 0232): each part of its model a rigid body of four points held at their
//! distances, each joined to its parent at the child's pivot, falling under gravity onto the ground and sliding to
//! a stop (position-based, as Jakobsen's verlet ragdolls). Presentation only: the client runs it, the server never.
//! Everything is in the body's own frame at its death: x its right, y up, z its look, the origin its feet.
use glam::{Mat4, Vec3, Vec4};

/// Steps a second, solver rounds a step, the pull (m/s^2, Terra's surface as the client feels it), and how much of
/// its sliding a point on the ground keeps a step.
const HZ: f32 = 120.0;
const ROUNDS: usize = 10;
const G: f32 = 9.81;
const GRIP: f32 = 0.55;
/// A part never comes nearer its parent than this share of their rest distance (no folding through the body).
const NEAR: f32 = 0.6;
/// A corner deeper than this under the ground's top is in a wall's side, not on its top (m).
const WALL: f32 = 0.3;
/// Steps run in one frame at most: a body first seen late, or after a hitch, catches up over a few frames.
const STEPS_A_FRAME: usize = 12;

/// One part: its four points now and a step ago, the six distances between them at rest, its rest frame's inverse
/// and its rest matrix (its voxels to the frame).
struct Part {
    p: [Vec3; 4],
    q: [Vec3; 4],
    d: [f32; 6],
    q0_inv: Mat4,
    rest: Mat4,
}

/// A child joined to its parent: the pivot in each one's rest frame, and their centres' nearest.
struct Joint {
    a: usize,
    b: usize,
    la: Vec4,
    lb: Vec4,
    near: f32,
}

pub struct Rag {
    parts: Vec<Part>,
    joints: Vec<Joint>,
    /// Seconds it has run.
    pub t: f32,
}

const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

/// The frame four points span: origin the first, axes to the other three.
fn frame(p: &[Vec3; 4]) -> Mat4 {
    Mat4::from_cols((p[1] - p[0]).extend(0.0), (p[2] - p[0]).extend(0.0), (p[3] - p[0]).extend(0.0), p[0].extend(1.0))
}

impl Rag {
    /// A ragdoll of parts whose rest matrices (voxels to the frame) are `rest`, each of `size` voxels, `parent` the
    /// index of each one's parent and `pivot` its pivot in its voxels; set moving at `push` m/s, each part a little
    /// otherwise by `seed` so no two fall alike.
    pub fn new(rest: &[Mat4], size: &[Vec3], parent: &[Option<usize>], pivot: &[Vec3], push: Vec3, seed: u32) -> Rag {
        let mut parts = Vec::new();
        for (k, (r, s)) in rest.iter().zip(size).enumerate() {
            let c = *s * 0.5;
            let h = s.max(Vec3::ONE) * 0.5;
            let p = [c, c + Vec3::X * h.x, c + Vec3::Y * h.y, c + Vec3::Z * h.z].map(|v| r.transform_point3(v));
            let d = PAIRS.map(|(i, j)| p[i].distance(p[j]));
            // a little turn of its own: the points' push differs by where they are
            let spin = Vec3::new(jitter(seed, k as u64 * 3), jitter(seed, k as u64 * 3 + 1), jitter(seed, k as u64 * 3 + 2)) * 1.5;
            let q = p.map(|x| x - (push + spin.cross(x - p[0])) / HZ);
            parts.push(Part { p, q, d, q0_inv: frame(&p).inverse(), rest: *r });
        }
        let mut joints = Vec::new();
        for (b, a) in parent.iter().enumerate() {
            let Some(a) = *a else { continue };
            let at = rest[b].transform_point3(pivot[b]).extend(1.0);
            let near = NEAR * parts[a].p[0].distance(parts[b].p[0]);
            joints.push(Joint { a, b, la: parts[a].q0_inv * at, lb: parts[b].q0_inv * at, near });
        }
        Rag { parts, joints, t: 0.0 }
    }

    /// Runs it on to `t` seconds (at most `STEPS_A_FRAME` steps at once), `ground` the ground's height under a point
    /// when the point is in it (None: in the air).
    pub fn run(&mut self, t: f32, ground: &dyn Fn(Vec3) -> Option<f32>) {
        let dt = 1.0 / HZ;
        let mut n = 0;
        while self.t + dt <= t && n < STEPS_A_FRAME {
            self.step(dt, ground);
            (self.t, n) = (self.t + dt, n + 1);
        }
    }

    fn step(&mut self, dt: f32, ground: &dyn Fn(Vec3) -> Option<f32>) {
        let g = Vec3::NEG_Y * G * dt * dt;
        for part in &mut self.parts {
            for k in 0..4 {
                let v = (part.p[k] - part.q[k]) * 0.995;
                part.q[k] = part.p[k];
                part.p[k] += v + g;
            }
        }
        let mut touched = vec![false; self.parts.len()];
        for _ in 0..ROUNDS {
            for part in &mut self.parts {
                for (n, &(i, j)) in PAIRS.iter().enumerate() {
                    let d = part.p[j] - part.p[i];
                    let l = d.length().max(1e-6);
                    let fix = d * ((l - part.d[n]) / l * 0.5);
                    part.p[i] += fix;
                    part.p[j] -= fix;
                }
            }
            for j in &self.joints {
                // the pivot is a mix of each part's four points: the gap is shared out by those weights, so a part
                // turns about it rather than only sliding
                let (wa, wb) = (weights(j.la), weights(j.lb));
                let gap = (frame(&self.parts[j.b].p) * j.lb - frame(&self.parts[j.a].p) * j.la).truncate();
                let s = gap / (wa.iter().chain(&wb).map(|w| w * w).sum::<f32>()).max(1e-6);
                (0..4).for_each(|k| self.parts[j.a].p[k] += s * wa[k]);
                (0..4).for_each(|k| self.parts[j.b].p[k] -= s * wb[k]);
                let d = self.parts[j.b].p[0] - self.parts[j.a].p[0];
                let l = d.length();
                if l < j.near && l > 1e-6 {
                    let push = d * ((j.near - l) / l * 0.5);
                    self.parts[j.a].p.iter_mut().for_each(|p| *p -= push);
                    self.parts[j.b].p.iter_mut().for_each(|p| *p += push);
                }
            }
            // the ground holds the box's eight corners, each a mix of the four points (weights 1-a-b-c, a, b, c):
            // a corner just under the top is lifted onto it, gaining no speed and losing its fall; one
            // deeper is in a wall's side and goes back across to where it was
            for (i, part) in self.parts.iter_mut().enumerate() {
                for n in 0..8 {
                    let s = Vec3::new([-1.0, 1.0][n & 1], [-1.0, 1.0][n >> 1 & 1], [-1.0, 1.0][n >> 2 & 1]);
                    let w = [1.0 - s.x - s.y - s.z, s.x, s.y, s.z];
                    let at = |p: &[Vec3; 4]| p[0] * w[0] + p[1] * w[1] + p[2] * w[2] + p[3] * w[3];
                    let c = at(&part.p);
                    let Some(y) = ground(c).filter(|y| c.y < *y) else { continue };
                    let ww = w.iter().map(|w| w * w).sum::<f32>();
                    if y - c.y <= WALL {
                        let lift = (y - c.y) / ww;
                        (0..4).for_each(|k| {
                            part.p[k].y += w[k] * lift;
                            // (no speed from the lift, and none left downwards)
                            part.q[k].y = (part.q[k].y + w[k] * lift).min(part.p[k].y);
                        });
                    } else {
                        let back = (at(&part.q) - c) * Vec3::new(1.0, 0.0, 1.0) / ww;
                        (0..4).for_each(|k| part.p[k] += back * w[k]);
                    }
                    touched[i] = true;
                }
            }
        }
        // a part on the ground slows: of the step's slide, only a share is kept
        for (part, _) in self.parts.iter_mut().zip(&touched).filter(|(_, t)| **t) {
            for k in 0..4 {
                let (p, q) = (part.p[k], part.q[k]);
                part.q[k] = Vec3::new(p.x + (q.x - p.x) * GRIP, q.y, p.z + (q.z - p.z) * GRIP);
            }
        }
    }

    /// Each part's matrix now: its voxels to the frame.
    pub fn poses(&self) -> Vec<Mat4> {
        self.parts.iter().map(|p| frame(&p.p) * p.q0_inv * p.rest).collect()
    }

    /// The middle of its parts now.
    pub fn middle(&self) -> Vec3 {
        self.parts.iter().map(|p| p.p[0]).sum::<Vec3>() / self.parts.len().max(1) as f32
    }
}

/// The four points' weights for a point at `l` in a part's rest frame.
fn weights(l: Vec4) -> [f32; 4] {
    [1.0 - l.x - l.y - l.z, l.x, l.y, l.z]
}

/// -0.5..0.5 for thing `k` of `seed`.
fn jitter(seed: u32, k: u64) -> f32 {
    let h = (seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (k + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let h = (h ^ h >> 31).wrapping_mul(0x94d0_49bb_1331_11eb);
    (h >> 40) as f32 / (1u64 << 24) as f32 - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body of 4 x 4 x 6 voxels a metre up with a 2 x 2 x 2 head on its front, at 0.125 m a voxel.
    fn two() -> Rag {
        let v = 0.125;
        let body = Mat4::from_scale(Vec3::splat(v)) * Mat4::from_translation(Vec3::new(-2.0, 8.0, -3.0));
        let head = body * Mat4::from_translation(Vec3::new(1.0, 3.0, 6.0));
        Rag::new(&[body, head], &[Vec3::new(4.0, 4.0, 6.0), Vec3::splat(2.0)], &[None, Some(0)], &[Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)], Vec3::new(1.0, 0.0, 0.0), 7)
    }

    /// Runs it on to `t` a frame at a time (60 a second), as the client does.
    fn play(r: &mut Rag, t: f32, ground: &dyn Fn(Vec3) -> Option<f32>) {
        while r.t < t - 1e-3 {
            r.run((r.t + 1.0 / 60.0).min(t) + 1e-4, ground);
        }
    }

    fn flat(p: Vec3) -> Option<f32> {
        (p.y < 0.0).then_some(0.0)
    }

    /// ADR 0232: it falls, lands and lies still on the ground, nothing under it; its parts keep their shape and stay
    /// joined; the push carries it the way it was pushed.
    #[test]
    fn a_body_falls_lands_and_lies_whole() {
        let mut r = two();
        let start = r.middle();
        let pivot = |r: &Rag| [0usize, 1].map(|k| r.poses()[k].transform_point3(if k == 0 { Vec3::new(1.0, 3.0, 6.0) + Vec3::X } else { Vec3::X }));
        play(&mut r, 0.2, &flat);
        assert!(r.middle().y < start.y - 0.1, "it falls: {} from {}", r.middle().y, start.y);
        play(&mut r, 3.0, &flat);
        let lying = r.middle();
        play(&mut r, 3.5, &flat);
        assert!(r.middle().distance(lying) < 0.02, "still by 3 s: moved {}", r.middle().distance(lying));
        let corners = |r: &Rag| r.poses().iter().zip([Vec3::new(4.0, 4.0, 6.0), Vec3::splat(2.0)]).flat_map(|(m, s)| (0..8).map(move |n| m.transform_point3(s * Vec3::new((n & 1) as f32, (n >> 1 & 1) as f32, (n >> 2 & 1) as f32)))).collect::<Vec<_>>();
        assert!(corners(&r).iter().all(|p| p.y > -0.01), "no corner under the ground: {:?}", corners(&r).iter().map(|p| p.y).fold(9.0, f32::min));
        for p in &r.parts {
            for (n, &(i, j)) in PAIRS.iter().enumerate() {
                assert!((p.p[i].distance(p.p[j]) - p.d[n]).abs() < 0.01, "a part keeps its shape");
            }
        }
        let [a, b] = pivot(&r);
        assert!(a.distance(b) < 0.03, "the head stays on its neck: {}", a.distance(b));
        assert!(lying.x > start.x + 0.1, "pushed along +x, it lands that way: {} from {}", lying.x, start.x);
    }

    /// On a step it lies on the higher ground where it is over it, and comes to rest.
    #[test]
    fn it_lies_on_the_ground_as_it_is() {
        let step = |p: Vec3| {
            let h = if p.x > 0.0 { 0.5 } else { 0.0 };
            (p.y < h).then_some(h)
        };
        let mut r = two();
        play(&mut r, 3.0, &step);
        assert!(r.parts.iter().flat_map(|p| p.p).all(|p| p.y > if p.x > 0.0 { 0.49 } else { -0.01 }));
    }

    /// ADR 0232: a body knocked into a wall a metre high is stopped by it, never thrown off it.
    #[test]
    fn a_wall_stops_a_body_and_never_throws_it() {
        let wall = |p: Vec3| {
            let h = if p.x > 0.6 { 1.0 } else { 0.0 };
            (p.y < h).then_some(h)
        };
        let v = 0.125;
        let body = Mat4::from_scale(Vec3::splat(v)) * Mat4::from_translation(Vec3::new(-2.0, 0.5, -3.0));
        let mut r = Rag::new(&[body], &[Vec3::new(4.0, 4.0, 6.0)], &[None], &[Vec3::ZERO], Vec3::new(4.0, 0.0, 0.0), 1);
        let mut fastest = 0.0f32;
        for k in 1..=240 {
            let (a, t) = (r.middle(), r.t);
            r.run(k as f32 / 120.0 + 1e-4, &wall);
            fastest = fastest.max(r.middle().distance(a) / (r.t - t).max(1e-6));
        }
        assert!(fastest < 6.0, "never faster than it was pushed: {fastest} m/s");
        assert!(r.middle().y < 0.9, "it does not climb the wall: {}", r.middle().y);
    }

    /// The same seed falls the same way; another differs.
    #[test]
    fn a_seed_is_its_own_fall() {
        let fall = |seed: u32| {
            let mut r = Rag { ..two() };
            r = Rag::new(&r.parts.iter().map(|p| p.rest).collect::<Vec<_>>(), &[Vec3::new(4.0, 4.0, 6.0), Vec3::splat(2.0)], &[None, Some(0)], &[Vec3::ZERO, Vec3::X], Vec3::X, seed);
            play(&mut r, 1.0, &flat);
            r.middle()
        };
        assert_eq!(fall(3), fall(3));
        assert_ne!(fall(3), fall(4));
    }
}
