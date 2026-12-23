//! The sun's shadows kept between frames (shader_light.wgsl `sk_find`): where a point was on last frame's screen, whose
//! turn it is to be traced anew, and the places whose shade is traced every frame.
use crate::gpu::SK_BALLS;
use glam::{DVec3, Mat4};

/// One block of pixels in this many is traced anew a frame (the setting on): with the camera still, no kept shadow is
/// older than two rounds; as it moves, most are younger and a few older.
pub const EVERY: u32 = 8;
/// The sun may turn this far, in radians, over a kept shadow's life (a day's pace is a tenth of it); faster, as in a
/// slept or skipped night, everything is traced.
const TURN: f64 = 0.01;

/// The end of `Globals`, as the shader has it.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Kept {
    pub vp: [[f32; 4]; 4],
    pub balls: [[f32; 4]; SK_BALLS],
    pub sk: [u32; 4],
    pub size: [u32; 4],
}

#[derive(Default)]
pub struct SunKeep {
    prev: Option<(Mat4, DVec3, usize, DVec3, [u32; 2])>,
    n: u32,
    /// this player's middle last frame
    me: Option<DVec3>,
}

impl SunKeep {
    /// The picture in between is lost (the map over the screen, a new size): the next frame traces everything.
    pub fn drop_history(&mut self) {
        self.prev = None;
    }

    /// The ball round a player's body, from its planet's centre, whose shade is traced every frame. This player's own fits
    /// the body, a penumbra and its step since the last frame closely, as the grass at one's feet fills the screen and each
    /// of its rays costs; another, whose step is not known, has room to run.
    pub fn body_ball(&mut self, q: &crate::proxy::Proxy, own: bool) -> (DVec3, f32) {
        let col = |k: usize| DVec3::new(q.x[k].into(), q.x[k + 4].into(), q.x[k + 8].into());
        let mid = col(3) + col(1) * (engine::phys::HEIGHT * 0.5);
        let was = if own { self.me.replace(mid) } else { None };
        (mid, was.map_or(3.0, |w| 1.5 + (mid - w).length() as f32))
    }

    /// This frame's words: `every` one place in how many is traced (0 off), the view `vp` of the camera at `cam` in
    /// frame `cf`, the sun's direction there, the scene's size, the balls to trace anew, nearest first.
    pub fn next(&mut self, every: u32, vp: Mat4, cam: DVec3, cf: usize, sun: DVec3, size: [u32; 2], balls: &[[f32; 4]]) -> Kept {
        self.n = self.n.wrapping_add(1);
        let kept = self.prev.filter(|p| p.2 == cf && p.4 == size && (cam - p.1).length() < 20.0 && p.3.angle_between(sun) * f64::from(every) < TURN);
        // (more to trace anew than there are balls for: everything)
        let kept = kept.filter(|_| balls.len() <= SK_BALLS);
        let (pvp, delta, n) = kept.map_or((vp, DVec3::ZERO, every.min(1)), |p| (p.0, cam - p.1, every));
        self.prev = (every > 0).then_some((vp, cam, cf, sun, size));
        let mut out = [[0.0; 4]; SK_BALLS];
        for (o, b) in out.iter_mut().zip(balls) {
            *o = *b;
        }
        let half = size[0] * size[1];
        // (15 stamps, never 0: an answer is taken only from the frame before; the half written is cleared first)
        let stamp = |n: u32| n % 15 + 1;
        Kept {
            vp: (pvp * Mat4::from_translation(delta.as_vec3())).to_cols_array_2d(),
            balls: out,
            sk: [n, stamp(self.n.wrapping_sub(1)), stamp(self.n), self.n],
            size: [half * ((self.n + 1) % 2), half * (self.n % 2), size[0], size[1]],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [64, 36];

    fn step(s: &mut SunKeep, cam: DVec3, sun: DVec3) -> Kept {
        s.next(EVERY, glam::camera::rh::proj::directx::perspective_infinite_reverse(1.0, 1.0, 0.1), cam, 0, sun, SIZE, &[])
    }

    /// Kept only from the frame just before: after a jump, a lost picture, a new size or a skipped night all is traced.
    #[test]
    fn shadows_are_kept_only_from_a_frame_that_still_holds() {
        let mut s = SunKeep::default();
        assert_eq!(step(&mut s, DVec3::ZERO, DVec3::X).sk[0], 1, "nothing before the first");
        assert_eq!(step(&mut s, DVec3::X, DVec3::X).sk[0], EVERY);
        assert_eq!(step(&mut s, DVec3::X * 30.0, DVec3::X).sk[0], 1, "a jump");
        assert_eq!(step(&mut s, DVec3::X * 30.0, DVec3::new(1.0, 0.1, 0.0).normalize()).sk[0], 1, "the sun jumped");
        s.drop_history();
        assert_eq!(step(&mut s, DVec3::X * 30.0, DVec3::new(1.0, 0.1, 0.0).normalize()).sk[0], 1, "a lost picture");
        let k = s.next(EVERY, Mat4::IDENTITY, DVec3::X * 30.0, 0, DVec3::new(1.0, 0.1, 0.0).normalize(), [32, 18], &[]);
        assert_eq!(k.sk[0], 1, "another size");
        assert_eq!(s.next(0, Mat4::IDENTITY, DVec3::ZERO, 0, DVec3::X, SIZE, &[]).sk[0], 0, "off");
        s.next(EVERY, Mat4::IDENTITY, DVec3::ZERO, 0, DVec3::X, SIZE, &[]);
        assert_eq!(s.next(EVERY, Mat4::IDENTITY, DVec3::ZERO, 0, DVec3::X, SIZE, &[[0.0, 0.0, 0.0, 1.0]; SK_BALLS + 1]).sk[0], 1, "more new than balls");
    }

    /// The ape's every corner, where it stands and where it stood a frame ago, is well inside its ball.
    #[test]
    fn a_body_fits_its_ball() {
        let pal = engine::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
        let ape = engine::models::parse_life("ape.toml", include_str!("../../../data/models/ape.toml"), &pal, &|_| true, &|_| true).unwrap().0;
        let mut s = SunKeep::default();
        let mut stood = 0.0;
        for h in [0.0, 0.0, -2.0, -2.0] {
            // (lying on its side in its planet's frame: up is x)
            let q = crate::proxy::Proxy { body: 0, x: [0.0, 1.0, 0.0, 6000.0 + h, 0.0, 0.0, 1.0, 5.0, 1.0, 0.0, 0.0, 7.0], id: 1 };
            let (mid, r) = s.body_ball(&q, true);
            for c in crate::proxy::boxes(&ape).into_iter().flatten() {
                for x in [stood, h] {
                    let at = DVec3::new(6000.0 + f64::from(x + c.y), 5.0 + f64::from(c.z), 7.0 + f64::from(c.x));
                    assert!((at - mid).length() + 0.3 < f64::from(r), "{c} at {x}, now {h}");
                }
            }
            stood = h;
        }
        let q = crate::proxy::Proxy { body: 0, x: [0.0, 1.0, 0.0, 6000.0, 0.0, 0.0, 1.0, 5.0, 1.0, 0.0, 0.0, 7.0], id: 1 };
        assert_eq!(s.body_ball(&q, false).1, 3.0, "another player's");
    }

    /// A frame reads the half and the stamp the one before wrote, and never writes the half it reads.
    #[test]
    fn a_frame_reads_what_the_last_one_wrote() {
        let mut s = SunKeep::default();
        let mut was = step(&mut s, DVec3::ZERO, DVec3::X);
        for _ in 0..70 {
            let now = step(&mut s, DVec3::ZERO, DVec3::X);
            assert_eq!((now.size[0], now.sk[1]), (was.size[1], was.sk[2]));
            assert!(now.size[0] != now.size[1] && now.sk[1] != now.sk[2] && now.sk[2] < 16 && now.sk[1] > 0);
            was = now;
        }
    }

    /// A point ahead is found where it stood on last frame's screen when the camera steps aside.
    #[test]
    fn a_point_is_found_where_it_was_on_the_last_screen() {
        let mut s = SunKeep::default();
        let vp = glam::camera::rh::proj::directx::perspective_infinite_reverse(1.0, 1.0, 0.1);
        step(&mut s, DVec3::ZERO, DVec3::X);
        let k = step(&mut s, DVec3::X, DVec3::X);
        let world = glam::Vec3::new(1.0, 0.5, -5.0);
        let (now, was) = (Mat4::from_cols_array_2d(&k.vp) * (world - glam::Vec3::X).extend(1.0), vp * world.extend(1.0));
        assert!((now - was).length() < 1e-5, "{now} {was}");
    }
}
