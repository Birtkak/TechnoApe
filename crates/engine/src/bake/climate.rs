//! What the map keeps of the bake's air (W3): the air columns' ground, the year's means per column, and the
//! grid's state at the year's end, world time 0, from which the live grid (`crate::weather`) starts. A cell's
//! baked temperature is the means brought to it the way the bake brought them (`land::upsample_at`) less the
//! lapse by its height, so the map need not keep 3.5 million of them.
use super::air::{Air, Params, State};
use super::grid::Grid;
use serde::{Deserialize, Serialize};

/// Steps of a hot planet's wind run into its climate: some three hours, until it blows steadily.
const HOT_STEPS: usize = 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Climate {
    /// Air columns per face edge (`LifeParams::air_cell_m` wide), and the bake's radius, metres.
    pub m: u32,
    pub r: f64,
    /// Per air column: the mean land height (0 over water) and the share of open water.
    pub ground: Vec<f32>,
    pub water: Vec<f32>,
    /// The year's means per air column: the surface air's potential temperature (C at sea level), its day
    /// swing (K) and rain and snow (mm a day).
    pub theta: Vec<f32>,
    pub swing: Vec<f32>,
    pub rain: Vec<f32>,
    /// The grid at the year's end.
    pub state: State,
    /// Its wind from its forces (ADR 0264), else the bands: not in the bytes, it follows from the map's version
    /// (15 on, `Map::from_bytes`).
    #[serde(skip)]
    pub forces: bool,
    /// A hot planet's (`Climate::hot`): its air runs by `Params::hot`. Not in the bytes either.
    #[serde(skip)]
    pub hot: bool,
    /// Titan's (`Climate::cold`): its air runs by `Params::cold`. Not in the bytes either.
    #[serde(skip)]
    pub cold: bool,
    /// A planet's under thin air (`Climate::thin`): its air runs by `Params::thin`.
    #[serde(skip)]
    pub thin: bool,
}

impl Climate {
    /// Checks a climate from a file or a server: sizes that fit its grid, numbers that are numbers.
    pub fn check(&self) -> Result<(), String> {
        if !(2..=4096).contains(&self.m) || !(self.r.is_finite() && self.r > 0.0) {
            return Err(format!("a climate of {} columns a face edge that does not fit", self.m));
        }
        let n = 6 * self.m as usize * self.m as usize;
        let fine = [&self.ground, &self.water, &self.theta, &self.swing, &self.rain].iter().all(|v| v.len() == n && v.iter().all(|x| x.is_finite()));
        if !fine {
            return Err(format!("a climate of {} columns a face edge that does not fit", self.m));
        }
        // the state against the grid it belongs to
        self.air().map(|_| ())
    }
    /// The climate of a planet under thick air (`bake::venus`), radius `r`, over its map's ground (`h` on `fine`): dry, one
    /// heat from pole to pole but for a few degrees, `HOT_STEPS` steps of its own wind run in.
    pub fn hot(r: f64, fine: &Grid, h: &[f32]) -> Climate {
        Climate { hot: true, ..Climate::dry(r, fine, h, Params::hot()) }
    }
    /// The climate of a moon under cold thick air (`bake::titan`), as `hot`: some -179 C from pole to pole.
    pub fn cold(r: f64, fine: &Grid, h: &[f32]) -> Climate {
        Climate { cold: true, ..Climate::dry(r, fine, h, Params::cold()) }
    }
    /// The climate of a planet under thin air (Mars), as `hot`. In no map: worked out from its ground when its wind is asked for.
    pub fn thin(r: f64, fine: &Grid, h: &[f32]) -> Climate {
        Climate { thin: true, ..Climate::dry(r, fine, h, Params::thin()) }
    }
    fn dry(r: f64, fine: &Grid, h: &[f32], p: Params) -> Climate {
        let m = super::life::air_cells(fine.m as f64 * 8.0, super::life::LifeParams::default().air_cell_m, 1).0;
        let g = Grid::new(m, r);
        let mut sum = vec![(0f64, 0u32); g.n()];
        for c in 0..fine.n() as u32 {
            let s = &mut sum[g.locate(fine.d(c)) as usize];
            *s = (s.0 + h[c as usize] as f64, s.1 + 1);
        }
        let ground: Vec<f32> = sum.iter().map(|s| (s.0 / s.1.max(1) as f64) as f32).collect();
        let n = g.n();
        let mut a = Air::new(m, r, ground.clone(), vec![0.0; n], p);
        for _ in 0..HOT_STEPS {
            a.step(crate::weather::DT);
        }
        a.t = 0.0;
        let theta = (0..n).map(|c| a.theta[c * super::air::LAYERS]).collect();
        Climate { m: m as u32, r, ground, water: vec![0.0; n], theta, swing: vec![0.0; n], rain: vec![0.0; n], state: a.state(), forces: true, hot: false, cold: false, thin: false }
    }
    /// The constants its air runs by.
    pub fn params(&self) -> Params {
        if self.hot {
            Params::hot()
        } else if self.cold {
            Params::cold()
        } else if self.thin {
            Params::thin()
        } else {
            Params { momentum: self.forces, ..Params::default() }
        }
    }
    /// The air columns' grid.
    pub fn grid(&self) -> Grid {
        Grid::new(self.m as usize, self.r)
    }
    /// The live grid at the state the bake left it in.
    pub fn air(&self) -> Result<Air, String> {
        let mut a = Air::new(self.m as usize, self.r, self.ground.clone(), self.water.clone(), self.params());
        a.restore(&self.state)?;
        Ok(a)
    }
    /// The year's means at unit direction `d`, smoothed over the air columns as the bake smoothed them to its
    /// cells: (potential temperature C, day swing K, rain mm a day). `g` is `grid()`.
    pub fn at(&self, g: &Grid, d: glam::DVec3) -> (f32, f32, f32) {
        let d32 = d.as_vec3().to_array();
        let k = g.locate(glam::DVec3::from_array(d32.map(f64::from)));
        let f = |v: &[f32]| super::land::upsample_at(g, d32, k, v);
        (f(&self.theta), f(&self.swing), f(&self.rain))
    }
    /// `at`'s temperature alone.
    pub fn theta_at(&self, g: &Grid, d: glam::DVec3) -> f32 {
        self.one_at(g, d, &self.theta)
    }
    /// The share of open water at unit direction `d`, 0 to 1, smoothed as `at` (what holds the season's heat).
    pub fn water_at(&self, g: &Grid, d: glam::DVec3) -> f32 {
        self.one_at(g, d, &self.water)
    }
    fn one_at(&self, g: &Grid, d: glam::DVec3, v: &[f32]) -> f32 {
        let d32 = d.as_vec3().to_array();
        super::land::upsample_at(g, d32, g.locate(glam::DVec3::from_array(d32.map(f64::from))), v)
    }
}
