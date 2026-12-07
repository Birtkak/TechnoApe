//! Guides (ADR 0239): how-to scenes in `data/guides/*.toml`, a small diorama of blocks built up step by step with a
//! line of text a step, callouts that point at cells, highlighted cells and models put in a state. The client
//! plays them in its guide screen (client `guide.rs`); here are the file's rows, their checks and what the diorama
//! holds at a moment of a step.
use crate::blocks::{Registry, AIR};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Seconds between two cells a step puts or takes, and how long a put cell falls into its place.
pub const EVERY: f32 = 0.12;
pub const FALL: f32 = 0.3;
/// The most cells a diorama is on an axis.
pub const MAX_SIDE: i32 = 16;
/// The id of a guide's water cell (`block = "water"`): water is not a block (it is the liquid's), so the guide
/// screen draws this cell itself; no block has this id.
pub const WATER: u16 = u16::MAX;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGuide {
    title: String,
    #[serde(default)]
    of: Vec<String>,
    size: [i32; 3],
    #[serde(default)]
    floor: Option<String>,
    step: Vec<RawStep>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStep {
    text: String,
    #[serde(default)]
    place: Vec<RawPut>,
    #[serde(default)]
    remove: Vec<[i32; 3]>,
    #[serde(default)]
    callout: Vec<Callout>,
    #[serde(default)]
    highlight: Vec<[i32; 3]>,
    #[serde(default)]
    state: Vec<SetState>,
    #[serde(default)]
    wait: Option<f32>,
}

/// A cell, or with `to` the box of cells from `at` to `to` (both in), of a block (or `water`, `WATER`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPut {
    at: [i32; 3],
    #[serde(default)]
    to: Option<[i32; 3]>,
    block: String,
}

/// Text standing beside cell `at`, a line drawn to the cell.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Callout {
    pub at: [i32; 3],
    pub text: String,
}

/// The model in cell `at` plays its state `state` ("" its rest) from this step on.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SetState {
    pub at: [i32; 3],
    pub state: String,
}

/// One change a step makes, in order: a cell put (a block id) or taken (`AIR`).
pub type Change = ([i32; 3], u16);

pub struct Step {
    pub text: String,
    pub changes: Vec<Change>,
    pub callouts: Vec<Callout>,
    pub highlights: Vec<[i32; 3]>,
    pub states: Vec<SetState>,
    /// Seconds it plays: its changes, then the time to read its text (or the file's `wait`).
    pub length: f32,
}

pub struct Guide {
    /// Its file's name: `/guide <name>`.
    pub name: String,
    pub title: String,
    /// The blocks and items it is the guide of (their names).
    pub of: Vec<String>,
    /// Cells on x, y (up) and z; the floor lies under y = 0.
    pub size: [i32; 3],
    pub floor: Option<u16>,
    pub steps: Vec<Step>,
}

/// What the diorama holds at a moment: each cell's block and how far it has fallen into its place (1 there), the
/// models' states.
#[derive(Default, Debug, PartialEq)]
pub struct Scene {
    pub cells: BTreeMap<[i32; 3], (u16, f32)>,
    pub states: BTreeMap<[i32; 3], String>,
}

impl Guide {
    /// A guide from its file's text, its blocks by name in `blocks`; every cell inside `size`.
    pub fn parse(name: &str, text: &str, blocks: &Registry) -> Result<Guide, String> {
        let raw: RawGuide = toml::from_str(text).map_err(|e| e.to_string())?;
        if raw.size.iter().any(|&s| !(1..=MAX_SIDE).contains(&s)) {
            return Err(format!("size {:?}: 1..{MAX_SIDE} cells an axis", raw.size));
        }
        if raw.step.is_empty() {
            return Err("no [[step]]".into());
        }
        let block = |n: &str| if n == "water" { Ok(WATER) } else { blocks.placeable().find(|d| d.name == n).map(|d| d.id).ok_or_else(|| format!("no block '{n}' in data/blocks.toml")) };
        let inside = |c: [i32; 3], what: &str| (0..3).all(|a| (0..raw.size[a]).contains(&c[a])).then_some(()).ok_or_else(|| format!("{what} at {c:?}: outside the size {:?}", raw.size));
        let floor = raw.floor.as_deref().map(block).transpose()?;
        let mut steps = Vec::new();
        for (k, s) in raw.step.into_iter().enumerate() {
            let at = |e: String| format!("step {}: {e}", k + 1);
            let mut changes = Vec::new();
            for p in &s.place {
                let id = block(&p.block).map_err(at)?;
                let to = p.to.unwrap_or(p.at);
                for c in [p.at, to] {
                    inside(c, "place").map_err(at)?;
                }
                let (lo, hi) = ((0..3).map(|a| p.at[a].min(to[a])).collect::<Vec<_>>(), (0..3).map(|a| p.at[a].max(to[a])).collect::<Vec<_>>());
                // bottom up, so a wall rises
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        for x in lo[0]..=hi[0] {
                            changes.push(([x, y, z], id));
                        }
                    }
                }
            }
            for &c in &s.remove {
                inside(c, "remove").map_err(at)?;
                changes.push((c, AIR));
            }
            for c in s.callout.iter().map(|c| c.at).chain(s.highlight.iter().copied()).chain(s.state.iter().map(|c| c.at)) {
                inside(c, "a callout, highlight or state").map_err(at)?;
            }
            if s.text.trim().is_empty() {
                return Err(at("no text".into()));
            }
            if s.wait.is_some_and(|w| !(0.0..=60.0).contains(&w)) {
                return Err(at(format!("wait {:?}: 0 to 60 seconds", s.wait.unwrap())));
            }
            let read = s.wait.unwrap_or((1.5 + s.text.chars().count() as f32 / 18.0).min(8.0));
            // (the last change starts at `(n - 1) * EVERY` and lands `FALL` after it: a step with one change lasts
            // its fall and its reading time, not an empty slot too)
            let length = if changes.is_empty() { read } else { (changes.len() - 1) as f32 * EVERY + FALL + read };
            steps.push(Step { text: s.text, changes, callouts: s.callout, highlights: s.highlight, states: s.state, length });
        }
        Ok(Guide { name: name.into(), title: raw.title, of: raw.of, size: raw.size, floor, steps })
    }

    /// The diorama `t` seconds into step `k` (a later step's `t` past its end holds it at its end): every earlier
    /// step's changes made, this step's made one by one `EVERY` seconds apart, a put cell falling into its place
    /// over `FALL`.
    pub fn scene(&self, k: usize, t: f32) -> Scene {
        let mut s = Scene::default();
        for (j, step) in self.steps.iter().enumerate().take(k + 1) {
            let now = if j < k { f32::INFINITY } else { t };
            for (i, &(c, id)) in step.changes.iter().enumerate() {
                let from = i as f32 * EVERY;
                if now < from {
                    break;
                }
                if id == AIR {
                    s.cells.remove(&c);
                    s.states.remove(&c);
                } else {
                    s.cells.insert(c, (id, ((now - from) / FALL).min(1.0)));
                }
            }
            // (the states come once the last change has landed, not when its slot opened)
            let states_at = if step.changes.is_empty() { 0.0 } else { (step.changes.len() - 1) as f32 * EVERY + FALL };
            if now >= states_at {
                for st in &step.states {
                    match st.state.as_str() {
                        "" => s.states.remove(&st.at),
                        n => s.states.insert(st.at, n.to_string()),
                    };
                }
            }
        }
        s
    }
}

/// Every guide of `data/guides/`, by file name.
#[derive(Default)]
pub struct Guides(pub Vec<Guide>);

impl Guides {
    /// The guides of `dir`'s `*.toml` (a file refused is said on the error list, the rest kept); none without it.
    pub fn load(dir: &std::path::Path, blocks: &Registry) -> (Guides, Vec<String>) {
        let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
        files.sort();
        let (mut out, mut errs) = (Vec::new(), Vec::new());
        for p in files {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| Guide::parse(&name, &t, blocks)) {
                Ok(g) => out.push(g),
                Err(e) => errs.push(format!("{}: {e}", p.display())),
            }
        }
        (Guides(out), errs)
    }

    /// The guide by its file's name.
    pub fn named(&self, name: &str) -> Option<&Guide> {
        self.0.iter().find(|g| g.name.eq_ignore_ascii_case(name))
    }

    /// The guide of a block or an item, by its name.
    pub fn of(&self, thing: &str) -> Option<&Guide> {
        self.0.iter().find(|g| g.of.iter().any(|o| o == thing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;

    const SMALL: &str = r#"
title = "Two stones"
of = ["granite"]
size = [3, 2, 3]
floor = "dirt"

[[step]]
text = "A row"
place = [{ at = [0, 0, 1], to = [2, 0, 1], block = "granite" }]

[[step]]
text = "One taken, a lamp lit"
remove = [[1, 0, 1]]
callout = [{ at = [0, 0, 1], text = "this one" }]
highlight = [[2, 0, 1]]
state = [{ at = [2, 0, 1], state = "lit" }]
wait = 1.0
"#;

    #[test]
    fn a_guide_s_steps_read_in_order_with_boxes_spread_into_cells() {
        let g = Guide::parse("two", SMALL, &BLOCKS).unwrap();
        let granite = BLOCKS.id("granite");
        assert_eq!((g.title.as_str(), g.size, g.floor), ("Two stones", [3, 2, 3], Some(BLOCKS.id("dirt"))));
        assert_eq!(g.steps[0].changes, vec![([0, 0, 1], granite), ([1, 0, 1], granite), ([2, 0, 1], granite)]);
        assert_eq!(g.steps[1].changes, vec![([1, 0, 1], AIR)]);
        // three cells, their fall, then the text's reading time; the second its own wait
        assert!((g.steps[0].length - (2.0 * EVERY + FALL + 1.5 + 5.0 / 18.0)).abs() < 1e-4);
        assert!((g.steps[1].length - (FALL + 1.0)).abs() < 1e-4, "one change: its fall and its wait, no empty slot");
    }

    #[test]
    fn a_guide_outside_its_size_or_with_an_unknown_block_is_refused() {
        let bad = |from: &str, to: &str| Guide::parse("x", &SMALL.replace(from, to), &BLOCKS).err().unwrap_or_default();
        assert!(bad("to = [2, 0, 1]", "to = [3, 0, 1]").contains("outside"), "{}", bad("to = [2, 0, 1]", "to = [3, 0, 1]"));
        assert!(bad("block = \"granite\"", "block = \"cheese\"").contains("cheese"));
        assert!(bad("size = [3, 2, 3]", "size = [0, 2, 3]").contains("size"));
        assert!(bad("wait = 1.0", "wiat = 1.0").contains("wiat"), "an unknown key is an error");
        assert!(bad("wait = 1.0", "wait = -1.0").contains("wait"), "a wait under 0 is refused");
        assert!(bad("wait = 1.0", "wait = nan").contains("wait"), "and not a number");
    }

    /// Water is not a block, but a guide may draw it: `block = "water"` puts the guide's own water cell.
    #[test]
    fn a_guide_may_put_water() {
        let g = Guide::parse("w", &SMALL.replace("block = \"granite\"", "block = \"water\""), &BLOCKS).unwrap();
        assert_eq!(g.steps[0].changes[0], ([0, 0, 1], WATER));
        assert!(BLOCKS.get(WATER).is_none(), "no real block has the water cell's id");
    }

    #[test]
    fn a_step_builds_its_cells_one_by_one_and_each_falls_into_place() {
        let g = Guide::parse("two", SMALL, &BLOCKS).unwrap();
        let granite = BLOCKS.id("granite");
        assert!(g.scene(0, -0.01).cells.is_empty());
        let s = g.scene(0, EVERY * 1.5);
        assert_eq!(s.cells.len(), 2, "two put, the third not yet");
        assert_eq!(s.cells[&[0, 0, 1]], (granite, 1.0f32.min(EVERY * 1.5 / FALL)));
        assert!(s.cells[&[1, 0, 1]].1 < s.cells[&[0, 0, 1]].1, "the later one higher up");
        assert!(g.scene(0, 10.0).cells.values().all(|c| c.1 == 1.0));
    }

    #[test]
    fn stepping_on_keeps_earlier_steps_and_back_takes_them_away() {
        let g = Guide::parse("two", SMALL, &BLOCKS).unwrap();
        // step 2 at its start: all of step 1 made, its own taking not yet... at 0 its first change is made
        let s = g.scene(1, 0.0);
        assert_eq!(s.cells.keys().copied().collect::<Vec<_>>(), vec![[0, 0, 1], [2, 0, 1]]);
        assert!(s.states.is_empty(), "the state waits for the step's changes");
        assert_eq!(g.scene(1, FALL).states[&[2, 0, 1]], "lit");
        // back to step 1: the middle one is there again, the state gone
        let s = g.scene(0, f32::INFINITY);
        assert_eq!((s.cells.len(), s.states.len()), (3, 0));
    }

    /// The guides in data/guides/ all read, every block and item they are of exists, and every state they play is
    /// one of the model of the block in that cell.
    #[test]
    fn the_data_guides_read_and_their_states_are_their_models() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides");
        let (gs, errs) = Guides::load(&dir, &BLOCKS);
        assert!(errs.is_empty(), "{errs:?}");
        assert!(gs.named("crucible").is_some() && gs.named("controls").is_some());
        assert_eq!(gs.of("crucible").map(|g| g.name.as_str()), Some("crucible"));
        // the template is not loaded, but stays valid
        let t = std::fs::read_to_string(dir.join("templates/multiblock.toml")).unwrap();
        let t = Guide::parse("multiblock", &t, &BLOCKS).unwrap();
        assert!(gs.named("multiblock").is_none() && t.scene(2, f32::INFINITY).states.len() == 1);
        for g in &gs.0 {
            for o in &g.of {
                assert!(crate::items::ITEMS.named(o).is_some(), "{}: of '{o}', no such block or item", g.name);
            }
            for k in 0..g.steps.len() {
                let s = g.scene(k, f32::INFINITY);
                for (c, st) in &s.states {
                    let id = s.cells.get(c).unwrap_or_else(|| panic!("{} step {}: a state in an empty cell {c:?}", g.name, k + 1)).0;
                    let model = BLOCKS.get(id).and_then(|d| d.model.clone()).unwrap_or_else(|| panic!("{} step {}: a state on a block with no model", g.name, k + 1));
                    let text = std::fs::read_to_string(dir.join(format!("../models/{model}.toml"))).unwrap();
                    assert!(text.contains(&format!("name = \"{st}\"")), "{}: model {model} has no state '{st}'", g.name);
                }
            }
        }
    }
}
