//! The globe map (docs/design/navigation.md part 3, ADR 0077): a body's baked map as a latitude-longitude
//! picture, drawn on an orthographic globe the player turns and zooms; what the player has seen as a bitmap
//! on the same grid. The picture is made once on a worker (`image`); the globe's pixels are the UI shader's
//! (`overlay.wgsl`, glyph GLYPH), which reads the pictures, the masks and this frame's `View` from one
//! storage buffer laid out as `OFF`. Everything here is plain numbers, so the tests and the spike
//! (prototypes/globe-map) run it without a GPU.
use engine::bake::{grid::Grid, Map};
use engine::survey::Finding;
use engine::world::{Block, World};
use glam::DVec3;
use std::f64::consts::PI;

/// The UI rectangle's glyph that the shader draws the globe into.
pub const GLYPH: u32 = 200;
/// The head's word that is 1.0 for the minimap: seen from straight above, no march and no lines (overlay.wgsl).
pub const FLAT: usize = 29;
/// Texels of a new picture handed to the GPU a frame while the map is not open: 4 MB, a planet's 32 MB in 8 frames.
pub const TEXELS_A_FRAME: usize = 1 << 20;
/// Seconds between two pictures made again in play for the ground's scars (`State::back_to_terrain`).
const SCARS_S: u64 = 10;
/// The head's words of the map's blocks (`State::blocks`): the pixels' size, how much of the map is blocks and its relief flat,
/// where they start, half the body's columns a face edge and its grid's warp.
const PIXEL: usize = 3;
const SHARE: usize = 7;
const BLOCKS_AT: usize = 15;
const HALF_N: usize = 19;
const WARP: usize = 30;
/// u32s of the buffer's head: the view (`View::head`).
pub const HEAD: usize = 32;

/// A body's picture in the buffer: where its texels start (u32s), the seen mask's size, the picture's (`DETAIL`
/// times finer each way), and where its seen bits start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub pic: usize,
    pub size: (usize, usize),
    pub pic_size: (usize, usize),
    pub mask: usize,
}

impl Slot {
    /// Where its picture ends (u32s).
    pub fn end(&self) -> usize {
        self.pic + self.pic_size.0 * self.pic_size.1
    }
}

/// The picture is this many times finer each way than the seen mask (bugs/2026-11-30_20-21-00: 48 m texels on the 8 km
/// Terra read as zoomed blocks; 12 m now). The mask keeps its grid, so old `.seen` files read as before.
pub const DETAIL: usize = 4;

/// A body's picture size by its row: one with a bake (a map) has one, a planet's 1024 x 512 (about 24 m a texel
/// on Terra), a smaller body's 512 x 256 (10 m on Luna); a gas body none. Of the thirty bodies of generation 38 only the widest moons have
/// that: the others' texels are no larger on a quarter of it, or a sixteenth (33 pictures of one size would be 330 MB).
pub fn size_of(row: &engine::bodies::Row) -> Option<(usize, usize)> {
    row.bake.as_ref().map(|_| match row.n {
        3000.. => (1024, 512),
        n if n >= 1500 || row.since < engine::world::PLANETS => (512, 256),
        300.. => (256, 128),
        _ => (128, 64),
    })
}

/// Where each row's picture and seen bits lie in the buffer: the head, every mask in row order (one run, written at
/// once), the map's blocks (`sharp`), then every picture in row order; and the length of the head and the masks, u32s: the buffer begins so and
/// grows to each picture as it comes (`Gpu::globe_room`; up to Pluto's it is 183 MB, Terra's and Luna's 42).
pub fn layout(rows: &[engine::bodies::Row]) -> (Vec<Option<Slot>>, usize) {
    let sizes: Vec<Option<(usize, usize)>> = rows.iter().map(size_of).collect();
    let mut at = HEAD;
    let mut take = |n: usize| {
        at += n;
        at - n
    };
    let masks: Vec<usize> = sizes.iter().map(|s| take(s.map_or(0, |(w, h)| w * h / 32))).collect();
    take(crate::sharp::LEN);
    let least = take(0);
    let slots = sizes.iter().zip(masks).map(|(s, mask)| s.map(|size| Slot { pic: take(size.0 * size.1 * DETAIL * DETAIL), size, pic_size: (size.0 * DETAIL, size.1 * DETAIL), mask })).collect();
    (slots, least)
}

/// Unit direction of (lat, lon) in degrees on a body whose longitude 0 runs through `zero` (`nav::geo`'s inverse).
pub fn dir(lat: f64, lon: f64, zero: DVec3) -> DVec3 {
    let (la, lo) = (lat.to_radians(), lon.to_radians() + zero.y.atan2(zero.x));
    DVec3::new(la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin())
}

/// The texel of (lat, lon) on a w x h picture: row 0 at the north pole, column 0 at 180 W.
pub fn texel(lat: f64, lon: f64, (w, h): (usize, usize)) -> usize {
    let x = (((lon + 180.0) / 360.0 * w as f64).floor() as i64).rem_euclid(w as i64) as usize;
    let y = (((90.0 - lat) / 180.0 * h as f64).floor().max(0.0) as usize).min(h - 1);
    y * w + x
}

/// The (lat, lon) in degrees of texel (x, y)'s middle.
fn texel_geo(x: usize, y: usize, (w, h): (usize, usize)) -> (f64, f64) {
    (90.0 - (y as f64 + 0.5) / h as f64 * 180.0, (x as f64 + 0.5) / w as f64 * 360.0 - 180.0)
}

/// Luna's kinds (`bake::luna`, HIGHLAND .. SHADOW) in the picture's colours: pale highlands, dark maria.
/// (by `luna::slot`: the first seven, then the later four, ADR 0330: dark mantle, swirl, impact melt, basin floor)
const LUNA: [[u8; 3]; 11] = [[168, 166, 160], [82, 82, 88], [214, 212, 204], [118, 118, 124], [150, 120, 96], [160, 140, 110], [40, 40, 52], [52, 48, 50], [200, 200, 196], [96, 92, 96], [128, 124, 120]];
/// The giant's icy moon's kinds (`bake::icy`, PLAIN .. FROST): dark plains, bright fresh ice, pale palimpsests, frost.
const ICY: [[u8; 3]; 4] = [[78, 70, 62], [196, 214, 230], [150, 140, 130], [228, 226, 224]];
/// Mars's kinds (`bake::mars`, HIGHLAND .. FROST): rust highlands, ochre plains, dark lava, pale sediment, white ice.
const MARS: [[u8; 3]; 11] = [
    [150, 84, 52],
    [184, 112, 66],
    [66, 57, 52],
    [74, 62, 55],
    [120, 76, 56],
    [140, 96, 70],
    [164, 120, 86],
    [196, 160, 120],
    [176, 140, 100],
    [236, 232, 226],
    [214, 204, 200],
];

/// Venus's kinds (`bake::venus`, PLAIN .. CRATER) under her orange light: brown plains, paler highlands, dark fresh flows,
/// frost-white peaks.
const VENUS: [[u8; 3]; 8] = [[156, 98, 48], [204, 156, 96], [92, 58, 36], [176, 116, 58], [138, 84, 52], [72, 46, 34], [236, 226, 206], [216, 178, 128]];
/// Mercury's kinds (`bake::mercury::KINDS`): grey-brown crust, smoother paler plains, a ruddy giant basin, black graphite, bright
/// hollows and rays, red vents, ice in the polar craters.
const MERCURY: [[u8; 3]; 9] = [[112, 104, 96], [136, 126, 114], [150, 130, 108], [58, 56, 60], [190, 204, 220], [184, 180, 174], [150, 84, 58], [98, 88, 82], [214, 228, 240]];

/// A body's picture, `size` texels as u32s (`pack`: red lowest byte, height top): ground by biome (Luna's by kind), sea
/// by depth, lakes and rivers blue; how far relief stands out, a share of the radius (`lift`) up to `cap`
/// (`relief_max`); sea a level surface. `zero`: where longitude 0 runs.
#[cfg(test)]
pub fn image(map: &Map, zero: DVec3, size: (usize, usize), cap: f64) -> (Vec<u32>, f64) {
    picture(map, zero, size, cap, Mode::Terrain, None, None, &Scars::default())
}

/// A body's scars (ADR 0351) and melted ground for its picture: and its radius, m, that their reach is measured on.
#[derive(Clone, Debug, Default)]
pub struct Scars {
    pub list: Vec<engine::world::Scar>,
    pub melts: Vec<engine::world::Melt>,
    pub radius: f64,
}

impl Scars {
    /// What they add to the ground at unit direction `d` of the body, m.
    fn offset(&self, d: DVec3) -> f64 {
        self.list.iter().map(|s| s.offset(self.radius * d.dot(s.dir).clamp(-1.0, 1.0).acos())).sum()
    }
}

/// `image` in a view mode (`Mode`): same heights and relief, its field's colours; `sky` the air columns
/// (`weather::Sky::cur`) for live modes; data modes shade by the slope light. Alpine colour from height and slope (ADR
/// 0327); zone heights from the biome row (`turf`, `snow_over`), blended over 30 m; a scar's dry floor under sea level
/// is grey-brown rock (ADR 0351).
const CRATER: [f32; 3] = [112.0, 102.0, 94.0];
/// Melted ground by how far it has cooled (`engine::world::Melt::stage`).
const MELT: [[f32; 3]; 3] = [[232.0, 96.0, 26.0], [112.0, 52.0, 34.0], [62.0, 58.0, 58.0]];

fn alpine_rgb(z: f32, slope: f32) -> [f32; 3] {
    const TURF: [f32; 3] = [118.0, 148.0, 88.0];
    const SCREE: [f32; 3] = [142.0, 139.0, 135.0];
    const SNOW: [f32; 3] = [240.0, 246.0, 252.0];
    const ROCK: [f32; 3] = [104.0, 101.0, 99.0];
    if slope as f64 > engine::world::ALPINE_CRAG {
        return ROCK;
    }
    let row = &engine::biomes::ROWS.biomes[engine::bake::life::ALPINE as usize];
    let (turf, snow) = (row.turf.map_or(f32::MIN, |t| t.1), row.snow_over.unwrap_or(f32::MAX));
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0));
    let up = |line: f32| (z - line + 15.0) / 30.0;
    mix(mix(TURF, SCREE, up(turf)), SNOW, up(snow))
}

pub fn picture(map: &Map, zero: DVec3, size: (usize, usize), cap: f64, mode: Mode, sky: Option<&Live>, dust: Option<&engine::world::Dust>, scars: &Scars) -> (Vec<u32>, f64) {
    let (w, h) = size;
    let air = if mode.live() { Fields::of(sky) } else { Fields::of(None) };
    let heights = if mode == Mode::Height { let (lo, hi) = height_range(map); height_stops(lo, hi, !map.crust()) } else { Vec::new() };
    let m = map.m as usize;
    let grid = Grid::bare(m, 1.0);
    // (a worker's, on the pool it is installed in: the finer picture is 16 times the texels)
    use rayon::prelude::*;
    let cells: Vec<usize> = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (lat, lon) = texel_geo(k % w, k / w, size);
            grid.locate(dir(lat, lon, zero)) as usize
        })
        .collect();
    // the scars' offsets on the map's heights; a scar dry under the sea (as `Body::scar_dry`) is its crater's rock
    let off: Vec<f32> = if scars.list.is_empty() {
        Vec::new()
    } else {
        (0..w * h).into_par_iter().map(|k| { let (lat, lon) = texel_geo(k % w, k / w, size); scars.offset(dir(lat, lon, zero)) as f32 }).collect()
    };
    let height: Vec<f32> = cells.iter().enumerate().map(|(k, &c)| map.h[c] + off.get(k).copied().unwrap_or(0.0)).collect();
    let melt: Vec<Option<u8>> = if scars.melts.is_empty() {
        vec![None; w * h]
    } else {
        (0..w * h).into_par_iter().map(|k| { let (lat, lon) = texel_geo(k % w, k / w, size); let d = dir(lat, lon, zero);
            let m = scars.melts.iter().rev().find(|m| m.over(d, scars.radius))?;
            // (a cooled planet's sea is back; the ground's patches left out, a texel is wider)
            let (z, airless) = (height[k] as f64, map.crust());
            (airless || z >= 0.0 || !m.is_whole(scars.radius) || !m.done(scars.radius)).then(|| m.stage_on(scars.radius, if airless { z } else { z - engine::world::LAVA_RISE }, 0.0))
        }).collect()
    };
    // (no sea lies on melted ground until it has cooled)
    let dry: Vec<bool> = cells.iter().enumerate().map(|(k, &c)| melt[k].is_some() || off.get(k).is_some_and(|&o| o < -1.0 && map.h[c] >= 0.0)).collect();
    let lake: std::collections::HashSet<u32> = map.lakes.iter().map(|l| l.0).collect();
    // an airless crust's map (Luna's, Mars's): its kinds' colours and relief below the datum too
    let venus = engine::bake::venus::is(map.version);
    let own = engine::bake::crusts::of(map.version);
    let (luna, mars, icy) = (map.crust(), engine::bake::mars::is(map.version), engine::bake::icy::is(map.version));
    // the ground's height a texel, the sea's level over a sea: its span over the body's radius (the columns, a metre
    // each, 4 n round) is how far the globe's surface stands out (`RELIEF`)
    let ground: Vec<f32> = height.iter().zip(&dry).map(|(&z, &dry)| if luna || dry { z } else { z.max(0.0) }).collect();
    let (lo, hi) = ground.iter().fold((f32::MAX, f32::MIN), |(a, b), &z| (a.min(z), b.max(z)));
    let span = (hi - lo).max(1e-3);
    let r = map.n as f64 * 2.0 / PI;
    let relief = (RELIEF * span as f64 / r).min(cap);
    // a texel's metres north, for the slope
    let dy = PI * r / h as f64;
    let mut out: Vec<u32> = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (x, y) = (k % w, k / w);
            let (c, z) = (cells[k], height[k]);
            if mode != Mode::Terrain {
                let (lat, lon) = texel_geo(x, y, size);
                let molten = melt[k].filter(|_| mode == Mode::Heat && dust.is_some()).and_then(|s| MELT_HEAT.get(s as usize));
                let rgb = molten.map_or_else(|| field_colour(mode, map, c, z, dir(lat, lon, zero), &air, &heights, dust), |m| m.1);
                return pack(rgb, 1 + ((ground[k] - lo) / span * 254.0).round() as u32);
            }
            let mut rgb = if let Some(stage) = melt[k] {
                MELT[(stage as usize).min(2)]
            } else if icy {
                ICY[(map.biome[c].saturating_sub(engine::bake::icy::PLAIN) as usize).min(3)].map(f32::from)
            } else if venus {
                VENUS[(map.biome[c].saturating_sub(engine::bake::venus::PLAIN) as usize).min(7)].map(f32::from)
            } else if engine::bake::mercury::is(map.version) {
                MERCURY[(map.biome[c].saturating_sub(engine::bake::mercury::FIRST) as usize).min(8)].map(f32::from)
            } else if let Some(c) = own {
                c.colour(map.biome[cells[k]]).map(f32::from)
            } else if mars {
                MARS[(map.biome[c].saturating_sub(engine::bake::mars::HIGHLAND) as usize).min(10)].map(f32::from)
            } else if luna {
                LUNA[engine::bake::luna::slot(map.biome[c]).min(LUNA.len() - 1)].map(f32::from)
            } else if map.biome[c] == engine::bake::life::ICE {
                // the polar caps over land, lake and sea alike (ADR 0107)
                engine::bake::life::BIOMES[0].1.map(f32::from)
            } else if dry[k] {
                CRATER
            } else if lake.contains(&(c as u32)) {
                [60.0, 120.0, 190.0]
            } else if z < 0.0 {
                let t = (-z / 160.0).clamp(0.0, 1.0);
                [70.0 + (16.0 - 70.0) * t, 140.0 + (40.0 - 140.0) * t, 190.0 + (100.0 - 190.0) * t]
            } else if map.biome[c] == engine::bake::life::ALPINE {
                let f = c / (m * m);
                alpine_rgb(z, map.slope(f, (c % m) as f64 + 0.5, (c / m % m) as f64 + 0.5))
            } else {
                engine::bake::life::named(map.biome[c]).map_or([128, 128, 128], |b| b.1).map(f32::from)
            };
            // every slope shaded to a light in the north-west, so the small relief reads under the real sun's (the
            // shader's, on the coarser height it stands out by)
            if luna || z >= 0.0 || dry[k] {
                let lat = texel_geo(x, y, size).0.to_radians();
                let dx = (2.0 * PI * r * lat.cos() / w as f64).max(1.0);
                let at = |x: usize, y: usize| ground[y.min(h - 1) * w + x % w] as f64;
                let east = (at(x + 1, y) - at(x + w - 1, y)) / (2.0 * dx);
                let north = (at(x, y.saturating_sub(1)) - at(x, y + 1)) / (2.0 * dy);
                let shade = (1.0 + if luna { 1.0 } else { 2.5 } * (north - east)).clamp(0.55, 1.35) as f32;
                rgb = rgb.map(|v| v * shade);
            }
            pack(rgb, 1 + ((ground[k] - lo) / span * 254.0).round() as u32)
        })
        .collect();
    // rivers are a cell or two wide, narrower than a texel: each river cell paints the texel it lies in
    if !luna && mode == Mode::Terrain {
        for reach in &map.rivers {
            let (f, i, j) = grid.fij(reach.cell);
            let d = grid.dir_at(f, i as f64 + 0.5, j as f64 + 0.5);
            let (lat, lon) = crate::nav::geo(d, zero);
            let k = texel(lat, lon, size);
            if melt[k].is_some() {
                continue;
            }
            out[k] = pack([50.0, 110.0, 200.0], out[k] >> 24);
        }
    }
    (out, relief)
}

/// What the globe's picture shows (ADR 0241, "The map's view modes"): the ground as it looks, or one field of the
/// bake or the air painted over the same relief. The keys under a view of the map (`places::View`) switch it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Terrain,
    Height,
    Heat,
    Wind,
    Rain,
    Rock,
    /// The ground as it looks, with the machines that stand still (ADR 0592, factory.rs).
    Factory,
}
impl Mode {
    pub const ALL: [Mode; 7] = [Mode::Terrain, Mode::Height, Mode::Heat, Mode::Wind, Mode::Rain, Mode::Rock, Mode::Factory];
    pub fn name(self) -> &'static str {
        ["Terrain", "Height", "Heat", "Wind", "Rain", "Rock", "Factory"][self as usize]
    }
    /// The view its picture is made in.
    pub fn picture(self) -> Mode {
        if self == Mode::Factory { Mode::Terrain } else { self }
    }
    /// Drawn from the server's air columns, so drawn again as they change.
    pub fn live(self) -> bool {
        matches!(self, Mode::Heat | Mode::Wind | Mode::Rain)
    }
}

/// The colour at `v` on a ramp of (value, rgb 0..255) stops in rising order: linear between them, the end's past them.
pub fn ramp(stops: &[(f32, [f32; 3])], v: f32) -> [f32; 3] {
    let k = stops.partition_point(|s| s.0 <= v);
    if k == 0 || k == stops.len() {
        return stops[k.min(stops.len() - 1)].1;
    }
    let ((a, ca), (b, cb)) = (stops[k - 1], stops[k]);
    let t = (v - a) / (b - a).max(1e-6);
    [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * t)
}

/// The air at the ground, C (the server's temperature is at sea level, `weather::encode`).
pub const HEAT: [(f32, [f32; 3]); 7] = [(-40.0, [120.0, 60.0, 160.0]), (-20.0, [50.0, 90.0, 200.0]), (0.0, [170.0, 220.0, 240.0]), (10.0, [110.0, 190.0, 110.0]), (20.0, [235.0, 215.0, 90.0]), (30.0, [235.0, 120.0, 50.0]), (40.0, [150.0, 20.0, 30.0])];
/// An airless body's ground at the surface, C: the Moon's from its night (about -180) to its noon (about 120).
pub const DUST_HEAT: [(f32, [f32; 3]); 6] = [(-180.0, [50.0, 30.0, 150.0]), (-120.0, [50.0, 90.0, 200.0]), (-60.0, [120.0, 200.0, 230.0]), (0.0, [110.0, 190.0, 110.0]), (60.0, [235.0, 200.0, 80.0]), (120.0, [200.0, 40.0, 40.0])];
/// The surface wind's speed, m/s.
pub const WIND: [(f32, [f32; 3]); 5] = [(0.0, [30.0, 40.0, 70.0]), (2.0, [40.0, 120.0, 150.0]), (5.0, [90.0, 190.0, 110.0]), (9.0, [240.0, 200.0, 70.0]), (15.0, [220.0, 60.0, 90.0])];
/// Rain and snow, mm an hour; under `RAIN_FROM` the sky's cover over dry ground instead.
pub const RAIN: [(f32, [f32; 3]); 4] = [(0.05, [150.0, 200.0, 230.0]), (1.0, [60.0, 130.0, 220.0]), (5.0, [30.0, 50.0, 170.0]), (20.0, [130.0, 40.0, 170.0])];
pub const RAIN_FROM: f32 = 0.05;
pub const DRY: [f32; 3] = [150.0, 130.0, 95.0];
pub const CLOUD: [f32; 3] = [205.0, 205.0, 210.0];
/// Rock province `k`'s colour: `ROCK`'s, then its crust's in the table (`bake::crusts`).
pub fn rock_colour(k: usize) -> [f32; 3] {
    ROCK.get(k).copied().or_else(|| engine::bake::crusts::CRUSTS.iter().find(|c| c.rocks().contains(&k)).map(|c| c.provinces[k - c.rocks().start].1)).unwrap_or(NONE)
}
/// The rock provinces (`bake::rock::OWN`, in id order).
pub const ROCK: [[f32; 3]; 24] =
    [[200.0, 120.0, 120.0], [210.0, 190.0, 130.0], [150.0, 110.0, 180.0], [220.0, 110.0, 60.0], [90.0, 170.0, 90.0], [50.0, 70.0, 130.0], [215.0, 215.0, 205.0], [70.0, 70.0, 80.0], [190.0, 150.0, 60.0],
     [175.0, 95.0, 65.0], [215.0, 140.0, 90.0], [85.0, 60.0, 60.0], [235.0, 215.0, 180.0], [225.0, 235.0, 245.0],
     [150.0, 90.0, 50.0], [215.0, 165.0, 105.0], [95.0, 60.0, 45.0],
     [150.0, 135.0, 115.0], [190.0, 165.0, 130.0], [55.0, 55.0, 65.0], [150.0, 200.0, 235.0], [170.0, 95.0, 75.0],
     [120.0, 108.0, 96.0], [205.0, 200.0, 190.0]];
/// Melted ground on an airless body's heat map, past `DUST_HEAT`'s end, by its stage (`engine::world::Melt::stage`; the blocks'
/// `radiates`): a cold one is the dust's again.
pub const MELT_HEAT: [(&str, [f32; 3]); 2] = [("magma 1100 C", [255.0, 240.0, 180.0]), ("crust 500 C", [245.0, 130.0, 30.0])];
/// The map's grey where a mode has nothing to show (no air, no provinces).
pub const NONE: [f32; 3] = [110.0, 110.0, 115.0];
fn rgb_stop((v, c): (f32, [u8; 3])) -> (f32, [f32; 3]) {
    (v, [c[0] as f32, c[1] as f32, c[2] as f32])
}

/// The height ramp of a body whose ground runs from `lo` to `hi`, metres over its sea: the sea pale to dark by its
/// depth down to the deepest, the land green to brown to white at the highest; an airless crust's all land.
pub fn height_stops(lo: f32, hi: f32, sea: bool) -> Vec<(f32, [f32; 3])> {
    let land = [[60, 130, 70], [140, 175, 90], [205, 185, 110], [150, 105, 70], [245, 245, 245]];
    let (from, sea) = if sea { (0.0, lo.min(-1.0)) } else { (lo, lo) };
    let span = (hi - from).max(1.0);
    let mut s = Vec::new();
    if from == 0.0 {
        s.extend([(sea, [15, 30, 90]), (sea * 0.3, [60, 120, 200]), (-0.01, [150, 200, 235])].map(rgb_stop));
    }
    s.extend(land.iter().enumerate().map(|(k, &c)| rgb_stop((from + span * k as f32 / 4.0, c))));
    s
}

/// The server's air column over unit direction `d` (`ToClient::Sky`'s cells or another planet's, the climate's grid), None before any came.
pub fn sky_at<T: Copy>(sky: &[T], d: DVec3) -> Option<T> {
    let m = ((sky.len() / 6) as f64).sqrt().round() as usize;
    engine::weather::is_grid(sky.len()).then(|| sky[Grid::bare(m, 1.0).locate(d) as usize])
}

/// Another planet's air as last told (`ToClient::FarSky`), for the map alone.
#[derive(Default)]
pub struct FarSky {
    /// the body asked for (`ToServer::FarSky`)
    pub asked: Option<u16>,
    body: usize,
    t: f64,
    air: std::sync::Arc<Vec<engine::weather::Column>>,
    stops: Stops,
}
impl FarSky {
    pub fn take(&mut self, body: u16, t: f64, air: Vec<engine::weather::Column>) {
        *self = FarSky { asked: self.asked, body: body as usize, t, stops: Stops::of(&air), air: air.into() };
    }
    /// Body `b`'s columns, the world time they landed and their ramps, once they are in.
    pub fn of(&self, b: usize) -> Option<(&std::sync::Arc<Vec<engine::weather::Column>>, f64, &Stops)> {
        (self.body == b && !self.air.is_empty()).then_some((&self.air, self.t, &self.stops))
    }
}

/// What the map says of the air of a body whose wind or rain it has none to show of, by the body's row.
pub fn no_air(row: &engine::bodies::Row) -> String {
    if row.makeup.kind == engine::bodies::Kind::Gas {
        format!("{}'s winds are not known", row.name)
    } else if row.gases.is_some() {
        format!("reading the air of {}...", row.name)
    } else {
        format!("no air on {}", row.name)
    }
}

/// The colour of the picture in `mode` at the texel over direction `d`, ground `z` metres over the sea, of cell `c`.
/// `air` is the live air smoothed over its columns (`Fields`); without it the year's means of the map's climate.
/// `dust`: an airless body's dust now (`World::dust`), its heat in place of the air's.
fn field_colour(mode: Mode, map: &Map, c: usize, z: f32, d: DVec3, air: &Fields, heights: &[(f32, [f32; 3])], dust: Option<&engine::world::Dust>) -> [f32; 3] {
    let cool = || engine::bake::air::Params::default().cool(z.max(0.0));
    let rgb = match mode {
        Mode::Terrain | Mode::Factory => unreachable!("the terrain is `image`'s"),
        Mode::Height => return ramp(heights, z),
        Mode::Rock => return rock_at(map, c).map_or(NONE, |r| rock_colour(r as usize)),
        Mode::Heat if dust.is_some() => return ramp(&DUST_HEAT, dust.unwrap().at(d) as f32),
        Mode::Heat => air.get(d, 0).or_else(|| map.climate.as_ref().zip(map.air.as_ref()).map(|(cl, g)| cl.theta_at(g, d))).map_or(NONE, |t| ramp(&air.1.heat, t - cool())),
        Mode::Wind => air.get(d, 3).zip(air.get(d, 4)).map_or(NONE, |(e, n)| ramp(&air.1.wind, e.hypot(n))),
        Mode::Rain => {
            let rain = air.get(d, 1).or_else(|| map.climate.as_ref().zip(map.air.as_ref()).map(|(cl, g)| cl.at(g, d).2 / 24.0));
            match (rain, air.get(d, 2).unwrap_or(0.0)) {
                (None, _) => NONE,
                (Some(r), _) if r >= RAIN_FROM => ramp(&RAIN, r),
                (_, cover) => [0, 1, 2].map(|i| DRY[i] + (CLOUD[i] - DRY[i]) * cover.clamp(0.0, 1.0)),
            }
        }
    };
    // the sea a shade darker, so the coasts read under the air's colours
    if z < 0.0 && !map.crust() { rgb.map(|v| v * 0.8) } else { rgb }
}

/// The live air a picture is made of.
#[derive(Clone)]
pub enum Live {
    /// the home planet's columns (`ToClient::Sky`)
    Home(Vec<engine::weather::Cell>),
    /// another planet's (`ToClient::FarSky`)
    Far(std::sync::Arc<Vec<engine::weather::Column>>),
}
impl Live {
    fn decoded(&self) -> Vec<(f32, f32, [f32; 2], f32, f32)> {
        match self {
            Live::Home(v) => v.iter().map(|&c| engine::weather::decode(c)).collect(),
            Live::Far(v) => v.iter().map(|c| c.decode()).collect(),
        }
    }
    /// The ramps its heat and wind are drawn on.
    fn stops(&self) -> Stops {
        if let Live::Far(v) = self { Stops::of(v) } else { Stops::default() }
    }
}

/// The ramps of an air's heat and wind: Terra's own, or stretched over what another planet's air spans, so that Venus's few degrees at
/// 460 C and her winds of a few decimetres a second show as Terra's do. The legend reads the same ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Stops {
    pub heat: Vec<(f32, [f32; 3])>,
    pub wind: Vec<(f32, [f32; 3])>,
}
impl Default for Stops {
    fn default() -> Stops {
        Stops { heat: HEAT.to_vec(), wind: WIND.to_vec() }
    }
}
/// The tops a wind ramp may have, m/s: the least that holds the fastest wind, so it stays the same from one step of the air to the next.
const WIND_TOPS: [f32; 7] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 15.0];
impl Stops {
    pub fn of(v: &[engine::weather::Column]) -> Stops {
        let mut s = Stops::default();
        let (lo, hi) = v.iter().map(|c| c.temp as f32 / 10.0).fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t)));
        let (first, last) = (HEAT[0].0, HEAT[HEAT.len() - 1].0);
        if lo <= hi && (lo < first || hi > last) {
            // (its high ground some 20 K under its datum's)
            let (lo, hi) = (((lo - 20.0) / 10.0).floor() * 10.0, (hi / 10.0).ceil() * 10.0);
            s.heat.iter_mut().for_each(|x| x.0 = lo + (x.0 - first) / (last - first) * (hi - lo));
        }
        let fast = v.iter().map(|c| (c.wind[0] as f32).hypot(c.wind[1] as f32) / 1000.0).fold(0.0, f32::max);
        let top = WIND_TOPS.into_iter().find(|t| fast <= *t).unwrap_or(15.0);
        s.wind.iter_mut().for_each(|x| x.0 *= top / 15.0);
        s
    }
}

/// The live air's fields (temperature C, rain mm/h, cover, wind east and north m/s) on its own grid, decoded once, and its ramps.
struct Fields(Option<(Grid, [Vec<f32>; 5])>, Stops);
impl Fields {
    fn of(sky: Option<&Live>) -> Fields {
        let stops = sky.map(Live::stops).unwrap_or_default();
        Fields(sky.and_then(|s| {
            let d = s.decoded();
            let m = ((d.len() / 6) as f64).sqrt().round() as usize;
            engine::weather::is_grid(d.len()).then(|| {
                (Grid::new(m, 1.0), [d.iter().map(|x| x.4).collect(), d.iter().map(|x| x.1).collect(), d.iter().map(|x| x.0).collect(), d.iter().map(|x| x.2[0]).collect(), d.iter().map(|x| x.2[1]).collect()])
            })
        }), stops)
    }
    fn get(&self, d: DVec3, k: usize) -> Option<f32> {
        let (g, f) = self.0.as_ref()?;
        let d32 = d.as_vec3().to_array();
        Some(engine::bake::land::upsample_at(g, d32, g.locate(DVec3::from_array(d32.map(f64::from))), &f[k]))
    }
}

/// Cell c's rock province: Luna's, Mars's and Mercury's from their kinds (their maps keep no rock field, `Map::rock`), else the map's; None on
/// a body without provinces.
pub fn rock_at(map: &Map, c: usize) -> Option<u8> {
    if engine::bake::luna::is(map.version) {
        return map.biome.get(c).map(|&k| engine::bake::luna::province(k));
    }
    if engine::bake::mars::is(map.version) {
        return map.biome.get(c).map(|&k| engine::bake::mars::province(k));
    }
    if engine::bake::venus::is(map.version) {
        return map.biome.get(c).map(|&k| engine::bake::venus::province(k));
    }
    if engine::bake::mercury::is(map.version) {
        return map.biome.get(c).map(|&k| engine::bake::mercury::province(k));
    }
    if let Some(own) = engine::bake::crusts::of(map.version) {
        return map.biome.get(c).and_then(|&k| own.rock(k));
    }
    map.rock.get(c).copied()
}

/// The ground's lowest and highest, metres, as the height mode's ramp and legend run (the sea's floor on a body with one).
pub fn height_range(map: &Map) -> (f32, f32) {
    map.h.iter().fold((0f32, 0f32), |(a, b), &z| (a.min(z), b.max(z)))
}

/// How much the globe's relief is stretched over the body's own (heights over radius): the map's taste knob (ADR 0201,
/// "The map zooms out to the system"), with the most each body's may stand out (`relief_max`).
pub const RELIEF: f64 = 1.0;
/// The most a body's globe relief stands out, a share of its radius, by name: the one table of the taste knob
/// (Terra and Luna higher so they read as small worlds, not painted balls; Mars's dichotomy reads as a potato over 2.5 %).
pub fn relief_max(name: &str) -> f64 {
    match name {
        "Terra" => 0.06,
        "Luna" => 0.05,
        _ => 0.025,
    }
}

/// A texel: colour in the low bytes, height in the top one (1 lowest of the body, 255 highest; 0 no picture).
fn pack(rgb: [f32; 3], height: u32) -> u32 {
    let [r, g, b] = rgb.map(|v| v.clamp(0.0, 255.0) as u32);
    r | g << 8 | b << 16 | height.clamp(1, 255) << 24
}

/// How far out a texel's ground stands, a share of the globe's radius: 1 at the body's highest, 1 - relief at its
/// lowest (so the globe never leaves its disc).
pub fn lift(texel: u32, relief: f64) -> f64 {
    1.0 - relief + relief * ((texel >> 24) as f64 - 1.0) / 254.0
}

/// What a player has seen of a body: a bit per texel of its picture, kept beside the save.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    pub size: (usize, usize),
    pub bits: Vec<u32>,
}

impl Seen {
    pub fn new(size: (usize, usize)) -> Seen {
        Seen { size, bits: vec![0; size.0 * size.1 / 32] }
    }
    pub fn get(&self, k: usize) -> bool {
        self.bits[k / 32] >> (k % 32) & 1 == 1
    }
    /// Marks every texel whose middle lies within `rho` radians of direction `d` (the meridian `zero`); true
    /// if any was new. A row's span comes from the spherical law of cosines, so a walk costs a few rows.
    pub fn mark(&mut self, d: DVec3, zero: DVec3, rho: f64) -> bool {
        let (w, h) = self.size;
        let (lat, lon) = crate::nav::geo(d.normalize(), zero);
        let (p1, cos) = (lat.to_radians(), rho.min(PI).cos());
        let row = |l: f64| (((90.0 - l) / 180.0 * h as f64).floor().max(0.0) as usize).min(h - 1);
        let mut new = false;
        for y in row((lat + rho.to_degrees()).min(90.0))..=row((lat - rho.to_degrees()).max(-90.0)) {
            let p2 = texel_geo(0, y, self.size).0.to_radians();
            // cos(distance) = sin p1 sin p2 + cos p1 cos p2 cos(dlon) >= cos(rho)
            let c = (cos - p1.sin() * p2.sin()) / (p1.cos() * p2.cos()).max(1e-12);
            if c > 1.0 {
                continue;
            }
            let half = if c < -1.0 { 180.0 } else { c.acos().to_degrees() };
            // the texels whose middles fall in lon - half ..= lon + half
            let first = ((lon - half + 180.0) / 360.0 * w as f64 - 0.5).ceil() as i64;
            let last = ((lon + half + 180.0) / 360.0 * w as f64 - 0.5).floor() as i64;
            for x in first..=last.min(first + w as i64 - 1) {
                let k = y * w + x.rem_euclid(w as i64) as usize;
                new |= !self.get(k);
                self.bits[k / 32] |= 1 << (k % 32);
            }
        }
        new
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bits.iter().flat_map(|b| b.to_le_bytes()).collect()
    }
    /// The bits from `to_bytes`; a file of another length (another picture size) reads as nothing seen.
    pub fn from_bytes(size: (usize, usize), b: &[u8]) -> Seen {
        let mut s = Seen::new(size);
        if b.len() == s.bits.len() * 4 {
            s.bits = b.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        }
        s
    }
}

/// How far a player sees over the ground from `over` metres above it on a body of radius `r`: the angle to
/// its horizon (a 2 m eye at the least, about 180 m on Terra).
pub fn horizon(r: f64, over: f64) -> f64 {
    (r / (r + over.max(2.0))).acos()
}

/// The globe on screen: its middle and radius in pixels, and the (lat, lon) turned to face the viewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub lat: f64,
    pub lon: f64,
}

impl View {
    /// East, north and towards the viewer at the globe's middle, in the body's frame.
    pub fn axes(&self, zero: DVec3) -> [DVec3; 3] {
        let d = dir(self.lat, self.lon, zero);
        let lo = self.lon.to_radians() + zero.y.atan2(zero.x);
        let e = DVec3::new(-lo.sin(), lo.cos(), 0.0);
        [e, d.cross(e), d]
    }
    /// The body's direction under screen pixel (x, y), None off the globe.
    pub fn pick(&self, x: f64, y: f64, zero: DVec3) -> Option<DVec3> {
        let (p, q) = ((x - self.cx) / self.r, (self.cy - y) / self.r);
        let s = p * p + q * q;
        (s <= 1.0).then(|| {
            let [e, n, d] = self.axes(zero);
            e * p + n * q + d * (1.0 - s).sqrt()
        })
    }
    /// Where direction `d` shows on screen, None on the far side.
    pub fn project(&self, d: DVec3, zero: DVec3) -> Option<(f64, f64)> {
        let [e, n, f] = self.axes(zero);
        let d = d.normalize();
        (d.dot(f) >= 0.0).then(|| (self.cx + d.dot(e) * self.r, self.cy - d.dot(n) * self.r))
    }
    /// Dragged by (dx, dy) pixels: the ground under the pointer follows it; north stays up.
    pub fn drag(&mut self, dx: f64, dy: f64) {
        let k = 1.0 / self.r * 180.0 / PI;
        self.lon = (self.lon - dx * k + 540.0).rem_euclid(360.0) - 180.0;
        self.lat = (self.lat + dy * k).clamp(-89.0, 89.0);
    }
    /// Where direction `d` shows on screen with its ground `lift` out (`State::lift`), None on the far side.
    pub fn project_at(&self, d: DVec3, zero: DVec3, lift: f64) -> Option<(f64, f64)> {
        let (x, y) = self.project(d, zero)?;
        Some((self.cx + (x - self.cx) * lift, self.cy + (y - self.cy) * lift))
    }
    /// The buffer's head for the shader (overlay.wgsl `globe_px`), as bits in UI pixels: middle, radius, pixel size;
    /// east, north, towards viewer; sun direction; has air; unseen shows (creative); meridian angle; UI width; then
    /// u32s of the body's picture: start, width, seen bits start (`Slot`); then relief (`lift`), a float.
    #[allow(clippy::too_many_arguments)]
    pub fn head(&self, zero: DVec3, px: f64, sun: DVec3, slot: Slot, all: bool, ui_w: f64, air: bool, relief: f64) -> [u32; HEAD] {
        let [e, n, d] = self.axes(zero);
        let mut f = [0f32; HEAD];
        f[..4].copy_from_slice(&[self.cx as f32, self.cy as f32, self.r as f32, px as f32]);
        for (k, v) in [e, n, d, sun.normalize_or_zero()].iter().enumerate() {
            f[4 + 4 * k..7 + 4 * k].copy_from_slice(&v.as_vec3().to_array());
        }
        f[20..24].copy_from_slice(&[air as u8 as f32, all as u8 as f32, zero.y.atan2(zero.x) as f32, ui_w as f32]);
        f[27] = relief as f32;
        let mut h = f.map(f32::to_bits);
        h[24..27].copy_from_slice(&[slot.pic as u32, slot.pic_size.0 as u32, slot.mask as u32]);
        h[28] = slot.size.0 as u32;
        h
    }
}

/// Steps the march takes through a chord of `chord` radii on a picture `width` texels round: two a texel, so a
/// one-texel ridge is never stepped over (between 8 and 768: the long chords are only the limb's). The shader's rule (overlay.wgsl `globe_px`) too.
pub fn march_steps(chord: f64, width: usize) -> usize {
    (chord * width as f64 / PI).ceil().clamp(8.0, 768.0) as usize
}

/// A column's key on the map: its body, face and column.
pub type Column = (u16, u8, i32, i32);
/// A picture a worker made: its body, the mode and the air's stamp it was made in, its texels and relief, its height range.
struct Made {
    b: usize,
    mode: Mode,
    stamp: f64,
    pic: (Vec<u32>, f64),
    range: (f32, f32),
    vents: Vec<engine::vents::Vent>,
    map: std::sync::Arc<Map>,
}

/// The globe in the game (`globe_ui.rs`): each body's picture as workers make it, what was seen and its file, the view
/// and focused body, a drag under way, the orbits, and what building and digging made of the told columns.
pub struct State {
    /// Each row's place in the buffer (`layout`).
    pub slots: Vec<Option<Slot>>,
    /// The workers' finished pictures, by body; and per body whether one was asked for and whether it came.
    pictures: (std::sync::mpsc::Sender<Made>, std::sync::mpsc::Receiver<Made>),
    pub asked: Vec<bool>,
    pub got: Vec<bool>,
    /// The bodies whose picture is still on its way to the GPU, each with the texel it goes on from (`shown`) and whether
    /// it goes over one of the same mode, so that the minimap can stay.
    uploads: std::collections::BTreeMap<usize, (usize, bool)>,
    /// When a picture was last made again for the minimap.
    remade: Option<std::time::Instant>,
    /// What the map shows (`Mode`); per body the mode and the air's stamp its picture in the buffer was made in, whether
    /// one is on a worker now, and its ground's lowest and highest (`height_range`) for the legend.
    pub mode: Mode,
    pub drawn: Vec<(Mode, f64)>,
    /// Each body's scars (ADR 0351), drawn on its picture; and whether they changed since its picture was begun.
    pub scars: Vec<Scars>,
    scars_new: Vec<bool>,
    pub busy: Vec<bool>,
    pub range: Vec<(f32, f32)>,
    /// Each body's map as its last picture was made from, so a body not loaded (its bake on the worker) is drawn
    /// again in another mode.
    pub maps: Vec<Option<std::sync::Arc<Map>>>,
    /// Each body's vents (`engine::vents`), from that map: their areas are marked from the start, whatever was charted.
    pub vents: Vec<Vec<engine::vents::Vent>>,
    /// Each body's name and the generation its ground is of, which say what vents it has.
    names: Vec<String>,
    pub gen: u8,
    /// Each body's whole air and liquids as the server last told them (`ToClient::Totals`, ADR 0333).
    pub totals: Vec<engine::atmos::Totals>,
    /// Each body's picture as its worker made it, without the edits (`stain`), and its relief: its heights (the top
    /// byte, `lift`) are for the marks to sit on the ground the shader draws.
    pub bare: Vec<Vec<u32>>,
    pub relief: Vec<f64>,
    /// What was seen of each body with a picture.
    pub seen: Vec<Option<Seen>>,
    /// The masks changed since the GPU had them, and since the file had them.
    pub dirty: (bool, bool),
    /// When and where the last marking was.
    pub marked: Option<(std::time::Instant, DVec3)>,
    pub view: View,
    /// How close: 1 is the whole globe of the focused body, up to `most` closer; under 1 the system around
    /// it (`system`), down to `least`.
    pub zoom: f64,
    /// How the system around it is turned (`seen_from`): round the ecliptic's north and tipped over from it, radians; (0, 0) from straight above.
    pub look: (f64, f64),
    /// The focused body.
    pub body: usize,
    /// Where a press on the globe began, and whether it has moved since (a drag, not a click).
    pub drag: Option<((f32, f32), bool)>,
    /// What the map is looked at for, the first row of its list shown, the thing picked by a click, and where (UI pixels) and when the last
    /// click was (a second there soon after is a double click).
    pub page: crate::places::View,
    pub list: usize,
    /// The wheel's part of a row over the list, and the view there was before a ship's helm opened Travel.
    pub wheel: f64,
    pub before: Option<crate::places::View>,
    pub picked: Option<crate::places::Pick>,
    /// The place picked for the ship flown to land, and the one it flies to: the body, and the way there from its middle (`site`).
    pub site: Option<crate::site::Site>,
    pub aim: Option<(usize, DVec3)>,
    /// The place the ship scans on the world ahead and since when, and those it has scanned on this trip (`site`).
    pub scan: Option<([f64; 3], std::time::Instant)>,
    pub scan_asked: Option<std::time::Instant>,
    pub scanned: Vec<(usize, DVec3)>,
    /// One being laid out from the map, and what is laid out (`lay`).
    pub(crate) lay: Option<crate::lay::Lay>,
    pub tints: crate::lay::Tints,
    pub clicked: Option<((f32, f32), std::time::Instant)>,
    /// What the server's prospecting drills found (ADR 0475), and the only ore shown (`ore`; None: all).
    pub findings: Vec<Finding>,
    /// A drone console was in reach as the map opened, or the radio of a ship on its way.
    pub(crate) console: bool,
    /// The ships, the station and the camera drones as the server last told them (ADR 0608, `ToClient::Places`).
    pub places: Vec<engine::ship::Place>,
    /// The satellites up as the server last told them ([draft], `ToClient::Satellites`); where each is follows from the clock.
    pub sats: Vec<engine::orbit::Sat>,
    /// The second the mapping satellites last marked the map.
    pub passed: f64,
    pub ore: Option<String>,
    pub file: Option<String>,
    /// Each body's meridian (`App::meridian`).
    pub zeros: Vec<DVec3>,
    /// When the masks were last written to their file.
    pub saved: std::time::Instant,
    /// Every player the server lists, with where they are (`ToClient::Players`), and this player's id in it.
    pub others: Vec<engine::net::Player>,
    pub id: u32,
    /// The columns an edit changed (`top`), each with the colour it counts in its texel's mark (0..255), and those touched since, with the highest layer touched; and
    /// by body those touched while the body was not loaded, worked out when it is.
    pub tops: std::collections::BTreeMap<Column, (Top, [u8; 3])>,
    /// The highest block of each column where it is not generation's (`roof`), any block at all: what the map shows of it as
    /// blocks (`sharp`), and those blocks.
    pub cuts: std::collections::BTreeMap<Column, (i32, u16)>,
    pub sharp: crate::sharp::Sharp,
    /// Where those blocks lie in the buffer (`layout`).
    pub sharp_at: usize,
    /// How far the focused globe's relief is laid flat for its blocks, 0 to 1 (`blocks`): in the relief the squares would be torn
    /// apart where one texel of the picture stands higher than the next.
    pub flat: f64,
    /// The picture's texels with edits in them, by body and texel; and those to be put on the GPU again (`stained`).
    marks: std::collections::BTreeMap<(usize, usize), Mark>,
    stale_marks: std::collections::BTreeSet<(usize, usize)>,
    pub touched: std::collections::BTreeMap<Column, i32>,
    pub waiting: Vec<std::collections::BTreeMap<Column, i32>>,
    /// Each body's most relief (`relief_max`).
    pub caps: Vec<f64>,
}

impl State {
    /// A map of `rows`' bodies with these meridians, what was seen read from `file` (one mask after another in
    /// row order, so a file of Terra's and Luna's from before reads as it did). Pictures start in `ask`.
    pub fn new(rows: &[engine::bodies::Row], zeros: Vec<DVec3>, file: Option<String>) -> State {
        let (slots, least) = layout(rows);
        let bytes = file.as_deref().and_then(|f| std::fs::read(f).ok()).unwrap_or_default();
        let mut at = 0;
        let seen = slots
            .iter()
            .map(|s| {
                s.map(|s| {
                    let n = s.size.0 * s.size.1 / 8;
                    at += n;
                    Seen::from_bytes(s.size, bytes.get(at - n..at).unwrap_or(&[]))
                })
            })
            .collect();
        let view = View { cx: 0.0, cy: 0.0, r: 1.0, lat: 0.0, lon: 0.0 };
        let n = rows.len();
        State {
            console: false,
            slots,
            pictures: std::sync::mpsc::channel(),
            asked: vec![false; n],
            got: vec![false; n],
            uploads: Default::default(),
            remade: None,
            mode: Mode::Terrain,
            drawn: vec![(Mode::Terrain, 0.0); n],
            scars: vec![Scars::default(); n],
            scars_new: vec![false; n],
            busy: vec![false; n],
            range: vec![(0.0, 0.0); n],
            maps: vec![None; n],
            vents: vec![Vec::new(); n],
            names: rows.iter().map(|r| r.name.clone()).collect(),
            gen: engine::world::GENERATION,
            totals: Vec::new(),
            bare: vec![Vec::new(); n],
            relief: vec![0.0; n],
            seen,
            dirty: (true, false),
            marked: None,
            view,
            zoom: 1.0,
            look: (0.0, 0.0),
            body: 0,
            drag: None,
            page: Default::default(),
            list: 0,
            wheel: 0.0,
            before: None,
            picked: None,
            site: None,
            aim: None,
            scan: None,
            scan_asked: None,
            scanned: Vec::new(),
            lay: None,
            tints: Default::default(),
            clicked: None,
            places: Vec::new(),
            findings: Vec::new(),
            sats: Vec::new(),
            passed: 0.0,
            ore: None,
            file,
            zeros,
            saved: std::time::Instant::now(),
            others: Vec::new(),
            id: 0,
            tops: Default::default(),
            cuts: Default::default(),
            sharp: Default::default(),
            sharp_at: least - crate::sharp::LEN,
            flat: 0.0,
            marks: Default::default(),
            stale_marks: Default::default(),
            touched: Default::default(),
            waiting: vec![Default::default(); n],
            caps: rows.iter().map(|r| relief_max(&r.name)).collect(),
        }
    }
    /// Findings from the server (ADR 0475), each in place of the one of its cell.
    pub fn found(&mut self, new: Vec<Finding>) {
        for f in new {
            match self.findings.iter_mut().find(|o| o.at == f.at) {
                Some(o) => *o = f,
                None => self.findings.push(f),
            }
        }
    }
    /// The elements found on body `b` by name, each with its ore's block.
    pub fn ores(&self, b: usize) -> Vec<(String, u16)> {
        let all = self.findings.iter().filter(|f| f.at.body as usize == b).flat_map(|f| &f.ores);
        all.map(|o| (o.gives.clone(), o.block)).collect::<std::collections::BTreeMap<_, _>>().into_iter().collect()
    }
    /// The findings shown on body `b`, each with the ores to colour it by: all of its own, or the one the map is kept to.
    /// (a kept ore that this body has none of keeps nothing back: its button is not there to let go)
    pub fn blotches(&self, b: usize) -> Vec<(&Finding, Vec<u16>)> {
        let only = self.ore.as_ref().filter(|o| self.ores(b).iter().any(|x| x.0 == **o));
        let here = self.findings.iter().filter(|f| f.at.body as usize == b);
        here.map(|f| (f, f.ores.iter().filter(|o| only.is_none_or(|k| *k == o.gives)).map(|o| o.block).collect::<Vec<_>>())).filter(|f| only.is_none() || !f.1.is_empty()).collect()
    }
    /// Starts body `b`'s picture of `map` on a worker of its own (tens of ms), once.
    pub fn ask(&mut self, b: usize, map: std::sync::Arc<Map>) {
        self.ask_with(b, move || Some(map));
    }
    /// `ask` with the map still to get on the worker (a body not loaded: its bake from memory or disk, or baked).
    pub fn ask_with(&mut self, b: usize, map: impl FnOnce() -> Option<std::sync::Arc<Map>> + Send + 'static) {
        if self.slots.get(b).is_some_and(Option::is_some) && !self.asked[b] {
            self.asked[b] = true;
            self.make(b, Mode::Terrain, None, None, 0.0, map);
        }
    }
    /// Whether body b's picture is to be made again for the mode shown and the air's `stamp` (`weather::Sky::stamp`;
    /// 0 for a mode that is not live): its first is in and none is on a worker.
    pub fn stale(&self, b: usize, stamp: f64) -> bool {
        self.got.get(b).is_some_and(|g| *g) && !self.busy[b] && (self.scars_new[b] || self.drawn[b] != (self.mode.picture(), if self.mode.live() { stamp } else { 0.0 }))
    }
    /// Body b's scars are now `list` (ADR 0351), its melted ground `melts`: its picture is drawn again with them (`stale`).
    pub fn set_scars(&mut self, b: usize, list: Vec<engine::world::Scar>, melts: Vec<engine::world::Melt>, radius: f64) {
        // (marked apart from `drawn`: a picture on a worker, begun without them, sets that when it comes)
        if let (Some(s), Some(new)) = (self.scars.get_mut(b), self.scars_new.get_mut(b)) {
            *s = Scars { list, melts, radius };
            *new = true;
            self.sharp.ground_changed(b);
        }
    }
    /// Makes body b's picture again in the mode shown (`stale`), from its map and the air's columns then.
    pub fn redraw(&mut self, b: usize, map: std::sync::Arc<Map>, sky: Option<Live>, dust: Option<engine::world::Dust>, stamp: f64) {
        let mode = self.mode.picture();
        self.make(b, mode, sky, dust, if mode.live() { stamp } else { 0.0 }, move || Some(map));
    }
    /// Makes body b's picture again as terrain for the minimap, when the map was left in another mode or the ground has
    /// new scars; those at most once in `SCARS_S`, as a cooling melt tells of itself often.
    pub fn back_to_terrain(&mut self, b: usize) {
        let other = self.drawn[b].0 != Mode::Terrain;
        let due = self.scars_new[b] && self.remade.is_none_or(|t| t.elapsed().as_secs() >= SCARS_S);
        if self.got[b] && !self.busy[b] && (other || due) {
            if let Some(map) = self.maps[b].clone() {
                self.remade = Some(std::time::Instant::now());
                self.make(b, Mode::Terrain, None, None, 0.0, move || Some(map));
            }
        }
    }
    fn make(&mut self, b: usize, mode: Mode, sky: Option<Live>, dust: Option<engine::world::Dust>, stamp: f64, map: impl FnOnce() -> Option<std::sync::Arc<Map>> + Send + 'static) {
        let Some(Some(slot)) = self.slots.get(b) else { return };
        let (size, zero, cap, tx) = (slot.pic_size, self.zeros[b], self.caps[b], self.pictures.0.clone());
        let scars = self.scars[b].clone();
        let (name, gen) = (self.names[b].clone(), self.gen);
        self.scars_new[b] = false;
        self.busy[b] = true;
        let _ = std::thread::Builder::new().name("globe picture".into()).spawn(move || {
            // (a map that cannot be had sends nothing, and the body stays busy: it is never asked again, as before)
            if let Some(map) = map() {
                // on two threads of its own: the global pool is the stream's meshing (the review of the finer picture)
                let pic = match rayon::ThreadPoolBuilder::new().num_threads(2).build() {
                    Ok(pool) => pool.install(|| picture(&map, zero, size, cap, mode, sky.as_ref(), dust.as_ref(), &scars)),
                    Err(_) => picture(&map, zero, size, cap, mode, sky.as_ref(), dust.as_ref(), &scars),
                };
                let _ = tx.send(Made { b, mode, stamp, pic, range: height_range(&map), vents: if b > 0 { engine::vents::on(&name, &map, gen) } else { Vec::new() }, map });
            }
        });
    }
    /// The direction on body b's globe under pixel (x, y) of view v: where the ray meets its ground as the shader
    /// marches it (`lift`, `march_steps`), so a click is where the mark under it is drawn; None off the globe.
    pub fn pick(&self, b: usize, v: &View, x: f64, y: f64) -> Option<DVec3> {
        let zero = self.zeros[b];
        let rel = match (self.slots.get(b).copied().flatten(), self.bare.get(b).is_some_and(|h| !h.is_empty())) {
            (Some(s), true) if self.relief[b] > 0.0 => (self.relief[b], s.pic_size.0),
            _ => return v.pick(x, y, zero),
        };
        let (p, q) = ((x - v.cx) / v.r, (v.cy - y) / v.r);
        let s = p * p + q * q;
        if s > 1.0 {
            return None;
        }
        let [e, n, d] = v.axes(zero);
        let at = |t: f64| e * p + n * q + d * t;
        let under = |t: f64| at(t).length() <= self.lift(b, at(t));
        let t0 = (1.0 - s).sqrt();
        let inner = (1.0 - rel.0) * (1.0 - rel.0);
        let t1 = if s < inner { (inner - s).sqrt() } else { -t0 };
        let k = march_steps(t0 - t1, rel.1);
        let step = (t0 - t1) / k as f64;
        let (mut above, mut below) = match (0..=k).map(|i| t0 - step * i as f64).find(|&t| under(t)) {
            Some(t) => ((t + step).min(t0), t),
            // a ray past the lowest ground's sphere misses; one that reaches it meets it there (the sea's level)
            None if s >= inner => return None,
            None => (t1, t1),
        };
        for _ in 0..6 {
            let t = 0.5 * (above + below);
            if under(t) {
                below = t;
            } else {
                above = t;
            }
        }
        Some(at(below).normalize())
    }
    /// A finished picture, if one came: its body (its texels: `shown`).
    pub fn take(&mut self) -> Option<usize> {
        let Made { b, mode, stamp, pic: (p, relief), range, vents, map } = self.pictures.1.try_recv().ok()?;
        (self.maps[b], self.vents[b]) = (Some(map), vents);
        // (over one of its own mode it goes unseen: the ground is where it was)
        self.uploads.insert(b, (0, self.ready(b, mode)));
        (self.got[b], self.relief[b], self.bare[b]) = (true, relief, p);
        (self.busy[b], self.drawn[b], self.range[b]) = (false, (mode, stamp), range);
        Some(b)
    }
    /// Whether body b's picture on the GPU is in this mode, all of it.
    pub fn ready(&self, b: usize, mode: Mode) -> bool {
        self.got.get(b).is_some_and(|g| *g) && self.drawn[b].0 == mode && self.uploads.get(&b).is_none_or(|u| u.1)
    }
    /// Hands `f` the next texels, at most `n`, of a picture that is to go to the GPU: its body, the first one's place, and
    /// the texels, a terrain picture's with its edits (put in and taken out again).
    pub fn shown(&mut self, n: usize, f: impl FnOnce(usize, usize, &[u32])) {
        let Some((&b, &(from, seen))) = self.uploads.first_key_value() else { return };
        let to = from.saturating_add(n).min(self.bare[b].len());
        if to == self.bare[b].len() {
            self.uploads.remove(&b);
        } else {
            self.uploads.insert(b, (to, seen));
        }
        let marks = if self.drawn[b].0 == Mode::Terrain { self.marks.range((b, from)..(b, to)).map(|m| m.0 .1).collect() } else { Vec::new() };
        let mut put: Vec<(usize, u32)> = marks.into_iter().filter_map(|k| Some((k, self.stain(b, k)?))).collect();
        let pic = &mut self.bare[b];
        put.iter_mut().for_each(|(k, t)| std::mem::swap(&mut pic[*k], t));
        f(b, from, &pic[from..to]);
        put.iter_mut().for_each(|(k, t)| std::mem::swap(&mut pic[*k], t));
    }
    /// How far out the ground in direction `d` stands on body b's globe, a share of its radius (`lift`; 1 before
    /// its picture came), laid flat as far as `flat` says: where a mark sits.
    pub fn lift(&self, b: usize, d: DVec3) -> f64 {
        let own = self.ground(b, d);
        own + (1.0 - own) * self.flat
    }
    /// The map's blocks (`sharp`) in a window on view v of body b, as much of them as its scale shows: `head` told of them, the
    /// chunks in sight kept coming, and those that came handed to `write` with their place in the buffer.
    pub fn blocks(&mut self, w: &World, b: usize, v: &View, window: [f64; 4], head: &mut [u32; HEAD], mut write: impl FnMut(usize, &[u32])) {
        let body = &w.bodies[b];
        // (over a picture of the ground alone, not over its ores or its weather)
        let there = w.loaded(b) && !body.gas && self.ready(b, Mode::Terrain);
        // (the minimap is blocks alone: it has one scale, and `FLAT` in its head)
        let close = if head[FLAT] != 0 { 1.0 } else { crate::sharp::share(v.r / body.radius) };
        self.flat = if there { close } else { 0.0 };
        if self.flat > 0.0 {
            let up = dir(v.lat, v.lon, self.zeros[b]);
            let season = if b == 0 { engine::sky::season_at(up, w.time, w.sky.year) } else { (0.0, 0.0) };
            self.sharp.look(b, body, v, self.zeros[b], window, season);
            let from = self.sharp_at;
            self.sharp.send(crate::sharp::A_FRAME, &self.cuts, &self.tints, |at, d| write(from + at, d));
            // (from the coarse map's pixels to single ones as the blocks come in)
            let px = f32::from_bits(head[PIXEL]);
            head[PIXEL] = (px + (1.0 - px) * self.flat as f32).to_bits();
        }
        head[SHARE] = (self.flat as f32).to_bits();
        head[BLOCKS_AT] = self.sharp_at as u32;
        head[HALF_N] = (body.n as f32 * 0.5).to_bits();
        head[WARP] = (body.warp as f32).to_bits();
    }
    fn ground(&self, b: usize, d: DVec3) -> f64 {
        match (self.slots.get(b).copied().flatten(), self.bare.get(b).filter(|h| !h.is_empty())) {
            (Some(s), Some(h)) => {
                let (lat, lon) = crate::nav::geo(d.normalize(), self.zeros[b]);
                lift(h[texel(lat, lon, s.pic_size)], self.relief[b])
            }
            _ => 1.0,
        }
    }
    /// Where a mark at `rel` from body b's centre is drawn in view v: on its ground (`lift`); what a click on it is
    /// tested against, so the two never part.
    pub fn at(&self, b: usize, v: &View, rel: DVec3) -> Option<(f64, f64)> {
        v.project_at(rel, self.zeros[b], self.lift(b, rel))
    }
    /// Every mask, one after another as the buffer and the file hold them.
    pub fn masks(&self) -> Vec<u32> {
        self.seen.iter().flatten().flat_map(|s| s.bits.iter().copied()).collect()
    }
    /// Every mask as bytes, in the file's order: what the file and the server keep (`ToServer::Charts`).
    pub fn bytes(&self) -> Vec<u8> {
        self.seen.iter().flatten().flat_map(Seen::to_bytes).collect()
    }
    /// What was charted before (the server's copy, `ToClient::Charts`, in `bytes`' order) added to what is: a
    /// mask of another size (another build's) adds nothing.
    pub fn merge(&mut self, b: &[u8]) {
        let mut at = 0;
        for s in self.seen.iter_mut().flatten() {
            let n = s.bits.len() * 4;
            let old = Seen::from_bytes(s.size, b.get(at..at + n).unwrap_or(&[]));
            at += n;
            for (m, o) in s.bits.iter_mut().zip(old.bits) {
                *m |= o;
            }
        }
        self.dirty.0 = true;
    }
    /// Writes what was seen to its file when it changed (none: only marked as written, the server keeps it); an
    /// error is the caller's to tell.
    pub fn save(&mut self) -> std::io::Result<()> {
        if !self.dirty.1 {
            return Ok(());
        }
        if let Some(f) = &self.file {
            // a new file renamed over the old: a crash while writing never leaves a short one (read as nothing seen)
            let tmp = format!("{f}.tmp");
            std::fs::write(&tmp, self.bytes())?;
            std::fs::rename(&tmp, f)?;
        }
        self.dirty.1 = false;
        Ok(())
    }
    /// Cell `b` is laid out to become `m`, or no longer.
    pub fn laid(&mut self, b: Block, m: Option<u16>) {
        let k = self.tints.set(b, m);
        self.sharp.recolour(k);
    }
    /// The one in hand covers these columns.
    pub fn tint(&mut self, new: std::collections::BTreeMap<Column, [f32; 3]>) {
        for k in self.tints.hold(new) {
            self.sharp.recolour(k);
        }
    }
    /// Cell `b` was edited (or its edit undone): its column is worked out again (`refresh`).
    pub fn touch(&mut self, b: Block) {
        let z = self.touched.entry((b.body, b.face, b.pos.x, b.pos.y)).or_insert(b.pos.z);
        *z = (*z).max(b.pos.z);
    }
    /// Works out up to `n` touched columns' tops against `w` (each a walk down a few cells): the frame's budget,
    /// so an edit never costs more than that whatever the server sends at once.
    pub fn refresh(&mut self, w: &World, n: usize) {
        // a body loaded since: what was touched on it while it was not, the higher of a column touched again since
        for (b, waiting) in self.waiting.iter_mut().enumerate() {
            if !waiting.is_empty() && w.loaded(b) {
                for (k, z) in std::mem::take(waiting) {
                    let at = self.touched.entry(k).or_insert(z);
                    *at = (*at).max(z);
                }
            }
        }
        for _ in 0..n {
            let Some((k, z)) = self.touched.pop_first() else { return };
            let (body, face, i, j) = k;
            if !w.loaded(body as usize) {
                let at = self.waiting[body as usize].entry(k).or_insert(z);
                *at = (*at).max(z);
                continue;
            }
            let from = self.top_of(k).map_or(z, |t| t.z.max(z));
            let new = top(w, Block { body, face, pos: glam::IVec3::new(i, j, from) });
            self.set_top(k, new);
            let from = self.cuts.get(&k).map_or(z, |c| c.0.max(z)).max(from);
            let new = roof(w, Block { body, face, pos: glam::IVec3::new(i, j, from) });
            if self.cuts.get(&k).copied() != new {
                match new {
                    Some(c) => self.cuts.insert(k, c),
                    None => self.cuts.remove(&k),
                };
                self.sharp.touch(k);
            }
        }
    }
    /// Column k's top as edits left it, if they changed it.
    pub fn top_of(&self, k: Column) -> Option<&Top> {
        self.tops.get(&k).map(|t| &t.0)
    }
    /// Column k's top is now `new` (None: generation's own again), and counts so in its texel's mark.
    fn set_top(&mut self, k: Column, new: Option<Top>) {
        let new = new.map(|t| (t, top_colour(&t).map(|v| (v * 255.0) as u8)));
        let old = match new {
            Some(t) => self.tops.insert(k, t),
            None => self.tops.remove(&k),
        };
        let b = k.0 as usize;
        let Some(size) = self.slots.get(b).copied().flatten().map(|s| s.pic_size) else { return };
        for (t, on) in old.iter().map(|t| (t, false)).chain(new.iter().map(|t| (t, true))) {
            let (lat, lon) = crate::nav::geo(t.0.dir, self.zeros[b]);
            let at = (b, texel(lat, lon, size));
            self.marks.entry(at).or_default().count(t.1, on);
            self.stale_marks.insert(at);
        }
    }
    /// How many columns edits changed.
    #[cfg(test)]
    pub fn edited(&self) -> usize {
        self.tops.len()
    }
    /// The texels whose edits changed since the last call, as they are to be on the GPU: body, texel, and its word.
    /// A body with no picture yet, or one of another mode, takes its marks with its next terrain picture (`take`).
    pub fn stained(&mut self) -> Vec<(usize, usize, u32)> {
        let all = std::mem::take(&mut self.stale_marks);
        let shown = all.iter().copied().filter(|&(b, _)| self.got[b] && self.drawn[b].0 == Mode::Terrain);
        let out: Vec<_> = shown.filter_map(|(b, k)| Some((b, k, self.stain(b, k)?))).collect();
        for at in all {
            if self.marks.get(&at).is_some_and(|m| m.n == 0) {
                self.marks.remove(&at);
            }
        }
        out
    }
    /// Texel k of body b's terrain picture with its edits mixed in.
    fn stain(&self, b: usize, k: usize) -> Option<u32> {
        let (size, bare) = (self.slots[b]?.pic_size, *self.bare[b].get(k)?);
        let Some(m) = self.marks.get(&(b, k)) else { return Some(bare) };
        // the columns, a metre each and 4 n round, that a texel of this latitude holds
        let wide = 4.0 * self.maps[b].as_ref()?.n as f64 / size.0 as f64;
        let holds = (wide * wide * texel_geo(k % size.0, k / size.0, size).0.to_radians().cos()).max(1.0);
        Some(m.over(bare, m.n as f64 / holds))
    }
}

/// The edits in one texel of the picture: how many columns, and their colours' sum (0..255 each).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mark {
    n: u32,
    sum: [u32; 3],
}

/// The share of a texel's columns edited from which it shows, and from which it is all in the edits' colour: a felled
/// tree or a few holes leave the map as it was, a house or a pit that fills two fifths of the texel is all seen.
const MARK_FROM: f64 = 0.06;
const MARK_FULL: f64 = 0.4;

impl Mark {
    fn count(&mut self, c: [u8; 3], on: bool) {
        let step = |v: &mut u32, by: u32| *v = if on { *v + by } else { *v - by };
        step(&mut self.n, 1);
        for (s, c) in self.sum.iter_mut().zip(c) {
            step(s, c as u32);
        }
    }
    /// The texel `bare` with these edits on `share` of it: their mean colour mixed in, its height kept.
    fn over(&self, bare: u32, share: f64) -> u32 {
        if self.n == 0 || share < MARK_FROM {
            return bare;
        }
        let k = (share / MARK_FULL).min(1.0) as f32;
        let ground = [0, 8, 16].map(|s| (bare >> s & 0xff) as f32);
        pack([0, 1, 2].map(|i| ground[i] + (self.sum[i] as f32 / self.n as f32 - ground[i]) * k), bare >> 24)
    }
}

/// What building and digging made of a column, as the map draws it: its top block, the layer it is in, how many
/// layers over (or, a pit, under) the ground generation gave it, and the column's middle as a direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Top {
    pub block: u16,
    pub z: i32,
    pub dz: i32,
    pub dir: DVec3,
}

/// Column `b`'s top as edits left it, walking down from layer `b.pos.z` (or from over the ground) to the first
/// solid block; None when it is generation's own (an edit undone) or its body is not in on this client.
pub fn top(w: &World, b: Block) -> Option<Top> {
    let body = &w.bodies[b.body as usize];
    if body.gas || !w.loaded(b.body as usize) {
        return None;
    }
    let h = w.column_height(b);
    // the generated top: the highest layer whose middle is under the surface (`generated_under`)
    let ground = (body.layer_of(h) - 0.5).floor() as i32;
    let mut c = Block { pos: glam::IVec3::new(b.pos.x, b.pos.y, b.pos.z.max(ground + 1)), ..b };
    for _ in 0..512 {
        let m = w.edit(c).unwrap_or_else(|| w.generated_under(c, h));
        // over the ground only an edit is a build: generation's own there is a plant (a trunk left of a felled tree)
        let built = c.pos.z <= ground || w.edit(c).is_some();
        if built && engine::blocks::BLOCKS.solid(m) || c.pos.z <= 0 {
            let dir = body.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
            return (c.pos.z != ground || w.edit(c).is_some_and(|e| e != w.generated_under(c, h))).then_some(Top { block: m, z: c.pos.z, dz: c.pos.z - ground, dir });
        }
        c.pos.z -= 1;
    }
    None
}

/// Column `b`'s highest block where digging and building made it another than generation's, walking down from layer `b.pos.z`:
/// its layer and what it is, a rail and a torch too. What was built or dug goes over a tree that hangs there; a felled tree's
/// column shows what is left of it, else the ground.
pub fn roof(w: &World, b: Block) -> Option<(i32, u16)> {
    let body = &w.bodies[b.body as usize];
    if body.gas || !w.loaded(b.body as usize) {
        return None;
    }
    let h = w.column_height(b);
    let ground = (body.layer_of(h) - 0.5).floor() as i32;
    let at = |z: i32| Block { pos: glam::IVec3::new(b.pos.x, b.pos.y, z), ..b };
    let air = engine::blocks::AIR;
    for z in (ground + 1..=b.pos.z).rev() {
        if let Some(m) = w.edit(at(z)).filter(|m| *m != air) {
            return Some((z, m));
        }
    }
    // the ground's highest block now and as generated (in a cave's mouth its floor)
    let highest = |of: &dyn Fn(i32) -> u16| (0..=ground).rev().map(|z| (z, of(z))).find(|c| c.1 != air);
    let (now, own) = (highest(&|z| w.block(at(z))), highest(&|z| w.generated_under(at(z), h)));
    if now != own {
        return now;
    }
    // only plants were cut here, if anything: the highest left, else the ground
    let plants = body.col_plants(b.face, b.pos.x, b.pos.y);
    let left = plants.iter().rev().find(|p| p.0 > ground && w.edit(at(p.0)).is_none()).copied();
    let was = plants.last().filter(|p| p.0 > ground).copied();
    if left != was { left.or(own) } else { None }
}

/// The colour a column's top shows in: its block's, brighter the higher it was built, darker the deeper dug.
pub fn top_colour(t: &Top) -> [f32; 3] {
    let c = engine::blocks::BLOCKS.get(t.block).map_or([0.5; 3], |d| d.colour);
    let k = if t.dz > 0 { (1.0 + 0.06 * t.dz as f32).min(1.6) } else { (1.0 + 0.1 * t.dz as f32).max(0.3) };
    c.map(|v| (v * k).min(1.0))
}

/// The least on-screen radius of a body in the system view, pixels.
pub const MIN_PX: f64 = 4.0;
/// Under this zoom the map is the system around the focused body; from it on that body's globe, as before.
pub fn system(zoom: f64) -> bool {
    zoom < 1.0
}
/// Pixels a metre at `zoom` on a body of radius r on a screen h high: at zoom 1 its globe fills `fit(h)` (the
/// game takes it as the view's radius over the body's, `globe_ui`).
#[cfg(test)]
pub fn scale(h: f64, zoom: f64, r: f64) -> f64 {
    fit(h) * zoom / r
}
/// The least zoom on a body of radius r: the farthest thing, `extent` metres from its centre, at 45 % of the
/// screen's height from the middle.
pub fn least(r: f64, extent: f64) -> f64 {
    (0.45 / 0.4 * r / extent.max(r)).min(1.0)
}

/// A body (or the sun) on the system view: its middle and radius, pixels, and how far it is before the focused one's middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub z: f64,
}

/// Offset `o` (inertial) as the system view shows it, turned by `look` (`State::look`): x to the right, y up the screen, z towards
/// the viewer. Tipped over by a quarter turn the ecliptic is a line and its north is up.
pub fn seen_from(o: DVec3, (turn, tip): (f64, f64)) -> DVec3 {
    let ((s, c), (st, ct)) = (turn.sin_cos(), tip.sin_cos());
    let (x, y) = (o.x * c - o.y * s, o.x * s + o.y * c);
    DVec3::new(x, y * ct + o.z * st, o.z * ct - y * st)
}
/// `look` after a drag of (dx, dy) pixels: what is near the viewer goes with the pointer; tipped from straight above to edge-on.
pub fn turned((turn, tip): (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
    const RAD_PX: f64 = 0.006;
    ((turn + dx * RAD_PX) % std::f64::consts::TAU, (tip - dy * RAD_PX).clamp(0.0, std::f64::consts::FRAC_PI_2))
}

/// Every body of `w` in row order, then the sun, on the system view, turned by `look` (`seen_from`; (0, 0): looked down on
/// from the ecliptic's north, inertial +z towards the viewer, +y up the screen), the focused body's centre at (cx, cy), `s` pixels a metre, each at least
/// `MIN_PX` across. Where they are is the sky's own (`World::pose`), now.
pub fn dots(w: &World, focus: usize, look: (f64, f64), (cx, cy): (f64, f64), s: f64) -> Vec<Dot> {
    let c = w.pose(focus, w.time).centre;
    let at = |p: DVec3, r: f64| {
        let o = seen_from(p - c, look) * s;
        Dot { x: cx + o.x, y: cy - o.y, r: (r * s).max(MIN_PX), z: o.z }
    };
    (0..w.bodies.len()).map(|i| at(w.pose(i, w.time).centre, w.bodies[i].radius)).chain([at(w.sky.sun(w.time), w.sky.sun_radius)]).collect()
}

/// The farthest any body or the sun is from body `focus`'s centre, metres: what `least` fits.
pub fn extent(w: &World, focus: usize) -> f64 {
    let c = w.pose(focus, w.time).centre;
    (0..w.bodies.len()).map(|i| (w.pose(i, w.time).centre - c).length() + w.bodies[i].radius).fold((w.sky.sun(w.time) - c).length() + w.sky.sun_radius, f64::max)
}

/// The dot under pixel (x, y): of those whose disc, 6 pixels larger, holds it, the one whose middle is nearest
/// (a small moon drawn over its planet is picked on itself).
pub fn pick(dots: &[Dot], x: f64, y: f64) -> Option<usize> {
    dots.iter().enumerate().map(|(k, d)| (k, (d.x - x).hypot(d.y - y), d.r)).filter(|&(_, e, r)| e <= r + 6.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, ..)| k)
}

/// Each dot's label, at its right (`width` px a text): its name; None when its disc and name would lie on an
/// earlier-labelled dot, whose label then names it too ("Terra, Luna"), or counts them when they are more than two ("Jupiter +5"), so
/// no labels overlap and none grows across the page.
pub fn labels(dots: &[Dot], names: &[String], width: impl Fn(&str) -> f64) -> Vec<Option<String>> {
    let bx = |d: &Dot, s: &str| [d.x - d.r - 4.0, d.y - d.r.max(10.0), d.x + d.r + 9.0 + width(s), d.y + d.r.max(10.0)];
    let over = |a: [f64; 4], b: [f64; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let mut out: Vec<Option<String>> = vec![None; dots.len()];
    let mut more = vec![0; dots.len()];
    for k in 0..dots.len() {
        match (0..k).find(|&j| out[j].as_ref().is_some_and(|l| over(bx(&dots[j], l), bx(&dots[k], &names[k])))) {
            Some(j) => {
                more[j] += 1;
                out[j] = Some(if more[j] == 1 { format!("{}, {}", names[j], names[k]) } else { format!("{} +{}", names[j], more[j]) });
            }
            None => out[k] = Some(names[k].clone()),
        }
    }
    out
}

/// Every player the server lists (`ToClient::Players`: all, wherever, once a second and on each join and leave), on the
/// body whose frame they're in, by name in list order, `me` as "you"; one out in space is on none.
pub fn players_on(w: &World, players: &[engine::net::Player], me: u32) -> Vec<Vec<String>> {
    let mut on = vec![Vec::new(); w.bodies.len()];
    for p in players {
        if let Some(names) = on.get_mut(w.frame_at(DVec3::from_array(p.pos))) {
            names.push(if p.id == me { "you".into() } else if p.name.is_empty() { format!("player {}", p.id) } else { p.name.clone() });
        }
    }
    on
}

/// A body's players as its mark says them: up to three names, else how many.
pub fn crowd(names: &[String]) -> Option<String> {
    match names.len() {
        0 => None,
        1..=3 => Some(names.join(", ")),
        n => Some(format!("{n} players")),
    }
}

/// The bodies in the map's list's order from each one's parent (`INERTIAL` the sun) and how far out it circles that, each with its moon
/// depth: every body circling the sun, from the nearest to it outwards, its moons (and theirs) under it, the nearest first.
pub fn order(orbits: &[(usize, f64)]) -> Vec<(usize, usize)> {
    fn under(orbits: &[(usize, f64)], parent: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
        let mut at: Vec<usize> = (0..orbits.len()).filter(|&i| orbits[i].0 == parent).collect();
        at.sort_by(|&a, &b| orbits[a].1.total_cmp(&orbits[b].1));
        for i in at {
            out.push((i, depth));
            under(orbits, i, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    under(orbits, engine::world::INERTIAL, 0, &mut out);
    out
}

/// Which bodies the map's list has a row for when it looks at `focus`: every one that circles the sun, the moons of the planet looked at (or
/// whose moon is), and the bodies in `keep`. The other planets' moons wait behind their planet: a system of forty worlds is ten rows.
pub fn listed(parents: &[usize], focus: usize, keep: &[usize]) -> Vec<bool> {
    let planet = |mut i: usize| {
        while parents[i] != engine::world::INERTIAL {
            i = parents[i];
        }
        i
    };
    (0..parents.len()).map(|i| parents[i] == engine::world::INERTIAL || planet(i) == planet(focus) || keep.contains(&i)).collect()
}

/// What a click in the system view at (x, y) does (`pick` on the dots): focuses a body, or on the focused body's
/// disc once it is `large` pixels in radius (its globe drawn with its marks) is a click on that globe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SystemClick {
    Nothing,
    Focus(usize),
    Globe,
}
pub fn system_click(dots: &[Dot], focus: usize, x: f64, y: f64, large: f64) -> SystemClick {
    // (what the focused body's disc hides is not clicked through it)
    let f = dots[focus];
    let seen: Vec<Dot> = dots.iter().map(|d| if d.z < f.z && (d.x - f.x).hypot(d.y - f.y) + d.r <= f.r { Dot { r: f64::NEG_INFINITY, ..*d } } else { *d }).collect();
    match pick(&seen, x, y) {
        Some(k) if k == focus && dots[k].r >= large => SystemClick::Globe,
        Some(k) => SystemClick::Focus(k),
        None => SystemClick::Nothing,
    }
}

/// Points an orbit is drawn through (`orbit`).
pub const ORBIT_POINTS: usize = 256;

/// Body i's orbit as `n + 1` points round its parent's centre (the sun's for one circling it), first and last the same:
/// its pose over one period by the sky's `World::pose`, the middle point where it is now and points closest there, so
/// the line runs through the body at any zoom its disc shows. Made each frame the system shows.
pub fn orbit(w: &World, i: usize, n: usize) -> Vec<DVec3> {
    let b = &w.bodies[i];
    let parent = |t: f64| if b.parent == engine::world::INERTIAL { w.sky.sun(t) } else { w.pose(b.parent, t).centre };
    (0..=n)
        .map(|k| {
            let x = 2.0 * k as f64 / n as f64 - 1.0;
            let t = w.time + b.period * 0.5 * x * x * x;
            w.pose(i, t).centre - parent(t)
        })
        .collect()
}

/// Segment a..b clipped to the box (0, 0)-(w, h) (Liang-Barsky), None when it misses it.
pub fn clip(a: (f64, f64), b: (f64, f64), (w, h): (f64, f64)) -> Option<((f64, f64), (f64, f64))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 <= t1).then_some(((a.0 + dx * t0, a.1 + dy * t0), (a.0 + dx * t1, a.1 + dy * t1)))
}

/// The radius at which the whole globe fits a screen whose shorter side is h, pixels.
pub fn fit(h: f64) -> f64 {
    h * 0.4
}
/// A share for the map's panels, six wide: per cent to two places, under a thousandth in parts per million (CO2 is
/// followed to a tenth of a ppm).
fn share(x: f64) -> String {
    if x >= 1e-3 { format!("{:>6.2} %", 100.0 * x) } else { format!("{:>6.1} ppm", 1e6 * x) }
}

/// How an air line stands for an ape breathing it (its colour on the map): fine, hard on it, deadly, or nothing to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Safe {
    Plain,
    Fine,
    Hard,
    Deadly,
}

impl Safe {
    /// Its colour on the map's panel.
    pub fn colour(self) -> [f32; 4] {
        match self {
            Safe::Plain => [0.85, 0.85, 0.9, 0.95],
            Safe::Fine => [0.45, 0.9, 0.5, 1.0],
            Safe::Hard => [1.0, 0.8, 0.3, 1.0],
            Safe::Deadly => [1.0, 0.4, 0.35, 1.0],
        }
    }
}

/// How a gas at partial pressure `pp` Pa stands for an ape: the rule its health goes by (`vitals::gas_level`, ADR 0334).
fn safe(gas: usize, pp: f64) -> Safe {
    match engine::vitals::gas_level(gas, pp) {
        None => Safe::Plain,
        Some(engine::vitals::Level::Fine) => Safe::Fine,
        Some(engine::vitals::Level::Hard) => Safe::Hard,
        Some(engine::vitals::Level::Deadly) => Safe::Deadly,
    }
}

/// The map's air panel: how it stands for an ape breathing it (the worst of its lines), the pressure at the datum,
/// then each gas's share by volume, most first, each by how it stands (`Safe`), and the warming its CO2 lays on the
/// planet (`warm`, K) once it is a hundredth; None: airless.
pub fn air_lines(g: Option<&engine::bodies::Gases>, warm: f64) -> Vec<(String, Safe)> {
    let Some(g) = g else { return vec![("no air".into(), Safe::Deadly)] };
    let kpa = g.pa / 1000.0;
    let mut gases: Vec<(usize, &str, f64)> = ["N2", "O2", "Ar", "CO2"].into_iter().enumerate().map(|(k, n)| (k, n, g.mix[k])).filter(|s| s.2 > 0.0).collect();
    gases.sort_by(|a, b| b.2.total_cmp(&a.2));
    let head = if kpa >= 10.0 { format!("Pressure {kpa:.0} kPa") } else { format!("Pressure {kpa:.2} kPa") };
    let pressure = if g.pa < engine::vitals::ARMSTRONG || g.pa > engine::vitals::CRUSH_DEADLY {
        Safe::Deadly
    } else if g.pa > engine::vitals::CRUSH_HARD {
        Safe::Hard
    } else {
        Safe::Plain
    };
    let mut lines = vec![(head, pressure)];
    lines.extend(gases.into_iter().map(|(k, n, x)| (format!("{n:<4}{}", share(x)), safe(k, x * g.pa))));
    // no oxygen at all is the worst of them
    let worst = if g.mix[engine::gas::O2] > 0.0 { lines.iter().map(|l| l.1).max().unwrap_or(Safe::Plain) } else { Safe::Deadly };
    let verdict = match worst {
        Safe::Deadly => "Deadly to breathe",
        Safe::Hard => "Hard to breathe",
        _ => "Breathable",
    };
    lines.insert(0, (verdict.into(), worst.max(Safe::Fine)));
    if warm.abs() >= 0.005 {
        lines.push((format!("Warmer by its CO2 {warm:+.2} K"), Safe::Plain));
    }
    lines
}

/// The map's liquids panel: every liquid on the body together, then each kind's share of it (`data/fluids.toml`'s
/// names), most first; (kind, m^3) as the server counts them (`atmos::Totals`).
pub fn liquid_lines(l: &[(u8, f64)]) -> Vec<String> {
    let all: f64 = l.iter().map(|x| x.1).sum();
    if !(all > 0.0) {
        return vec!["no liquids".into()];
    }
    let mut l = l.to_vec();
    l.sort_by(|a, b| b.1.total_cmp(&a.1));
    let rows = engine::fluids::FLUIDS.now();
    let head = if all >= 1e6 { format!("All {:.3} km3", all / 1e9) } else { format!("All {all:.0} m3") };
    std::iter::once(head)
        .chain(l.iter().map(|&(k, v)| {
            let mut name = rows.get(k).name.clone();
            if let Some(c) = name.get_mut(..1) {
                c.make_ascii_uppercase();
            }
            format!("{name:<7}{}", share(v / all))
        }))
        .collect()
}

/// How far the wheel zooms on a body of this radius on a screen `h` on its shorter side: from the whole globe to where each block is
/// `sharp::CLOSEST` pixels, 64 times closer at the least.
pub fn most(radius: f64, h: f64) -> f64 {
    (crate::sharp::CLOSEST * radius / fit(h)).max(ZOOM_MAX)
}
const ZOOM_MAX: f64 = 64.0;

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn the_air_panel_lists_terras_gases_most_first_and_luna_has_none() {
        let rows = &*engine::bodies::BODIES;
        let text = |l: Vec<(String, Safe)>| l.into_iter().map(|l| l.0).collect::<Vec<_>>();
        let terra = rows.iter().find(|r| r.name == "Terra").unwrap();
        assert_eq!(text(air_lines(terra.gases.as_ref(), 0.0)), ["Breathable", "Pressure 101 kPa", "N2   78.08 %", "O2   20.95 %", "Ar    0.93 %", "CO2  400.0 ppm"]);
        let mars = rows.iter().find(|r| r.name == "Mars").unwrap();
        assert_eq!(text(air_lines(mars.gases.as_ref(), 0.0))[1..3], ["Pressure 0.61 kPa", "CO2  95.30 %"]);
        assert_eq!(text(air_lines(None, 0.0)), ["no air"]);
        // a planet warmed by its CO2 says so
        assert_eq!(air_lines(terra.gases.as_ref(), 0.25).last().unwrap().0, "Warmer by its CO2 +0.25 K");
    }

    #[test]
    fn the_air_is_rated_by_what_an_ape_breathes() {
        use Safe::*;
        let rows = &*engine::bodies::BODIES;
        let safes = |g: &engine::bodies::Gases| air_lines(Some(g), 0.0).into_iter().map(|l| l.1).collect::<Vec<_>>();
        let terra = rows.iter().find(|r| r.name == "Terra").unwrap().gases.unwrap();
        // verdict, pressure, N2, O2, Ar, CO2
        assert_eq!(safes(&terra), [Fine, Plain, Plain, Fine, Plain, Fine]);
        // Mars: too thin to live in, no oxygen to speak of, its CO2 a hard 0.58 kPa
        let mars = rows.iter().find(|r| r.name == "Mars").unwrap().gases.unwrap();
        // verdict, pressure, CO2, N2, Ar, O2
        assert_eq!(safes(&mars), [Deadly, Deadly, Hard, Plain, Plain, Deadly]);
        // half Terra's oxygen burnt to CO2: short of breath, and the CO2 deadly
        let mut a = engine::atmos::Atmos::new(&terra, 1e8, 19.62);
        a.burn(a.kg0[engine::gas::O2] / 2.0);
        let l = air_lines(Some(&a.gases()), 0.0);
        assert_eq!(l[0], ("Deadly to breathe".to_string(), Deadly));
        assert_eq!((l.iter().find(|l| l.0.starts_with("O2")).unwrap().1, l.iter().find(|l| l.0.starts_with("CO2")).unwrap().1), (Hard, Deadly));
        assert_eq!(air_lines(None, 0.0)[0].1, Deadly);
    }

    #[test]
    fn the_liquids_panel_lists_every_liquid_by_its_share() {
        let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
        assert_eq!(liquid_lines(&[(0, 4.0e9), (lava, 2.0e4)]), ["All 4.000 km3", "Water  100.00 %", "Lava      5.0 ppm"]);
        assert_eq!(liquid_lines(&[(lava, 300.0)]), ["All 300 m3", "Lava   100.00 %"]);
        assert_eq!(liquid_lines(&[]), ["no liquids"]);
    }

    #[test]
    fn the_heights_show_turf_scree_snow_and_crags() {
        let grey = |c: [f32; 3]| c.iter().fold(0.0f32, |a, &v| a.max(v)) - c.iter().fold(255.0f32, |a, &v| a.min(v));
        let (turf, scree, snow, crag) = (alpine_rgb(160.0, 0.5), alpine_rgb(212.0, 0.5), alpine_rgb(280.0, 0.5), alpine_rgb(212.0, 1.6));
        assert!(turf[1] > turf[0] && turf[1] > turf[2], "turf is green: {turf:?}");
        assert!(grey(scree) < 20.0, "scree is grey: {scree:?}");
        assert!(snow.iter().all(|&v| v > 220.0), "snow is white: {snow:?}");
        assert!(grey(crag) < 20.0 && crag[0] < scree[0] - 15.0, "a crag is darker rock: {crag:?}");
    }

    #[test]
    fn a_direction_comes_back_through_its_latitude_and_longitude() {
        let zero = DVec3::new(0.3, 0.9, 0.1);
        for (lat, lon) in [(0.0, 0.0), (12.4, 48.1), (-60.0, -170.0), (89.0, 179.0)] {
            let (a, b) = crate::nav::geo(dir(lat, lon, zero), zero);
            assert!((a - lat).abs() < 1e-9 && (b - lon).abs() < 1e-9, "{lat} {lon}: {a} {b}");
        }
    }

    #[test]
    fn the_globe_projects_and_picks_the_same_point() {
        let zero = DVec3::Y;
        let v = View { cx: 500.0, cy: 400.0, r: 300.0, lat: 30.0, lon: -40.0 };
        // the middle is the view's own place, north up the screen
        let (a, b) = crate::nav::geo(v.pick(500.0, 400.0, zero).unwrap(), zero);
        assert!((a - 30.0).abs() < 1e-9 && (b + 40.0).abs() < 1e-9);
        assert!(crate::nav::geo(v.pick(500.0, 300.0, zero).unwrap(), zero).0 > 30.0, "up the screen is north");
        assert!(crate::nav::geo(v.pick(600.0, 400.0, zero).unwrap(), zero).1 > -40.0, "right is east");
        assert!(v.pick(500.0, 99.0, zero).is_none(), "off the disc");
        for (x, y) in [(510.0, 420.0), (700.0, 250.0), (320.0, 600.0)] {
            let (px, py) = v.project(v.pick(x, y, zero).unwrap(), zero).unwrap();
            assert!((px - x).abs() < 1e-6 && (py - y).abs() < 1e-6);
        }
        assert!(v.project(-dir(30.0, -40.0, zero), zero).is_none(), "the far side is hidden");
    }

    #[test]
    fn a_drag_moves_the_ground_with_the_pointer() {
        let zero = DVec3::Y;
        let mut v = View { cx: 0.0, cy: 0.0, r: 100.0, lat: 0.0, lon: 0.0 };
        let under = v.pick(10.0, 0.0, zero).unwrap();
        v.drag(-10.0, 0.0);
        let (x, _) = v.project(under, zero).unwrap();
        assert!(x.abs() < 0.1, "the place that was under the pointer followed it: {x}");
    }

    #[test]
    fn seeing_marks_a_cap_and_no_more() {
        let zero = DVec3::Y;
        let mut s = Seen::new((256, 128));
        let d = dir(20.0, 10.0, zero);
        assert!(s.mark(d, zero, 10f64.to_radians()));
        assert!(!s.mark(d, zero, 10f64.to_radians()), "nothing new the second time");
        assert!(s.get(texel(20.0, 10.0, s.size)) && s.get(texel(28.0, 10.0, s.size)) && s.get(texel(20.0, 19.0, s.size)));
        assert!(!s.get(texel(32.0, 10.0, s.size)) && !s.get(texel(20.0, 25.0, s.size)) && !s.get(texel(-20.0, 10.0, s.size)));
        // across the date line and over a pole too
        s.mark(dir(85.0, 179.0, zero), zero, 10f64.to_radians());
        assert!(s.get(texel(89.9, 0.0, s.size)) && s.get(texel(82.0, -178.0, s.size)));
        assert_eq!(Seen::from_bytes(s.size, &s.to_bytes()), s);
        assert_eq!(Seen::from_bytes(s.size, &[1, 2, 3]), Seen::new(s.size), "a file of another size reads as nothing seen");
    }

    #[test]
    fn a_rows_span_marks_what_the_texel_by_texel_test_marks() {
        // the slow reference: every texel's middle against the cap
        let zero = DVec3::new(0.2, 0.9, 0.0);
        for (lat, lon, rho) in [(0.0, 0.0, 0.05), (40.0, 170.0, 0.3), (-80.0, -20.0, 0.4), (10.0, 60.0, 1.4), (5.0, 5.0, 3.0)] {
            let (d, mut s) = (dir(lat, lon, zero), Seen::new((128, 64)));
            s.mark(d, zero, rho);
            let mut slow = Seen::new(s.size);
            for k in 0..128 * 64 {
                let (a, b) = texel_geo(k % 128, k / 128, s.size);
                if dir(a, b, zero).dot(d) >= rho.cos() {
                    slow.bits[k / 32] |= 1 << (k % 32);
                }
            }
            let diff: u32 = s.bits.iter().zip(&slow.bits).map(|(a, b)| (a ^ b).count_ones()).sum();
            assert!(diff <= 2, "{lat} {lon} {rho}: {diff} texels differ (the edge's rounding)");
        }
    }

    #[test]
    fn the_buffer_is_laid_out_as_the_shader_reads_it() {
        // every body with a map has a picture, a gas body none; the masks in row order, then the pictures
        let rows = &engine::bodies::BODIES;
        let (slots, len) = layout(rows);
        assert_eq!(slots.len(), rows.len());
        for (r, s) in rows.iter().zip(&slots) {
            assert_eq!(s.is_some(), r.bake.is_some(), "{}", r.name);
        }
        let (t, l) = (slots[0].unwrap(), slots[1].unwrap());
        let masks: usize = slots.iter().flatten().map(|s| s.size.0 * s.size.1 / 32).sum();
        assert_eq!((t.pic, t.size, l.pic, l.size), (32 + masks + crate::sharp::LEN, (1024, 512), 32 + masks + crate::sharp::LEN + 4096 * 2048, (512, 256)), "Terra's and Luna's masks the size they were");
        assert_eq!((t.pic_size, l.pic_size), ((4096, 2048), (2048, 1024)), "the pictures DETAIL times finer");
        assert_eq!((t.mask, l.mask), (HEAD, HEAD + 1024 * 512 / 32), "the masks before every picture");
        assert_eq!(len, HEAD + masks + crate::sharp::LEN, "the buffer begins without a picture");
        let mut at = len;
        for s in slots.iter().flatten() {
            assert_eq!(s.pic, at, "each picture after the last: the buffer grows to it and keeps those before");
            at = s.end();
        }
        // the head carries the slot the shader reads (overlay.wgsl globe_px: words 24, 25, 26 and the mask's width 28)
        let v = View { cx: 1.0, cy: 2.0, r: 3.0, lat: 0.0, lon: 0.0 };
        let h = v.head(DVec3::Y, 3.0, DVec3::X, l, true, 800.0, true, 0.05);
        assert_eq!(h[24..29], [l.pic as u32, 2048, l.mask as u32, h[27], 512]);
        assert_eq!([f32::from_bits(h[20]), f32::from_bits(h[21]), f32::from_bits(h[27])], [1.0, 1.0, 0.05], "air, all, relief");
    }

    #[test]
    fn what_was_seen_comes_back_from_its_file() {
        let f = std::env::temp_dir().join(format!("technoape-seen-{}", std::process::id()));
        let file = Some(f.to_string_lossy().into_owned());
        let rows = &engine::bodies::BODIES;
        let zeros = vec![-DVec3::X; rows.len()];
        let mut s = State::new(rows, zeros.clone(), file.clone());
        s.seen[1].as_mut().unwrap().mark(DVec3::X, -DVec3::X, 0.2);
        s.seen[2].as_mut().unwrap().mark(DVec3::Y, -DVec3::X, 0.2);
        s.dirty.1 = true;
        s.save().unwrap();
        let back = State::new(rows, zeros.clone(), file.clone());
        assert_eq!(back.seen, s.seen);
        assert!(back.seen[1].as_ref().unwrap().bits.iter().any(|b| *b != 0) && back.seen[0].as_ref().unwrap().bits.iter().all(|b| *b == 0));
        // a file from before (Terra's and Luna's masks only) reads as it did, the new bodies unseen
        std::fs::write(&f, [s.seen[0].as_ref().unwrap().to_bytes(), s.seen[1].as_ref().unwrap().to_bytes()].concat()).unwrap();
        let old = State::new(rows, zeros, file);
        assert_eq!(old.seen[..2], s.seen[..2]);
        assert!(old.seen[2].as_ref().unwrap().bits.iter().all(|b| *b == 0));
        let _ = std::fs::remove_file(f);
        // the server's copy (`ToClient::Charts`) adds to what this client saw since, never takes it away
        let mut fresh = State::new(rows, vec![-DVec3::X; rows.len()], None);
        fresh.seen[0].as_mut().unwrap().mark(DVec3::Z, -DVec3::X, 0.2);
        let mine = fresh.seen[0].clone();
        fresh.merge(&s.bytes());
        assert_eq!(fresh.seen[1..], s.seen[1..]);
        assert!(mine.unwrap().bits.iter().zip(&fresh.seen[0].as_ref().unwrap().bits).all(|(a, b)| a & b == *a));
        fresh.merge(&[1, 2, 3]);
        assert_eq!(fresh.seen[1..], s.seen[1..], "bytes of another size add nothing");
    }

    /// A small world of the noise land (no bake) with every row's body, at a time `t`.
    fn world_at(t: f64) -> World {
        let rows = &engine::bodies::BODIES;
        let mut w = World::of(rows, engine::bodies::sizes(rows, 768, 256).into_iter().map(|n| (n, None)).collect(), 1, 0.0, engine::world::GENERATION);
        w.time = t;
        w
    }

    /// The zoom picks the view: from 1 on the globe as before (its radius `fit`), under it the system, and the
    /// focused body's disc there the same size the globe would be, so the zoom runs on without a jump.
    #[test]
    fn the_zoom_maps_to_the_globe_or_the_system() {
        let (h, r) = (1080.0, 3900.0);
        assert!(!system(1.0) && !system(ZOOM_MAX) && system(0.99) && system(1e-6));
        assert!((scale(h, 1.0, r) * r - fit(h)).abs() < 1e-9, "zoom 1: the globe fits as before");
        assert!((scale(h, 0.5, r) * r - fit(h) * 0.5).abs() < 1e-9);
        // the least zoom puts the farthest thing at 45 % of the height from the middle
        let far = 4.6e8;
        assert!((scale(h, least(r, far), r) * far - 0.45 * h).abs() < 1e-6);
        assert_eq!(least(r, r * 0.5), 1.0, "never past the globe");
        // the focused body's dot is the globe's disc at every zoom it is drawn at (globe_ui: view.r = fit(h) * zoom,
        // the dots at view.r over the radius), so the zoom runs on without a jump
        let w = world_at(0.0);
        for zoom in [0.05, 0.5, 0.99] {
            let vr = fit(h) * zoom;
            let d = dots(&w, 0, (0.0, 0.0), (0.0, 0.0), vr / w.bodies[0].radius);
            assert!((d[0].r - vr.max(MIN_PX)).abs() < 1e-9, "{zoom}: {} against {vr}", d[0].r);
            assert!((scale(h, zoom, w.bodies[0].radius) - vr / w.bodies[0].radius).abs() < 1e-12);
        }
    }

    /// Every body of the world's list shows on the system view, the sun last; a far body at least `MIN_PX`, a near
    /// one its real size; the focused body in the middle.
    #[test]
    fn every_body_shows_at_its_least_size() {
        let w = world_at(4321.0);
        let s = 1e-6;
        let d = dots(&w, 0, (0.0, 0.0), (500.0, 400.0), s);
        assert_eq!(d.len(), w.bodies.len() + 1, "every body and the sun");
        assert_eq!(w.bodies.len(), engine::bodies::BODIES.len());
        assert!(d.iter().all(|d| d.x.is_finite() && d.y.is_finite() && d.r >= MIN_PX));
        assert_eq!((d[0].x, d[0].y), (500.0, 400.0));
        // the sun is a far body's size from its real radius, Terra a dot at this scale
        assert_eq!(d[0].r, MIN_PX);
        assert!((d[w.bodies.len()].r - (w.sky.sun_radius * s).max(MIN_PX)).abs() < 1e-9);
        // close in, a body is its real size
        let near = dots(&w, 1, (0.0, 0.0), (0.0, 0.0), 1.0);
        assert!((near[1].r - w.bodies[1].radius).abs() < 1e-9);
        // the whole system fits at the least zoom
        let s = scale(1080.0, least(w.bodies[0].radius, extent(&w, 0)), w.bodies[0].radius);
        for look in [(0.0, 0.0), (1.0, 0.7)] {
            assert!(dots(&w, 0, look, (0.0, 0.0), s).iter().all(|d| d.x.abs() <= 0.45 * 1080.0 + 1e-6 && d.y.abs() <= 0.45 * 1080.0 + 1e-6));
        }
    }

    /// The system turned by a drag (bug 2026-12-25_23-12-55): tipped right over Terra's way round the sun is a line and what is
    /// nearer the viewer than the focused body lies before it; a turn keeps every distance; it tips no further than edge-on.
    #[test]
    fn the_system_turns_with_a_drag() {
        let o = DVec3::new(3.0, -4.0, 12.0);
        assert_eq!(seen_from(o, (0.0, 0.0)), o, "from straight above, as before");
        let look = turned((0.0, 0.0), 200.0, -5000.0);
        assert_eq!(look.1, std::f64::consts::FRAC_PI_2);
        assert_eq!(turned(look, 0.0, 9000.0).1, 0.0);
        assert!((seen_from(o, (look.0, 0.4)).length() - 13.0).abs() < 1e-9);
        let near = seen_from(DVec3::new(0.0, -1.0, 0.0), look);
        assert!(near.z > 0.0 && near.x > 0.0 && near.y.abs() < 1e-9, "what is near goes with the pointer: {near}");
        assert!(seen_from(DVec3::Z, look).y > 0.999, "its north is up");
    }

    /// A click picks the dot under it, a small moon over its planet on itself, nothing off every dot.
    #[test]
    fn a_click_picks_the_body_under_it() {
        let d = [Dot { x: 100.0, y: 100.0, r: 40.0, z: 0.0 }, Dot { x: 130.0, y: 100.0, r: 4.0, z: 0.0 }, Dot { x: 400.0, y: 300.0, r: 4.0, z: 0.0 }];
        assert_eq!(pick(&d, 131.0, 101.0), Some(1), "the moon on itself");
        assert_eq!(pick(&d, 90.0, 95.0), Some(0));
        assert_eq!(pick(&d, 405.0, 305.0), Some(2), "a far dot a little off its edge");
        assert_eq!(pick(&d, 250.0, 250.0), None);
        let names: Vec<String> = ["Terra", "Luna", "Mars"].map(String::from).to_vec();
        let width = |s: &str| 6.0 * s.len() as f64;
        assert_eq!(labels(&d, &names, width), [Some("Terra, Luna".to_string()), None, Some("Mars".to_string())], "a moon on its planet named with it");
        // a dot clear of another's disc but under its label is named with it; one past the label has its own
        let row = [Dot { x: 100.0, y: 100.0, r: 4.0, z: 0.0 }, Dot { x: 130.0, y: 102.0, r: 4.0, z: 0.0 }, Dot { x: 200.0, y: 100.0, r: 4.0, z: 0.0 }];
        assert_eq!(labels(&row, &names, width), [Some("Terra, Luna".to_string()), None, Some("Mars".to_string())]);
        let many: Vec<Dot> = (0..6).map(|k| Dot { x: 100.0 + 5.0 * k as f64, y: 100.0, r: 4.0, z: 0.0 }).collect();
        let six = ["Jupiter", "Io", "Europa", "Ganymede", "Callisto", "Amalthea"].map(String::from);
        assert_eq!(labels(&many, &six, width)[0].as_deref(), Some("Jupiter +5"));
    }

    /// Every body has a button, one click from the page: a moon under its planet, whatever the rows' order.
    #[test]
    fn every_body_has_a_button_under_its_parent() {
        let w = world_at(0.0);
        let o = order(&w.bodies.iter().map(|b| (b.parent, b.orbit)).collect::<Vec<_>>());
        let mut bodies: Vec<usize> = o.iter().map(|b| b.0).collect();
        let at = |n: &str| w.find(n).unwrap();
        let planets: Vec<usize> = o.iter().filter(|b| b.1 == 0).map(|b| b.0).collect();
        assert_eq!(planets, ["Mercury", "Venus", "Terra", "Mars", "Ceres", "Jupiter", "Saturn", "Uranus", "Neptune", "Pluto"].map(at), "from the sun outwards");
        for (k, &(b, depth)) in o.iter().enumerate().filter(|(_, b)| b.1 > 0) {
            assert_eq!(depth, 1);
            assert_eq!(o[..k].iter().rev().find(|p| p.1 == 0).unwrap().0, w.bodies[b].parent, "{} is under its planet", w.bodies[b].name);
        }
        let i = bodies.iter().position(|b| *b == at("Jupiter")).unwrap();
        assert_eq!(bodies[i..i + 6], ["Jupiter", "Amalthea", "Io", "Europa", "Ganymede", "Callisto"].map(at), "the nearest moon first");
        bodies.sort();
        assert_eq!(bodies, (0..w.bodies.len()).collect::<Vec<_>>(), "each once");
        // a moon's moon under the moon
        let i = engine::world::INERTIAL;
        assert_eq!(order(&[(i, 2.0), (i, 9.0), (0, 1.0), (1, 1.0), (3, 1.0)]), [(0, 0), (2, 1), (1, 0), (3, 1), (4, 2)]);
    }

    /// The list opens on the planet looked at alone, from the planet and from its moons, and keeps what it is told to.
    #[test]
    fn the_list_opens_one_planet_at_a_time() {
        let w = world_at(0.0);
        let parents: Vec<usize> = w.bodies.iter().map(|b| b.parent).collect();
        let at = |n: &str| w.find(n).unwrap();
        let rows = |focus: &str, keep: &[usize]| listed(&parents, at(focus), keep).iter().enumerate().filter(|k| *k.1).map(|k| k.0).collect::<Vec<_>>();
        assert_eq!(rows("Terra", &[]).len(), 11, "ten that circle the sun, and Luna");
        assert_eq!(rows("Jupiter", &[]), rows("Io", &[]));
        assert!(rows("Io", &[]).contains(&at("Europa")) && !rows("Io", &[]).contains(&at("Titan")));
        assert!(rows("Io", &[at("Titan")]).contains(&at("Titan")));
    }

    /// Every player shows on the body they are on, however far from you (the far side of Terra, Luna); you as
    /// "you"; one who left is gone with the next list; a crowd is counted.
    #[test]
    fn every_player_is_on_the_map() {
        let w = world_at(0.0);
        let player = |id: u32, name: &str, pos: DVec3| engine::net::Player { id, name: name.into(), pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand: 0, wear: [0; 5], off: 0 };
        let (t, l) = (&w.bodies[0], &w.bodies[1]);
        let list = vec![
            player(1, "ape", t.centre + DVec3::X * (t.radius + 2.0)),
            player(2, "far", t.centre - DVec3::X * (t.radius + 2.0)),
            player(3, "moon", l.centre + DVec3::Z * (l.radius + 2.0)),
        ];
        let on = players_on(&w, &list, 1);
        assert_eq!(on[0], ["you", "far"], "the far side of Terra too");
        assert_eq!(on[1], ["moon"], "and Luna");
        assert!(on[2..].iter().all(Vec::is_empty));
        let on = players_on(&w, &list[..2], 1);
        assert!(on[1].is_empty(), "who left is gone");
        assert_eq!(crowd(&on[0]).as_deref(), Some("you, far"));
        assert_eq!(crowd(&["a", "b", "c", "d"].map(String::from)).as_deref(), Some("4 players"));
        assert_eq!(crowd(&[]), None);
    }

    /// Each body's orbit line, as drawn, runs through the body and follows its path within a pixel over a screen's
    /// width round it, at a zoom its disc shows at (20 px in radius, and at 1 px); and it closes.
    #[test]
    fn an_orbit_runs_through_the_body() {
        let w = world_at(1000.0 + 0.37 * 3.1e5);
        for i in 0..w.bodies.len() {
            let b = &w.bodies[i];
            let rel = |t: f64| w.pose(i, t).centre - if b.parent == engine::world::INERTIAL { w.sky.sun(t) } else { w.pose(b.parent, t).centre };
            let line = orbit(&w, i, ORBIT_POINTS);
            let off = |q: DVec3| {
                line.windows(2)
                    .map(|s| {
                        let (a, c) = (s[0], s[1]);
                        let u = ((q - a).dot(c - a) / (c - a).length_squared().max(1e-30)).clamp(0.0, 1.0);
                        (a + (c - a) * u - q).length()
                    })
                    .fold(f64::MAX, f64::min)
            };
            let r = rel(w.time).length();
            for disc in [20.0, 1.0] {
                // pixels a metre with the body's disc `disc` pixels in radius; the path 2000 px either side of it
                let s = disc / b.radius;
                let span = (2000.0 / s / (2.0 * PI * r)).min(0.5);
                for k in -20..=20 {
                    let t = w.time + b.period * span * k as f64 / 20.0;
                    let px = off(rel(t)) * s;
                    assert!(px < 1.0, "{} (disc {disc} px): {px} px off its line at {k}/20 of {span} of a period", b.name);
                }
            }
            assert!((line[0] - line[line.len() - 1]).length() < r * 1e-6, "{}: open", b.name);
        }
    }

    /// Segments are clipped to the screen: one across it with both ends off it is kept, one beside it is not.
    #[test]
    fn a_segment_across_the_screen_is_drawn() {
        let box_ = (800.0, 600.0);
        let (a, b) = clip((-100.0, 300.0), (900.0, 300.0), box_).expect("across the screen");
        assert!((a.0 - 0.0).abs() < 1e-9 && (b.0 - 800.0).abs() < 1e-9 && a.1 == 300.0);
        assert_eq!(clip((-100.0, -10.0), (900.0, -5.0), box_), None, "over the top");
        assert_eq!(clip((10.0, 10.0), (20.0, 20.0), box_), Some(((10.0, 10.0), (20.0, 20.0))), "inside it whole");
        assert_eq!(clip((-50.0, 700.0), (700.0, -50.0), box_).map(|s| s.0 .0.round()), Some(50.0), "a diagonal through a corner's side");
    }

    /// In the system view a click on the focused body's disc, once it is large, is the globe's (a waypoint), not a
    /// focus that would turn it back; a small one, or another body, is focused.
    #[test]
    fn a_click_on_the_large_focused_disc_is_the_globes() {
        let d = [Dot { x: 500.0, y: 400.0, r: 420.0, z: 0.0 }, Dot { x: 960.0, y: 400.0, r: 6.0, z: 0.0 }];
        assert_eq!(system_click(&d, 0, 300.0, 300.0, 40.0), SystemClick::Globe);
        assert_eq!(system_click(&d, 0, 961.0, 401.0, 40.0), SystemClick::Focus(1), "a moon over it is itself");
        assert_eq!(system_click(&d, 1, 300.0, 300.0, 40.0), SystemClick::Focus(0));
        let small = [Dot { r: 20.0, ..d[0] }, d[1]];
        assert_eq!(system_click(&small, 0, 505.0, 405.0, 40.0), SystemClick::Focus(0));
        assert_eq!(system_click(&d, 0, 10.0, 10.0, 40.0), SystemClick::Nothing);
        let (globe, moon) = (Dot { x: 500.0, y: 400.0, r: 200.0, z: 0.0 }, Dot { x: 560.0, y: 400.0, r: 5.0, z: -9.0 });
        assert_eq!(system_click(&[globe, moon], 0, 560.0, 400.0, 40.0), SystemClick::Globe, "a moon behind it is not clicked through it");
        assert_eq!(system_click(&[globe, Dot { z: 9.0, ..moon }], 0, 560.0, 400.0, 40.0), SystemClick::Focus(1), "one before it is");
    }

    /// ADR 0351, the review: a scar that comes while body b's picture is on a worker (the scars sent on joining, as
    /// the first pictures are made) is drawn: the picture that comes, made without it, leaves b to be made again.
    #[test]
    fn a_scar_that_comes_while_the_picture_is_made_is_drawn_after() {
        let b = 0;
        let mut g = level(b, 100, 0.1);
        assert!(!g.stale(b, 0.0), "drawn as shown");
        g.busy[b] = true;
        g.set_scars(b, vec![engine::impact::scar(DVec3::Y, 30.0)], Vec::new(), 40.0);
        assert!(!g.stale(b, 0.0), "not asked again while one is on a worker");
        // the picture begun before the scar comes in
        let map = std::sync::Arc::new(Map::empty());
        g.pictures.0.send(Made { b, mode: Mode::Terrain, stamp: 0.0, pic: (g.bare[b].clone(), 0.1), range: (0.0, 1.0), vents: Vec::new(), map }).unwrap();
        assert!(g.take().is_some());
        assert!(g.stale(b, 0.0), "made again, with the scar");
    }

    /// The minimap's picture is made again in play when the map was left in another mode, or a scar came; the scars'
    /// not again at once.
    #[test]
    fn the_minimaps_picture_is_made_again_in_play() {
        let b = 1;
        let mut g = level(b, 100, 0.1);
        g.maps[b] = Some(std::sync::Arc::new(Map { version: engine::bake::VERSION, n: 64, m: 8, h: vec![50.0; 6 * 64], biome: vec![4; 6 * 64], ..Map::empty() }));
        g.back_to_terrain(b);
        assert!(!g.busy[b], "nothing to make");
        g.set_scars(b, vec![engine::impact::scar(DVec3::Y, 30.0)], Vec::new(), 40.0);
        g.back_to_terrain(b);
        assert!(g.busy[b] && !g.scars_new[b], "with the scar");
        g.busy[b] = false;
        g.set_scars(b, Vec::new(), Vec::new(), 40.0);
        g.back_to_terrain(b);
        assert!(!g.busy[b], "a melt that tells of itself every second waits its turn");
        g.drawn[b].0 = Mode::Heat;
        g.back_to_terrain(b);
        assert!(g.busy[b], "another mode's never waits");
    }

    /// A State with body b's picture of one height everywhere (`height`, 1..=255) and `relief`.
    fn level(b: usize, height: u8, relief: f64) -> State {
        let rows = &engine::bodies::BODIES;
        let mut g = State::new(rows, vec![-DVec3::X; rows.len()], None);
        let size = g.slots[b].unwrap().pic_size;
        (g.bare[b], g.relief[b], g.got[b]) = (vec![(height as u32) << 24; size.0 * size.1], relief, true);
        g
    }

    /// A mark is drawn on the raised ground (`State::at`); a click at the pixel it is drawn at picks the place it
    /// marks (`State::pick`, the shader's march), near the limb too, where the unit sphere's pick is far off.
    #[test]
    fn a_click_on_a_mark_at_the_limb_picks_its_place() {
        let g = level(0, 1, 0.06);
        let zero = g.zeros[0];
        let v = View { cx: 960.0, cy: 540.0, r: 432.0 * 4.0, lat: 10.0, lon: 20.0 };
        let [e, _, f] = v.axes(zero);
        for tilt in [0.2f64, 0.5, 1.2, 1.45] {
            // a place `tilt` radians from the middle towards the east limb
            let d = (f * tilt.cos() + e * tilt.sin()).normalize();
            let (x, y) = g.at(0, &v, d).unwrap();
            let picked = g.pick(0, &v, x, y).expect("on the globe");
            let px = (picked - d).length() * v.r;
            assert!(px < 2.0, "tilt {tilt}: the pick is {px} px from the mark");
            // the unit sphere's pick misses it by more than a mark's 12 px hit radius near the limb
            if tilt > 1.0 {
                let flat = v.pick(x, y, zero).unwrap();
                let (fx, fy) = v.project_at(flat, zero, g.lift(0, flat)).unwrap();
                assert!((fx - x).hypot(fy - y) > 12.0, "tilt {tilt}: the old pick would have found it");
            }
        }
        // a ridge one texel wide (east to west) near the limb is met wherever the ray crosses it, not stepped over
        let mut g = level(0, 1, 0.06);
        let size = g.slots[0].unwrap().pic_size;
        let (lat, lon) = crate::nav::geo((f * 1.4f64.cos() + e * 1.4f64.sin()).normalize(), zero);
        let ridge = texel(lat, lon, size);
        for k in [ridge - size.0, ridge, ridge + size.0] {
            g.bare[0][k] = 255 << 24;
        }
        let (rlat, rlon) = texel_geo(ridge % size.0, ridge / size.0, size);
        let dl = 360.0 / size.0 as f64;
        for u in -4..=4 {
            // a point inside the ridge, high on it, across its width
            let d = dir(rlat, rlon + dl * 0.1 * u as f64, zero);
            let (x, y) = v.project_at(d, zero, 0.99).unwrap();
            let hit = g.pick(0, &v, x, y).unwrap();
            let (a, b) = crate::nav::geo(hit, zero);
            assert_eq!(texel(a, b, size), ridge, "{u}: the ray stepped over the ridge");
        }
        assert!(march_steps(0.44, 1024) >= 143 && march_steps(0.0, 1024) == 8);
    }

    /// Report 2026-12-23 ("the way the map shows edited blocks is very ugly"): edits are part of the picture, a texel at
    /// a time in the ground's own grid and light. One lone block leaves no dot, a dug patch tints its texel, a wide
    /// pit is all in its colour, the heights stay, and put back it is the ground again.
    #[test]
    fn edits_are_mixed_into_the_pictures_own_texels() {
        let rows = &engine::bodies::BODIES;
        let mut g = State::new(rows, vec![-DVec3::X; rows.len()], None);
        let size = g.slots[0].unwrap().pic_size;
        let green = pack([60.0, 140.0, 50.0], 77);
        // a world whose texels at the equator are 10 m wide: 100 columns
        let map = std::sync::Arc::new(Map { n: (size.0 * 10 / 4) as i32, ..Map::empty() });
        g.pictures.0.send(Made { b: 0, mode: Mode::Terrain, stamp: 0.0, pic: (vec![green; size.0 * size.1], 0.0), range: (0.0, 1.0), vents: Vec::new(), map }).unwrap();
        assert_eq!(g.take(), Some(0));
        let k = size.1 / 2 * size.0 + 5;
        let (lat, lon) = texel_geo(5, size.1 / 2, size);
        let t = Top { block: engine::blocks::BLOCKS.id("stone"), z: 1, dz: 0, dir: dir(lat, lon, g.zeros[0]) };
        let dig = |g: &mut State, upto: i32, to: Option<Top>| {
            for j in 0..upto {
                g.set_top((0, 0, 0, j), to);
            }
            let got = g.stained();
            assert!(got.iter().all(|&(b, at, _)| (b, at) == (0, k)), "only its own texel: {got:?}");
            got[0].2
        };
        assert_eq!(dig(&mut g, 1, Some(t)), green, "a lone block is no dot on the map");
        let some = dig(&mut g, 20, Some(t));
        let all = dig(&mut g, 100, Some(t));
        let [stone, mid, ground] = [all, some, green].map(|c| (c >> 8 & 0xff) as i32);
        assert_eq!(all & 0xff_ffff, pack(top_colour(&t).map(|v| (v * 255.0).floor()), 1) & 0xff_ffff, "a wide pit is all its colour");
        assert!((mid - (stone + ground) / 2).abs() <= 1, "a fifth dug is half way: {stone} {mid} {ground}");
        assert_eq!((some >> 24, all >> 24), (77, 77), "the ground's height stays");
        // the whole picture as it goes to the GPU has it, the kept one does not
        // (in parts, the second one with the edit)
        assert!(!g.ready(0, Mode::Terrain));
        g.shown(k, |b, from, p| assert!((b, from, p.len()) == (0, 0, k) && p.iter().all(|&t| t == green)));
        assert!(!g.ready(0, Mode::Terrain));
        g.shown(usize::MAX, |b, from, p| assert_eq!((b, from, p[0], p[1], p.len()), (0, k, all, green, size.0 * size.1 - k)));
        assert!(g.ready(0, Mode::Terrain) && !g.ready(0, Mode::Heat));
        g.shown(1, |_, _, _| panic!("nothing is left to go"));
        assert_eq!(g.bare[0][k], green);
        // another mode's picture is left alone, and nothing is told twice
        assert!(g.stained().is_empty());
        g.drawn[0].0 = Mode::Heat;
        g.uploads.insert(0, (0, false));
        g.shown(usize::MAX, |_, _, p| assert_eq!(p[k], green));
        g.drawn[0].0 = Mode::Terrain;
        assert_eq!(dig(&mut g, 100, None), green, "put back, it is the ground again");
        assert!(g.marks.is_empty() && g.stained().is_empty());
    }

    /// An edit on a body not in on this client is kept and shown once the body loads.
    #[test]
    fn an_edit_on_a_body_not_loaded_shows_when_it_is() {
        let rows = &engine::bodies::BODIES;
        let sources = engine::bodies::sizes(rows, 768, 256).into_iter().enumerate().map(|(i, n)| (n, if i == 2 { engine::world::Source::Later(7) } else { engine::world::Source::Now(None) })).collect();
        let mut w = World::of_sources(rows, sources, 1, 0.0, engine::world::GENERATION);
        assert!(!w.loaded(2), "Mars is out");
        let mut g = State::new(rows, vec![-DVec3::X; rows.len()], None);
        // the layer over the generated ground as `top` reckons it (the stub's own heights)
        let at = w.air_over_ground(2, w.bodies[2].spawn_point().normalize());
        let z = (w.bodies[2].layer_of(w.column_height(at)) - 0.5).floor() as i32 + 1;
        let ground = Block { pos: glam::IVec3::new(at.pos.x, at.pos.y, z), ..at };
        for k in 0..3 {
            let b = Block { pos: ground.pos + glam::IVec3::Z * k, ..ground };
            w.set_block(b, engine::blocks::BLOCKS.id("stone"));
            g.touch(b);
            // (its foot put off already when the rest is built, just before the load)
            if k == 0 {
                g.refresh(&w, 64);
                assert_eq!(g.edited(), 0, "nothing to work it out against yet");
            }
        }
        w.lazy[2].as_mut().unwrap().loaded = true;
        g.refresh(&w, 64);
        assert_eq!(g.top_of((2, ground.face, ground.pos.x, ground.pos.y)).map(|t| t.dz), Some(3), "the tower, once Mars is in");
    }

    /// What a column shows of itself as a block of the map: what was built on it, the floor of a hole, under a felled tree the
    /// ground, over a tunnel nothing new; and what was undone is generation's again.
    #[test]
    fn a_columns_block_on_the_map_is_its_highest() {
        let mut w = World::baked(1536, engine::bodies::moon_columns(1536), 7);
        let mut g = State::new(&engine::bodies::BODIES, vec![-DVec3::X; w.bodies.len()], None);
        let spawn = w.air_over_ground(0, w.bodies[0].spawn_point().normalize());
        let (x, y) = (spawn.pos.x.div_euclid(32), spawn.pos.y.div_euclid(32));
        let roofs = w.bodies[0].roofs(spawn.face, x, y);
        // every column of the spawn's chunk by its highest block: (its cell, what it is)
        let tops: Vec<(Block, u16)> = (0..32 * 32)
            .map(|k| {
                let (u, v) = (k % 32, k / 32);
                let at = (u + 1 + (v + 1) * 34) as usize;
                (Block { pos: glam::IVec3::new(x * 32 + u, y * 32 + v, roofs.z[at]), ..spawn }, roofs.block[at])
            })
            .collect();
        let col = |b: Block| (b.body, b.face, b.pos.x, b.pos.y);
        let up = |b: Block, k: i32| Block { pos: b.pos + glam::IVec3::Z * k, ..b };
        let floor = |w: &World, b: Block| (w.bodies[0].layer_of(w.column_height(b)) - 0.5).floor() as i32;
        let (torch, air) = (engine::blocks::BLOCKS.id("torch"), engine::blocks::AIR);
        let set = |g: &mut State, w: &mut World, b: Block, m: u16| {
            w.set_block(b, m);
            g.touch(b);
            g.refresh(w, 64);
            g.cuts.get(&col(b)).copied()
        };
        let bare = tops.iter().find(|t| t.0.pos.z == floor(&w, t.0)).expect("open ground").0;
        assert_eq!(set(&mut g, &mut w, up(bare, 1), torch), Some((bare.pos.z + 1, torch)), "a torch too");
        assert_eq!(set(&mut g, &mut w, up(bare, 1), air), None, "taken away again");
        assert_eq!(set(&mut g, &mut w, up(bare, -3), air), None, "a tunnel under it shows nothing");
        let hole = set(&mut g, &mut w, bare, air).expect("a hole");
        assert_eq!(hole, (bare.pos.z - 1, w.block(up(bare, -1))));
        let tree = tops.iter().find(|t| t.0.pos.z > floor(&w, t.0)).expect("a plant").0;
        let ground = floor(&w, tree);
        for z in ground + 1..=tree.pos.z {
            set(&mut g, &mut w, Block { pos: tree.pos.with_z(z), ..tree }, air);
        }
        let under = Block { pos: tree.pos.with_z(ground), ..tree };
        assert_eq!(g.cuts.get(&col(tree)), Some(&(ground, w.block(under))), "the ground under a felled tree");
        // in a cave's open mouth the highest is its floor: dug deeper, and floored over
        let body = w.bodies[0].clone();
        let mouth = |c: &engine::world::Cave| {
            let b = Block { body: 0, face: c.face, pos: glam::IVec3::new(c.at.x as i32, c.at.y as i32, 0) };
            let r = body.roofs(b.face, b.pos.x >> 5, b.pos.y >> 5);
            let z = r.z[((b.pos.x & 31) + 1 + ((b.pos.y & 31) + 1) * 34) as usize];
            (z < floor(&w, b)).then_some(Block { pos: b.pos.with_z(z), ..b })
        };
        let cave = body.caves.iter().find_map(mouth).expect("a cave's mouth");
        assert_eq!(set(&mut g, &mut w, up(cave, 1), torch), Some((cave.pos.z + 1, torch)), "on a cave's floor");
        assert_eq!(set(&mut g, &mut w, up(cave, 1), air), None);
        assert_eq!(set(&mut g, &mut w, cave, air).map(|c| c.0), Some(cave.pos.z - 1), "dug deeper");
    }

    /// What building and digging changed shows on the map: a tower and a pit near the spawn are touched, worked
    /// out and read as their top blocks, over and under the ground; undone, they are gone from it.
    #[test]
    fn a_build_and_a_dig_show_on_the_map() {
        let mut w = world_at(0.0);
        let mut g = State::new(&engine::bodies::BODIES, vec![-DVec3::X; w.bodies.len()], None);
        let ground = w.air_over_ground(0, w.bodies[0].spawn_point().normalize());
        let col = |b: Block| (b.body, b.face, b.pos.x, b.pos.y);
        let stone = engine::blocks::BLOCKS.id("stone");
        // a tower five high, and two columns over a pit three deep
        let tower = ground;
        for k in 0..5 {
            let b = Block { pos: tower.pos + glam::IVec3::Z * k, ..tower };
            w.set_block(b, stone);
            g.touch(b);
        }
        let pit = Block { pos: ground.pos + glam::IVec3::X * 2, ..ground };
        let pit = w.air_over_ground(0, w.bodies[0].dir(pit.face as usize, pit.pos.x as f64 + 0.5, pit.pos.y as f64 + 0.5));
        for k in 1..=3 {
            let b = Block { pos: pit.pos - glam::IVec3::Z * k, ..pit };
            w.set_block(b, engine::blocks::AIR);
            g.touch(b);
        }
        g.refresh(&w, 1);
        assert_eq!(g.touched.len(), 1, "one column a call of one: the budget holds");
        g.refresh(&w, 64);
        let t = *g.top_of(col(tower)).unwrap();
        assert_eq!((t.block, t.dz), (stone, 5), "the tower's top, five over the ground");
        let p = *g.top_of(col(pit)).unwrap();
        assert_eq!(p.dz, -3, "the pit's floor, three under");
        assert!(top_colour(&t).iter().sum::<f32>() > top_colour(&Top { dz: 0, ..t }).iter().sum::<f32>(), "a tower brighter");
        // an untouched column is not on it; a column put back is gone from it
        assert_eq!(g.edited(), 2);
        for k in 0..5 {
            let b = Block { pos: tower.pos + glam::IVec3::Z * k, ..tower };
            w.put_edit(b, None);
            g.touch(b);
        }
        g.refresh(&w, 64);
        assert!(g.top_of(col(tower)).is_none(), "{:?}", g.top_of(col(tower)));
    }

    #[test]
    fn the_horizon_grows_with_height() {
        let r = 3900.0;
        assert!((horizon(r, 2.0) * r - 125.0).abs() < 5.0, "{}", horizon(r, 2.0) * r);
        assert!(horizon(r, 100.0) > horizon(r, 10.0));
        assert!(horizon(r, 1e7) > 1.5 && horizon(r, 1e7) < FRAC_PI_2);
    }

    /// ADR 0351: a scar shows on the globe, its bowl lower than the land round it and, dry under the sea's level,
    /// bare rock, not sea.
    #[test]
    fn a_scar_shows_on_the_globe_as_a_dry_bowl() {
        let m = 8;
        let map = Map { version: engine::bake::VERSION, n: 64, m, h: vec![50.0; 6 * 64], biome: vec![4; 6 * 64], ..Map::empty() };
        let size = (64, 32);
        let scars = Scars { list: vec![engine::impact::scar(DVec3::Y, 30.0)], radius: 40.0, ..Default::default() };
        let scars = Scars { list: vec![engine::world::Scar { depth: 100.0, ..scars.list[0] }], ..scars };
        let (img, _) = picture(&map, DVec3::Y, size, 10.0, Mode::Terrain, None, None, &scars);
        let (mid, far) = (img[texel(0.0, 0.0, size)], img[texel(0.0, 90.0, size)]);
        assert!(mid >> 24 < far >> 24, "the bowl lower: {} against {}", mid >> 24, far >> 24);
        let (r, b) = (mid & 0xff, (mid >> 16) & 0xff);
        assert!(r > b, "bare rock, not sea: {mid:08x}");
    }

    /// A world an impact melted glows on the globe, its sea gone, and is dark when it has cooled.
    #[test]
    fn a_molten_world_glows_on_the_globe() {
        let map = Map { version: engine::bake::VERSION, n: 64, m: 8, h: vec![-100.0; 6 * 64], biome: vec![13; 6 * 64], ..Map::empty() };
        let size = (64, 32);
        let whole = engine::world::Melt::sheet(DVec3::Y, 200.0, 0.0);
        let rgb = |melts| {
            let v = picture(&map, DVec3::Y, size, 10.0, Mode::Terrain, None, None, &Scars { melts, radius: 40.0, ..Default::default() }).0[texel(0.0, 180.0, size)];
            [v & 255, v >> 8 & 255, v >> 16 & 255]
        };
        let (sea, hot, cold) = (rgb(vec![]), rgb(vec![whole]), rgb(vec![engine::world::Melt { stage: engine::world::STEPS - 5, ..whole }]));
        assert!(sea[2] > sea[0] && hot[0] > 2 * hot[2] && cold[0] < 80, "{sea:?} {hot:?} {cold:?}");
        assert_eq!(rgb(vec![engine::world::Melt { stage: engine::world::STEPS, ..whole }]), sea, "its sea is back");
    }

    /// Luna's heat map read -180 C over her magma (bugs/2026-12-11_23-28-06): melted ground is at its own heat until it is cold.
    #[test]
    fn melted_ground_is_hot_on_an_airless_heat_map() {
        let luna = Map { version: engine::bake::luna::VERSION, n: 64, m: 8, h: vec![0.0; 6 * 64], biome: vec![engine::bake::luna::HIGHLAND; 6 * 64], ..Map::empty() };
        let size = (64, 32);
        let dust = engine::world::Dust { to_sun: -DVec3::Y, sign: 1.0, s: 1361.0, cycle: None };
        let whole = engine::world::Melt::sheet(DVec3::Y, 200.0, 0.0);
        let at = |melts| picture(&luna, DVec3::Y, size, 10.0, Mode::Heat, None, Some(&dust), &Scars { melts, radius: 40.0, ..Default::default() }).0[texel(0.0, 0.0, size)] & 0xff_ffff;
        let night = at(vec![]);
        for (step, s) in [(0, 0), (engine::world::STEPS / 2, 1)] {
            assert_eq!(at(vec![engine::world::Melt { stage: step, ..whole }]), pack(MELT_HEAT[s].1, 1) & 0xff_ffff);
        }
        assert_eq!(at(vec![engine::world::Melt { stage: engine::world::STEPS, ..whole }]), night, "cold again");
    }

    #[test]
    fn the_picture_shows_land_and_sea_where_the_map_has_them() {
        // a tiny map: one face's cells over the sea, the rest under it
        let m = 8;
        let mut map = Map { version: engine::bake::VERSION, n: 64, m, h: vec![-100.0; 6 * 64], biome: vec![13; 6 * 64], ..Map::empty() };
        // face 2 is +y, where zero's meridian runs: land there
        for c in 2 * 64..3 * 64 {
            (map.h[c], map.biome[c]) = (50.0, 4);
        }
        let size = (64, 32);
        let (img, relief) = image(&map, DVec3::Y, size, 10.0);
        let rgb = |lat, lon| {
            let v = img[texel(lat, lon, size)];
            [v & 255, v >> 8 & 255, v >> 16 & 255]
        };
        let (land, sea) = (rgb(0.0, 0.0), rgb(0.0, 180.0));
        assert!(land[1] > land[2], "grassland is green: {land:?}");
        assert!(sea[2] > sea[0] && sea[2] > sea[1], "the deep sea is blue: {sea:?}");
        // the relief: the land stands out of a level sea by its height over the radius (40 m), none deeper for the sea
        let at = |lat, lon| lift(img[texel(lat, lon, size)], relief);
        assert!((relief - RELIEF * 50.0 / (64.0 * 2.0 / PI)).abs() < 1e-9, "{relief}");
        assert_eq!(image(&map, DVec3::Y, size, 0.01).1, 0.01, "the cap holds it");
        assert!((at(0.0, 0.0) - 1.0).abs() < 1e-9 && (at(0.0, 180.0) - (1.0 - relief)).abs() < 1e-9, "land high, sea level");
        assert!(img.iter().all(|t| t >> 24 >= 1), "every texel has its height (0 is no picture)");
        assert_eq!(img.len(), size.0 * size.1);
    }

    /// An icy moon's map (`bake::icy`) is drawn in its own colours: dark plains, bright ice, each kind its own.
    #[test]
    fn an_icy_map_has_its_own_colours() {
        use engine::bake::icy;
        let m = 8;
        let colour = |kind: u8| {
            let map = Map { version: icy::VERSION, n: 64, m, h: vec![0.0; 6 * 64], biome: vec![kind; 6 * 64], ..Map::empty() };
            let v = image(&map, DVec3::Y, (16, 8), 0.025).0[texel(0.0, 0.0, (16, 8))];
            [v & 255, v >> 8 & 255, v >> 16 & 255]
        };
        let sum = |c: [u32; 3]| c.iter().sum::<u32>();
        assert!(sum(colour(icy::PLAIN)) * 2 < sum(colour(icy::FRESH)), "dark plains, bright ice");
        let all: std::collections::HashSet<[u32; 3]> = (icy::PLAIN..=icy::FROST).map(colour).collect();
        assert_eq!(all.len(), icy::KINDS.len(), "every kind its own colour");
    }

    /// A Mars map (`bake::mars`) is drawn in Mars's colours, not taken for Luna's: its dust plains and highlands
    /// red, its polar ice white, every kind its own colour.
    #[test]
    fn a_mars_map_has_mars_colours() {
        use engine::bake::mars;
        let m = 8;
        let colour = |kind: u8| {
            let map = Map { version: mars::VERSION, n: 64, m, h: vec![0.0; 6 * 64], biome: vec![kind; 6 * 64], ..Map::empty() };
            let v = image(&map, DVec3::Y, (16, 8), 0.025).0[texel(0.0, 0.0, (16, 8))];
            [v & 255, v >> 8 & 255, v >> 16 & 255]
        };
        for k in [mars::HIGHLAND, mars::PLAIN] {
            let c = colour(k);
            assert!(c[0] > c[1] && c[1] >= c[2] && c[0] > c[2] + 25, "{}: red-brown, {c:?}", mars::KINDS[(k - mars::HIGHLAND) as usize]);
        }
        // the young lava and the shields dark (their basalt sand), under half the dust's brightness
        let sum = |c: [u32; 3]| c.iter().sum::<u32>();
        for k in [mars::LAVA, mars::SHIELD] {
            assert!(sum(colour(k)) * 2 < sum(colour(mars::PLAIN)) + 40, "{}: dark, {:?}", mars::KINDS[(k - mars::HIGHLAND) as usize], colour(k));
        }
        let ice = colour(mars::CAP);
        assert!(ice.iter().all(|&v| v > 180), "the cap is white: {ice:?}");
        let all: std::collections::HashSet<[u32; 3]> = (mars::HIGHLAND..=mars::FROST).map(colour).collect();
        assert_eq!(all.len(), mars::KINDS.len(), "every kind its own colour");
        // (Venus's too, each of them warmer than Luna's grey)
        use engine::bake::venus;
        let hers: Vec<[u32; 3]> = (venus::PLAIN..=venus::CRATER)
            .map(|k| {
                let map = Map { version: venus::VERSION, n: 64, m, h: vec![0.0; 6 * 64], biome: vec![k; 6 * 64], ..Map::empty() };
                let v = image(&map, DVec3::Y, (16, 8), 0.025).0[texel(0.0, 0.0, (16, 8))];
                [v & 255, v >> 8 & 255, v >> 16 & 255]
            })
            .collect();
        assert!(hers.iter().all(|c| c[0] > c[1] && c[1] > c[2]), "{hers:?}");
        assert_eq!(hers.iter().collect::<std::collections::HashSet<_>>().len(), venus::KINDS.len(), "every kind its own colour");
    }

    #[test]
    fn a_ramp_runs_between_its_stops_and_holds_past_them() {
        let r = [(0.0, [0.0, 0.0, 0.0]), (10.0, [100.0, 200.0, 50.0])];
        assert_eq!(ramp(&r, 5.0), [50.0, 100.0, 25.0]);
        assert_eq!(ramp(&r, -3.0), [0.0; 3]);
        assert_eq!(ramp(&r, 99.0), [100.0, 200.0, 50.0]);
    }

    /// ADR 0475: a finding told again replaces its own; the map kept to one ore shows only the holes that met it, in its colour, and a body
    /// without it shows all of its own.
    #[test]
    fn the_map_keeps_to_one_ore() {
        let rows = &engine::bodies::BODIES;
        let mut s = State::new(rows, vec![DVec3::X; rows.len()], None);
        let at = |body: u16, x: i32| Block { body, face: 0, pos: glam::IVec3::new(x, 0, 9) };
        let ore = |gives: &str, block: u16| engine::survey::Ore { gives: gives.into(), block, depth: 9, off: 2, blocks: 300 };
        let f = |at: Block, ores: Vec<engine::survey::Ore>| Finding { at, by: "ape".into(), ores, layers: vec![], mined: false };
        s.found(vec![f(at(0, 1), vec![ore("tin", 7), ore("lead", 8)]), f(at(0, 2), vec![ore("lead", 8)]), f(at(0, 3), vec![]), f(at(1, 1), vec![ore("iron", 9)])]);
        s.found(vec![Finding { mined: true, ..f(at(0, 2), vec![ore("lead", 8)]) }]);
        assert!(s.findings.len() == 4 && s.findings[1].mined);
        assert_eq!(s.ores(0), [("lead".to_string(), 8), ("tin".to_string(), 7)]);
        let shown = |s: &State, b: usize| s.blotches(b).into_iter().map(|(f, c)| (f.at.pos.x, c)).collect::<Vec<_>>();
        assert_eq!(shown(&s, 0), [(1, vec![7, 8]), (2, vec![8]), (3, vec![])]);
        s.ore = Some("tin".into());
        assert_eq!(shown(&s, 0), [(1, vec![7])]);
        assert_eq!(shown(&s, 1), [(1, vec![9])]);
    }

    /// Every mode colours by its own field, and the globe's relief (the top byte) is the same in all of them.
    #[test]
    fn every_mode_colours_the_globe_by_its_field() {
        use engine::weather::encode;
        let m = 8;
        let mut map = Map { version: engine::bake::VERSION, n: 64, m, h: vec![-100.0; 6 * 64], biome: vec![13; 6 * 64], rock: vec![5; 6 * 64], ..Map::empty() };
        for c in 2 * 64..3 * 64 {
            (map.h[c], map.biome[c], map.rock[c]) = (50.0, 4, 0);
        }
        // the sky: face 2 (+y, longitude 0) hot, windy and raining under a cloud; the rest cold, calm and clear
        let mut sky = vec![encode(0.0, 0.0, [0.0, 0.0], 0.0, -30.0); 6 * 4 * 4];
        for c in &mut sky[2 * 16..3 * 16] {
            *c = encode(1.0, 8.0, [15.0, 0.0], 0.0, 35.0);
        }
        let size = (64, 32);
        let (here, there) = (texel(0.0, 0.0, size), texel(0.0, 180.0, size));
        let terrain = image(&map, DVec3::Y, size, 10.0);
        let rgb = |mode| {
            let (img, relief) = picture(&map, DVec3::Y, size, 10.0, mode, Some(&Live::Home(sky.clone())), None, &Scars::default());
            assert_eq!(relief, terrain.1, "{mode:?}: the same relief");
            assert!(img.iter().zip(&terrain.0).all(|(a, b)| a >> 24 == b >> 24), "{mode:?}: the same heights");
            let c = |k: usize| [img[k] & 255, img[k] >> 8 & 255, img[k] >> 16 & 255];
            (c(here), c(there))
        };
        let (hot, cold) = rgb(Mode::Heat);
        assert!(hot[0] > hot[2] + 60 && cold[2] > cold[0] + 60, "hot red, cold blue: {hot:?} {cold:?}");
        let (fast, calm) = rgb(Mode::Wind);
        assert!(fast != calm && fast[0] > calm[0] + 60, "a strong wind warm, a calm dark: {fast:?} {calm:?}");
        let (wet, dry) = rgb(Mode::Rain);
        assert!(wet[2] > wet[0] + 40 && dry[0] >= dry[2], "rain blue, a clear sky's ground dry: {wet:?} {dry:?}");
        let (land, sea) = rgb(Mode::Height);
        assert!(sea[2] > sea[0] + 60 && land.iter().all(|&v| v > 200), "the sea blue by its depth, the highest land white: {land:?} {sea:?}");
        let (shield, ocean) = rgb(Mode::Rock);
        assert_ne!(shield, ocean, "every province its own colour");
        // Luna keeps no rock field: her provinces come from her kinds
        let luna = Map { version: engine::bake::luna::VERSION, n: 64, m, h: vec![0.0; 6 * 64], biome: vec![engine::bake::luna::HIGHLAND; 6 * 64], ..Map::empty() };
        let c = picture(&luna, DVec3::Y, size, 10.0, Mode::Rock, None, None, &Scars::default()).0[here] & 0xff_ffff;
        assert_eq!(c, pack(ROCK[engine::bake::rock::LUNA_HIGHLAND as usize], 1) & 0xff_ffff, "Luna's highlands in their province's colour");
        // Luna has no air: her heat is her dust's, hot under the sun and cold on her night side (bugs/2026-11-28_22-41-54)
        let dust = engine::world::Dust { to_sun: dir(0.0, 0.0, DVec3::Y), sign: 1.0, s: 1361.0, cycle: None };
        let img = picture(&luna, DVec3::Y, size, 10.0, Mode::Heat, None, Some(&dust), &Scars::default()).0;
        let c = |k: usize| [img[k] & 255, img[k] >> 8 & 255, img[k] >> 16 & 255];
        let (noon, night) = (c(here), c(there));
        assert!(noon[0] > noon[2] + 60 && night[2] > night[0] + 60, "Luna's noon red, her night blue: {noon:?} {night:?}");
        // without the server's sky: the year's means where the map has them, a flat grey where it has none
        let (a, b) = (picture(&map, DVec3::Y, size, 10.0, Mode::Heat, None, None, &Scars::default()).0, picture(&map, DVec3::Y, size, 10.0, Mode::Wind, None, None, &Scars::default()).0);
        let grey = pack(NONE, 1) & 0xff_ffff;
        assert_eq!((a[here] & 0xff_ffff, b[here] & 0xff_ffff), (grey, grey), "no climate on this map: the grey");
        assert_eq!(sky_at(&sky, dir(0.0, 0.0, DVec3::Y)), Some(sky[2 * 16]), "the column over a place");
        assert_eq!(sky_at::<engine::weather::Cell>(&[], DVec3::X), None);
    }

    /// Another planet's air on the map: her winds and heat on ramps stretched over what they span, the legend's too; and "no air" said of a
    /// world without any alone.
    #[test]
    fn another_planets_air_shows_on_its_own_ramps() {
        let col = |e: i16, temp: i16| engine::weather::Column { wind: [e, 0], temp, cover: 255, rain: 0 };
        let mut air = vec![col(0, 4600); 6 * 16];
        air[2 * 16..3 * 16].fill(col(400, 4680));
        let s = Stops::of(&air);
        assert_eq!((s.wind[4].0, s.heat[0].0, s.heat[6].0), (0.5, 440.0, 470.0), "{s:?}");
        assert_eq!(Stops::of(&[col(12_000, 200)]), Stops::default(), "an air as Terra's: her ramps");
        let mut map = Map { version: engine::bake::venus::VERSION, n: 64, m: 8, h: vec![0.0; 6 * 64], biome: vec![0; 6 * 64], ..Map::empty() };
        map.h[0] = 1.0;
        let size = (64, 32);
        let (here, there) = (texel(0.0, 0.0, size), texel(0.0, 180.0, size));
        for mode in [Mode::Wind, Mode::Heat] {
            let img = picture(&map, DVec3::Y, size, 10.0, mode, Some(&Live::Far(air.clone().into())), None, &Scars::default()).0;
            let c = |k: usize| [img[k] & 255, img[k] >> 8 & 255, img[k] >> 16 & 255];
            assert!(c(here)[0] > c(there)[0] + 40, "{mode:?}: {:?} {:?}", c(here), c(there));
        }
        let mut far = FarSky { asked: Some(5), ..Default::default() };
        assert!(far.of(5).is_none() && far.of(0).is_none());
        far.take(5, 30.0, air);
        assert!(far.asked == Some(5) && far.of(5).is_some_and(|f| f.1 == 30.0) && far.of(2).is_none());
        let says = |name: &str| no_air(&engine::bodies::BODIES[engine::bodies::find(name).unwrap()]);
        assert_eq!(says("luna"), "no air on Luna");
        assert_eq!(says("mercury"), "no air on Mercury");
        assert!(["mars", "venus", "jupiter"].iter().all(|n| !says(n).contains("no air")));
    }
}
