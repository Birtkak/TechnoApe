//! Waves on the open sea (ADR 0252, docs/decisions/sky-weather-and-water.md "Waves"): a coarse field of wind sea over
//! the generated sea, apart from the stored water (`liquid`), which never sees it. Each cell of CELL x CELL columns
//! holds its significant height squared (the wave energy over rho g / 16, m^2) and its mean direction. Each step the
//! wind of the air grid grows it toward the fully developed sea (Pierson-Moskowitz), whitecapping takes what stands
//! over that, it runs downwind at its group speed (so a short fetch keeps it low: JONSWAP's growth), and a shallow
//! cell breaks it to BREAK of its depth. Land, sea ice and lakes hold none; the shore takes what runs onto it.
//! Deterministic: the same steps of the same wind give the same sea, at any dt.
use crate::world::Body;
use glam::DVec3;

/// Columns a side of a cell.
pub const CELL: i32 = 64;
/// The fully developed sea's height, Hs = PM_HS U^2 / g (Pierson-Moskowitz).
pub const PM_HS: f64 = 0.21;
/// The wind sea's growth time over U / g: a steady wind's sea grows as E_pm (1 - exp(-t / tau)), and over a fetch x
/// at the group speed cg as E_pm (1 - exp(-x / (cg tau))). At 3.0e4 the small fetch's growth is JONSWAP's,
/// E = 2.56e-6 U^2 x / g (Hs = 0.0016 U^2/g sqrt(g x / U^2)), with cg the developed sea's 0.57 U.
pub const GROW: f64 = 3.0e4;
/// The least wind (m/s) the growth time is taken at: a calm sea's swell dies over GROW SWELL_U / g (51 min on Terra).
pub const SWELL_U: f64 = 2.0;
/// Waves break where their height passes this share of the depth.
pub const BREAK: f64 = 0.78;
/// The wind sea's steepness, Hs over its peak wavelength: Pierson-Moskowitz's (0.21 over 2 pi 1.3).
pub const STEEP: f64 = 0.0257;
/// Advection sub-steps at most a step: a time warp's long step moves the sea at most this many half cells.
const SUBSTEPS: usize = 16;
/// No neighbour (land, ice, a lake): what runs onto it is gone.
const NONE: u32 = u32::MAX;

pub struct Waves {
    /// Cells a face edge, and gravity at the surface (m/s^2).
    pub m: i32,
    pub g: f64,
    /// A cell's width, m.
    dx: f64,
    /// The sea cells: their index on the body (face m^2 + j m + i), depth (m), centre (unit direction), the sea cells
    /// next to them toward -i, +i, -j, +j (NONE for none) and the unit tangents toward those.
    pub cells: Vec<u32>,
    depth: Vec<f64>,
    pub up: Vec<DVec3>,
    nb: Vec<[u32; 4]>,
    to: Vec<[DVec3; 4]>,
    /// Each sea cell's Hs^2 (m^2) and mean direction (a unit tangent).
    pub e: Vec<f64>,
    pub d: Vec<DVec3>,
}

impl Waves {
    /// The field over body `b`'s open sea, calm; None on a body without a sea.
    pub fn new(b: &Body) -> Option<Waves> {
        b.sea?;
        let m = b.n / CELL;
        let dx = CELL as f64 * std::f64::consts::FRAC_PI_2 * b.radius / b.n as f64;
        let id = |f: usize, i: i32, j: i32| (f as i32 * m * m + j.clamp(0, m - 1) * m + i.clamp(0, m - 1)) as u32;
        let mut at = vec![NONE; (6 * m * m) as usize];
        let (mut cells, mut depth, mut up, mut to) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut nbid = Vec::new();
        for f in 0..6 {
            for cj in 0..m {
                for ci in 0..m {
                    let (x, y) = ((ci as f64 + 0.5) * CELL as f64, (cj as f64 + 0.5) * CELL as f64);
                    let u = b.dir(f, x, y);
                    let Some((top, reach, None)) = b.water_at(f as u8, x as i32, y as i32) else { continue };
                    let h = b.layer_r(top) - b.ground_r(f, x, y);
                    if reach != crate::liquid::SEA || h <= 0.0 || b.biome_at(f, x, y, u) == Some(crate::bake::life::ICE) {
                        continue;
                    }
                    let ti = (b.dir(f, x + 1.0, y) - b.dir(f, x - 1.0, y)).normalize();
                    let tj = (b.dir(f, x, y + 1.0) - b.dir(f, x, y - 1.0)).normalize();
                    let (mut n4, mut t4) = ([0u32; 4], [DVec3::ZERO; 4]);
                    for (q, t) in [-ti, ti, -tj, tj].into_iter().enumerate() {
                        let p = (u + t * (dx / b.radius)).normalize();
                        let (nf, ni, nj) = b.locate(p);
                        n4[q] = id(nf, (ni / CELL as f64).floor() as i32, (nj / CELL as f64).floor() as i32);
                        t4[q] = (p - u * p.dot(u)).normalize();
                    }
                    at[id(f, ci, cj) as usize] = cells.len() as u32;
                    cells.push(id(f, ci, cj));
                    (depth.push(h), up.push(u), to.push(t4), nbid.push(n4));
                }
            }
        }
        let nb = nbid.iter().map(|n4: &[u32; 4]| n4.map(|k| at[k as usize])).collect();
        Some(Waves::from_cells(m, b.interior.surface_g, dx, cells, depth, up, nb, to))
    }

    #[allow(clippy::too_many_arguments)]
    fn from_cells(m: i32, g: f64, dx: f64, cells: Vec<u32>, depth: Vec<f64>, up: Vec<DVec3>, nb: Vec<[u32; 4]>, to: Vec<[DVec3; 4]>) -> Waves {
        let n = cells.len();
        let d = to.iter().map(|t| t[1]).collect();
        Waves { m, g, dx, cells, depth, up, nb, to, e: vec![0.0; n], d }
    }

    /// Sea cell k's significant height, m.
    pub fn hs(&self, k: usize) -> f64 {
        self.e[k].sqrt()
    }

    /// Sea cell k's peak period, s: a wind sea's wavelength is its height over STEEP.
    pub fn period(&self, k: usize) -> f64 {
        (std::f64::consts::TAU * self.hs(k) / STEEP / self.g).sqrt()
    }

    /// Sea cell k as the wire carries it (`ToClient::Waves`): Hs in 4 cm (a storm's 10 m fits), the peak period in 0.1 s (both at most
    /// 255), the direction in 256ths of a turn from the face's +i toward its +j.
    pub fn sent(&self, k: usize) -> [u8; 3] {
        let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        let a = self.d[k].dot(self.to[k][3]).atan2(self.d[k].dot(self.to[k][1]));
        [q(self.hs(k) / 0.04), q(self.period(k) / 0.1), (a / std::f64::consts::TAU * 256.0).round().rem_euclid(256.0) as u8]
    }

    /// Whether a client told `a` of a cell is to be told `b`: Hs or the period two steps off, the direction three.
    pub fn moved(a: [u8; 3], b: [u8; 3]) -> bool {
        a[0].abs_diff(b[0]) >= 2 || a[1].abs_diff(b[1]) >= 2 || (a[2].wrapping_sub(b[2]) as i8).unsigned_abs() >= 3
    }

    /// Sea cell k's group speed, m/s: half the deep water's phase speed, never over the shallow water's sqrt(g h).
    fn group(&self, k: usize) -> f64 {
        (self.g * self.period(k) / (2.0 * std::f64::consts::TAU)).min((self.g * self.depth[k]).sqrt())
    }

    /// `dt` seconds of wind sea: `wind(k)` the surface wind over sea cell k, a tangent in m/s.
    pub fn step(&mut self, dt: f64, wind: impl Fn(usize) -> DVec3) {
        if dt <= 0.0 {
            return;
        }
        let n = self.e.len();
        // the wind's input and whitecapping: toward its developed sea, exactly over dt (bounded at any dt); what it
        // adds turns the sea toward it
        for k in 0..n {
            let w = wind(k);
            let u = w.length();
            let e_pm = (PM_HS * u * u / self.g).powi(2);
            let a = 1.0 - (-dt * self.g / (GROW * u.max(SWELL_U))).exp();
            let grown = (e_pm - self.e[k]).max(0.0) * a;
            if grown > 0.0 {
                self.d[k] = (self.d[k] * self.e[k] + w / u * grown).normalize_or(w / u);
            }
            self.e[k] += (e_pm - self.e[k]) * a;
        }
        // downwind at the group speed, upwind (donor cell) in sub-steps of at most half a cell; a cell's energy
        // leaves toward its neighbours by how far its direction points at each, and brings its direction along
        let speed: Vec<f64> = (0..n).map(|k| self.group(k)).collect();
        let most = speed.iter().fold(0.0f64, |a, &b| a.max(b)) * dt / self.dx;
        let subs = ((most / 0.5).ceil() as usize).clamp(1, SUBSTEPS);
        let h = dt / subs as f64;
        for _ in 0..subs {
            let (mut e2, mut v2) = (vec![0.0; n], vec![DVec3::ZERO; n]);
            for k in 0..n {
                let (e, d) = (self.e[k], self.d[k]);
                let out = self.to[k].map(|t| d.dot(t).max(0.0));
                let sum: f64 = out.iter().sum();
                let mut stay = 1.0;
                if sum > 0.0 {
                    let f = (speed[k] * h / self.dx).min(0.5);
                    for q in 0..4 {
                        let share = f * out[q] / sum;
                        stay -= share;
                        let j = self.nb[k][q] as usize;
                        if self.nb[k][q] != NONE {
                            e2[j] += e * share;
                            v2[j] += (d - self.up[j] * d.dot(self.up[j])) * e * share;
                        }
                    }
                }
                e2[k] += e * stay;
                v2[k] += d * e * stay;
            }
            for k in 0..n {
                self.e[k] = e2[k];
                self.d[k] = v2[k].try_normalize().unwrap_or(self.d[k]);
            }
        }
        // depth-induced breaking
        for k in 0..n {
            self.e[k] = self.e[k].min((BREAK * self.depth[k]).powi(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight channel of `n` cells `dx` wide, `depth` deep, running along x: land past both ends.
    fn channel(n: usize, dx: f64, depth: f64) -> Waves {
        let (x, y) = (DVec3::X, DVec3::Y);
        let nb = (0..n).map(|k| [if k > 0 { k as u32 - 1 } else { NONE }, if k + 1 < n { k as u32 + 1 } else { NONE }, NONE, NONE]).collect();
        Waves::from_cells(1, 9.81, dx, (0..n as u32).collect(), vec![depth; n], vec![DVec3::Z; n], nb, vec![[-x, x, -y, y]; n])
    }

    /// The same, but a ring: no shore, so no fetch.
    fn ring(n: usize, dx: f64, depth: f64) -> Waves {
        let mut w = channel(n, dx, depth);
        w.nb[0][0] = n as u32 - 1;
        w.nb[n - 1][1] = 0;
        w
    }

    fn run(w: &mut Waves, secs: f64, dt: f64, wind: DVec3) {
        for _ in 0..(secs / dt) as usize {
            w.step(dt, |_| wind);
        }
    }

    /// Calm air keeps a calm sea calm, and lets a sea that was there die down.
    #[test]
    fn calm_air_gives_a_calm_sea() {
        let mut w = ring(8, 64.0, 30.0);
        run(&mut w, 3600.0, 1.0, DVec3::ZERO);
        assert!(w.e.iter().all(|&e| e == 0.0), "{:?}", w.e);
        w.e.iter_mut().for_each(|e| *e = 1.0);
        // over GROW SWELL_U / g: 1.7 h at 9.81 m/s^2
        run(&mut w, 10.0 * 3600.0, 10.0, DVec3::ZERO);
        assert!(w.e.iter().all(|&e| e < 0.01), "a swell dies down in calm air: {:?}", w.e);
    }

    /// A steady wind over a sea with no shore grows it to the fully developed sea, Hs = 0.21 U^2 / g, and no higher.
    #[test]
    fn a_steady_wind_grows_the_sea_to_the_pierson_moskowitz_limit() {
        let mut w = ring(8, 64.0, 1000.0);
        let u = 10.0;
        let pm = PM_HS * u * u / 9.81;
        run(&mut w, 2.0 * 3600.0, 10.0, DVec3::X * u);
        assert!(w.hs(0) > 0.1 * pm && w.hs(0) < 0.9 * pm, "growing after 2 h: {} of {pm}", w.hs(0));
        run(&mut w, 40.0 * 3600.0, 10.0, DVec3::X * u);
        assert!((0..8).all(|k| (w.hs(k) / pm - 1.0).abs() < 0.02), "fully developed: {} against {pm}", w.hs(0));
        assert!(w.d.iter().all(|d| d.dot(DVec3::X) > 0.99), "running with the wind: {:?}", w.d[0]);
    }

    /// Off a shore the wind sea grows with the fetch: low by the shore, higher downwind, as JONSWAP's
    /// Hs = 0.0016 U^2/g sqrt(g x / U^2) within a factor of 2 at a few kilometres.
    #[test]
    fn a_longer_fetch_gives_higher_waves() {
        let (u, dx) = (10.0, 64.0);
        let mut w = channel(64, dx, 1000.0);
        run(&mut w, 30.0 * 3600.0, 10.0, DVec3::X * u);
        assert!((1..64).all(|k| w.hs(k) >= w.hs(k - 1)), "higher downwind: {:?}", (0..64).map(|k| w.hs(k)).collect::<Vec<_>>());
        for k in [15, 31, 63] {
            let x = (k as f64 + 0.5) * dx;
            let jonswap = 0.0016 * u * u / 9.81 * (9.81 * x / (u * u)).sqrt();
            assert!(w.hs(k) > 0.5 * jonswap && w.hs(k) < 2.0 * jonswap, "{x} m off the shore: {} against JONSWAP's {jonswap}", w.hs(k));
        }
    }

    /// Waves break in shallow water: never higher than BREAK of the depth.
    #[test]
    fn a_shallow_shore_breaks_them() {
        let mut w = ring(8, 64.0, 1000.0);
        w.depth[3] = 0.3;
        w.depth[4] = 0.2;
        run(&mut w, 40.0 * 3600.0, 10.0, DVec3::X * 15.0);
        assert!(w.hs(3) <= BREAK * 0.3 + 1e-9 && w.hs(4) <= BREAK * 0.2 + 1e-9, "{} {}", w.hs(3), w.hs(4));
        // (the shoal shelters what lies downwind of it: the deep cells' fetch starts there)
        assert!(w.hs(2) > BREAK * 0.3, "the deep water stands higher than the shoal lets through: {}", w.hs(2));
    }

    /// A time warp's long step stays bounded: never negative, never over the developed sea, never NaN.
    #[test]
    fn a_big_dt_stays_bounded() {
        let u = 20.0;
        let pm = PM_HS * u * u / 9.81;
        for dt in [1e3, 1e5, 1e7] {
            let mut w = channel(16, 64.0, 1000.0);
            w.step(dt, |_| DVec3::X * u);
            w.step(dt, |_| DVec3::Y * u);
            assert!(w.e.iter().all(|&e| e.is_finite() && e >= 0.0 && e.sqrt() <= pm * (1.0 + 1e-9)), "dt {dt}: {:?}", w.e);
            assert!(w.d.iter().all(|d| d.is_finite() && (d.length() - 1.0).abs() < 1e-9));
            assert!(w.hs(15) > 0.0, "dt {dt}: the wind made a sea");
        }
    }
}
