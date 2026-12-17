//! Guides (ADR 0239): how-to scenes in `data/guides/*.toml`, a small diorama of blocks built up step by step with a
//! line of text a step, callouts that point at cells, highlighted cells and models put in a state. The client
//! plays them in its guide screen (client `guide.rs`); here are the file's rows, their checks and what the diorama
//! holds at a moment of a step.
use crate::blocks::{Registry, AIR};
use glam::IVec3;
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
    group: String,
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

/// Text standing beside cell `at`, a line drawn to the cell; over it, as pictures, what goes in there (`from`) and what comes of it
/// (`to`), each an item's name, with its count before it if more than one ("3 stick").
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Callout {
    pub at: [i32; 3],
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub from: Vec<String>,
    #[serde(default)]
    pub to: Vec<String>,
}

/// An item and its count from a callout's "3 stick".
pub fn counted(s: &str) -> Option<(u16, u32)> {
    let items = &crate::items::ITEMS;
    let split = s.split_once(' ').and_then(|(n, rest)| Some((items.named(rest)?, n.parse().ok()?)));
    split.or_else(|| Some((items.named(s)?, 1)))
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
    /// Its changes are all made at once, with no fall: a multiblock forming.
    pub formed: bool,
    /// Seconds it plays: its changes, then the time to read its text (or the file's `wait`).
    pub length: f32,
}

/// The groups of the guides' list, in its order.
pub const GROUPS: [&str; 5] = ["Basics", "Fire and metal", "Machines", "Steam", "Electricity"];

pub struct Guide {
    /// Its file's name: `/guide <name>`.
    pub name: String,
    pub title: String,
    /// Which of `GROUPS` it is listed under.
    pub group: usize,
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
        let group = GROUPS.iter().position(|g| *g == raw.group).ok_or_else(|| format!("group '{}': one of {GROUPS:?}", raw.group))?;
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
            for c in &s.callout {
                if let Some(n) = c.from.iter().chain(&c.to).find(|n| counted(n).is_none()) {
                    return Err(at(format!("a callout's '{n}': no such item")));
                }
            }
            if s.text.trim().is_empty() {
                return Err(at("no text".into()));
            }
            if s.wait.is_some_and(|w| !(0.0..=60.0).contains(&w)) {
                return Err(at(format!("wait {:?}: 0 to 60 seconds", s.wait.unwrap())));
            }
            let length = length(changes.len(), &s.text, s.wait);
            steps.push(Step { text: s.text, changes, callouts: s.callout, highlights: s.highlight, states: s.state, formed: false, length });
        }
        Ok(Guide { name: name.into(), title: raw.title, group, of: raw.of, size: raw.size, floor, steps })
    }

    /// The guide drawn from multiblock `p`'s row (ADR 0429): named as the row with hyphens, of its placed pieces that are items; a
    /// step a layer from the bottom, one that marks its ports and sets in each the other piece it takes, one with every cell
    /// formed, and its row's own lines on how it is run. A cell of floor lies free all round it.
    pub fn of_pattern(p: &crate::multiblocks::Pattern, blocks: &Registry) -> Guide {
        let name = |m: u16| blocks.get(m).and_then(|d| blocks.get(d.upright())).map_or("?".to_string(), |d| d.name.clone());
        // (turned so its front is on a side the picture shows)
        let t = if p.turns() == 4 { 2 } else { 0 };
        let (lo, hi) = p.cells(t).fold((IVec3::MAX, IVec3::MIN), |(lo, hi), (d, _)| (lo.min(d), hi.max(d)));
        // (the pattern's up is the guide's y, the grid's j its x and its i its z, as a cell's model has them)
        let cell = |d: IVec3| [d.y - lo.y + 1, d.z - lo.z, d.x - lo.x + 1];
        let step = |text: String, changes: Vec<Change>, callouts: Vec<Callout>, highlights: Vec<[i32; 3]>| Step { length: length(changes.len(), &text, None), text, changes, callouts, highlights, states: Vec::new(), formed: false };
        let mut steps = Vec::new();
        for z in lo.z..=hi.z {
            let mut layer: Vec<(IVec3, u16)> = p.cells(t).filter(|(d, _)| d.z == z).map(|(d, ps)| (d, ps[0].placed(t))).collect();
            layer.sort_by_key(|(d, _)| (d.y, d.x));
            let mut counts: Vec<(u16, usize)> = Vec::new();
            for &(_, m) in &layer {
                match counts.iter_mut().find(|c| c.0 == m) {
                    Some(c) => c.1 += 1,
                    None => counts.push((m, 1)),
                }
            }
            let list = counts.iter().map(|&(m, n)| format!("{n} {}", name(m))).collect::<Vec<_>>().join(" and ");
            let heart = layer.iter().find(|c| c.0 == IVec3::ZERO).map(|c| Callout { at: cell(c.0), text: name(c.1), from: Vec::new(), to: Vec::new() });
            steps.push(step(format!("Layer {} of {}: {list}.", z - lo.z + 1, hi.z - lo.z + 1), layer.iter().map(|&(d, m)| (cell(d), m)).collect(), heart.into_iter().collect(), Vec::new()));
        }
        // (a port's first piece is the plain one the layers were built of; of the others one each, on the sides the picture shows, in the
        // middle of the top, then further down: cells with one side open, a bottom lying on the ground)
        let ports = |d: IVec3| p.cells(t).find(|c| c.0 == d).map_or(&[][..], |c| c.1).iter().skip(1);
        let held = |d: IVec3| p.cells(t).any(|c| c.0 == d);
        let mut spots: Vec<IVec3> = p.cells(t).map(|c| c.0).filter(|&d| {
            let open = |s: IVec3| !held(d + s);
            ports(d).len() > 0 && !open(IVec3::NEG_X) && !open(IVec3::NEG_Y) && [IVec3::X, IVec3::Y, IVec3::Z].into_iter().filter(|s| open(*s)).count() == 1
        }).collect();
        spots.sort_by_key(|d| (-d.z, -d.y, d.x));
        let mut parts: Vec<(IVec3, &crate::multiblocks::Piece)> = Vec::new();
        for d in spots {
            parts.extend(ports(d).find(|q| parts.iter().all(|o| o.1.placed != q.placed)).map(|q| (d, q)));
        }
        if !parts.is_empty() {
            let text = "Swap any outer casing for a part: as many as you like, wherever you like. It stays one machine.";
            let calls = parts.iter().map(|(d, q)| Callout { at: cell(*d), text: name(q.placed(t)), from: Vec::new(), to: Vec::new() }).collect();
            steps.push(step(text.into(), parts.iter().map(|(d, q)| (cell(*d), q.placed(t))).collect(), calls, Vec::new()));
        }
        let formed: Vec<Change> = p.cells(t).map(|(d, ps)| (cell(d), parts.iter().find(|o| o.0 == d).map_or(&ps[0], |o| o.1).formed(t))).collect();
        // (formed all at once, as in the world: no cell falls in again)
        let text = format!("With its last piece in place it is a {}. Take one piece out and it stops until you put one back.", p.name);
        steps.push(Step { formed: true, length: length(0, &text, None), ..step(text, formed, Vec::new(), Vec::new()) });
        steps.extend(p.guide.iter().map(|t| step(t.clone(), Vec::new(), Vec::new(), Vec::new())));
        let mut of: Vec<String> = p.cells.iter().flat_map(|c| c.1.iter().map(|q| name(q.placed[0]))).filter(|n| crate::items::ITEMS.named(n).is_some()).collect();
        of.sort();
        of.dedup();
        let size = hi - lo + IVec3::ONE;
        let title = p.name[..1].to_uppercase() + &p.name[1..];
        Guide { name: p.name.replace(' ', "-"), title, of, group: GROUPS.iter().position(|g| *g == "Steam").unwrap(), size: [size.y + 2, size.z, size.x + 2], floor: blocks.placeable().find(|d| d.name == "grass").map(|d| d.id), steps }
    }

    /// The diorama `t` seconds into step `k` (a later step's `t` past its end holds it at its end): every earlier
    /// step's changes made, this step's made one by one `EVERY` seconds apart, a put cell falling into its place
    /// over `FALL`.
    pub fn scene(&self, k: usize, t: f32) -> Scene {
        let mut s = Scene::default();
        for (j, step) in self.steps.iter().enumerate().take(k + 1) {
            let now = if j < k { f32::INFINITY } else { t };
            for (i, &(c, id)) in step.changes.iter().enumerate() {
                let (from, fall) = if step.formed { (0.0, 0.0) } else { (i as f32 * EVERY, FALL) };
                if now < from {
                    break;
                }
                if id == AIR {
                    s.cells.remove(&c);
                    s.states.remove(&c);
                } else {
                    s.cells.insert(c, (id, if fall == 0.0 { 1.0 } else { ((now - from) / fall).min(1.0) }));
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

/// Seconds a step of `n` changes and `text` plays: its changes, then the time to read its text (or its `wait`).
fn length(n: usize, text: &str, wait: Option<f32>) -> f32 {
    let read = wait.unwrap_or((1.5 + text.chars().count() as f32 / 18.0).min(8.0));
    // (the last change starts at `(n - 1) * EVERY` and lands `FALL` after it: a step with one change lasts its fall and its
    // reading time, not an empty slot too)
    if n == 0 { read } else { (n - 1) as f32 * EVERY + FALL + read }
}

/// Every guide of `data/guides/`, by file name, and one drawn from each multiblock that has no file of its name.
#[derive(Default)]
pub struct Guides(pub Vec<Guide>);

impl Guides {
    /// The guides of `dir`'s `*.toml` (a file refused is said on the error list, the rest kept), and the multiblocks' drawn ones.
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
        for p in &crate::multiblocks::MULTIBLOCKS.rows {
            if !out.iter().any(|g: &Guide| g.name.eq_ignore_ascii_case(&p.name.replace(' ', "-"))) {
                out.push(Guide::of_pattern(p, blocks));
            }
        }
        // (the list's order: by group, then title, the keys' guide first of all)
        out.sort_by_key(|g| (g.group, g.name != "controls", g.title.to_lowercase()));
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
group = "Basics"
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
        assert!(bad("text = \"this one\"", "from = [\"3 cheese\"]").contains("3 cheese"));
        assert_eq!((counted("3 stick"), counted("stick")), (crate::items::ITEMS.named("stick").map(|i| (i, 3)), crate::items::ITEMS.named("stick").map(|i| (i, 1))));
        assert!(bad("size = [3, 2, 3]", "size = [0, 2, 3]").contains("size"));
        assert!(bad("group = \"Basics\"", "group = \"Cheese\"").contains("Cheese"));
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

    /// The steel boiler has a guide drawn from its row: a step a layer, its port, and the 27 cells formed at the end; holding a
    /// casing finds it.
    #[test]
    fn the_steel_boiler_s_guide_is_drawn_from_its_row() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides");
        let (gs, _) = Guides::load(&dir, &BLOCKS);
        let g = gs.named("steel-boiler").unwrap();
        assert_eq!((g.title.as_str(), g.size, g.steps.len()), ("Steel boiler", [5, 3, 5], 10));
        assert_eq!(gs.of("boiler casing").map(|g| g.name.as_str()), Some("steel-boiler"));
        assert!(g.of.contains(&"steel boiler interface".to_string()) && g.of.contains(&"safety valve".to_string()));
        assert!(g.steps[0].text.contains("8 boiler casing") && g.steps[0].text.contains("1 steel boiler interface"), "{}", g.steps[0].text);
        let ports: Vec<&str> = g.steps[3].callouts.iter().map(|c| c.text.as_str()).collect();
        assert!(ports.contains(&"safety valve") && ports.contains(&"boiler intake") && ports.contains(&"generator"), "{ports:?}");
        let last = g.scene(g.steps.len() - 1, f32::INFINITY);
        assert_eq!(last.cells.len(), 27);
        assert_eq!(last.cells[&[2, 0, 3]].0, BLOCKS.id("steel boiler 2"), "its front on the side the picture shows");
        assert_eq!(last.cells.values().filter(|c| c.0 == BLOCKS.id("boiler generator")).count(), 1, "one of each part");
        assert!(g.scene(4, 0.0).cells.values().all(|c| c.1 == 1.0), "it forms at once");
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
