//! Stage 9 of `docs/design/worldgen.md`, its map part (W4, ADR 0063): each cell's rock province, from what
//! the plates did there. The rocks a column holds under its soil come from the province's layers in
//! `data/rocks.toml` (`crate::rock`).
use super::crusts::CRUSTS;
use super::grid::Grid;
use super::land::{at, dijkstra, noise, Params, Tectonics};

/// Old continental interior: granite over gneiss.
pub const SHIELD: u8 = 0;
/// Continental interior under a sedimentary cover: sandstone, shale, limestone.
pub const BASIN: u8 = 1;
/// Where continents collided: slate, marble, quartzite, schist.
pub const FOLDED: u8 = 2;
/// The continental side over a sinking ocean: a chain of old volcanoes, tuff over andesite.
pub const ARC: u8 = 3;
/// Where a continent is pulled apart: basalt.
pub const RIFT: u8 = 4;
/// Oceanic crust: basalt over gabbro.
pub const OCEAN: u8 = 5;
/// Luna's (0165-bake-stages; a world of generation 4 on): her old pale crust, anorthosite.
pub const LUNA_HIGHLAND: u8 = 6;
/// Luna's maria: the basins' dark basalt fill over the anorthosite.
pub const LUNA_MARE: u8 = 7;
/// Luna's thorium province round the largest mare (KREEP rock over the anorthosite).
pub const LUNA_KREEP: u8 = 8;
/// Mars's, from her map's kinds (`super::mars::province`): the southern crust, the northern plains, the lava plains and
/// shields, the dried lakes and the canyon, the caps.
pub const MARS_CRUST: u8 = 9;
pub const MARS_PLAINS: u8 = 10;
pub const MARS_LAVA: u8 = 11;
pub const MARS_LAKES: u8 = 12;
pub const MARS_CAPS: u8 = 13;
/// Venus's, from her map's kinds (`super::venus::province`): the lava plains, the highlands, the shields.
pub const VENUS_PLAINS: u8 = 14;
pub const VENUS_TESSERA: u8 = 15;
pub const VENUS_SHIELDS: u8 = 16;
/// Mercury's, five rows, read from its map's kinds (`super::mercury::province`): the old crust; the lava
/// plains; ground dark with graphite; the bright hollows; and the ground opposite its giant basin.
pub const MERCURY_CRUST: u8 = VENUS_SHIELDS + 1;
pub const MERCURY_PLAIN: u8 = MERCURY_CRUST + 1;
pub const MERCURY_DARK: u8 = MERCURY_CRUST + 2;
pub const MERCURY_HOLLOWS: u8 = MERCURY_CRUST + 3;
pub const MERCURY_JUMBLED: u8 = MERCURY_CRUST + 4;
/// Callisto's, in worlds of generation `world::PLANETS` on (`super::icy::province`, `Body::rock_field`): her old dirty ice, and the floors of
/// the basins that lie in rings, where the ice holds the iron of what fell.
pub const CALLISTO_ICE: u8 = MERCURY_JUMBLED + 1;
pub const CALLISTO_RINGED: u8 = MERCURY_JUMBLED + 2;
/// The rows of `data/rocks.toml`, in id order: Terra's (`SHIELD` .. `OCEAN`, what `provinces` lays), then Luna's
/// (`LUNA_HIGHLAND` .. `LUNA_KREEP`, read from her map's kinds, `super::luna::province`), then Mars's, then Venus's (`super::venus::province`), then Mercury's, then Callisto's;
/// then those of `super::crusts`' worlds (`NAMES`).
pub const OWN: [&str; 24] = ["shield", "basin", "folded belt", "volcanic arc", "rift", "ocean floor", "highland crust", "mare", "kreep terrane", "cratered crust", "northern plains", "volcanic rise", "dry lakes", "polar layers", "lava plains", "tessera highland", "shield volcano", "mercury crust", "mercury plains", "graphite terrain", "hollow field", "jumbled terrain", "dirty ice", "ringed basin"];

const COUNT: usize = {
    let (mut k, mut n) = (0, OWN.len());
    while k < CRUSTS.len() {
        n += CRUSTS[k].provinces.len();
        k += 1;
    }
    n
};
/// Every row of `data/rocks.toml` in id order: `OWN`, then the crusts' of the table.
pub const NAMES: [&str; COUNT] = {
    let mut out = [""; COUNT];
    let mut n = 0;
    while n < OWN.len() {
        out[n] = OWN[n];
        n += 1;
    }
    let mut k = 0;
    while k < CRUSTS.len() {
        let mut j = 0;
        while j < CRUSTS[k].provinces.len() {
            out[n] = CRUSTS[k].provinces[j].0;
            (n, j) = (n + 1, j + 1);
        }
        k += 1;
    }
    out
};

/// The body, by its bodies.toml name, whose own a province is. None: the home's (to OCEAN) or her moon's.
pub fn planet_of(province: u8) -> Option<&'static str> {
    match province {
        MARS_CRUST..=MARS_CAPS => Some("Mars"),
        VENUS_PLAINS..=VENUS_SHIELDS => Some("Venus"),
        MERCURY_CRUST..=MERCURY_JUMBLED => Some("Mercury"),
        CALLISTO_ICE..=CALLISTO_RINGED => Some("Callisto"),
        p => CRUSTS.iter().find(|c| c.rocks().contains(&(p as usize))).map(|c| c.body),
    }
}

/// Each cell's province: belts as wide as the uplift that boundary raised (`Params`), so folded rock lies under ranges;
/// old sutures are old belts; shields and basins share the rest by broad noise.
pub fn provinces(g: &Grid, t: &Tectonics, seed: u64, p: &Params) -> Vec<u8> {
    let (mut collide, mut arc, mut rift) = (Vec::new(), Vec::new(), Vec::new());
    for c in 0..g.n() as u32 {
        let pc = t.plate[c as usize];
        match t.boundary[c as usize] {
            1 => {
                let other_land = g.around(c).filter(|&o| t.plate[o as usize] != pc).any(|o| t.continental[o as usize]);
                if t.continental[c as usize] && other_land { collide.push((c, 0.0)) } else { arc.push((c, 0.0)) }
            }
            2 => rift.push((c, 0.0)),
            _ => {}
        }
    }
    let near = |src: &[(u32, f64)], w: f64| dijkstra(g, src, w, |_, _, d, _| d).0;
    let (dc, da, dr) = (near(&collide, 1.5 * p.collision_w * g.r), near(&arc, 1.5 * p.arc_w * g.r), near(&rift, 2.0 * p.rift_w * g.r));
    let shields = noise(seed as i32 ^ 0x5a1d, 3);
    // the old worn ranges along ancient sutures (`land::tectonics`, the same noise): old folded belts
    let old = noise(seed as i32 ^ 0x0e1d, 3);
    (0..g.n())
        .map(|c| match () {
            _ if !t.continental[c] => OCEAN,
            _ if dc[c].is_finite() || 1.0 - 4.0 * at(&old, g.d(c as u32), 2.2).abs() > 0.8 => FOLDED,
            _ if da[c].is_finite() => ARC,
            _ if dr[c].is_finite() => RIFT,
            _ if at(&shields, g.d(c as u32), 2.5) > 0.05 => SHIELD,
            _ => BASIN,
        })
        .collect()
}
