//! The fluids (docs/design/liquids.md "Fluids are rows"): every fluid's row from `data/fluids.toml`, built into
//! the binary as the blocks are. A row's place is its kind (`liquid::Node::kind`), on the wire and in saves; row 0
//! is water, which every world before fluid rows holds.
//! shortcut: not reloaded live (ADR 0134 has blocks, items, creatures and herds): a kind is a row's place, and a
//! reload would have to reach every client's copy; add it to `live::apply` once a fluid's numbers need tuning in play.
use serde::Deserialize;

/// Kinds a node may hold: the wire packs one into a gap's top byte, kept positive (`liquid::pack`).
pub const KINDS: usize = 128;

/// A later step's change of phase: at `at` degrees C it turns into `into` (liquids.md step 5; unused yet).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Phase {
    pub at: f32,
    pub into: String,
}

/// A reaction: meeting fluid `with` it gives `gives` and `heat` kJ a unit of it that reacts (liquids.md step 4,
/// `Liquids::react`: lava and water, by the heat each row carries).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct React {
    pub with: String,
    pub gives: Vec<String>,
    #[serde(default)]
    pub heat: f32,
}

/// How a fluid holds and gives off heat (liquids.md "Phases"), SI units: what `liquid::Liquids::cool` steps it by.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Heat {
    /// The temperature it is poured at, C.
    pub pour: f32,
    /// Specific heat, J/(kg K).
    pub capacity: f32,
    /// Latent heat of its freeze, J/kg.
    pub latent: f32,
    /// Thermal conductivity, W/(m K).
    pub conduct: f32,
    /// Emissivity of its open surface, 0..1.
    pub emissivity: f32,
    /// Latent heat of its boil, J/kg (0: none given): what a reaction that boils it off takes (`Liquids::react`).
    #[serde(default)]
    pub vaporise: f32,
    /// Its solid's thermal conductivity, W/(m K) (0: none given): heat up through a sheet of it (`liquid::phases`).
    #[serde(default)]
    pub solid_conduct: f32,
    /// Molar mass, kg/mol, and its triple point's pressure, Pa (0: none given): with `boil` at one atmosphere they set
    /// its vapour pressure curves, so where it boils at any pressure and where it goes straight from solid to gas.
    #[serde(default)]
    pub molar: f32,
    #[serde(default)]
    pub triple: f32,
    /// The temperature its open surface radiates at, C (0: its own): a crust cooled over the melt (lava's), what the
    /// felt temperature sees (`world::felt`); the fluid itself keeps its own heat.
    #[serde(default)]
    pub surface: f32,
    /// How fast its own heat loss to the air and the rock runs against the world's (`interior::HEAT_PACE`), over 0:
    /// 1 (the default) at it. A taste call per row: lava's 0.5 (the developer, 2026-11-24: "make heat loss a bit
    /// slower", so a flow runs further before it crusts). Not on a reaction or on what it gives an ice block.
    #[serde(default = "one")]
    pub pace: f32,
}

fn one() -> f32 {
    1.0
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fluid {
    pub name: String,
    /// kg/m3.
    pub density: f32,
    /// Times water's friction a link loses a step (`liquid.rs`): water 1.
    pub viscosity: u16,
    pub colour: [f32; 3],
    /// The light it gives, a colour times its strength (0..4, as a block's); one that gives light glows by it.
    #[serde(default)]
    pub light: [f32; 3],
    pub freeze: Option<Phase>,
    pub boil: Option<Phase>,
    #[serde(default)]
    pub reacts: Vec<React>,
    /// Its heat (none: it carries no temperature; water's waits for liquids.md step 5).
    pub heat: Option<Heat>,
}

impl Fluid {
    pub fn glows(&self) -> bool {
        self.light.iter().any(|&c| c > 0.0)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    fluid: Vec<Fluid>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fluids {
    pub rows: Vec<Fluid>,
}

impl Fluids {
    pub fn parse(text: &str) -> Result<Fluids, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        if f.fluid.first().is_none_or(|r| r.name != "water") {
            return Err("the first fluid must be water: every older world's stored water is kind 0".into());
        }
        if f.fluid.len() > KINDS {
            return Err(format!("{} fluids, over the {KINDS} a gap's kind holds", f.fluid.len()));
        }
        for r in &f.fluid {
            let bad = |what: &str| Err(format!("fluid '{}': {what}", r.name));
            if f.fluid.iter().filter(|o| o.name == r.name).count() > 1 {
                return bad("name used twice");
            }
            if !(r.density > 0.0) {
                return bad("density must be over 0");
            }
            if r.viscosity == 0 {
                return bad("viscosity must be 1 or more");
            }
            if r.colour.iter().any(|c| !(0.0..=1.0).contains(c)) {
                return bad("colour outside 0..1");
            }
            if r.light.iter().any(|c| !(0.0..=4.0).contains(c)) {
                return bad("light outside 0..4");
            }
            if let Some(h) = &r.heat {
                if !(h.capacity > 0.0 && h.latent > 0.0 && h.conduct > 0.0 && (0.0..=1.0).contains(&h.emissivity)) {
                    return bad("heat: capacity, latent and conduct over 0, emissivity 0..1");
                }
                if !(h.pace > 0.0 && h.pace.is_finite()) {
                    return bad("heat: pace must be over 0");
                }
                if r.freeze.as_ref().is_some_and(|f| h.pour <= f.at) {
                    return bad("heat: poured at or under its freeze point");
                }
                if h.surface != 0.0 && !(h.surface > -273.15 && h.surface <= h.pour) {
                    return bad("heat: surface over its pour heat or under absolute zero");
                }
            }
        }
        if f.fluid[0].viscosity != 1 {
            return Err("fluid 'water': viscosity must be 1 (water's friction is the unit)".into());
        }
        Ok(Fluids { rows: f.fluid })
    }
    /// The kind of the fluid named `name`.
    pub fn kind(&self, name: &str) -> Option<u8> {
        self.rows.iter().position(|r| r.name == name).map(|k| k as u8)
    }
    /// Every fluid row, by kind.
    pub fn all(&self) -> &[Fluid] {
        &self.rows
    }
    pub fn get(&self, kind: u8) -> &Fluid {
        // a kind no row has (a save or a message from another build) is water: the one every older world means,
        // never the last row's fluid by its position
        self.rows.get(kind as usize).unwrap_or(&self.rows[0])
    }
    pub fn names(&self) -> String {
        self.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")
    }
}

pub const FLUIDS_TOML: &str = include_str!("../../../data/fluids.toml");
/// The fluid rows in force.
pub static FLUIDS: crate::live::Live<Fluids> = crate::live::Live::new(|| Fluids::parse(FLUIDS_TOML).expect("data/fluids.toml"));
/// Water's kind.
pub const WATER: u8 = 0;

/// What block `m` melts into when heated through (the dev heat gun; ADR draft-molten-metals): a fluid's kind, the
/// share of a block of it, and the heat that takes from the place's rest, J. By the data: the block's `melts` row
/// (snow's water); else the fluid whose `freeze` makes it (or its rubble's block), a block of it (ice into water,
/// copper into molten copper, basalt into lava); else lava, a block (rock and ore). The heat is the fluid's: warmed
/// from `liquid::AMBIENT` to its pour heat, then its latent heat, its density's worth for each cubic metre (for lava
/// `impact::melt`'s rock); a fluid poured no hotter than the rest (water) takes its latent heat only.
/// shortcut: an ore melts into lava only; its metal (1 to 3 ingots, ore.rs: well under a unit of molten metal) is
/// not given, until ore rows carry their metal's share.
pub fn melt_of(m: u16) -> (u8, f64, f64) {
    let rows = FLUIDS.now();
    let def = crate::blocks::BLOCKS.get(m);
    let named = |id: u16| crate::blocks::BLOCKS.get(id).map(|d| d.name.clone());
    let froze = |name: Option<String>| rows.rows.iter().position(|r| r.freeze.as_ref().is_some_and(|f| Some(&f.into) == name.as_ref()));
    let (kind, share) = match def.and_then(|d| d.melts.clone()) {
        Some((f, share)) => (rows.kind(&f).expect("a block's melts names a fluid"), share as f64),
        None => {
            let k = froze(named(m)).or_else(|| froze(def.and_then(|d| d.rubble_of).and_then(named)));
            (k.map_or_else(|| rows.kind("lava").expect("data/fluids.toml's lava"), |k| k as u8), 1.0)
        }
    };
    let r = rows.get(kind);
    let per_m3 = r.heat.as_ref().map_or(0.0, |h| r.density as f64 * (h.capacity as f64 * (h.pour as f64 - crate::liquid::AMBIENT as f64).max(0.0) + h.latent as f64));
    (kind, share, share * per_m3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fluids_file_parses_with_water_first() {
        let f = Fluids::parse(FLUIDS_TOML).unwrap();
        assert_eq!((f.rows[0].name.as_str(), f.rows[0].viscosity), ("water", 1));
        let lava = f.get(f.kind("lava").unwrap());
        assert!(lava.viscosity > 1 && lava.glows() && lava.density > f.rows[0].density);
        assert!(!f.rows[0].glows());
        let oil = f.get(f.kind("oil").unwrap());
        assert!(oil.density < f.rows[0].density && oil.viscosity > 1 && !oil.glows(), "oil floats on water, thicker, dark");
        assert!(f.rows[0].heat.as_ref().is_some_and(|h| h.vaporise > 0.0), "water's heat: what boiling it takes");
        // a save or a message with a kind past the rows (a fluid taken out of a later build) reads as water, the
        // meaning every older save has, never as the last row's fluid by luck
        assert_eq!(f.get(u8::MAX).name, "water");
        assert_eq!(f.get(f.rows.len() as u8).name, "water");
    }

    #[test]
    fn a_bad_fluid_row_is_refused_by_name() {
        let ok = "[[fluid]]\nname = \"water\"\ndensity = 1000.0\nviscosity = 1\ncolour = [0.1, 0.3, 0.4]\n";
        let row = |extra: &str| format!("{ok}[[fluid]]\nname = \"tar\"\ndensity = 1200.0\ncolour = [0.1, 0.1, 0.1]\n{extra}\n");
        assert!(Fluids::parse(&row("viscosity = 8")).is_ok());
        let e = Fluids::parse(&row("viscosity = 8\nsmell = 3")).unwrap_err();
        assert!(e.contains("smell"), "an unknown field is named: {e}");
        let e = Fluids::parse(&row("viscosity = 0")).unwrap_err();
        assert!(e.contains("'tar'") && e.contains("viscosity"), "{e}");
        let e = Fluids::parse(&row("viscosity = 8\nlight = [9.0, 0.0, 0.0]")).unwrap_err();
        assert!(e.contains("'tar'") && e.contains("light"), "{e}");
        let e = Fluids::parse(&row("viscosity = 8\ndensity = 3.0")).unwrap_err();
        assert!(e.contains("density"), "a field twice is refused: {e}");
        // a surface that radiates cooler than the melt is a crust; hotter than it is poured is refused
        let heat = |surface: f32| row(&format!("viscosity = 8\nheat = {{ pour = 500.0, capacity = 1.0, latent = 1.0, conduct = 1.0, emissivity = 0.9, surface = {surface} }}"));
        assert_eq!(Fluids::parse(&heat(300.0)).unwrap().rows[1].heat.as_ref().unwrap().surface, 300.0);
        let e = Fluids::parse(&heat(600.0)).unwrap_err();
        assert!(e.contains("'tar'") && e.contains("surface"), "{e}");
        let e = Fluids::parse(&format!("{}{}", &row("viscosity = 8")[ok.len()..], ok)).unwrap_err();
        assert!(e.contains("first fluid must be water"), "{e}");
        let heat = "viscosity = 8\nheat = { pour = 200.0, capacity = 1.0, latent = 1.0, conduct = 1.0, emissivity = 0.5";
        let e = Fluids::parse(&row(&format!("{heat}, pace = 0.0 }}"))).unwrap_err();
        assert!(e.contains("'tar'") && e.contains("pace"), "{e}");
    }

    /// Molten metals (ADR draft-molten-metals): every metal with an ingot or a block of its own has a molten fluid that
    /// freezes into a block which melts back into it, a block for a block; snow melts to the snow store's water; rock
    /// and ore into lava at `impact::melt`'s heat; the heats are a real metal's, per cubic metre.
    #[test]
    fn every_metal_melts_into_its_own_liquid_and_freezes_back_into_its_block() {
        use crate::blocks::BLOCKS;
        let rows = FLUIDS.now();
        let items = crate::items::ITEMS.now();
        let ingots: Vec<String> = items.all().filter_map(|i| items.get(i)?.name.strip_suffix(" ingot").map(str::to_owned)).collect();
        assert!(ingots.len() >= 4, "{ingots:?}");
        for metal in ingots.iter().map(String::as_str).chain(["copper", "iron-nickel"]) {
            let kind = rows.kind(&format!("molten {metal}")).unwrap_or_else(|| panic!("no molten {metal}"));
            let r = rows.get(kind);
            let block = BLOCKS.id(&r.freeze.as_ref().expect("it freezes").into);
            assert!(BLOCKS.solid(block), "{metal}");
            let (back, share, j) = melt_of(block);
            assert_eq!((back, share), (kind, 1.0), "{metal}'s block melts back into its own liquid, a block");
            assert!(r.heat.is_some() && j > 5.0e8 && j < 2.0e10, "{metal}: {j} J/m3");
        }
        let gj = |name: &str| melt_of(BLOCKS.id(name)).2 / 1e9;
        // copper: 8020 kg/m3 x (425 J/(kg K) x 1170 K + 209 kJ/kg), some 5.7 GJ; iron about twice that; tin a sixth
        assert!((gj("copper") - 5.66).abs() < 0.05, "{}", gj("copper"));
        assert!(gj("iron") > 1.8 * gj("copper") && gj("tin") < 0.2 * gj("copper"));
        let lava = rows.kind("lava").unwrap();
        for rock in ["stone", "granite", "malachite", "basalt"] {
            let (k, share, j) = melt_of(BLOCKS.id(rock));
            assert_eq!((k, share), (lava, 1.0), "{rock}");
            assert!((crate::impact::melt(j) - 1.0).abs() < 1e-9, "{rock} melts at the crater's rock heat");
        }
        let (k, share, _) = melt_of(BLOCKS.id("snow"));
        assert_eq!((k, share), (WATER, crate::snow::BLOCK as f64 / crate::liquid::U as f64), "snow's water is the snow store's");
        let (k, share, j) = melt_of(BLOCKS.id("ice"));
        assert_eq!((k, share), (WATER, 1.0), "a block of ice holds the U units its freeze took");
        assert!((j - 334.0e6).abs() < 1.0, "ice takes its latent heat: {j}");
    }

    /// The heat loss's pace against the calendar's: 1 where a row gives none (water), lava's the developer's 0.5.
    #[test]
    fn a_rows_heat_pace_defaults_to_one_and_lavas_is_half() {
        let f = Fluids::parse(FLUIDS_TOML).unwrap();
        let pace = |k: u8| f.get(k).heat.as_ref().unwrap().pace;
        assert_eq!((pace(WATER), pace(f.kind("lava").unwrap())), (1.0, 0.5));
    }
}
