//! What each block holds and passes of heat (ADR 0361 amended): its conductivity, W/(m K), and its heat capacity a
//! cubic metre, J/(m3 K), by class from `data/thermal.toml`. A block no class names is the first class's (rock); a
//! rubble block the class marked `rubble`'s.
use serde::Deserialize;

pub const THERMAL_TOML: &str = include_str!("../../../data/thermal.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    conduct: f64,
    capacity: f64,
    #[serde(default)]
    rubble: bool,
    #[serde(default)]
    blocks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    class: Vec<Row>,
}

/// Every block's (conductivity, capacity) by id.
pub struct Thermal {
    by_id: Vec<(f64, f64)>,
    default: (f64, f64),
}

impl Thermal {
    /// The classes of `text` over the block rows of `blocks`; a class with no name, a value that is no positive
    /// number, a block named that has no row or is in two classes, or two `rubble` classes is refused by name.
    pub fn parse(text: &str, blocks: &crate::blocks::Registry) -> Result<Thermal, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let first = f.class.first().ok_or("no class")?;
        let default = (first.conduct, first.capacity);
        let n = blocks.placeable().map(|d| d.id as usize + 1).max().unwrap_or(1);
        let mut by_id: Vec<Option<(f64, f64)>> = vec![None; n];
        let mut rubble = None;
        for r in &f.class {
            if r.name.is_empty() || !(r.conduct > 0.0 && r.conduct.is_finite()) || !(r.capacity > 0.0 && r.capacity.is_finite()) {
                return Err(format!("class '{}': a name, and a conduct and capacity over 0", r.name));
            }
            if r.rubble && rubble.replace((r.conduct, r.capacity)).is_some() {
                return Err(format!("class '{}': a second class of rubble", r.name));
            }
            for b in &r.blocks {
                let d = blocks.placeable().find(|d| &d.name == b).ok_or_else(|| format!("class '{}': no block '{b}'", r.name))?;
                if by_id[d.id as usize].replace((r.conduct, r.capacity)).is_some() {
                    return Err(format!("class '{}': block '{b}' is in another class", r.name));
                }
            }
        }
        let by_id = (0..n)
            .map(|id| {
                let rub = blocks.get(id as u16).is_some_and(|d| d.rubble_of.is_some());
                by_id[id].or(if rub { rubble } else { None }).unwrap_or(default)
            })
            .collect();
        Ok(Thermal { by_id, default })
    }

    /// Block m's (conductivity W/(m K), capacity J/(m3 K)); the first class's for an id past the rows read.
    /// shortcut: read once; a block row added by a live reload is rock's until the next start.
    pub fn of(&self, m: u16) -> (f64, f64) {
        self.by_id.get(m as usize).copied().unwrap_or(self.default)
    }
}

pub static THERMAL: std::sync::LazyLock<Thermal> =
    std::sync::LazyLock::new(|| Thermal::parse(THERMAL_TOML, crate::blocks::BLOCKS.now()).unwrap_or_else(|e| panic!("data/thermal.toml: {e}")));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;

    /// Every block resolves: the data parses, its rows are real (copper conducts 200 times rock, snow holds a tenth of
    /// rock's heat), an unnamed block and a rubble block take their default classes, and a bad row is refused by name.
    #[test]
    fn every_block_has_a_heat_class() {
        let t = &*THERMAL;
        for d in BLOCKS.placeable() {
            let (k, c) = t.of(d.id);
            assert!(k > 0.0 && c > 0.0, "{}", d.name);
        }
        let of = |n: &str| t.of(BLOCKS.id(n));
        assert_eq!(of("granite"), (2.0, 2.4e6), "rock, the default");
        assert_eq!(of("copper"), (401.0, 3.45e6));
        assert!(of("snow").1 < 0.1 * of("granite").1);
        assert_eq!(of("granite rubble"), of("gravel"), "rubble is loose");
        // (the review of 3815b871: every rubble block, whatever its id, is in the table)
        for d in BLOCKS.placeable().filter(|d| d.rubble_of.is_some()) {
            assert_eq!(t.of(d.id), of("gravel"), "{}", d.name);
        }
        let b = BLOCKS.now();
        let bad = |s: &str| Thermal::parse(s, b).err().unwrap_or_default();
        assert!(bad("[[class]]\nname = \"rock\"\nconduct = 2.0\ncapacity = 1.0\nblocks = [\"nothing\"]\n").contains("nothing"));
        assert!(bad("[[class]]\nname = \"rock\"\nconduct = 2.0\ncapacity = 1.0\nblocks = [\"air\"]\n").contains("'air'"), "air is no block of a class: refused, no panic");
        assert!(bad("[[class]]\nname = \"rock\"\nconduct = 0.0\ncapacity = 1.0\n").contains("'rock'"));
        assert!(bad("[[class]]\nname = \"a\"\nconduct = 1.0\ncapacity = 1.0\nblocks = [\"ice\"]\n[[class]]\nname = \"b\"\nconduct = 1.0\ncapacity = 1.0\nblocks = [\"ice\"]\n").contains("'ice'"));
        assert!(bad("[[class]]\nname = \"rock\"\nconduct = 2.0\ncapacity = 1.0\nsmell = 1\n").contains("smell"));
    }
}
