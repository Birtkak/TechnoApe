//! The live air grid (W3, `docs/design/air.md`, ADR 0060): the bake's own model (`bake::air`) stepping on
//! with the world's clock on the server, off its thread.
//!
//! - **A step is `DT` seconds of world time.** When the grid is a step or more behind the clock, the server
//!   hands it to a worker thread for up to `MAX_STEPS` steps and takes it back `LAG` ticks later (waiting if
//!   it is not done; on Terra it takes 1.6 ms). What a job does is fixed when it is handed over, and
//!   what the game reads changes only on the tick it is taken back, so the weather is the same on every run
//!   of the same ticks: thread timing never shows.
//! - **Under a time warp it keeps up to `MAX_STEPS` steps a second;** further behind, its clock jumps to the
//!   world's and the weather in between is skipped.
//! - It starts from the map's climate, the grid as the bake's year left it at world time 0, or from a save.
use crate::same::Same;
use crate::bake::air::{Air, State, LAYERS};
use crate::bake::grid::Grid;
use crate::bake::Climate;
use crate::world::{fnv, FNV0};
use glam::DVec3;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

/// Seconds of world time a live step: the bake's own, so a year of live weather is the bake's year (at 5 s
/// it rained 10 to 20 % less in every biome: W3's rain check). Once every 200 ticks.
pub const DT: f32 = 10.0;
/// Ticks from handing a job over to taking it back.
pub const LAG: u64 = 20;
/// Steps a job takes at most: a second of real time keeps up with a time warp of 80.
pub const MAX_STEPS: usize = 8;
/// How far a biome's mean rain over a year of live weather may lie from the bake's, as a share of the bake's
/// (W3's rain check, `tests::the_bakes_rain_is_a_year_of_live_weather_in_every_biome`).
/// 5 %: a year after the bake's repeats it to 0.1 % in every biome; the live step at 5 s (10 to 20 %) or a bake
/// without seasons (18 % at 60 to 70 degrees, `prototypes/air`) fail it.
pub const RAIN_TOLERANCE: f64 = 0.05;
/// What a planet blazing from a melt (`Body::blaze` 1) lays on its weather: K of warming, and the optical depth of the ash
/// that hangs over all of it. As it cools the sea its hot air held comes down as rain. Taste defaults.
pub const BLAZE_K: f32 = 60.0;
pub const ASH_TAU: f32 = 1.4;
/// The share of a river's flow at rest that generation carries: its dry-weather base (W5, ADR 0059). The rain
/// brings the rest: a column hands the reaches draining it (1 - BASE) of its land's runoff, by catchment.
pub const BASE: f64 = 0.5;

/// What the game reads of the grid, made on the worker after each job. Per air column:
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct View {
    /// the grid's clock, world seconds
    pub t: f64,
    /// the surface air's potential temperature, C at sea level (less `Params::lapse` a metre over the sea)
    pub theta: Vec<f32>,
    /// rain and snow over the job, mm an hour
    pub rain: Vec<f32>,
    /// the share of the sky the column's cloud covers, 0 to 1 (ADR 0076: by `Air::cloud_share`)
    pub cover: Vec<f32>,
    /// the surface wind, east and north, m/s
    pub wind: Vec<[f32; 2]>,
    /// every layer's wind (`Params::tops`), east and north, m/s: what a balloon drifts in ([draft]). Not sent or kept
    /// (a view read from elsewhere has none: the surface's is used)
    #[serde(skip)]
    pub aloft: Vec<[[f32; 2]; LAYERS]>,
    /// water units (`liquid::U` a block) the column's ground ran off to its rivers over the job: what W5's
    /// reaches take as live rain (air.md, pass 7)
    pub runoff: Vec<u32>,
    /// the air's ledger (`Air::ledger`) when the job ended, before the reaches took their share
    pub ledger: i128,
    /// FNV of all of it: the soak's state hash
    pub hash: u64,
    /// the job's wall time on its worker, ms (not in the hash)
    pub ms: f32,
    /// What the open sea holds (`Air::sea`), units: read off the air as `aloft` is, not saved.
    #[serde(skip)]
    pub sea: i64,
}

impl View {
    /// Every layer's wind of every column (`aloft`), read off the air.
    fn aloft(a: &Air) -> Vec<[[f32; 2]; LAYERS]> {
        (0..a.n).map(|c| std::array::from_fn(|l| a.layer_wind(c, l).into())).collect()
    }
    fn of(a: &Air, runoff: Vec<u32>, rain_units: &[u64], steps: usize) -> View {
        let n = a.n;
        let theta: Vec<f32> = (0..n).map(|c| a.theta[c * LAYERS]).collect();
        let secs = (steps.max(1) as f64) * DT as f64;
        let rain: Vec<f32> = (0..n).map(|c| (rain_units[c] as f64 / 4096.0 / a.area[c] as f64 * 1000.0 * 3600.0 / secs) as f32).collect();
        // the share of what the column holds where it rains (on Terra: none over a tenth of it, 0.7 its median,
        // 1.1 its wettest tenth), as a cover: clear stays clear, a mean sky is broken, a raining one overcast
        let cover: Vec<f32> = (0..n)
            .map(|c| {
                let x = ((a.cloud_share(c) - 0.2) / 1.0).clamp(0.0, 1.0);
                (x * x * (3.0 - 2.0 * x)).max(a.p.overcast)
            })
            .collect();
        let wind: Vec<[f32; 2]> = (0..n).map(|c| a.surface_wind(c).into()).collect();
        let mut h = fnv(FNV0, &a.t.to_bits().to_le_bytes());
        for v in theta.iter().chain(&rain).chain(&cover).chain(wind.iter().flatten()) {
            h = fnv(h, &v.to_bits().to_le_bytes());
        }
        for v in &runoff {
            h = fnv(h, &v.to_le_bytes());
        }
        View { t: a.t, theta, rain, cover, wind, aloft: Self::aloft(a), runoff, ledger: a.ledger(), hash: h, ms: 0.0, sea: a.sea }
    }
}

/// The air where someone stands (`Weather::here`), what a client is sent.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Here {
    /// the air at that height, C
    pub temp: f32,
    /// rain and snow, mm an hour
    pub rain: f32,
    /// cloud cover, 0 to 1
    pub cover: f32,
    /// the surface wind, east and north, m/s
    pub wind: [f32; 2],
    /// morning fog, 0 to 1 (`mist::fog`): the server's, where a player stands on the home; else 0
    pub fog: f32,
}

/// The threads every live air steps on, apart from the process's own pool: that one builds terrain, its queue is long and in the
/// client its threads give way to every other program. A step waited its turn there while the server's tick waited for the step
/// (13 s on Venus with the PC busy, 2026-12-23).
static POOL: std::sync::LazyLock<rayon::ThreadPool> =
    std::sync::LazyLock::new(|| rayon::ThreadPoolBuilder::new().num_threads(2).thread_name(|k| format!("air {k}")).build().expect("the air's threads"));

/// What a client draws of one air column (ADR 0076), a byte each: cloud cover (0 to 1 as 0 to 255), rain (the root of
/// its share of `RAIN_TOP`), wind east and north (`WIND_STEP` m/s a step, signed), lying snow (mm over `SNOW_TOP`),
/// surface air at sea level (C + 128), and dust's optical depth (`dust_byte`, ADR 0339; `encode` leaves it 0).
pub type Cell = [u8; 7];
/// Rain, mm an hour, the top of a cell's rain byte: a cloudburst.
pub const RAIN_TOP: f32 = 40.0;
/// Lying snow, mm of water, from which the ground shows all white (about 10 cm of snow).
pub const SNOW_TOP: f32 = 10.0;
pub const WIND_STEP: f32 = 0.25;

/// One air column of a planet that is not the home, as the map shows it (`ToClient::FarSky`): its wind too faint and its heat
/// too far off for a `Cell`'s bytes (Venus: 0.1 m/s at 460 C).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Column {
    /// the surface wind east and north, mm/s
    pub wind: [i16; 2],
    /// the surface air at the datum, tenths of a degree C
    pub temp: i16,
    /// cloud cover and rain, as a `Cell`'s
    pub cover: u8,
    pub rain: u8,
}

/// Whether `n` columns are a whole grid of the sphere: six square faces.
pub fn is_grid(n: usize) -> bool {
    let m = ((n / 6) as f64).sqrt().round() as usize;
    m > 0 && 6 * m * m == n
}

impl Column {
    /// The numbers a `Cell` is `decode`d to (no lying snow is told of).
    pub fn decode(self) -> (f32, f32, [f32; 2], f32, f32) {
        let (cover, rain, ..) = decode([self.cover, self.rain, 0, 0, 0, 0, 0]);
        (cover, rain, self.wind.map(|w| w as f32 / 1000.0), 0.0, self.temp as f32 / 10.0)
    }
}

/// A cell's bytes from the air's numbers, and back (`decode`).
pub fn encode(cover: f32, rain: f32, wind: [f32; 2], snow: f32, temp: f32) -> Cell {
    let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let s = |x: f32| ((x / WIND_STEP).round().clamp(-127.0, 127.0) as i8) as u8;
    [u(cover), u((rain.max(0.0) / RAIN_TOP).sqrt()), s(wind[0]), s(wind[1]), u(snow / SNOW_TOP), (temp.round().clamp(-128.0, 127.0) + 128.0) as u8, 0]
}
/// A cell's dust byte from an optical depth: log2(1 + tau) in steps of 1/25.5, so 0 is exactly 0, a step is under 3 %
/// and 255 is about 1000 (`dust_tau` back).
pub fn dust_byte(tau: f32) -> u8 {
    // (NaN and below 0: none)
    ((tau.max(0.0) + 1.0).log2_same() * 25.5).round().clamp(0.0, 255.0) as u8
}
pub fn dust_tau(b: u8) -> f32 {
    (b as f32 / 25.5).exp2_same() - 1.0
}
/// (cover 0..1, rain mm/h, wind east and north m/s, snow 0..1 of `SNOW_TOP`, temperature C)
pub fn decode(c: Cell) -> (f32, f32, [f32; 2], f32, f32) {
    let r = c[1] as f32 / 255.0;
    let s = |b: u8| b as i8 as f32 * WIND_STEP;
    (c[0] as f32 / 255.0, r * r * RAIN_TOP, [s(c[2]), s(c[3])], c[4] as f32 / 255.0, c[5] as f32 - 128.0)
}

/// How much of what falls is hail, 0 to 1, in rain of `rain` mm an hour and ground air of `temp` C at world time `t`
/// (ADR 0633): only a warm season's cloudburst throws its drops high enough to freeze, and its
/// hail comes in bursts of half a minute or so.
pub fn hail(rain: f32, temp: f32, t: f64) -> f32 {
    let up = |a: f32, b: f32, x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0);
    let heavy = up(11.0, 20.0, rain) * up(3.0, 7.0, temp) * (1.0 - up(28.0, 34.0, temp));
    // (two slow waves out of step, on the hour's clock, so everyone's hail starts together)
    let t = t.rem_euclid(3600.0) * std::f64::consts::TAU;
    let burst = ((t / 60.0).sin_same() + (t / 144.0 + 1.0).sin_same()) as f32;
    heavy * up(0.0, 0.5, burst)
}

/// A weather forced over the whole planet for testing and filming (`/weather`, ADR 0076): only what is sent
/// to clients changes, never the grid itself, so the rivers, the ledger and the soak's hash run on as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Force {
    pub cover: f32,
    /// mm an hour
    pub rain: f32,
    /// the wind's least speed, m/s (the grid's direction kept; east where it is calm)
    pub wind: f32,
    /// the surface air's temperature at sea level, C, where it is set
    pub temp: Option<f32>,
    /// lying snow, 0 to 1, where it is set
    pub snow: Option<f32>,
    /// fog, 0 to 1 (`Here::fog`)
    pub fog: f32,
}

impl Force {
    /// The names `/weather` takes: Some(None) is the grid's own weather again.
    pub fn named(name: &str) -> Option<Option<Force>> {
        let f = |cover, rain, wind| Force { cover, rain, wind, temp: None, snow: None, fog: 0.0 };
        Some(Some(match name {
            "auto" | "live" | "off" => return Some(None),
            "clear" => Force { snow: Some(0.0), ..f(0.0, 0.0, 0.0) },
            "cloudy" => f(0.75, 0.0, 0.0),
            "rain" => f(0.95, 4.0, 3.0),
            "storm" => f(1.0, 20.0, 12.0),
            // a dry, fresh breeze of at least 8 m/s (a windmill's good day, [draft])
            "windy" => Force { snow: Some(0.0), ..f(0.3, 0.0, 8.0) },
            "snow" => Force { temp: Some(-6.0), snow: Some(1.0), ..f(0.9, 3.0, 2.0) },
            // still, damp air under a clear sky (ADR 0633): thickest whatever the hour
            "fog" => Force { fog: 1.0, ..f(0.1, 0.0, 0.0) },
            // a warm cloudburst with hailstones in it (`hail`)
            "hail" => Force { temp: Some(14.0), ..f(1.0, 26.0, 8.0) },
            // a shower with the sun on it: a rainbow wherever the sun stands under 42 degrees
            "rainbow" => Force { temp: Some(15.0), snow: Some(0.0), ..f(0.45, 1.5, 2.0) },
            // a dry sky of that cover share, 0 to 1, for the clouds' stills (ADR 0108)
            _ => f(name.parse().ok().filter(|c: &f32| (0.0..=1.0).contains(c))?, 0.0, 0.0),
        }))
    }
    pub const NAMES: &'static str = "clear, cloudy, rain, storm, windy, snow, fog, hail, rainbow, auto, or a cover 0 to 1";
    fn wind(&self, w: [f32; 2]) -> [f32; 2] {
        let s = w[0].hypot_same(w[1]);
        if s >= self.wind {
            w
        } else if s > 0.01 {
            [w[0] / s * self.wind, w[1] / s * self.wind]
        } else {
            [self.wind, 0.0]
        }
    }
    /// The air someone stands in under this weather (the temperature moved by as much as at sea level).
    pub fn here(&self, h: Here, sea_temp: f32) -> Here {
        Here { temp: self.temp.map_or(h.temp, |t| h.temp - sea_temp + t), rain: self.rain, cover: self.cover, wind: self.wind(h.wind), fog: self.fog }
    }
}

/// What a job steps: the air, and in the water cycle the coarse land under it (`hydro::Land`, ADR 0236 stage 3), each
/// land step after its air step.
pub struct Sim {
    pub air: Air,
    pub land: Option<crate::hydro::Land>,
}

impl Sim {
    /// The air's ledger plus the land's stores: what the water cycle keeps.
    fn ledger(&self) -> i128 {
        self.air.ledger() + self.land.as_ref().map_or(0, |l| l.held())
    }
}

enum Job {
    Idle(Box<Sim>),
    /// handed over on a tick, back at `due`
    Busy { back: Receiver<(Box<Sim>, View)>, due: u64 },
    /// back early (a save asked for the state), not yet shown: shown at `due`
    Back { air: Box<Sim>, view: View, due: u64 },
}

/// When a job handed over lands (its air and view shown, its runoff handed on). The server's running loop never
/// waits for one (`Ready`); a replay of its recording lands each on the tick the recording says (`Told`).
#[derive(Default)]
pub enum Land {
    /// At its due tick, waited for there: tests, and the replay of a recording from before `Ready`.
    #[default]
    Due,
    /// On the first tick from its due on that it is back by; each such tick goes in `landed` (the recording's).
    Ready,
    /// At the ticks given (the replay of `Ready`'s recording), waited for there; none lands before.
    Told(std::collections::VecDeque<u64>),
}

pub struct Weather {
    /// When a job lands, and (`Land::Ready`) the ticks jobs landed on since the caller last took them.
    pub landing: Land,
    pub landed: Vec<u64>,
    /// How many jobs have landed since it was made or loaded.
    pub landings: u64,
    grid: Grid,
    p: crate::bake::air::Params,
    job: Mutex<Option<Job>>,
    view: View,
    /// The air's ledger after the reaches took their share: with the units handed out, it never changes.
    ledger: i128,
    /// Each column's lying snow, mm of water, as of the last landing (not in the view: the saves keep the
    /// view's layout; a loaded grid has it from its state).
    snow: Vec<f32>,
    /// What each column can give the live snow, units, as of the last landing: its lying snow and soil, and the water
    /// outside the grid (`snow::Here::has`; settled in that order).
    has: Vec<i64>,
    /// Each column's surface humidity (`Air::humidity`), as of the last landing (not in the view, as `snow`).
    humid: Vec<f32>,
    /// The `/heat` dev command's warming, K (`Params::heat`), laid on the grid from the next job on; not saved.
    pub heat: f32,
    /// The warming the planet's CO2 lays on it (`atmos::Atmos::warming`, ADR 0333), K, on top of `heat`; set by the
    /// server each second from its whole air, not saved (the air is).
    pub greenhouse: f32,
    /// How much of the planet's surface blazes (`Body::blaze`), for its ash (`ASH_TAU`); set as `greenhouse` is.
    pub ash: f32,
    /// Each column's dust's optical depth (`Air::tau`), as of the last landing (not in the view, as `snow`).
    tau: Vec<f32>,
    /// Each column's surface pressure over the planet's mean (`Air::surface_lows`), Pa, as of the last landing (not in the view, as
    /// `snow`): a weather station's barometer ([draft]).
    low: Vec<f32>,
    /// Dust and vapour to loft (`loft_dust`, `loft_vapour`): laid into the grid when it is next handed to its worker.
    lofts: Vec<(Loft, DVec3, f64, f64)>,
    /// Smoke given off since the grid was last handed over (`smoke`), kg by column; what is left of a unit stays for the next.
    smoke: std::collections::BTreeMap<u32, f64>,
    /// What the lofts' whole units left over, dust's and vapour's, in units: carried into the next (ADR 0346: a plume
    /// lofted in 6 parts lost or gained up to 3 units a kind, all of a small one).
    carry: [f64; 2],
    /// Water units lofted from outside the grid (`loft_vapour`): `ledger` leaves them out, so it never changes.
    pub lofted: i128,
    /// What the open sea held as the map was baked (`sea_gained`), units.
    sea0: i64,
}

#[derive(Clone, Copy)]
enum Loft {
    Dust,
    Vapour,
}

fn has(a: &Air) -> Vec<i64> {
    // shortcut: every column counts the whole of the sea term, which dwarfs what live snow takes; a share each if a
    // world's sea is ever small enough to run dry
    (0..a.n).map(|c| a.snow[c] as i64 + a.soil[c] as i64 + a.sea.max(0)).collect()
}

fn humid(a: &Air) -> Vec<f32> {
    (0..a.n).map(|c| a.humidity(c)).collect()
}

fn tau(a: &Air) -> Vec<f32> {
    (0..a.n).map(|c| a.tau(c)).collect()
}

fn snow_mm(a: &Air) -> Vec<f32> {
    (0..a.n).map(|c| (a.snow[c] as f64 / 4096.0 / a.area[c] as f64 * 1000.0) as f32).collect()
}

impl Weather {
    /// The live grid at world time 0 from the map's climate, or at the clock of a saved `state`, its sun going
    /// round once a `year` (the world's, `sky::Sky::year`, as its map was baked over: `bake::Map::year`).
    pub fn new(c: &Climate, state: Option<&State>, year: f64) -> Result<Weather, String> {
        let mut a = c.air()?;
        a.year = year;
        match state {
            Some(s) => a.restore(s)?,
            // the bake's year ended at its turn: world time 0 to the sun
            None => a.t = 0.0,
        }
        let view = View::of(&a, vec![0; a.n], &vec![0; a.n], 0);
        let ledger = view.ledger;
        let (snow, has, humid, tau, low) = (snow_mm(&a), has(&a), humid(&a), tau(&a), a.surface_lows());
        Ok(Weather { landing: Land::Due, landed: Vec::new(), landings: 0, grid: c.grid(), p: a.p.clone(), job: Mutex::new(Some(Job::Idle(Box::new(Sim { air: a, land: None })))), view, ledger, snow, has, humid, heat: 0.0, greenhouse: 0.0, ash: 0.0, tau, low, lofts: Vec::new(), smoke: Default::default(), carry: [0.0; 2], lofted: 0, sea0: c.state.sea })
    }

    /// The live air of a planet that is not the home, from its map's climate at world time `time`: its sun by its own `year`
    /// and sidereal `day`, seconds (`Body::period`, `Body::day`; under 0: it turns the other way; 0: never).
    pub fn elsewhere(c: &Climate, year: f64, day: f64, time: f64) -> Result<Weather, String> {
        let mut w = Weather::new(c, None, year)?;
        let Some(Job::Idle(sim)) = w.job.get_mut().unwrap().as_mut() else { unreachable!("a new grid is idle") };
        // (as `Sky::round_sun` turns it: the way to the sun goes round by the year, the ground under it by the day)
        let turn = |s: f64| if s == 0.0 { 0.0 } else { std::f64::consts::TAU / s };
        sim.air.turn_round = Some(turn(year) - turn(day));
        w.start_at(time);
        Ok(w)
    }
    /// An air made ahead (`elsewhere`) and not stepped yet starts at world time `time`.
    pub fn start_at(&mut self, time: f64) {
        if let Some(Job::Idle(sim)) = self.job.get_mut().unwrap().as_mut() {
            sim.air.t = time;
            self.view.t = time;
        }
    }

    /// The water cycle on `map` (ADR 0236 stage 3): the coarse land under the air, at the bake's rest
    /// or a save's (`land`), stepped with it; the runoff feeds it, not the reaches (`tick_world` trades with the stored water).
    pub fn cycle(mut self, map: &crate::bake::Map, land: Option<&crate::hydro::State>) -> Result<Weather, String> {
        self.ice(map);
        let Some(Job::Idle(sim)) = self.job.get_mut().unwrap().as_mut() else { unreachable!("a new grid is idle") };
        let mut l = crate::hydro::Land::new(map, &sim.air);
        if let Some(st) = land {
            l.restore(st)?;
        }
        sim.land = Some(l);
        self.ledger = sim.ledger();
        Ok(self)
    }
    /// Tells the grid where `map` has ice (`Air::ice`, ADR 0107's sheets and sea ice): each column's share of the
    /// map's cells whose biome is ice. `cycle` calls it, which every live grid goes through.
    fn ice(&mut self, map: &crate::bake::Map) {
        let Some(Job::Idle(sim)) = self.job.get_mut().unwrap().as_mut() else { unreachable!("a new grid is idle") };
        let m = map.m as usize;
        let cells = Grid::bare(m, 1.0);
        // shortcut: every k-th cell each way (k up to 4 on the 8 km planet's map), plenty for columns of tens of cells
        let k = (m / 512).max(1);
        let (mut ice, mut all) = (vec![0f32; sim.air.n], vec![0f32; sim.air.n]);
        for f in 0..6 {
            for j in (0..m).step_by(k) {
                for i in (0..m).step_by(k) {
                    let c = self.grid.locate(cells.dir_at(f, i as f64 + 0.5, j as f64 + 0.5)) as usize;
                    all[c] += 1.0;
                    if map.biome.get((f * m + j) * m + i) == Some(&crate::bake::life::ICE) {
                        ice[c] += 1.0;
                    }
                }
            }
        }
        sim.air.set_ice(ice.iter().zip(&all).map(|(i, a)| if *a > 0.0 { i / a } else { 0.0 }).collect());
    }

    /// The coarse land's state to save (the water cycle's; None before it), a job in flight waited for as `state` does.
    pub fn land_state(&self) -> Option<crate::hydro::State> {
        self.wait();
        match self.job.lock().unwrap().as_ref() {
            Some(Job::Idle(a)) | Some(Job::Back { air: a, .. }) => a.land.as_ref().map(|l| l.state()),
            _ => unreachable!("not busy by now"),
        }
    }
    fn wait(&self) {
        let mut job = self.job.lock().unwrap();
        if let Some(Job::Busy { .. }) = job.as_ref() {
            let Some(Job::Busy { back, due }) = job.take() else { unreachable!() };
            let (air, view) = back.recv().expect("the air's worker ends with its job");
            *job = Some(Job::Back { air, view, due });
        }
    }

    /// `tick_owing` with the world's clock and snow, and in the water cycle the trade with its stored water at each landing
    /// (`liquid::Liquids::hand`, `take`, `own`): what the stored water gave the land goes into it, what the land ran into
    /// the stores the stored water owns is poured at their inlets, and the land is told which those are now.
    /// The units the open sea has gained since its map was baked (negative: lost), as of the job last landed.
    pub fn sea_gained(&self) -> i64 {
        self.view.sea - self.sea0
    }
    pub fn tick_world(&mut self, tick: u64, world: &mut crate::world::World) {
        let time = world.time;
        let mut owed = std::mem::take(&mut world.snow.owed);
        self.tick_with(tick, time, &mut owed, Some(&mut |sim: &mut Sim| world.trade_water(sim)));
        world.snow.owed = owed;
    }

    /// A job back but not shown yet, as (ticks till it shows, what it shows): a save asked for the state in
    /// the job's last ticks (`state`). Saved with it, a loaded server shows it and hands its runoff to the
    /// reaches on the same tick as one that kept running (`with_pending`).
    pub fn pending(&self, tick: u64) -> Option<(u64, View)> {
        match self.job.lock().unwrap().as_ref() {
            Some(Job::Back { view, due, .. }) => Some((due.saturating_sub(tick), view.clone())),
            _ => None,
        }
    }
    /// The weather of a save, with the job it had back but not shown yet (`pending`), at this tick.
    pub fn with_pending(mut self, pending: Option<(u64, View)>, tick: u64) -> Weather {
        let job = self.job.get_mut().unwrap();
        if let (Some((left, mut view)), Some(Job::Idle(_))) = (pending, job.as_ref()) {
            let Some(Job::Idle(air)) = job.take() else { unreachable!() };
            // (its winds aloft are not saved: the job's air, which the save kept, gives them back)
            view.aloft = View::aloft(&air.air);
            view.sea = air.air.sea;
            *job = Some(Job::Back { air, view, due: tick + left });
        }
        self
    }

    /// Lays `kg` of fine dust into the air's upper layers over the columns within `reach_m` of unit direction `at`
    /// (Terra's frame), nearer ones more (ADR 0339): an impact's. It dims the sunlight (`Air::tau`), moves with the
    /// wind and is washed down by rain. Laid when the grid is next handed to its worker.
    pub fn loft_dust(&mut self, at: DVec3, kg: f64, reach_m: f64) {
        if kg > 0.0 {
            self.lofts.push((Loft::Dust, at, kg, reach_m));
        }
    }

    /// `kg` of smoke let out near the ground at unit direction `at`: into the surface air of its column when the grid is next
    /// handed to its worker, and from there with the wind, thinning as it settles (`Air::settle_smoke`) or rain washes it down.
    /// Cheap enough to call for every fire a tick.
    pub fn smoke(&mut self, at: DVec3, kg: f64) {
        if kg > 0.0 && kg.is_finite() {
            *self.smoke.entry(self.grid.locate(at)).or_default() += kg;
        }
    }

    /// As `loft_dust` for `kg` of water vapour (an impact's steam): it makes cloud and rain by the grid's own rules. It
    /// is water from outside the grid, counted in `lofted`.
    pub fn loft_vapour(&mut self, at: DVec3, kg: f64, reach_m: f64) {
        if kg > 0.0 {
            self.lofts.push((Loft::Vapour, at, kg, reach_m));
        }
    }

    /// The air's ledger now, less what it handed to the reaches (constant with those units added back).
    pub fn ledger(&self) -> i128 {
        self.ledger - self.lofted
    }

    /// Once a tick, with the tick's number and world time: takes a job back when due, hands the next one over when the
    /// grid is a step behind.
    pub fn tick(&mut self, tick: u64, time: f64) {
        self.tick_owing(tick, time, &mut Default::default())
    }

    /// `tick`, and at a landing what the live snow owes each column (`snow::Owed`, ADR 0189) settled with the
    /// grid on the tick it is taken back: units the snow took come out of the column's lying snow (then its soil), and
    /// what it gave back goes to the lying snow and the soil. What a column cannot give yet stays owed. The air's ledger
    /// moves by what was settled, so it plus the snow's `lent` less `owed` never changes.
    pub fn tick_owing(&mut self, tick: u64, time: f64, owed: &mut crate::snow::Owed) {
        self.tick_with(tick, time, owed, None)
    }

    fn tick_with(&mut self, tick: u64, time: f64, owed: &mut crate::snow::Owed, trade: Option<&mut dyn FnMut(&mut Sim)>) {
        let job = self.job.get_mut().unwrap();
        // (a replay: whether the recording landed one on this tick)
        let told = match &mut self.landing {
            Land::Told(at) => {
                while at.front().is_some_and(|&t| t < tick) {
                    at.pop_front();
                }
                Some(at.front() == Some(&tick))
            }
            _ => None,
        };
        let ready = match job.take() {
            Some(Job::Busy { back, due }) => match told {
                Some(true) => Some(back.recv().expect("the air's worker ends with its job")),
                None if tick >= due && matches!(self.landing, Land::Ready) => match back.try_recv() {
                    Ok(r) => Some(r),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        // late: the tick goes on with the air it has, and looks again next tick
                        *job = Some(Job::Busy { back, due });
                        return;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the air's worker ends with its job"),
                },
                None if tick >= due => Some(back.recv().expect("the air's worker ends with its job")),
                _ => {
                    *job = Some(Job::Busy { back, due });
                    return;
                }
            },
            Some(Job::Back { air, view, due }) if told.unwrap_or(tick >= due) => Some((air, view)),
            Some(Job::Idle(air)) => {
                *job = Some(Job::Idle(air));
                None
            }
            other => {
                *job = other;
                return;
            }
        };
        if ready.is_some() {
            self.landings += 1;
            match &mut self.landing {
                Land::Ready => self.landed.push(tick),
                Land::Told(at) => {
                    at.pop_front();
                }
                Land::Due => {}
            }
        }
        if let Some((mut sim, view)) = ready {
            let air = &mut sim.air;
            let mut settled = 0i64;
            for (&c, o) in owed.iter_mut().filter(|(&c, _)| (c as usize) < air.n) {
                let c = c as usize;
                let from_snow = o.0.clamp(-(1 << 30), air.snow[c] as i64);
                air.snow[c] = (air.snow[c] as i64 - from_snow) as u32;
                let from_soil = (o.0 - from_snow).clamp(0, air.soil[c] as i64);
                air.soil[c] -= from_soil as u32;
                // (what the column's lying snow and soil cannot give comes from the water outside the grid: snow
                // falling on a dry place, a forced weather's, is the sea's vapour)
                let from_sea = (o.0 - from_snow - from_soil).clamp(0, air.sea.max(0));
                air.sea -= from_sea;
                let from_soil = from_soil + from_sea;
                let to_soil = (-o.1).clamp(0, 1 << 30);
                air.soil[c] += to_soil as u32;
                settled += from_snow + from_soil - to_soil;
                *o = (o.0 - from_snow - from_soil, o.1 + to_soil);
            }
            owed.retain(|_, o| *o != (0, 0));
            self.ledger = view.ledger - settled as i128;
            self.view = view;
            self.snow = snow_mm(air);
            self.has = has(air);
            self.humid = humid(air);
            self.tau = tau(air);
            self.low = air.surface_lows();
            if sim.land.is_some() {
                if let Some(t) = trade {
                    t(&mut sim);
                }
                // the water cycle: the air and the land, less what the land handed the stored water (counted there)
                self.ledger = sim.ledger();
            }
            // (with what it was handed just now)
            self.view.sea = sim.air.sea;
            *job = Some(Job::Idle(sim));
        }
        let Some(Job::Idle(mut sim)) = job.take() else { unreachable!("idle by now") };
        let air = &mut sim.air;
        for (what, at, kg, reach) in self.lofts.drain(..) {
            // (in whole units, what they leave carried into the next)
            let (k, unit) = match what {
                Loft::Dust => (0, crate::bake::air::KG_PER_DIRT),
                Loft::Vapour => (1, crate::bake::air::G_PER_UNIT / 1000.0),
            };
            let units = kg / unit + self.carry[k];
            let whole = units.round();
            self.carry[k] = units - whole;
            let kg = whole * unit;
            match what {
                Loft::Dust => {
                    air.loft_dirt(at, kg, reach);
                }
                Loft::Vapour => {
                    let u = air.loft_vap(at, kg, reach) as i128;
                    (self.ledger, self.lofted) = (self.ledger + u, self.lofted + u);
                }
            }
        }
        self.smoke.retain(|&c, kg| {
            let units = (*kg / crate::bake::air::KG_PER_DIRT).floor();
            if units >= 1.0 {
                air.lay_smoke(c as usize, units as u32);
                *kg -= units * crate::bake::air::KG_PER_DIRT;
            }
            *kg > 0.0
        });
        // a clock set back (/time set): the weather keeps its state and follows the clock from there
        if time < air.t {
            air.t = time;
        }
        let behind = time - air.t;
        if behind < DT as f64 {
            *job = Some(Job::Idle(sim));
            return;
        }
        let steps = ((behind / DT as f64) as usize).min(MAX_STEPS);
        if behind > 2.0 * MAX_STEPS as f64 * DT as f64 {
            // the heat still follows the seasons over the jump (bugs/2026-11-29_15-18-00)
            air.skip(time - (MAX_STEPS as f64 * DT as f64) - air.t, self.heat + self.greenhouse);
        }
        air.p.heat = self.heat + self.greenhouse;
        let (done, back) = channel();
        std::thread::Builder::new()
            .name("air".into())
            .spawn(move || {
                let t0 = std::time::Instant::now();
                let n = sim.air.n;
                let (mut runoff, mut rain) = (vec![0u32; n], vec![0u64; n]);
                POOL.install(|| {
                    for _ in 0..steps {
                        let Sim { air, land } = &mut *sim;
                        let sea = air.sea;
                        air.step(DT);
                        air.settle_smoke(DT);
                        for c in 0..n {
                            runoff[c] = runoff[c].saturating_add(air.runoff[c]);
                            rain[c] += air.fell[c] as u64;
                        }
                        if let Some(l) = land {
                            l.step(air, sea, DT as f64);
                        }
                    }
                });
                let view = View { ms: t0.elapsed().as_secs_f32() * 1000.0, ledger: sim.ledger(), ..View::of(&sim.air, runoff, &rain, steps) };
                let _ = done.send((sim, view));
            })
            .expect("a thread for the air");
        *job = Some(Job::Busy { back, due: tick + LAG });
    }

    /// The grid's state to save: a job in flight is waited for, and its result still shows only when due.
    pub fn state(&self) -> State {
        self.wait();
        match self.job.lock().unwrap().as_ref() {
            Some(Job::Idle(a)) | Some(Job::Back { air: a, .. }) => a.air.state(),
            _ => unreachable!("not busy by now"),
        }
    }

    /// Whether a job is out on its worker (a `state` now would wait for it).
    pub fn busy(&self) -> bool {
        matches!(self.job.lock().unwrap().as_ref(), Some(Job::Busy { .. }))
    }

    /// What the game reads now.
    pub fn view(&self) -> &View {
        &self.view
    }

    /// Every column as the map shows it of a planet that is not the home.
    pub fn columns(&self) -> Vec<Column> {
        let (v, i) = (&self.view, |x: f32| x.round() as i16);
        (0..v.cover.len())
            .map(|c| {
                let [cover, rain, ..] = encode(v.cover[c], v.rain[c], [0.0; 2], 0.0, 0.0);
                Column { wind: v.wind[c].map(|w| i(w * 1000.0)), temp: i(v.theta[c] * 10.0), cover, rain }
            })
            .collect()
    }

    /// Every column as a client draws it (ADR 0076), under a forced weather if one is set.
    pub fn cells(&self, force: Option<&Force>) -> Vec<Cell> {
        let v = &self.view;
        (0..v.cover.len())
            .map(|c| match force {
                None => encode(v.cover[c], v.rain[c], v.wind[c], self.snow[c], v.theta[c]),
                Some(f) => encode(f.cover, f.rain, f.wind(v.wind[c]), f.snow.map_or(self.snow[c], |s| s * SNOW_TOP), f.temp.unwrap_or(v.theta[c])),
            })
            // (the dust is the grid's under a forced weather too)
            .enumerate()
            .map(|(c, mut cell)| {
                cell[6] = dust_byte(self.tau(c));
                // (no snow lies on a molten world; what the grid holds shows again as it goes cold)
                cell[4] = (cell[4] as f32 * (1.0 - 8.0 * self.ash).max(0.0)) as u8;
                cell
            })
            .collect()
    }
    /// The surface air's humidity at unit direction `d`, 0 to 1 (`Air::humidity`), smoothed over the columns as
    /// `here`: what ice sublimates into (ADR 0249).
    pub fn humidity(&self, d: DVec3) -> f32 {
        let d32 = d.as_vec3().to_array();
        let k = self.grid.locate(DVec3::from_array(d32.map(f64::from)));
        crate::bake::land::upsample_at(&self.grid, d32, k, &self.humid).clamp(0.0, 1.0)
    }
    /// The surface pressure at unit direction `d` over the planet's mean, Pa (`Air::surface_lows`), smoothed over the columns as `here`.
    pub fn low(&self, d: DVec3) -> f32 {
        let d32 = d.as_vec3().to_array();
        let k = self.grid.locate(DVec3::from_array(d32.map(f64::from)));
        crate::bake::land::upsample_at(&self.grid, d32, k, &self.low)
    }
    /// Air column `c`'s dust's optical depth (`Air::tau`), as of the last landing: its smog; a blazing planet's ash at least.
    pub fn tau(&self, c: usize) -> f32 {
        self.tau.get(c).copied().unwrap_or(0.0).max(ASH_TAU * self.ash)
    }
    /// Air column `c`'s lying snow, mm of water, as of the last landing: the snow's formula where no column is live.
    pub fn lying(&self, c: usize) -> f32 {
        self.snow.get(c).copied().unwrap_or(0.0)
    }
    /// What air column `c` can give the live snow, units, as of the last landing (`snow::Here::has`).
    pub fn has(&self, c: usize) -> i64 {
        self.has.get(c).copied().unwrap_or(0)
    }
    /// The columns per face edge.
    pub fn m(&self) -> usize {
        self.grid.m
    }

    /// The air column that holds unit direction `d` (an index into the view's vectors).
    pub fn column(&self, d: DVec3) -> usize {
        self.grid.locate(d) as usize
    }

    /// The air at unit direction `d`, `over_sea` metres over the sea level: the surface layer smoothed over
    /// the columns as the bake smooths its climate, less the lapse by the height (held at the air's top
    /// layer above it, never past absolute zero).
    pub fn here(&self, d: DVec3, over_sea: f64) -> Here {
        let d32 = d.as_vec3().to_array();
        let k = self.grid.locate(DVec3::from_array(d32.map(f64::from)));
        let at = |v: &[f32]| crate::bake::land::upsample_at(&self.grid, d32, k, v);
        let v = &self.view;
        Here { temp: at(&v.theta) - self.p.cool((over_sea as f32).min(self.p.tops[LAYERS - 1])), rain: at(&v.rain), cover: at(&v.cover), wind: v.wind[k as usize], fog: 0.0 }
    }

    /// Wind at direction `d`, `over_sea` m above sea level, east and north, m/s: that height's grid layer.
    pub fn wind_at(&self, d: DVec3, over_sea: f64) -> [f32; 2] {
        let k = self.grid.locate(d) as usize;
        let l = self.p.tops.iter().position(|&t| over_sea as f32 <= t).unwrap_or(LAYERS - 1);
        self.view.aloft.get(k).map_or(self.view.wind[k], |w| w[l])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn climate() -> Climate {
        crate::bake::shared(5, 256).climate.clone().expect("a baked map keeps its climate")
    }

    /// The air's step comes back while every thread of the process's own pool is taken (the client's terrain): it used to wait behind
    /// them, and the server's tick for it.
    #[test]
    fn a_step_never_waits_for_the_terrains_threads() {
        // (over `ONE_THREAD_BELOW` columns: a small grid never used the pool)
        let (m, r) = (320, 1700.0);
        let fine = Grid::new(m, r);
        let c = Climate::thin(r, &fine, &vec![0.0; fine.n()]);
        assert!(c.theta.len() >= crate::bake::air::ONE_THREAD_BELOW);
        let mut w = Weather::elsewhere(&c, crate::sky::YEAR, crate::sky::DAY, 0.0).unwrap();
        let (hold, held) = std::sync::mpsc::channel::<()>();
        let held = std::sync::Arc::new(Mutex::new(held));
        let threads = rayon::current_num_threads();
        let (up, ups) = channel();
        for _ in 0..threads {
            let (held, up) = (held.clone(), up.clone());
            rayon::spawn(move || {
                let _ = up.send(());
                let _ = held.lock().unwrap().recv();
            });
        }
        (0..threads).for_each(|_| ups.recv().unwrap());
        w.tick(0, 10.0);
        let t0 = std::time::Instant::now();
        let back = loop {
            if matches!(w.job.lock().unwrap().as_ref(), Some(Job::Busy { back, .. }) if back.try_recv().is_ok()) {
                break true;
            }
            if t0.elapsed().as_secs() >= 20 {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        drop(hold);
        assert!(back, "the step waited for threads that others hold");
    }

    /// Hail falls in bursts in a warm cloudburst, never in a plain rain, a frost or a hot desert's.
    #[test]
    fn hail_comes_in_bursts_in_a_warm_cloudburst() {
        let share = |rain: f32, temp: f32| (0..3600).filter(|&t| hail(rain, temp, t as f64) > 0.3).count() as f32 / 3600.0;
        assert!((0.2..0.6).contains(&share(22.0, 14.0)), "{}", share(22.0, 14.0));
        assert_eq!((share(6.0, 14.0), share(22.0, -4.0), share(22.0, 36.0)), (0.0, 0.0, 0.0));
        let f = Force::named("hail").unwrap().unwrap();
        assert!(share(f.rain, f.temp.unwrap()) > 0.2);
    }

    /// Steam lofted (`loft_vapour`) is counted in the ledger; the air it leaves yields more cloud and rain.
    #[test]
    fn lofted_vapour_is_counted_and_comes_down() {
        let c = climate();
        let (mut wet, mut dry) = (Weather::new(&c, None, crate::sky::YEAR).unwrap(), Weather::new(&c, None, crate::sky::YEAR).unwrap());
        let start = wet.ledger();
        wet.loft_vapour(DVec3::X, 1e6, 150.0);
        let fallen = |w: &Weather| {
            let s = w.state();
            s.cloud.iter().chain(&s.soil).chain(&s.snow).map(|&x| x as i128).sum::<i128>() + s.sea as i128
        };
        for tick in 0..2000u64 {
            wet.tick(tick, tick as f64);
            dry.tick(tick, tick as f64);
            assert_eq!(wet.ledger(), start, "tick {tick}");
        }
        assert!(wet.lofted > 0, "the steam was laid");
        let more = fallen(&wet) - fallen(&dry);
        assert!(more > wet.lofted / 10, "{more} of {} units lofted came out as cloud or rain", wet.lofted);
    }

    /// A molten world's air (`BLAZE_K`, falling over 20 days) holds the sea it boiled; it comes down as it cools: more rain in
    /// the second half of the cooling than the planet has in the same days unburnt, and no snow lies while it blazes.
    #[test]
    fn a_molten_worlds_rains_come_as_it_cools() {
        let c = climate();
        let run = |hot: bool| {
            let mut w = Weather::new(&c, None, crate::sky::YEAR).unwrap();
            let mut rain = [0f64; 6];
            for tick in 0..36_000u64 {
                let blaze = if hot { (1.0 - tick as f32 / 30_600.0).max(0.0) } else { 0.0 };
                (w.ash, w.greenhouse) = (blaze, BLAZE_K * blaze);
                w.tick(tick, tick as f64);
                if tick % 200 == 0 {
                    rain[(tick / 6000) as usize] += w.view().rain.iter().map(|&r| r as f64).sum::<f64>() / w.view().rain.len() as f64 / 30.0;
                }
                assert!(blaze < 0.2 || tick % 6000 != 0 || w.cells(None).iter().all(|c| c[4] == 0), "snow on a molten world");
            }
            rain
        };
        let (hot, same) = (run(true), run(false));
        eprintln!("{hot:.3?} against {same:.3?} mm/h");
        assert!(hot[2..].iter().sum::<f64>() > 1.5 * same[2..].iter().sum::<f64>(), "{hot:?} {same:?}");
    }

    /// (ADR 0346, review) a plume lofted in sub-half-unit parts keeps its mass: whole units carry on to the next.
    #[test]
    fn a_plume_lofted_in_small_parts_keeps_its_mass() {
        let mut w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        let unit = crate::bake::air::G_PER_UNIT / 1000.0;
        for _ in 0..6 {
            w.loft_vapour(DVec3::X, 0.4 * unit, 150.0);
        }
        for tick in 0..200u64 {
            w.tick(tick, tick as f64);
        }
        assert_eq!(w.lofted, 2, "2.4 units lofted in six parts");
    }

    /// Smoke given in parts far smaller than the grid's unit is all laid, in its own column's surface air, and smog where a client
    /// draws it; a fire's last part of a unit waits for the next.
    #[test]
    fn a_factorys_smoke_is_smog_over_it() {
        let c = climate();
        let mut w = Weather::new(&c, None, crate::sky::YEAR).unwrap();
        let k = w.column(DVec3::X);
        let part = 0.01 * crate::bake::air::KG_PER_DIRT;
        for tick in 0..200u64 {
            assert_eq!(w.tau(k), 0.0, "clear at tick {tick}");
            w.smoke(DVec3::X, part);
            w.tick(tick, tick as f64 / 20.0);
        }
        w.smoke(DVec3::X, 0.5 * part);
        for tick in 200..=220u64 {
            w.tick(tick, tick as f64 / 20.0);
        }
        let s = w.state();
        assert_eq!(s.dirt.iter().chain(&s.dirt_down).sum::<u32>(), 2, "200 parts of a hundredth are two units");
        for tick in 221..4000u64 {
            w.smoke(DVec3::X, 0.2);
            w.tick(tick, tick as f64);
        }
        assert!(w.tau(k) > 0.5 && w.cells(None)[k][6] > 10, "smog over it: {}", w.tau(k));
        assert!(w.tau(w.column(-DVec3::X)) < 0.2 * w.tau(k), "less of it on the far side");
    }

    /// Weather steps with the clock, shows a job only when due, and matches for the same ticks, saved between or not.
    #[test]
    fn the_live_air_steps_with_the_clock_and_saving_changes_nothing() {
        let c = climate();
        let run = |save_at: Option<u64>| {
            let mut w = Weather::new(&c, None, crate::sky::YEAR).unwrap();
            let mut hashes = Vec::new();
            for tick in 0..400u64 {
                w.tick(tick, tick as f64 / 20.0);
                if Some(tick) == save_at {
                    let s = w.state();
                    assert!(s.t > 0.0, "the job in flight is in the state");
                }
                hashes.push(w.view().hash);
            }
            (hashes, w.view().t, w.state())
        };
        let (a, t, s) = run(None);
        let (b, _, s2) = run(Some(205));
        assert_eq!(a, b, "a save changes nothing the game reads");
        assert_eq!(s, s2);
        // a step every 10 s (200 ticks), shown 20 ticks after it was handed over
        assert_eq!(a[219], a[0]);
        assert_ne!(a[220], a[219]);
        assert!((t - 10.0).abs() < 1e-9, "the grid's clock after 20 s: {t}");
        // a save carries it on
        let mut w = Weather::new(&c, Some(&s), crate::sky::YEAR).unwrap();
        assert_eq!(w.state(), s);
        w.tick(400, 20.0);
        w.tick(420, 20.0);
        assert!((w.view().t - 20.0).abs() < 1e-9);
    }

    /// The server's tick never waits for the air (`Land::Ready`; live 2026-11-29: a 1.4 s job against a 1 s lag
    /// held the tick 0.4 s every 10 s, and the first after loading 8 to 34 s): a job late at its due tick lands on
    /// the first tick it is back by, which is kept; told those ticks, a replay lands each on the same one and
    /// shows the same weather.
    #[test]
    fn a_late_air_job_is_not_waited_for_and_lands_where_told() {
        let c = climate();
        // (no time passes before the first job is due, so it is late there; later ticks take 2 ms)
        let run = |land: Land, ticks: u64| {
            let mut w = Weather::new(&c, None, crate::sky::YEAR).unwrap();
            w.landing = land;
            let (mut hashes, mut worst, mut landed) = (Vec::new(), 0f64, Vec::new());
            for tick in 0..ticks {
                let t = std::time::Instant::now();
                w.tick(tick, 200.0 + tick as f64 / 20.0);
                worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
                hashes.push(w.view().hash);
                landed.append(&mut w.landed);
                if tick > LAG + 5 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            (hashes, worst, landed)
        };
        // waited for, it lands at its due tick; not, on a later one (the ticks before took microseconds)
        let (due, _, _) = run(Land::Due, LAG + 2);
        assert_ne!(due[LAG as usize], due[LAG as usize - 1], "landed at its due tick");
        let (seen, worst, landed) = run(Land::Ready, 1200);
        assert!(landed.len() >= 2 && landed[0] > LAG, "landed at {landed:?} (the longest tick {worst:.2} ms)");
        assert_eq!(seen[LAG as usize], seen[0], "not waited for at its due tick");
        let (again, _, _) = run(Land::Told(landed.iter().copied().collect()), 1200);
        assert_eq!(again, seen, "the replay shows the same weather on the same ticks");
    }

    /// Far behind the clock (a time warp), the grid jumps to it rather than running days of steps.
    #[test]
    fn far_behind_the_clock_the_air_jumps() {
        let mut w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        w.tick(0, 10_000.0);
        w.tick(20, 10_000.0);
        assert!((w.view().t - 10_000.0).abs() < 1e-9, "{}", w.view().t);
    }

    /// The live grid knows the map's ice (bugs/2026-11-29_15-16-03): its polar columns carry the ice biome's share,
    /// its tropics none.
    #[test]
    fn the_live_grid_has_the_maps_ice() {
        let map = crate::bake::shared(5, 256);
        let w = Weather::new(map.climate.as_ref().unwrap(), None, map.year()).unwrap().cycle(&map, None).unwrap();
        let Some(Job::Idle(sim)) = w.job.lock().unwrap().take() else { unreachable!("a new grid is idle") };
        let a = &sim.air;
        let share = |lo: f32, hi: f32| {
            let cs: Vec<usize> = (0..a.n).filter(|&c| (lo..hi).contains(&a.lat[c].to_degrees().abs())).collect();
            cs.iter().map(|&c| a.ice[c]).sum::<f32>() / cs.len() as f32
        };
        let (polar, tropic) = (share(75.0, 90.0), share(0.0, 30.0));
        eprintln!("ice: polar {polar:.2}, tropics {tropic:.2}");
        assert!(polar > 0.1 && tropic == 0.0, "ice: polar {polar:.2}, tropics {tropic:.2}");
    }

    /// Under a time warp the steps cannot keep up, but the seasons still come: a grid ticked at 10,000x from the
    /// spring equinox to the northern summer stands within 6 K of one stepped through every second of it,
    /// at both poles (bugs/2026-11-29_15-18-00: no seasons at the poles under the warp).
    /// (The jump leaves out the carry between columns, which tempers a dark pole: the southern winter comes 6 K
    /// colder than stepped; the jump before this left the north 17 K behind its summer.)
    #[test]
    fn under_a_time_warp_the_seasons_still_come() {
        let c = climate();
        let to = 0.25 * crate::sky::YEAR;
        let mut real = c.air().unwrap();
        real.year = crate::sky::YEAR;
        real.t = 0.0;
        real.steps((to / DT as f64).round() as usize, DT);
        let mut w = Weather::new(&c, None, crate::sky::YEAR).unwrap();
        let (mut tick, mut time) = (0u64, 0.0);
        while time < to {
            time = (time + 10_000.0).min(to);
            w.tick(tick, time);
            tick += LAG;
            w.tick(tick, time);
        }
        assert!((w.view().t - to).abs() < 1e-6, "{}", w.view().t);
        let lat = |k: usize| real.lat[k].to_degrees();
        let mut off = Vec::new();
        // (the poles, where the seasons are: the tropics have none to follow, and their hour and rain differ by 5 K
        // between two runs of other steps)
        for (lo, hi) in [(60.0, 90.0), (-90.0, -60.0)] {
            let cs: Vec<usize> = (0..real.n).filter(|&k| (lo..hi).contains(&lat(k))).collect();
            let mean = |f: &dyn Fn(usize) -> f32| cs.iter().map(|&k| f(k)).sum::<f32>() / cs.len() as f32;
            let (a, b) = (mean(&|k| real.theta[k * LAYERS]), mean(&|k| w.view().theta[k]));
            eprintln!("{lo}..{hi}: stepped {a:.1} C, warped {b:.1} C");
            if (a - b).abs() > 6.0 {
                off.push(format!("{lo}..{hi} degrees: stepped {a:.1} C, warped {b:.1} C"));
            }
        }
        assert!(off.is_empty(), "{off:?}");
    }

    /// W3's rain check: per biome, the bake's mean rain (its year at 10 s steps) against the live grid's next
    /// year at `DT` from where the bake left it, both brought to the map's cells the same way. Rows of (biome,
    /// cells, bake mm a day, live mm a day), biomes of at least `min_cells` cells.
    /// Also the live air at the spawn's ground at noon of the four seasons (the views' times), C.
    pub(crate) fn rain_check(map: &crate::bake::Map, min_cells: usize) -> (Vec<(u8, usize, f64, f64)>, Vec<f32>) {
        let c = map.climate.clone().unwrap();
        let mut a = c.air().unwrap();
        let year = map.year();
        (a.t, a.year) = (0.0, year);
        let steps = (year / DT as f64).round() as usize;
        // noon at the spawn (09:00 at world time 0) on the first day of each season
        let season_noons: Vec<f64> = (0..4).map(|k| (k as f64 * year / 4.0 / crate::sky::DAY).floor() * crate::sky::DAY + 225.0).collect();
        let mut fell = vec![0f64; a.n];
        let (g, m) = (c.grid(), map.m as usize);
        let spawn = DVec3::from_array(map.spawn);
        let (sf, sx, sy) = crate::bake::grid::Grid::bare(m, c.r).locate_xy(spawn);
        let spawn_h = map.h[(sf * m + (sy as usize).min(m - 1)) * m + (sx as usize).min(m - 1)].max(0.0);
        let mut noons = Vec::new();
        for k in 0..steps {
            let t = k as f64 * DT as f64;
            if season_noons.iter().any(|&noon| t <= noon && noon < t + DT as f64) {
                let now = Climate { theta: (0..a.n).map(|i| a.theta[i * LAYERS]).collect(), ..c.clone() };
                noons.push(now.at(&g, spawn).0 - a.p.lapse * spawn_h);
            }
            a.step(DT);
            for (f, &x) in fell.iter_mut().zip(&a.fell) {
                *f += x as f64;
            }
        }
        let days = year / crate::sky::DAY;
        let live = Climate { rain: (0..a.n).map(|k| (fell[k] / days / 4096.0 / a.area[k] as f64 * 1000.0) as f32).collect(), ..c.clone() };
        let mut by = [(0usize, 0f64, 0f64); crate::bake::life::ALL_BIOMES];
        for (cell, &bio) in map.biome.iter().enumerate() {
            let d = crate::bake::grid::Grid::bare(m, c.r).dir_at(cell / (m * m), (cell % m) as f64 + 0.5, ((cell / m) % m) as f64 + 0.5);
            let row = &mut by[bio as usize];
            row.0 += 1;
            row.1 += c.at(&g, d).2 as f64;
            row.2 += live.at(&g, d).2 as f64;
        }
        let rows = (0..crate::bake::life::ALL_BIOMES as u8)
            .filter(|&b| by[b as usize].0 >= min_cells)
            .map(|b| {
                let (k, x, y) = by[b as usize];
                (b, k, x / k as f64, y / k as f64)
            })
            .collect();
        (rows, noons)
    }

    /// The bake's mean rain against a year of live weather, per biome (W3): within `RAIN_TOLERANCE` of the
    /// bake's in every biome of 100 cells or more, on the tests' small planet, its wind by the bands (generation 22:
    /// a small planet's air grid, 8 columns a face edge, is too coarse for the wind by its forces, ADR 0264).
    /// shortcut: the forces' bake against their live year is not checked; on an 8 km planet, a day's run.
    #[test]
    fn the_bakes_rain_is_a_year_of_live_weather_in_every_biome() {
        let (rows, _) = rain_check(&crate::bake::Map::bake_with(5, 256, &crate::bake::land::Params::before_forces()), 100);
        let worst = rows.iter().map(|r| ((r.3 - r.2) / r.2).abs()).fold(0.0, f64::max);
        eprintln!("{rows:?}");
        assert!(rows.len() >= 4, "biomes seen: {rows:?}");
        assert!(worst <= RAIN_TOLERANCE, "worst biome off by {:.1} %: {rows:?}", worst * 100.0);
    }

    /// Terra (seed 1337): `cargo test --release -p engine -- --ignored terra_rain` (minutes). The bake's year runs on
    /// the live grid's own columns (`coarse_air` off), since a version 11 map runs its year on a grid twice as coarse,
    /// a climate of its own (ADR 0204: 6 % drier; the live year ran savanna +31.9 %).
    #[test]
    #[ignore]
    fn terra_rain_check() {
        let map = crate::bake::Map::bake_with(1337, 6144, &crate::bake::land::Params { coarse_air: false, ..Default::default() });
        let (rows, noons) = rain_check(&map, 2000);
        eprintln!("the spawn's air at noon, spring summer autumn winter: {noons:?} C");
        for r in &rows {
            eprintln!("{:<18} cells {:>8}  bake {:.3}  live {:.3} mm/day  {:+.1} %", crate::bake::life::named(r.0 as u8).map_or("?", |b| b.0), r.1, r.2, r.3, (r.3 / r.2 - 1.0) * 100.0);
        }
        let worst = rows.iter().map(|r| ((r.3 - r.2) / r.2).abs()).fold(0.0, f64::max);
        assert!(worst <= RAIN_TOLERANCE, "worst biome off by {:.1} %", worst * 100.0);
    }

    /// A clock set back (/time set to an earlier hour) does not freeze the weather: it steps on from there.
    #[test]
    fn a_clock_set_back_does_not_freeze_the_air() {
        let mut w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        w.tick(0, 1000.0);
        w.tick(20, 1000.0);
        assert!((w.view().t - 1000.0).abs() < 1e-9);
        w.tick(40, 20.0);
        w.tick(60, 30.0);
        w.tick(80, 30.0);
        assert!((w.view().t - 30.0).abs() < 1e-9, "the air's clock: {}", w.view().t);
    }

    /// A client's bytes of a column come back to its numbers within a step, and a forced weather is the
    /// same on every column while the grid itself is left as it was (ADR 0076).
    #[test]
    fn a_columns_bytes_carry_its_weather_and_a_force_leaves_the_grid() {
        let (c, r, w, s, t) = decode(encode(0.4, 9.0, [3.1, -2.6], 4.0, -7.2));
        assert!((c - 0.4).abs() < 0.003 && (r - 9.0).abs() < 0.3 && (w[0] - 3.0).abs() < 0.2 && (w[1] + 2.5).abs() < 0.2, "{c} {r} {w:?}");
        assert!((s - 0.4).abs() < 0.003 && t == -7.0, "{s} {t}");
        assert_eq!(decode(encode(2.0, 1e6, [100.0, -100.0], 1e3, 900.0)).0, 1.0);
        // the dust's optical depth: 0 exactly 0, within 3 % to about 1000, held there above
        assert_eq!((dust_byte(0.0), dust_tau(0), dust_byte(-1.0), dust_byte(f32::NAN)), (0, 0.0, 0, 0));
        for tau in [0.05, 1.0, 10.0, 100.0, 900.0] {
            let back = dust_tau(dust_byte(tau));
            assert!((back - tau).abs() <= 0.03 * (1.0 + tau), "tau {tau} back {back}");
        }
        assert_eq!(dust_byte(1e9), 255);
        let w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        let live = w.cells(None);
        assert!(live.iter().any(|c| c[0] > 0) && live.iter().any(|c| c[0] < 255), "the grid's own cover varies");
        let storm = Force::named("storm").unwrap().unwrap();
        let forced = w.cells(Some(&storm));
        assert!(forced.iter().all(|c| { let d = decode(*c); d.0 == 1.0 && (d.1 - 20.0).abs() < 0.5 && d.2[0].hypot(d.2[1]) >= 11.5 }));
        assert_eq!(w.cells(None), live, "the force is in what is sent only");
        assert_eq!(Force::named("auto"), Some(None));
        assert_eq!(Force::named("frogs"), None);
        assert_eq!(Force::named("0.3").unwrap().unwrap().cover, 0.3, "a cover share, dry");
        assert_eq!(Force::named("1.5"), None);
    }

    /// The air someone stands in: warmer at the sea than on a hill, by the lapse.
    #[test]
    fn the_air_here_cools_with_height() {
        let w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        let d = DVec3::new(0.3, 0.8, 0.2).normalize();
        let (low, high) = (w.here(d, 0.0), w.here(d, 100.0));
        assert!((low.temp - high.temp - w.p.cool(100.0)).abs() < 1e-3, "{low:?} {high:?}");
        assert!((-40.0..50.0).contains(&low.temp));
        // over the air's top it reads as the top layer, never past absolute zero (60 km read -6409 C, ADR 0072)
        assert_eq!(w.here(d, 60_000.0).temp, w.here(d, w.p.tops[LAYERS - 1] as f64).temp);
        assert!(w.here(d, 60_000.0).temp > -273.15);
    }

    /// A balloon's wind ([draft]): at the ground the surface wind, higher up its layer's, which is not the ground's
    /// everywhere.
    #[test]
    fn the_wind_aloft_is_its_layers() {
        let w = Weather::new(&climate(), None, crate::sky::YEAR).unwrap();
        let d = DVec3::new(0.3, 0.8, 0.2).normalize();
        assert_eq!(w.wind_at(d, 0.0), w.here(d, 0.0).wind);
        let k = w.column(d);
        assert_eq!(w.wind_at(d, 1000.0), w.view.aloft[k][LAYERS - 1]);
        assert_eq!(w.wind_at(d, 9000.0), w.view.aloft[k][LAYERS - 1]);
        let differs = w.view.aloft.iter().zip(&w.view.wind).filter(|(a, s)| a[LAYERS - 1] != **s).count();
        println!("{differs} of {} columns: their top layer's wind not the ground's; here {:?} against {:?}", w.view.wind.len(), w.wind_at(d, 1000.0), w.wind_at(d, 0.0));
        assert!(differs * 2 > w.view.wind.len());
    }
}
