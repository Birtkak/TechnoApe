//! Playtest starts ([draft]): `data/starts.toml`, each the beginning of an age or a step in one, with the gear, machines and materials an
//! ape would have by then, and the camp they stand in (`Start::camp`), laid out here and set in the world by the server's `/start`.
use crate::blocks::{AIR, BLOCKS};
use crate::items::{self, Slot, Stack, CHEST_SLOTS, HOTBAR, ITEMS, ROWS_AT, SLOTS};
use crate::journal::{Trigger, AGES, JOURNAL};
use crate::recipes::RECIPES;
use crate::structures::Structure;
use glam::IVec3;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

type Count = (String, u16);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    start: Vec<Row>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct ChestRow {
    label: String,
    things: Vec<Count>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    title: String,
    about: String,
    done_to: Option<String>,
    like: Option<String>,
    floor: Option<String>,
    cable: Option<String>,
    #[serde(default)]
    machines: Vec<Count>,
    #[serde(default)]
    without: Vec<String>,
    #[serde(default)]
    pieces: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    loads: BTreeMap<String, Vec<Count>>,
    #[serde(default)]
    wear: Vec<String>,
    #[serde(default)]
    hand: Vec<Count>,
    #[serde(default)]
    pack: Vec<Count>,
    #[serde(default)]
    chest: Vec<ChestRow>,
    #[serde(default)]
    pads: i32,
    #[serde(default)]
    loader: Vec<Count>,
    structure: Option<String>,
    probe: Option<String>,
    factory: Option<f64>,
}

pub struct Start {
    pub name: String,
    pub title: String,
    pub about: String,
    /// The journal's entries ticked at it, by index: every main one before it.
    pub done: Vec<usize>,
    /// Every slot of the ape: worn, in the hotbar and in the pack.
    pub slots: Vec<Slot>,
    pub chests: Vec<(String, Vec<Stack>)>,
    /// The body a probe of the player's lands on in the first seconds.
    pub probe: Option<String>,
    floor: u16,
    cable: Option<u16>,
    /// Each machine placed (a multiblock's interface: the whole of it), in the rows' order.
    machines: Vec<u16>,
    pieces: BTreeMap<u16, Vec<u16>>,
    loads: BTreeMap<u16, Vec<Stack>>,
    /// What stands behind the camp on its launch pads, by cell from its corner.
    yard: Vec<(IVec3, u16)>,
    /// What the fuel loaders at the pads' front edge hold.
    pub loader: Vec<Stack>,
    /// The huge factory in place of a camp (`megafactory`), at so many times its goals.
    pub factory: Option<f64>,
}

/// A camp laid out: every cell from its corner, x away from who stands at its front, y along the front, z up, 0 the first over the floor.
#[derive(Default)]
pub struct Camp {
    /// Its floor's sides along x and y; nothing: the start has no camp.
    pub size: [i32; 2],
    pub floor: u16,
    pub cells: Vec<(IVec3, u16)>,
    /// What lies in its chests and its machines (a furnace's slots).
    pub chests: Vec<(IVec3, Vec<Slot>)>,
    pub loads: Vec<(IVec3, Vec<Slot>)>,
    pub signs: Vec<(IVec3, String)>,
    /// Where the player stands, looking along x.
    pub stand: IVec3,
    /// The launch gantry, if it has one.
    pub gantry: Option<IVec3>,
    /// The recipes its assemblers are set to, and its robot stations, their stores full (`megafactory`).
    pub choices: Vec<(IVec3, String)>,
    pub stations: Vec<IVec3>,
    /// How uneven the ground it is set on may be, blocks; 0: a camp's own measure.
    pub rough: i32,
}

/// The most cells a row of machines is wide, and the free ones before each row.
const WIDE: i32 = 28;
const AISLE: i32 = 3;
/// The row of chests stands here, and the machines from here on.
const CHESTS_X: i32 = 3;
/// The most stacks a camp's fuel loader is given.
const LOADED: usize = 12;

fn stack((n, k): &Count) -> Result<Stack, String> {
    let id = ITEMS.named(n).ok_or(format!("'{n}' is no block or item"))?;
    if *k == 0 || *k > ITEMS.stack(id) {
        return Err(format!("{k} '{n}': a stack holds 1 to {}", ITEMS.stack(id)));
    }
    Ok(filled(Stack::new(id, *k)))
}

/// A full bucket holds its block of fluid; one of a bare number pours nothing.
fn filled(s: Stack) -> Stack {
    let full = ITEMS.get(s.item).is_some_and(|d| d.full.is_some());
    Stack { payload: if full { crate::liquid::U as u64 } else { s.payload }, ..s }
}

/// So many of each, in as many stacks as they take, `most` at the most.
fn stacks(v: &[Count], most: usize) -> Result<Vec<Stack>, String> {
    let mut out = Vec::new();
    for (n, k) in v {
        out.extend(items::stacks(ITEMS.named(n).ok_or(format!("'{n}' is no block or item"))?, *k as u32).map(filled));
    }
    if out.len() > most {
        return Err(format!("{} stacks where {most} fit", out.len()));
    }
    Ok(out)
}

fn block(n: &str) -> Result<u16, String> {
    BLOCKS.placeable().find(|d| d.name == n).map(|d| d.id).ok_or(format!("'{n}' is no block to place"))
}

/// Whether `m` is a thing a camp stands ready: a furnace of any kind, or a multiblock's interface.
fn machine(m: u16) -> bool {
    BLOCKS.get(m).is_some() && crate::multiblocks::formed(m).is_none() && (RECIPES.furnace(m).is_some() || crate::multiblocks::heart(m).is_some_and(|h| !h.2))
}

fn yard(r: &Row) -> Result<Vec<(IVec3, u16)>, String> {
    let Some(name) = &r.structure else {
        let pad = block("launch pad")?;
        return Ok((0..r.pads * r.pads).map(|k| (IVec3::new(k / r.pads, k % r.pads, 0), pad)).collect());
    };
    let text = match name.as_str() {
        "ship" => include_str!("../../../data/structures/ship.toml"),
        "large-ship" => include_str!("../../../data/structures/large-ship.toml"),
        _ => return Err(format!("structure '{name}': ship or large-ship")),
    };
    // (x along j, z along i, y up, as `/structure` stands one)
    let cells: Vec<(IVec3, u16)> = Structure::parse(name, text, &BLOCKS)?.blocks(&BLOCKS).into_iter().filter(|c| c.1 != AIR).map(|(d, m)| (IVec3::new(d[2], d[0], d[1]), m)).collect();
    let lo = cells.iter().fold(IVec3::MAX, |lo, c| lo.min(c.0));
    Ok(cells.into_iter().map(|(d, m)| (d - lo, m)).collect())
}

pub fn parse(text: &str) -> Result<Vec<Start>, String> {
    let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut out: Vec<Start> = Vec::new();
    for r in &f.start {
        let at = |e: String| format!("start '{}': {e}", r.name);
        if r.name.is_empty() || r.name.contains(char::is_whitespace) || out.iter().any(|s| s.name == r.name) {
            return Err(at("a name of one word, used once".into()));
        }
        out.push(start(r, &f.start).map_err(at)?);
    }
    Ok(out)
}

fn start(r: &Row, all: &[Row]) -> Result<Start, String> {
    let mut r = r.clone();
    if let Some(l) = &r.like {
        let o = all.iter().find(|o| o.name == *l && o.like.is_none()).ok_or(format!("like '{l}': another start that is like none"))?.clone();
        r.floor = r.floor.or(o.floor);
        r.cable = r.cable.or(o.cable);
        if r.machines.is_empty() {
            (r.machines, r.without, r.pieces, r.loads) = (o.machines, o.without, o.pieces, o.loads);
        }
    }
    // the journal's main entries before it: every one of an earlier age, and its own age's in the file's order
    let done: Vec<usize> = match &r.done_to {
        None => Vec::new(),
        Some(n) => {
            let to = JOURNAL.index(n).ok_or(format!("done_to '{n}' is no entry of the journal"))?;
            let age = |k: usize| AGES.iter().position(|a| *a == JOURNAL.entries[k].age);
            (0..JOURNAL.entries.len()).filter(|&k| k == to || JOURNAL.entries[k].main && age(k).is_some() && (age(k) < age(to) || age(k) == age(to) && k < to)).collect()
        }
    };
    let mut machines = Vec::new();
    for (n, k) in &r.machines {
        machines.extend(std::iter::repeat_n(block(n)?, *k as usize));
    }
    let every = r.without.iter().any(|n| n == "*");
    let without: Vec<u16> = r.without.iter().filter(|n| *n != "*").map(|n| block(n)).collect::<Result<_, _>>()?;
    if !every {
        for t in done.iter().flat_map(|k| &JOURNAL.entries[*k].known_by) {
            if let Trigger::Have(i) = *t {
                if machine(i) && !machines.contains(&i) && !without.contains(&i) {
                    machines.push(i);
                }
            }
        }
    }
    // (the deep ones last, so the small ones share their rows)
    machines.sort_by_key(|m| crate::multiblocks::heart(*m).map_or(0, |(p, ..)| p.cells(0).map(|c| c.0.x).max().unwrap_or(0)));
    let mut slots: Vec<Slot> = vec![None; SLOTS];
    for n in &r.wear {
        let id = ITEMS.named(n).ok_or(format!("wear '{n}' is no item"))?;
        let k = items::worn_at(id).filter(|k| slots[*k].is_none()).ok_or(format!("wear '{n}': nowhere to wear it"))?;
        slots[k] = Some(Stack::new(id, 1));
    }
    if r.hand.len() > HOTBAR {
        return Err(format!("hand holds {HOTBAR} stacks"));
    }
    for (k, c) in r.hand.iter().enumerate() {
        slots[k] = Some(stack(c)?);
    }
    for (k, s) in stacks(&r.pack, items::BASE_ROWS)?.into_iter().enumerate() {
        slots[ROWS_AT + k] = Some(s);
    }
    let mut chests = Vec::new();
    for c in &r.chest {
        if c.label.len() > crate::signs::WIDTH {
            return Err(format!("chest '{}': {} letters at most", c.label, crate::signs::WIDTH));
        }
        // (more than one chest holds: the next one beside it has the same label)
        let things = stacks(&c.things, usize::MAX).map_err(|e| format!("chest '{}': {e}", c.label))?;
        chests.extend(things.chunks(CHEST_SLOTS).map(|v| (c.label.clone(), v.to_vec())));
    }
    let mut pieces = BTreeMap::new();
    for (n, v) in &r.pieces {
        pieces.insert(block(n)?, v.iter().map(|p| block(p)).collect::<Result<_, _>>()?);
    }
    let mut loads = BTreeMap::new();
    for (n, v) in &r.loads {
        loads.insert(block(n)?, v.iter().map(stack).collect::<Result<_, _>>()?);
    }
    if r.probe.as_ref().is_some_and(|p| !crate::bodies::BODIES.iter().any(|b| b.name == *p && !b.gas())) {
        return Err("probe: a body with ground".into());
    }
    Ok(Start {
        done,
        slots,
        chests,
        floor: r.floor.as_deref().map_or(Ok(BLOCKS.id("planks")), block)?,
        cable: r.cable.as_deref().map(block).transpose()?,
        machines,
        pieces,
        loads,
        yard: yard(&r)?,
        loader: stacks(&r.loader, usize::MAX)?,
        factory: r.factory,
        name: r.name,
        title: r.title,
        about: r.about,
        probe: r.probe,
    })
}

impl Start {
    /// The cells of machine `m` from its front's bottom left, and its heart's among them.
    fn built(&self, m: u16) -> (Vec<(IVec3, u16)>, IVec3) {
        let Some((p, ..)) = crate::multiblocks::heart(m) else { return (vec![(IVec3::ZERO, m)], IVec3::ZERO) };
        let lo = p.cells(0).fold(IVec3::MAX, |lo, c| lo.min(c.0));
        let mut cells: Vec<_> = p.cells(0).map(|(d, ps)| (d - lo, ps)).collect();
        // (the front's bottom row first: the pieces asked for go where the cable runs under them)
        cells.sort_by_key(|(d, _)| (d.z, d.x, d.y));
        let mut asked: Vec<u16> = self.pieces.get(&m).cloned().unwrap_or_default();
        let put = cells.into_iter().map(|(d, ps)| match asked.iter().position(|a| d != -lo && ps.iter().any(|q| q.placed(0) == *a)) {
            Some(k) => (d, asked.remove(k)),
            None => (d, ps[0].placed(0)),
        });
        (put.collect(), -lo)
    }

    /// What lies in machine `m`: its fuel in the fuel slot, the rest in its inputs.
    fn load(&self, m: u16) -> Option<Vec<Slot>> {
        let formed = crate::multiblocks::heart(m).map_or(m, |(p, ..)| p.cells[0].1[0].formed(0));
        let def = RECIPES.furnace(formed)?;
        let mut slots = crate::furnace::Furnace::default().slots;
        let mut ins = crate::furnace::INS.into_iter();
        for s in self.loads.get(&m)? {
            let k = if def.fuel(&RECIPES, s.item).is_some() { crate::furnace::FUEL } else { ins.next()? };
            slots[k] = Some(*s);
        }
        Some(slots)
    }

    /// The camp: a row of chests at its front (`kept`, what the player had, in more of them), the machines in rows behind it with their
    /// fronts to it, one cable under each row's front and one that joins the rows, lamps in the floor, and the yard at the back.
    pub fn camp(&self, kept: &[Stack]) -> Camp {
        if let Some(size) = self.factory {
            return crate::megafactory::build(size, kept);
        }
        let mut c = Camp { floor: self.floor, stand: IVec3::new(1, 4, 0), ..Camp::default() };
        let (chest, sign) = (BLOCKS.id("chest"), BLOCKS.id("wooden sign"));
        let mut chests = self.chests.clone();
        chests.extend(kept.chunks(CHEST_SLOTS).map(|v| ("What you had".to_string(), v.to_vec())));
        if chests.is_empty() && self.machines.is_empty() && self.yard.is_empty() {
            return c;
        }
        // (with one chest the floor still reaches past who stands on it)
        c.size[1] = c.stand.y + 2;
        for (k, (label, things)) in chests.into_iter().enumerate() {
            let at = IVec3::new(CHESTS_X, 1 + 2 * k as i32, 0);
            c.cells.extend([(at, chest), (at + IVec3::Z, sign)]);
            c.chests.push((at, things.into_iter().map(Some).chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()));
            c.signs.push((at + IVec3::Z, label));
            c.size[1] = c.size[1].max(at.y + 2);
        }
        let (mut x, mut y, mut deep) = (CHESTS_X + 1 + AISLE, 1, 0);
        let mut rows = Vec::new();
        for &m in &self.machines {
            let (cells, heart) = self.built(m);
            let size = cells.iter().fold(IVec3::ZERO, |s, c| s.max(c.0 + IVec3::ONE));
            if y > 1 && y + size.y > WIDE {
                rows.push((x, y - 1));
                (x, y, deep) = (x + deep + AISLE, 1, 0);
            }
            let at = IVec3::new(x, y, 0);
            c.cells.extend(cells.iter().map(|(d, b)| (at + *d, *b)));
            if let Some(slots) = self.load(m) {
                c.loads.push((at + heart, slots));
            }
            if m == BLOCKS.id("launch gantry") {
                c.gantry = Some(at);
            }
            (y, deep) = (y + size.y + 1, deep.max(size.x));
            c.size[1] = c.size[1].max(y);
        }
        if deep > 0 {
            rows.push((x, y - 1));
            x += deep;
        }
        if let (Some(m), Some(&(first, _)), Some(&(last, _))) = (self.cable, rows.first(), rows.last()) {
            c.cells.extend((first..=last).map(|x| (IVec3::new(x, 0, -1), m)));
            c.cells.extend(rows.iter().flat_map(|&(x, w)| (1..w).map(move |y| (IVec3::new(x, y, -1), m))));
        }
        let mut end = x.max(CHESTS_X + 1) + 1;
        if !self.yard.is_empty() {
            let at = IVec3::new(end + 1, 1, 0);
            c.cells.extend(self.yard.iter().map(|(d, b)| (at + *d, *b)));
            // (a ship that stands ready has oxygen in its life support: a suit's battery does not last the way to Luna)
            let (unit, tank) = (BLOCKS.id("ship life support"), Stack::new(ITEMS.named("oxygen tank").expect("in items.toml"), 1));
            for (d, _) in self.yard.iter().filter(|b| b.1 == unit) {
                c.chests.push((at + *d, std::iter::once(Some(tank)).chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()));
            }
            // (fuel loaders on the ground from the middle of the pads' front edge on, each with room left for its empties)
            let wide = self.yard.iter().map(|c| c.0.y).max().unwrap_or(0);
            for (k, v) in self.loader.chunks(LOADED).enumerate() {
                let edge = at + IVec3::new(-1, wide / 2 + k as i32, 0);
                c.cells.push((edge, BLOCKS.id("fuel loader")));
                c.chests.push((edge, v.iter().copied().map(Some).chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()));
            }
            let far = self.yard.iter().fold(IVec3::ZERO, |s, c| s.max(c.0));
            end = at.x + far.x + 2;
            c.size[1] = c.size[1].max(at.y + far.y + 2);
        }
        c.size[0] = end;
        let lamp = BLOCKS.id("lamp");
        let taken: std::collections::HashSet<IVec3> = c.cells.iter().map(|c| c.0).collect();
        c.cells.extend((0..c.size[0]).flat_map(|x| (0..c.size[1]).map(move |y| IVec3::new(x, y, -1))).filter(|d| d.x % 6 == 5 && d.y % 6 == 2 && !taken.contains(d)).map(|d| (d, lamp)));
        c
    }
}

pub fn named(name: &str) -> Option<&'static Start> {
    STARTS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

pub static STARTS: LazyLock<Vec<Start>> = LazyLock::new(|| parse(include_str!("../../../data/starts.toml")).unwrap_or_else(|e| panic!("data/starts.toml: {e}")));

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// The file reads, and in every camp each block has a cell of its own inside the floor, every chest and load stands on its block, and the
    /// player has room. (The huge factory has a test of its own: `megafactory`.)
    #[test]
    fn every_camp_is_laid_out_without_two_things_in_one_cell() {
        for s in STARTS.iter().filter(|s| s.factory.is_none()) {
            for n in [1, 18, 19] {
                let c = s.camp(&vec![Stack::new(BLOCKS.id("dirt"), 1); n]);
                assert!(c.stand.x < c.size[0] && c.stand.y < c.size[1], "{}: {n} stacks kept, and one stands off the floor", s.name);
            }
            for st in s.chests.iter().flat_map(|c| &c.1).chain(s.slots.iter().flatten()) {
                assert!(ITEMS.get(st.item).is_none_or(|d| d.full.is_none()) || ITEMS.held_fluid(*st).unwrap().1 > 0, "{}: an empty '{}'", s.name, ITEMS.name(st.item));
            }
            let kept = vec![Stack::new(BLOCKS.id("dirt"), 1); 40];
            let c = s.camp(&kept);
            println!("{}: {:?}, {} cells, {} machines, {} ticks", s.name, c.size, c.cells.len(), s.machines.len(), s.done.len());
            let at: HashMap<IVec3, u16> = c.cells.iter().copied().collect();
            assert_eq!(at.len(), c.cells.len(), "{}: two things in a cell", s.name);
            assert!(at.keys().all(|d| (0..c.size[0]).contains(&d.x) && (0..c.size[1]).contains(&d.y) && d.z >= -1), "{}: off its floor", s.name);
            assert!(c.chests.iter().all(|(d, _)| [BLOCKS.id("chest"), BLOCKS.id("fuel loader"), BLOCKS.id("ship life support")].contains(&at[d])) && c.loads.iter().all(|(d, _)| machine(at[d])));
            assert_eq!(c.loads.len(), s.machines.iter().filter(|m| s.loads.contains_key(m)).count(), "{}: a load found its machine", s.name);
            assert!((0..2).all(|z| !at.contains_key(&(c.stand + IVec3::Z * z))));
            assert!(c.chests.iter().flat_map(|c| c.1.iter().flatten()).filter(|s| s.item == BLOCKS.id("dirt")).count() == 40, "{}: all the player had is kept", s.name);
        }
        assert_eq!(named("steam").unwrap().camp(&[]).size, [0, 0], "bare hands: no camp");
    }

    /// Each start ticks more of the journal than the one before it, and stands every machine the ticked entries are about, but those left out.
    #[test]
    fn the_starts_go_on_through_the_journal_and_stand_its_machines() {
        let camps: Vec<&Start> = STARTS.iter().filter(|s| s.factory.is_none()).collect();
        for w in camps.windows(2) {
            let (a, b): (HashSet<_>, HashSet<_>) = (w[0].done.iter().collect(), w[1].done.iter().collect());
            assert!(a.is_subset(&b) && a.len() < b.len(), "{} after {}", w[1].name, w[0].name);
        }
        let space = named("space").unwrap();
        for m in ["machine works interface", "rocket works interface", "induction furnace interface", "assembler", "cryocooler"] {
            assert!(space.machines.contains(&BLOCKS.id(m)), "{m}");
        }
    }

    #[test]
    fn a_wrong_row_says_what_is_wrong() {
        let bad = |line: &str| parse(&format!("[[start]]\nname = \"a\"\ntitle = \"A\"\nabout = \"b\"\n{line}\n")).err().unwrap_or_default();
        assert!(bad("machines = [[\"cheese press\", 1]]").contains("cheese press"));
        assert!(bad("hand = [[\"iron pick\", 2]]").contains("iron pick"));
        assert!(bad("done_to = \"nowhere\"").contains("nowhere"));
        assert!(bad("wear = [\"stick\"]").contains("nowhere to wear"));
        assert!(bad("like = \"b\"").contains("like"));
        assert!(bad("colour = 3").contains("colour"));
    }
}
