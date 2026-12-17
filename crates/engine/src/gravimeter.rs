//! The gravimeter ([draft]): local gravity read from the real mass field. The pull the world moves by (`World::gravity`) is
//! each body's interior as a sphere; the gravimeter adds what the cells within `REACH` hold more or less than that: every
//! cell's density (`recipes::density_of`: a block row's own `density`, an ore's real one) less plain rock's under the ground
//! as it formed (its column's height), less nothing over it, each pulling as a point mass by the world's constant
//! (`Interior::k`). So it reads as a surveyor's anomaly with the land's shape taken out: a dense ore body under it reads
//! more, a cave, soil or a light ore less, a hill mined away less, a building more. shortcut: the felt pull leaves these
//! out (under a thousandth of it); cells over a face's seam are not counted.
use crate::blocks::BLOCKS;
use crate::ore::Bearing;
use crate::world::{Block, World};
use glam::{DVec3, IVec3};

/// How far the instrument counts cells, m: a body's anomaly falls as its distance squared, one 50 m down is a few
/// mm/s2.
pub const REACH: i32 = 48;
/// The block it is.
pub const NAME: &str = "gravimeter";

/// What the gravimeter reads where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// The pull there, m/s2: the planet's smooth one (`mean`) and the cells' (`anomaly`, down positive).
    pub g: f64,
    pub mean: f64,
    pub anomaly: f64,
    /// The cells' pull across the ground, m/s2 (its length: towards the mass in excess).
    pub across: DVec3,
}

/// Plain rock's density, kg/m3: what the instrument is zeroed on.
pub fn rock() -> f64 {
    crate::recipes::density_of(BLOCKS.id("stone"))
}

/// The gravimeter standing in cell `at` (its floor the cell under it).
pub fn read(w: &World, at: Block) -> Reading {
    let body = &w.bodies[at.body as usize];
    let (n, k, rock) = (body.n, body.interior.k, rock());
    let p = w.block_centre(at);
    let up = crate::phys::up(w, p);
    let mut pull = DVec3::ZERO;
    for di in -REACH..=REACH {
        for dj in -REACH..=REACH {
            let col = at.pos + IVec3::new(di, dj, 0);
            if !(0..n).contains(&col.x) || !(0..n).contains(&col.y) || di * di + dj * dj > REACH * REACH {
                continue;
            }
            let top = Block { pos: col, ..at };
            let height = w.column_height(top);
            let rise = ((REACH * REACH - di * di - dj * dj) as f64).sqrt() as i32;
            for dz in -rise..=rise {
                let c = Block { pos: col + IVec3::Z * dz, ..at };
                if c.pos.z < 0 || c == at {
                    continue;
                }
                let m = w.edit(c).unwrap_or_else(|| w.generated_under(c, height));
                let rho = if BLOCKS.solid(m) { crate::recipes::density_of(m) } else { 0.0 };
                let d = rho - if body.layer_r(c.pos.z as f64 + 0.5) < height { rock } else { 0.0 };
                if d != 0.0 {
                    let r = w.block_centre(c) - p;
                    pull += r * (k * d / r.length().powi(3));
                }
            }
        }
    }
    let mean = w.gravity(p).length();
    let anomaly = -pull.dot(up);
    Reading { g: mean + anomaly, mean, anomaly, across: pull + up * anomaly }
}

impl Reading {
    /// The line the instrument shows: the pull, its mean, the difference in mm/s2 and which way the ground pulls more.
    pub fn line(&self, p: DVec3, up: DVec3) -> String {
        let mm = |a: f64| a * 1000.0;
        let way = if mm(self.across.length()) >= 0.05 {
            crate::ore::bearing(p, p + self.across.normalize() - up * up.dot(self.across.normalize()), 2).map(|b| Bearing { tilt: None, ..b }.text())
        } else {
            None
        };
        format!(
            "Gravimeter: {:.4} m/s2, the planet's mean here {:.4}: {:+.2} mm/s2{}",
            self.g,
            self.mean,
            mm(self.anomaly),
            way.map_or(String::new(), |w| format!("; pulled most to the {w} ({:.2} mm/s2 across)", mm(self.across.length())))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spot on the noise land, the gravimeter's cell on it.
    fn ground() -> (World, Block) {
        let w = World::new(768, 32, 5);
        let at = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        (w, at)
    }

    fn fill(w: &mut World, at: Block, from: IVec3, to: IVec3, m: u16) {
        for i in from.x..=to.x {
            for j in from.y..=to.y {
                for z in from.z..=to.z {
                    w.set_block(Block { pos: at.pos + IVec3::new(i, j, z), ..at }, m);
                }
            }
        }
    }

    /// Ground as it formed reads the planet's mean and what its soil and caves weigh less than rock; a body of hematite 20 m under the
    /// instrument reads about what its excess mass pulls at that distance (a few mm/s2 more), and from beside it the ground pulls
    /// across towards it; a room dug under the instrument, or a hill beside it mined away, reads less.
    #[test]
    fn a_gravimeter_reads_the_mass_under_it() {
        let (mut w, at) = ground();
        let plain = read(&w, at);
        assert!((plain.g - plain.mean - plain.anomaly).abs() < 1e-12 && (plain.mean - w.gravity(w.block_centre(at)).length()).abs() < 1e-12);
        let side = Block { pos: at.pos + IVec3::new(30, 0, 0), ..at };
        let side = w.air_over_ground(0, w.block_centre(side).normalize());
        let plain_side = read(&w, side);
        // 12 x 12 x 4 m of hematite, its middle 20 m under the instrument's floor
        let hematite = BLOCKS.id("hematite");
        fill(&mut w, at, IVec3::new(-6, -6, -22), IVec3::new(5, 5, -19), hematite);
        let over = read(&w, at);
        let excess = (crate::recipes::density_of(hematite) - rock()) * 576.0;
        let expect = w.bodies[0].interior.k * excess / (20.0f64 * 20.0);
        let ore = over.anomaly - plain.anomaly;
        assert!(ore > 0.8 * expect && ore < 1.25 * expect, "{ore} against {expect}");
        assert!(ore > 1e-3, "a few mm/s2 at least: {ore}");
        // 30 m off to the side it pulls across towards the body, and less down
        let beside = read(&w, side);
        let towards = w.block_centre(at) - w.block_centre(side);
        assert!((beside.across - plain_side.across).dot(towards) > 0.0, "{beside:?}");
        assert!(beside.anomaly - plain_side.anomaly < ore);
        // a room dug out under it pulls less
        fill(&mut w, at, IVec3::new(-3, -3, -6), IVec3::new(3, 3, -2), crate::blocks::AIR);
        assert!(read(&w, at).anomaly < over.anomaly - 1e-3);
        let t = std::time::Instant::now();
        let now = read(&w, at);
        println!("a read {:.1} ms; plain {}", t.elapsed().as_secs_f64() * 1000.0, plain.line(w.block_centre(at) - w.bodies[0].centre, crate::phys::up(&w, w.block_centre(at))));
        println!("over the ore, k {:.3e}: {} (the ore's own {:+.2} mm/s2 against {:.2} by its excess mass); dug {:+.2}", w.bodies[0].interior.k, over.line(w.block_centre(at) - w.bodies[0].centre, crate::phys::up(&w, w.block_centre(at))), ore * 1e3, expect * 1e3, now.anomaly * 1e3);
    }
}
