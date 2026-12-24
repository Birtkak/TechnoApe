//! The table of worlds with a crust bake of their own, from the outer moons on: a row of `data/bodies.toml` picks its entry
//! with `crust = "triton"`, and everything that must know a map's kind of ground (its version, its kinds' ids in
//! `data/biomes.toml`, its rock, its colours on the globe) reads it here. A new world is its bake file, one entry at the
//! end of `CRUSTS`, its kinds' rows at the end of `data/biomes.toml` and its provinces' at the end of `data/rocks.toml`,
//! both in the table's order.
//!
//! One entry is one body: a map says its body by its version, so two bodies that share a bake have an entry (and a
//! version) each. Never reorder entries: a kept map holds its kinds by id.
use super::{Map, Stage};

/// What a bake of the table is given.
#[derive(Clone, Copy, Debug)]
pub struct Order<'a> {
    pub stages: &'a [Stage],
    pub seed: i32,
    pub n: i32,
    /// The row's `age` (`bodies::Planet::age`).
    pub age: f64,
    /// The sun's height over its equator at most, rad (`bodies::Planet::high`).
    pub high: f64,
    /// The version of the map it makes: its entry's, or the one before it (`OLDER`).
    pub version: u32,
}

/// One world's crust.
pub struct Crust {
    /// The word a row's `crust` says.
    pub name: &'static str,
    /// The body whose rock it is (its row's `name`), as `body` of its provinces in `data/rocks.toml`.
    pub body: &'static str,
    /// Its map's version, over `FROM`: changes whenever its bake makes other ground or bytes.
    pub version: u32,
    /// Its kinds of ground, rows of `data/biomes.toml` in this order from `first(version)`; each with its colour on the globe.
    pub kinds: &'static [(&'static str, [u8; 3])],
    /// Its rock provinces, rows of `data/rocks.toml` in this order from `first_province(version)`; each with its colour on
    /// the map's rock page. None: its deep is its row's `ground`, without ore or caves.
    pub provinces: &'static [(&'static str, [f32; 3])],
    /// The province (from 0, of `provinces`) under a kind (from 0, of `kinds`).
    pub province: fn(usize) -> usize,
    /// Its bake: a map of `version` whose kinds are `first(version)` on.
    pub bake: fn(&Order) -> Map,
}

/// Map versions from here on are the table's (Mercury's are the last before it).
pub const FROM: u32 = 600;

/// The worlds. Versions: 600 to 699 Jupiter's moons, 700 to 799 Saturn's, 800 to 899 Uranus's and Neptune's, 900 to 999
/// the rest.
pub const CRUSTS: &[Crust] = &[
    Crust {
        name: "io",
        body: "Io",
        version: super::io::VERSION,
        kinds: &super::io::KINDS,
        provinces: &super::io::PROVINCES,
        province: super::io::province,
        bake: |o| super::io::run(o.stages, o.seed, o.n, o.age, o.high).0,
    },
    Crust {
        name: "europa",
        body: "Europa",
        version: super::europa::VERSION,
        kinds: &super::europa::KINDS,
        provinces: &super::europa::PROVINCES,
        province: super::europa::province,
        bake: |o| super::europa::run(o.stages, o.seed, o.n, o.age, o.high).0,
    },
    Crust {
        name: "ganymede",
        body: "Ganymede",
        version: super::ganymede::VERSION,
        kinds: &super::ganymede::KINDS,
        provinces: &super::ganymede::PROVINCES,
        province: super::ganymede::province,
        bake: |o| super::ganymede::run(o.stages, o.seed, o.n, o.age, o.high).0,
    },
    super::triton::CRUST, super::miranda::CRUST, super::outer::ARIEL, super::outer::UMBRIEL, super::outer::TITANIA, super::outer::OBERON,
    super::titan::CRUST, super::saturn::MIMAS, super::saturn::ENCELADUS, super::saturn::TETHYS, super::saturn::DIONE, super::saturn::RHEA, super::saturn::IAPETUS,
    super::dwarfs::PLUTO, super::dwarfs::CHARON, super::dwarfs::CERES, super::rubble::PHOBOS, super::rubble::DEIMOS,
    super::small::AMALTHEA, super::small::HYPERION, super::small::PHOEBE, super::small::PUCK, super::small::PROTEUS, super::small::NEREID,
];

/// Entries whose bake changed: (the version now, the one of the worlds before `world::LANDMARKS`). The kinds are the same.
pub const OLDER: [(u32, u32); 1] = [(super::saturn::RHEA.version, super::saturn::RHEA_BEFORE)];

/// The version of the maps of an entry (its version `now`) in worlds before `world::LANDMARKS`.
pub fn before(now: u32) -> u32 {
    OLDER.iter().find(|o| o.0 == now).map_or(now, |o| o.1)
}
/// The entry's version of a map of `version`, now or before.
const fn now(version: u32) -> u32 {
    let mut k = 0;
    while k < OLDER.len() {
        if OLDER[k].1 == version {
            return OLDER[k].0;
        }
        k += 1;
    }
    version
}

/// The entry of a map's version.
pub fn of(version: u32) -> Option<&'static Crust> {
    let version = now(version);
    CRUSTS.iter().find(|c| c.version == version)
}
/// The entry a row's `crust` names.
pub fn named(name: &str) -> Option<&'static Crust> {
    CRUSTS.iter().find(|c| c.name == name)
}
/// Whether `version` is a map of one of them.
pub fn is(version: u32) -> bool {
    of(version).is_some()
}

/// The lakes of the world of a map's version: the fluid (`data/fluids.toml`) that lies in all of its ground under a level, m over the
/// datum. Terra's sea is not one of them.
pub fn lakes(version: u32) -> Option<(&'static str, f64)> {
    super::titan::is(version).then_some(("methane", super::titan::LEVEL))
}

/// The year's mean temperature of the ground on a map of `version`, C: an airless body has no climate to say it, and
/// neither lava nor water under ice can rest at a heat nobody knows (`Body::heat`). None: no fluid of its own there.
pub fn ground_c(version: u32) -> Option<f32> {
    use super::{europa, ganymede, io};
    match version {
        io::VERSION => Some(io::GROUND_C),
        europa::VERSION => Some(europa::GROUND_C),
        ganymede::VERSION => Some(ganymede::GROUND_C),
        _ => None,
    }
}
/// The level of the sea under the ice on a map of `version`, m over the datum; None: no sea.
pub fn sea_under(version: u32) -> Option<f64> {
    (version == super::europa::VERSION).then_some(super::europa::SEA)
}

/// The id of the first of the kinds of the entry of `version`.
pub const fn first(version: u32) -> u8 {
    let version = now(version);
    let (mut k, mut id) = (0, super::mercury::FIRST as usize + super::mercury::KINDS.len());
    while k < CRUSTS.len() && CRUSTS[k].version != version {
        id += CRUSTS[k].kinds.len();
        k += 1;
    }
    assert!(id + if k < CRUSTS.len() { CRUSTS[k].kinds.len() } else { 0 } <= 256);
    id as u8
}
/// The id of the first of the provinces of the entry of `version`.
pub const fn first_province(version: u32) -> u8 {
    let version = now(version);
    let (mut k, mut id) = (0, super::rock::OWN.len());
    while k < CRUSTS.len() && CRUSTS[k].version != version {
        id += CRUSTS[k].provinces.len();
        k += 1;
    }
    assert!(id < 256);
    id as u8
}

impl PartialEq for Crust {
    fn eq(&self, o: &Crust) -> bool {
        self.name == o.name
    }
}
impl std::fmt::Debug for Crust {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Crust({})", self.name)
    }
}

impl Crust {
    /// Whether biome `kind` is one of its own.
    pub fn has(&self, kind: u8) -> bool {
        (kind as usize).checked_sub(first(self.version) as usize).is_some_and(|k| k < self.kinds.len())
    }
    /// The rock province id under biome `kind`; None on a crust without any.
    pub fn rock(&self, kind: u8) -> Option<u8> {
        let k = (kind as usize).checked_sub(first(self.version) as usize)?.min(self.kinds.len() - 1);
        (!self.provinces.is_empty()).then(|| first_province(self.version) + (self.province)(k) as u8)
    }
    /// Its provinces' ids.
    pub fn rocks(&self) -> std::ops::Range<usize> {
        let a = first_province(self.version) as usize;
        a..a + self.provinces.len()
    }
    /// Biome `kind`'s colour on the globe.
    pub fn colour(&self, kind: u8) -> [u8; 3] {
        self.kinds[(kind as usize).saturating_sub(first(self.version) as usize).min(self.kinds.len() - 1)].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry is whole: its name, body and version its own, its body in `data/bodies.toml` baked by it, its kinds'
    /// and provinces' rows where the table puts them (`biomes` and `rock` check the names), a province for every kind.
    #[test]
    fn every_entry_is_whole_and_its_own() {
        for (k, c) in CRUSTS.iter().enumerate() {
            assert!(c.version >= FROM && !c.kinds.is_empty(), "{}", c.name);
            assert!(!CRUSTS[..k].iter().any(|o| o.name == c.name || o.body == c.body || o.version == c.version), "{} is there twice", c.name);
            if let Some(row) = crate::bodies::BODIES.iter().find(|r| r.name == c.body) {
                assert_eq!(row.bake.as_ref().and_then(|b| b.2.as_ref()).and_then(|p| p.crust).map(|c| c.name), Some(c.name), "{}'s row bakes it", c.body);
            }
            for kind in 0..c.kinds.len() {
                assert!(c.provinces.is_empty() || (c.province)(kind) < c.provinces.len(), "{}: {}", c.name, c.kinds[kind].0);
            }
        }
    }

    /// Every entry's bake: the same twice, of its version and kinds alone, read back from its bytes, a kind that is not its
    /// own refused, its heights in the world's columns.
    #[test]
    fn every_entrys_map_is_its_own_and_reads_back() {
        // (96: a moon of the server tests' and the soak's small worlds)
        for (c, n) in CRUSTS.iter().flat_map(|c| [(c, 384), (c, 96)]) {
            let stages = crate::bodies::BODIES.iter().find(|r| r.name == c.body).and_then(|r| r.bake.as_ref()).map_or(vec![Stage::Crust, Stage::Impacts, Stage::Ice], |b| b.0.clone());
            let order = Order { stages: &stages, seed: 7, n, age: 1.0, high: 0.03, version: c.version };
            let (a, b) = ((c.bake)(&order), (c.bake)(&order));
            assert_eq!((a.version, a.hash), (c.version, b.hash), "{}: the same twice", c.name);
            assert!(a.biome.iter().all(|&k| c.has(k)), "{}: a kind that is not its own", c.name);
            let (lo, hi) = a.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
            assert!(lo >= -56.0 && hi < 378.0, "{}: heights {lo:.1} to {hi:.1}", c.name);
            let back = Map::from_bytes(&a.to_bytes()).unwrap();
            assert_eq!((back.hash, &back.biome, &back.tubes, back.volcanoes.len()), (a.hash, &a.biome, &a.tubes, a.volcanoes.len()), "{}", c.name);
            let mut odd = back;
            odd.biome[0] = first(c.version) - 1;
            assert!(Map::from_bytes(&odd.to_bytes()).is_err(), "{}: a kind that is not its own is refused", c.name);
        }
    }
}
