//! The journal (docs/design/journal.md, ADR 0150): the entries are `data/journal.toml`'s rows, checked at load,
//! and the recipes' pages. Every entry is readable from the start (draft ADR journal-open): nothing is noticed, learned or
//! unlocked by doing or seeing; the rows' triggers and `points_at` are still read and checked, so the data and the
//! saves that name states load, but they gate nothing. An entry is ticked as done once an ape has had one of
//! its `known_by` things (ADR 0405): a mark in the book, no more.
use std::collections::HashMap;
use crate::blocks::BLOCKS;
use crate::bodies::BODIES;
use crate::items::Items;
use crate::world::{World, AIR_TOP_M, INERTIAL};
use serde::{Deserialize, Serialize};

/// An entry's state for one ape: `Known` is done, ticked in the book (ADR 0405); `Unknown` not yet. `Noticed`
/// is only in saves from before ADR 0302 and counts as not done.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum State {
    #[default]
    Unknown,
    /// Its question shows.
    Noticed,
    /// Its text shows.
    Known,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Unknown => "unknown",
            State::Noticed => "noticed",
            State::Known => "known",
        }
    }

    pub fn named(s: &str) -> Option<State> {
        [State::Unknown, State::Noticed, State::Known].into_iter().find(|t| t.name() == s)
    }
}

/// The ages an entry may belong to (docs/design/progression.md); past the last, landing on Luna, each world has a part of its own (`world`).
pub const AGES: [&str; 4] = ["steam", "electric", "compute", "space"];

/// The world an entry's `age` names, when it is no age but a body's own part of the journal: its row in data/bodies.toml.
pub fn world(age: &str) -> Option<usize> {
    BODIES.iter().position(|b| b.name == age)
}

/// How far on an entry's `age` is: the ages in order, then the worlds' parts together (the file's order tells them apart); None: recipes.
pub fn rank(age: &str) -> Option<usize> {
    AGES.iter().position(|a| *a == age).or(world(age).map(|_| AGES.len()))
}

/// The bodies as they are listed: the planets from the sun outwards, each with its moons after it, nearest first.
pub fn worlds() -> Vec<usize> {
    let far = |b: usize| match (BODIES[b].sun, BODIES[b].orbit) {
        // (the sun's distance is told in the body's own radii)
        (Some(s), _) => s / BODIES[b].size.unwrap_or(1.0),
        (_, o) => o.map_or(0.0, |o| o.0),
    };
    let round = |p: Option<usize>| {
        let mut v: Vec<usize> = (0..BODIES.len()).filter(|&b| BODIES[b].parent == p).collect();
        v.sort_by(|&a, &b| far(a).total_cmp(&far(b)));
        v
    };
    round(None).into_iter().flat_map(|p| std::iter::once(p).chain(round(Some(p)))).collect()
}

/// What raises an entry, resolved at load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// `look:block:<name>`: the crosshair on that block.
    Look(u16),
    /// `have:<name>`: that block or item in the slots.
    Have(u16),
    /// `at:space` or `at:<body>`: standing there (the server's `places`, once a second).
    At(Place),
}

/// A place an entry may send an ape to ([draft], the space age's guide).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    /// Over the top of the home's air (`world::AIR_TOP_M`).
    Space,
    /// On that body's ground, or in a ship set down on it (its row in data/bodies.toml).
    Body(usize),
}

impl Place {
    fn named(w: &str) -> Option<Place> {
        if w == "space" {
            return Some(Place::Space);
        }
        BODIES.iter().position(|b| b.name == w && !b.gas()).map(Place::Body)
    }

    /// The goal in words: what the book and the HUD's card say to do.
    pub fn goal(self) -> String {
        match self {
            Place::Space => "Fly above the air".into(),
            Place::Body(i) => format!("Land on {}", BODIES[i].name),
        }
    }
}

/// How near its ground an ape is on a body, m: on it, or up in a ship that stands there.
pub const LANDED_M: f64 = 48.0;

/// The places a position (shared coordinates) is at: above the home's air, or down on another body or home. Asks for the
/// ground's height, so once a second an ape at most.
pub fn places(w: &World, p: glam::DVec3) -> Option<Place> {
    // (the Indigenti's city has bodies of its own, none of the journal's)
    if w.bodies.first().is_some_and(|b| b.city.is_some()) {
        return None;
    }
    let f = w.frame_at(p);
    if let Some(b) = w.bodies.get(f).filter(|b| !b.gas) {
        let up = p - b.centre;
        if up.length() > 0.0 && up.length() < b.height(up.normalize()) + LANDED_M {
            return Some(Place::Body(f));
        }
    }
    // (another body's thin air is not the home's: only the way up from home is "space")
    let far = f == INERTIAL || f == 0;
    (far && w.over_air(p) > AIR_TOP_M).then_some(Place::Space)
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub was: Option<String>,
    pub age: String,
    pub title: String,
    pub question: String,
    pub text: String,
    /// Having a `have:` thing of `known_by` ticks the entry done (ADR 0405); gates nothing.
    pub noticed_by: Vec<Trigger>,
    pub known_by: Vec<Trigger>,
    /// The entries its page leads to, by index.
    pub points_at: Vec<usize>,
    /// The book's map (ADR 0403): its group (node colour, by index in `Journal::groups`), the item its node shows
    /// (`icon`, else the first `known_by`), and its cell (column, row): `at`, else a shelf place under the placed ones.
    pub group: Option<usize>,
    pub icon: Option<u16>,
    pub at: [i32; 2],
    /// On its age's main path (`main = true`, ADR 0408): framed in gold; others are optional.
    pub main: bool,
    /// Done, it ends an age and begins the next (the row's `ends` and `begins`, the ages' names as shown): the age-over pop-up ([draft]).
    pub age_over: Option<(String, String)>,
    /// What to have along or built before it, and how many: the page's and the goal card's list ("BRING"). Gates nothing.
    pub bring: Vec<(u16, u16)>,
    /// Where the thing to find lies, in a few words for the goal's card (`lies`); empty: not said.
    pub lies: String,
    /// Further blocks and items its text is about, which tick nothing: the guide key on one opens this page ([draft]).
    pub explains: Vec<u16>,
}

impl Entry {
    /// The place it sends an ape to, if any (`at:` in `known_by`).
    pub fn place(&self) -> Option<Place> {
        self.known_by.iter().find_map(|t| match *t {
            Trigger::At(p) => Some(p),
            _ => None,
        })
    }
}

/// A group of entries: its name in the rows, its title in the book's legend and the colour of its nodes.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub title: String,
    pub colour: [u8; 3],
}

/// Columns of the shelf the entries without a place of their own stand on.
pub const SHELF: i32 = 12;

/// Unplaced entries (`at` below zero) go on the shelf: rows of `SHELF` under their age's, in list order.
fn shelve(entries: &mut [Entry]) {
    let mut ages: Vec<String> = Vec::new();
    for e in entries.iter().filter(|e| e.at[1] < 0) {
        if !ages.contains(&e.age) {
            ages.push(e.age.clone());
        }
    }
    for age in ages {
        let row0 = entries.iter().filter(|e| e.age == age).map(|e| e.at[1] + 1).max().unwrap_or(0).max(0);
        for (n, e) in entries.iter_mut().filter(|e| e.age == age && e.at[1] < 0).enumerate() {
            e.at = [n as i32 % SHELF, row0 + n as i32 / SHELF];
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    /// Its name before a rename: a save's tick under it still counts (`Journal::load`).
    was: Option<String>,
    age: String,
    title: String,
    question: String,
    text: String,
    #[serde(default)]
    noticed_by: Vec<String>,
    #[serde(default)]
    known_by: Vec<String>,
    #[serde(default)]
    points_at: Vec<String>,
    group: Option<String>,
    icon: Option<String>,
    at: Option<[i32; 2]>,
    #[serde(default)]
    main: bool,
    ends: Option<String>,
    begins: Option<String>,
    #[serde(default)]
    bring: Vec<(String, u16)>,
    #[serde(default)]
    lies: String,
    #[serde(default)]
    explains: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    group: Vec<Group>,
    entry: Vec<Row>,
}

pub struct Journal {
    pub entries: Vec<Entry>,
    pub groups: Vec<Group>,
    /// The entries a thing ticks as done when an ape has it (`had`), by index.
    have: HashMap<u16, Vec<usize>>,
    /// The entries a place ticks when an ape is there (`been`), by index.
    at: HashMap<Place, Vec<usize>>,
}

/// `Journal::have` of these entries: each `have:` of `known_by`.
/// shortcut: a `look:` in `known_by` ticks nothing (no row has one), when a row needs a tick by looking.
fn ticked_by(entries: &[Entry]) -> HashMap<u16, Vec<usize>> {
    let mut have: HashMap<u16, Vec<usize>> = HashMap::new();
    for (k, e) in entries.iter().enumerate() {
        for t in &e.known_by {
            if let Trigger::Have(i) = *t {
                have.entry(i).or_default().push(k);
            }
        }
    }
    have
}

/// `Journal::at` of these entries: each `at:` of `known_by`.
fn ticked_at(entries: &[Entry]) -> HashMap<Place, Vec<usize>> {
    let mut at: HashMap<Place, Vec<usize>> = HashMap::new();
    for (k, e) in entries.iter().enumerate() {
        for t in &e.known_by {
            if let Trigger::At(p) = *t {
                at.entry(p).or_default().push(k);
            }
        }
    }
    at
}

impl Journal {
    /// Reads and checks the entries: names unique, an age of `AGES` or a body's name, words in every text, every trigger of a
    /// kind built so far naming a block or item there is, every `points_at` another entry, a `group` one of the
    /// file's, an `icon` a block or item, and an `at` a cell no other entry of its age stands on.
    pub fn parse(text: &str, items: &Items) -> Result<Journal, String> {
        let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let index = |n: &str| f.entry.iter().position(|r| r.name == n);
        let trigger = |t: &str| -> Result<Trigger, String> {
            let (kind, what) = t.split_once(':').ok_or(format!("trigger '{t}' has no kind (look:, have:, at:)"))?;
            match kind {
                "look" => {
                    let name = what.strip_prefix("block:").ok_or(format!("trigger '{t}': look: names a block, as look:block:clay"))?;
                    BLOCKS.placeable().find(|d| d.name == name).map(|d| Trigger::Look(d.id)).ok_or(format!("trigger '{t}': data/blocks.toml has no block '{name}'"))
                }
                // `named` reads '_' as a space for typed commands (/give flint_pick); the file writes names as
                // data/items.toml does, so a search for a row by its name finds its triggers
                "have" if what.contains('_') => Err(format!("trigger '{t}': write the name as data/items.toml does, with spaces, not '_'")),
                "have" => items.named(what).map(Trigger::Have).ok_or(format!("trigger '{t}': data/items.toml has no block or item '{what}'")),
                "at" => Place::named(what).map(Trigger::At).ok_or(format!("trigger '{t}': at: names space or a body of data/bodies.toml with ground")),
                "do" | "see" | "need" => Err(format!("trigger '{t}': {kind}: comes with the process runner (journal.md, step 4)")),
                _ => Err(format!("trigger '{t}': no kind '{kind}' (look:, have:, at:)")),
            }
        };
        let mut entries = Vec::new();
        for (k, r) in f.entry.iter().enumerate() {
            let at = |e: String| format!("entry '{}': {e}", r.name);
            if r.name.is_empty() || index(&r.name) != Some(k) {
                return Err(at("a name, used once".into()));
            }
            if rank(&r.age).is_none() {
                return Err(at(format!("age '{}' is none of {}, nor a body of data/bodies.toml", r.age, AGES.join(", "))));
            }
            if [&r.title, &r.question, &r.text].iter().any(|s| s.trim().is_empty()) {
                return Err(at("a title, a question and a text".into()));
            }
            let age_over = match (&r.ends, &r.begins) {
                (Some(e), Some(b)) if !e.trim().is_empty() && !b.trim().is_empty() => Some((e.clone(), b.clone())),
                (None, None) => None,
                _ => return Err(at("ends and begins together, each an age's name".into())),
            };
            let noticed_by = r.noticed_by.iter().map(|t| trigger(t)).collect::<Result<_, _>>().map_err(at)?;
            let known_by: Vec<Trigger> = r.known_by.iter().map(|t| trigger(t)).collect::<Result<_, _>>().map_err(at)?;
            let points_at = r.points_at.iter().map(|p| index(p).filter(|&i| i != k).ok_or(at(format!("points_at '{p}' is no other entry")))).collect::<Result<_, _>>()?;
            let group = r.group.as_ref().map(|g| f.group.iter().position(|x| x.name == *g).ok_or(at(format!("group '{g}' is none of the file's [[group]] rows")))).transpose()?;
            let icon = match &r.icon {
                Some(i) => Some(items.named(i).ok_or(at(format!("icon '{i}': data/items.toml has no block or item of that name")))?),
                None => known_by.iter().find_map(|t: &Trigger| match t {
                    Trigger::Have(i) => Some(*i),
                    Trigger::Look(_) | Trigger::At(_) => None,
                }),
            };
            let bring = r.bring.iter().map(|(n, k)| items.named(n).filter(|_| *k > 0).map(|i| (i, *k)).ok_or(at(format!("bring '{n}': an item or block there is, one or more")))).collect::<Result<_, _>>()?;
            let explains = r.explains.iter().map(|n| items.named(n).ok_or(at(format!("explains '{n}': data/items.toml has no block or item of that name")))).collect::<Result<_, _>>()?;
            if let Some(p) = r.at {
                if p[0] < 0 || p[1] < 0 {
                    return Err(at(format!("at {p:?}: a column and a row from 0")));
                }
                if let Some(o) = f.entry[..k].iter().find(|o| o.age == r.age && o.at == Some(p)) {
                    return Err(at(format!("at {p:?}: '{}' stands there", o.name)));
                }
            }
            entries.push(Entry { name: r.name.clone(), was: r.was.clone(), age: r.age.clone(), title: r.title.clone(), question: r.question.clone(), text: r.text.clone(), noticed_by, known_by, points_at, group, icon, at: r.at.unwrap_or([-1, -1]), main: r.main, age_over, bring, lies: r.lies.clone(), explains });
        }
        shelve(&mut entries);
        Ok(Journal { have: ticked_by(&entries), at: ticked_at(&entries), entries, groups: f.group })
    }

    /// Recipe pages (2026-11-28; ADR 0276): an entry per item a grid recipe or furnace work makes, after the file's,
    /// age "recipes", named "recipe:<item>", text every way it is made. None for `decor` blocks (2026-12-09, ADR 0419).
    pub fn with_recipes(mut self, r: &crate::recipes::Recipes, items: &Items) -> Journal {
        let mut made: Vec<u16> = Vec::new();
        for out in r.rows.iter().map(|x| x.out.0).chain(r.works.iter().flat_map(|w| w.outputs().map(|o| o.0))) {
            if !made.contains(&out) && !BLOCKS.get(out).is_some_and(|d| d.decor) {
                made.push(out);
            }
        }
        let n = |id: u16| items.name(id).to_string();
        let count = |v: &[(u16, u16)]| v.iter().map(|&(i, k)| format!("{k} {}", n(i))).collect::<Vec<_>>().join(", ");
        for out in made {
            let mut ways = Vec::new();
            for x in r.rows.iter().filter(|x| x.out.0 == out) {
                // the cells' items counted, the first of a cell's choices named (", or another" when it has more)
                let mut need: Vec<(u16, u16)> = Vec::new();
                let mut any = false;
                for c in x.cells.iter().flatten() {
                    any |= c.len() > 1;
                    match need.iter_mut().find(|v| v.0 == c[0]) {
                        Some(v) => v.1 += 1,
                        None => need.push((c[0], 1)),
                    }
                }
                let kept: Vec<String> = x.cells.iter().zip(&x.kept).filter(|(c, k)| **k && c.is_some()).map(|(c, _)| n(c.as_ref().unwrap()[0])).collect();
                let at = if x.bench() { "At a workbench" } else { "By hand, in the 2 x 2" };
                let mut t = format!("{at}: {}{}, making {} {}.", count(&need), if any { " (or a like one)" } else { "" }, x.out.1, n(out));
                if !kept.is_empty() {
                    t += &format!(" The {} is kept.", kept.join(" and "));
                }
                ways.push(t);
            }
            for (w, gives) in r.works.iter().filter_map(|w| Some((w, w.outputs().find(|o| o.0 == out)?.1))) {
                // the furnace that can run it: a crucible's work only where one fits (held to its own top), a
                // machine's only there; the first that is too cold (or takes no crucible) is no furnace for it
                let furnace = r
                    .furnaces
                    .iter()
                    .find(|f| {
                        // a crucible work only where a crucible fits, held to the crucible's own top; anything
                        // else at the furnace's top (a machine's only in that machine)
                        let hot = if w.crucible { f.crucible.is_some_and(|c| w.heat <= c.1) } else { w.heat <= f.top };
                        hot && w.machine.map_or(!r.machine(f.block), |m| m == f.block)
                    })
                    .map(|f| n(f.block))
                    .unwrap_or("a furnace not yet built".into());
                let ins: Vec<(u16, u16)> = w.inputs().collect();
                let mould = w.mould.map_or(String::new(), |m| format!(" in a {} (kept)", n(m)));
                let in_it = if w.crucible { " with a crucible in it" } else { "" };
                let heat = if w.heats() { format!(" at {:.0} °C", w.heat) } else { String::new() };
                ways.push(format!("In a {furnace}{in_it}{heat} for {:.0} s: {}{mould}, making {} {}.", w.secs, count(&ins), gives, n(out)));
            }
            let name = n(out);
            self.entries.push(Entry {
                name: format!("recipe:{name}"),
                was: crate::blocks::BLOCKS.get(out).and_then(|d| d.was.first()).map(|w| format!("recipe:{w}")),
                age: "recipes".into(),
                title: format!("How to make {name}"),
                question: format!("How is {name} made?"),
                text: ways.join(" Or: "),
                noticed_by: Vec::new(),
                known_by: vec![Trigger::Have(out)],
                points_at: Vec::new(),
                group: None,
                icon: Some(out),
                at: [-1, -1],
                main: false,
                age_over: None,
                bring: Vec::new(), lies: String::new(), explains: Vec::new(),
            });
        }
        shelve(&mut self.entries);
        self.have = ticked_by(&self.entries);
        self
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.name == name)
    }

    /// A new ape's journal: no entry done.
    pub fn fresh(&self) -> Vec<State> {
        vec![State::Unknown; self.entries.len()]
    }

    /// An ape has a block or item of this id: the entries about it are done.
    pub fn had(&self, s: &mut [State], item: u16) {
        for &k in self.have.get(&item).into_iter().flatten() {
            s[k] = State::Known;
        }
    }

    /// An ape is at this place: the entries that send there are done.
    pub fn been(&self, s: &mut [State], p: Place) {
        for &k in self.at.get(&p).into_iter().flatten() {
            s[k] = State::Known;
        }
    }

    /// Whether an ape with these states has been at this place; false where no entry sends there.
    pub fn knows(&self, s: &[State], p: Place) -> bool {
        self.at.get(&p).into_iter().flatten().any(|&k| s.get(k) == Some(&State::Known))
    }

    /// What a save keeps: the done entries by name, in the journal's order.
    pub fn saved(&self, s: &[State]) -> Vec<(String, State)> {
        self.entries.iter().zip(s).filter(|(_, t)| **t == State::Known).map(|(e, t)| (e.name.clone(), *t)).collect()
    }

    /// A save's entries as states: the done ones still in this journal; a lost name is dropped.
    pub fn load(&self, v: &[(String, State)]) -> Vec<State> {
        let mut s = self.fresh();
        for (name, _) in v.iter().filter(|(_, t)| *t == State::Known) {
            if let Some(k) = self.index(name).or_else(|| self.entries.iter().position(|e| e.was.as_ref() == Some(name))) {
                s[k] = State::Known;
            }
        }
        s
    }
}

/// What `of` has done is done in `all` too.
pub fn share(all: &mut [State], of: &[State]) {
    for (a, s) in all.iter_mut().zip(of).filter(|(_, s)| **s == State::Known) {
        *a = *s;
    }
}

/// The entries. shortcut: not reloaded live (ADR 0134 has blocks, items, creatures and herds): a reload would
/// have to tell the clients; when the starter's entries are written.
pub static JOURNAL: std::sync::LazyLock<Journal> = std::sync::LazyLock::new(|| {
    Journal::parse(include_str!("../../../data/journal.toml"), &crate::items::ITEMS).unwrap_or_else(|e| panic!("data/journal.toml: {e}")).with_recipes(&crate::recipes::RECIPES, &crate::items::ITEMS)
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ITEMS;

    const ROW: &str = "[[entry]]\nname = \"a\"\nage = \"steam\"\ntitle = \"A\"\nquestion = \"q\"\ntext = \"t\"\n";

    fn parse(extra: &str) -> Result<Journal, String> {
        Journal::parse(&format!("{ROW}known_by = [\"have:flint\"]\n{extra}"), &ITEMS)
    }

    #[test]
    fn the_file_loads() {
        let j = &*JOURNAL;
        assert!(j.entries.len() >= 5, "a handful of entries");
    }

    /// No machine stands there unexplained (the developer: nobody can look this game up): each has a page of the file's, not only its recipe's.
    #[test]
    fn every_machine_has_a_page() {
        let j = &*JOURNAL;
        let told: std::collections::HashSet<u16> = (j.entries.iter().filter(|e| e.age != "recipes"))
            .flat_map(|e| e.explains.iter().copied().chain(e.icon).chain(e.known_by.iter().filter_map(|t| if let Trigger::Have(i) = t { Some(*i) } else { None })))
            .collect();
        let name = |m: u16| ITEMS.name(m).to_string();
        let mut machines: Vec<String> = crate::recipes::RECIPES.furnaces.iter().map(|f| f.block).chain(crate::power::MACHINES.rows.iter().map(|m| m.block)).map(name).collect();
        // (a machine of many blocks by the block that is placed for it)
        machines.extend(crate::multiblocks::MULTIBLOCKS.rows.iter().map(|p| format!("{} interface", p.name)).filter(|n| ITEMS.named(n).is_some()));
        machines.sort();
        machines.dedup();
        // a formed or lit twin is explained by the block that is placed
        let formed = |n: &str| crate::multiblocks::MULTIBLOCKS.named(n).is_some();
        let placed = |n: &str| ITEMS.named(n).filter(|i| BLOCKS.get(*i).is_none_or(|d| d.drops.is_none_or(|x| x == *i)));
        // (a developer's tool is nobody's to look up)
        let bare: Vec<&String> = machines.iter().filter(|n| !formed(n) && !n.starts_with("dev ")).filter(|n| placed(n).is_some_and(|i| !told.contains(&i))).collect();
        assert!(bare.is_empty(), "no journal page explains {bare:?}: add them to `explains` of the page that does");
    }

    /// Every made item has its recipe's page after the file's entries: the workbench's names its inputs and
    /// where; a cast's its furnace, heat and mould.
    #[test]
    fn every_made_item_has_a_recipe_page() {
        let j = &*JOURNAL;
        let file = j.entries.iter().take_while(|e| e.age != "recipes").count();
        assert!(j.entries[file..].iter().all(|e| e.age == "recipes" && e.name.starts_with("recipe:")), "after the file's");
        let made = |name: &str| {
            let k = j.index(&format!("recipe:{name}")).unwrap_or_else(|| panic!("no page for {name}"));
            (k, j.entries[k].text.clone())
        };
        let (_, text) = made("workbench");
        assert!(text.starts_with("By hand") && text.contains("making 1 workbench"), "{text}");
        let (_, ingot) = made("copper ingot");
        assert!(ingot.contains("°C") && ingot.contains(" s:"), "{ingot}");
        // the fire a crucible work runs in: one that holds the crucible to its heat, not the first hot one
        assert!(ingot.contains("campfire") && !ingot.contains("bloomery"), "a crucible work's furnace: {ingot}");
        assert!(ingot.contains("crucible"), "{ingot}");
        // every thing that goes in is named, a machine's own work at that machine, and what comes out beside the first has its page too
        let (_, chip) = made("chip");
        assert!(chip.contains("gold nugget") && chip.contains("plastic") && chip.contains("In a chip fab"), "{chip}");
        let (_, plate) = made("steel plate");
        assert!(plate.contains("In a trip hammer for 2 s"), "a hammer heats nothing: {plate}");
        let (_, diesel) = made("diesel");
        assert!(diesel.contains("refinery column") && diesel.contains("making 1 diesel"), "{diesel}");
        for r in crate::recipes::RECIPES.rows.iter().filter(|r| !BLOCKS.get(r.out.0).is_some_and(|d| d.decor)) {
            assert!(j.index(&format!("recipe:{}", ITEMS.name(r.out.0))).is_some());
        }
    }

    /// A page that tells how to make its thing names all that goes in the grid, by the name it has there: "fibre cord" is no thing one can look for.
    #[test]
    fn a_page_that_tells_a_recipe_names_all_that_goes_in() {
        let told = [
            ("workbench", "workbench"), ("flint-tools", "flint pick"), ("flint-tools", "flint knife"), ("campfire", "campfire"), ("fire-making", "bow drill"), ("fire-making", "tinder"), ("torch", "torch"),
            ("crucible", "raw crucible"), ("bloomery", "bloomery"), ("chest", "chest"), ("furniture", "bed"), ("furniture", "chair"), ("furniture", "ladder"),
            ("packs", "basket"), ("packs", "hide pack"), ("packs", "frame pack"), ("copper-armour", "copper helmet"), ("bellows", "bellows"), ("circuit", "circuit"),
        ];
        let mut short = Vec::new();
        for (page, makes) in told {
            let text = JOURNAL.entries[JOURNAL.index(page).unwrap()].text.to_lowercase();
            let r = crate::recipes::RECIPES.rows.iter().find(|r| ITEMS.name(r.out.0) == makes).unwrap_or_else(|| panic!("no recipe for {makes}"));
            for (cell, _) in r.cells.iter().zip(&r.kept).filter(|c| !c.1) {
                let Some(any) = cell else { continue };
                if !any.iter().any(|&i| text.contains(ITEMS.name(i))) {
                    short.push(format!("{page}: {makes} takes {}", ITEMS.name(any[0])));
                }
            }
        }
        short.dedup();
        assert!(short.is_empty(), "{short:#?}");
    }

    /// The developer, 2026-12-09 (ADR 0419): decoration is not in the journal. No entry is about a `decor` block, by its
    /// icon or by what ticks it, and a recipe that makes one has no page; the recipe itself is still there to make.
    #[test]
    fn decoration_has_no_page() {
        let j = &*JOURNAL;
        let decor = |id: u16| BLOCKS.get(id).is_some_and(|d| d.decor);
        let made: Vec<u16> = crate::recipes::RECIPES.rows.iter().map(|r| r.out.0).filter(|&o| decor(o)).collect();
        assert!(made.len() >= 10 && made.contains(&BLOCKS.id("wooden fence")), "the decoration's recipes: {}", made.len());
        for e in &j.entries {
            let about = e.icon.into_iter().chain(e.known_by.iter().chain(&e.noticed_by).filter_map(|t| match *t {
                Trigger::Look(b) | Trigger::Have(b) => Some(b),
                Trigger::At(_) => None,
            }));
            for id in about {
                assert!(!decor(id), "{} is about {}, which is decoration", e.name, ITEMS.name(id));
            }
        }
        // every decoration block is an item or a twin of one, so the flag reaches all of them
        for d in BLOCKS.placeable().filter(|d| d.decor) {
            assert!(j.index(&format!("recipe:{}", d.name)).is_none(), "{}", d.name);
            assert!(d.drops.is_none_or(decor), "{} drops something that is no decoration", d.name);
        }
    }

    #[test]
    fn a_bad_row_is_refused_with_its_name() {
        let bad = |extra: &str, says: &str| {
            let e = parse(extra).err().unwrap_or_else(|| panic!("'{extra}' loaded"));
            assert!(e.contains(says), "'{extra}': {e}");
        };
        bad("noticed_by = [\"look:block:no such block\"]", "no block 'no such block'");
        bad("noticed_by = [\"look:clay\"]", "look: names a block");
        bad("noticed_by = [\"have:no such item\"]", "no block or item 'no such item'");
        bad("noticed_by = [\"have:flint_pick\"]", "with spaces, not '_'");
        bad("noticed_by = [\"see:process:dry:clay\"]", "step 4");
        bad("noticed_by = [\"smell:clay\"]", "no kind 'smell'");
        bad("noticed_by = [\"clay\"]", "has no kind");
        bad("points_at = [\"b\"]", "points_at 'b' is no other entry");
        bad("points_at = [\"a\"]", "points_at 'a' is no other entry");
        bad("colour = 3", "unknown field");
        let twice = format!("{ROW}known_by = [\"have:flint\"]\n{ROW}known_by = [\"have:flint\"]\n");
        assert!(Journal::parse(&twice, &ITEMS).err().is_some_and(|e| e.contains("used once")));
        let old = ROW.replace("steam", "stone");
        assert!(Journal::parse(&format!("{old}known_by = [\"have:flint\"]\n"), &ITEMS).err().is_some_and(|e| e.contains("age 'stone'")));
        let wordless = ROW.replace("\"q\"", "\" \"");
        assert!(Journal::parse(&format!("{wordless}known_by = [\"have:flint\"]\n"), &ITEMS).err().is_some_and(|e| e.contains("a question")));
        assert!(parse("noticed_by = [\"look:block:clay\", \"have:flint pick\"]").is_ok());
    }

    /// Book map (ADR 0403): every entry has an icon, its own cell in its age, and a group colour.
    #[test]
    fn every_entry_has_its_icon_its_place_and_its_group() {
        let j = &*JOURNAL;
        assert!(!j.groups.is_empty(), "groups");
        for (k, e) in j.entries.iter().enumerate() {
            assert!(e.icon.is_some(), "{}: an icon", e.name);
            assert!(e.at[0] >= 0 && e.at[1] >= 0, "{}: placed, {:?}", e.name, e.at);
            assert!(!j.entries[..k].iter().any(|o| o.age == e.age && o.at == e.at), "{}: a cell of its own", e.name);
            assert!(e.group.is_some() || e.age == "recipes", "{}: a group", e.name);
        }
    }

    /// No `at`: shelf under the placed ones, in file order; icon: first `known_by` unless the row names one.
    #[test]
    fn a_row_takes_its_group_and_a_row_without_a_place_is_shelved() {
        let row = |name: &str, extra: &str| ROW.replace("\"a\"", &format!("\"{name}\"")) + extra;
        let group = "[[group]]\nname = \"g\"\ntitle = \"G\"\ncolour = [1, 2, 3]\n";
        let text = group.to_string() + &row("a", "at = [3, 1]\ngroup = \"g\"\nknown_by = [\"have:flint\"]\n") + &row("b", "icon = \"clay\"\nknown_by = [\"have:flint\"]\n") + &row("c", "");
        let j = Journal::parse(&text, &ITEMS).unwrap();
        assert_eq!(j.entries.iter().map(|e| e.at).collect::<Vec<_>>(), [[3, 1], [0, 2], [1, 2]]);
        assert_eq!((j.entries[0].group, j.entries[1].group, j.groups[0].colour), (Some(0), None, [1, 2, 3]));
        assert_eq!(j.entries.iter().map(|e| e.icon).collect::<Vec<_>>(), [ITEMS.named("flint"), ITEMS.named("clay"), None]);
        let bad = |extra: &str, says: &str| {
            let e = parse(extra).err().unwrap_or_else(|| panic!("'{extra}' loaded"));
            assert!(e.contains(says), "'{extra}': {e}");
        };
        bad("group = \"nope\"", "group 'nope'");
        bad("icon = \"no such item\"", "icon 'no such item'");
        bad("at = [-1, 0]", "at [-1, 0]");
        let twice = row("a", "at = [1, 1]\n") + &row("b", "at = [1, 1]\n");
        assert!(Journal::parse(&twice, &ITEMS).err().is_some_and(|e| e.contains("'a' stands there")));
    }

    /// `main = true` marks the main path (ADR 0408; gold frame, others optional). The Steam Age's runs from flint to
    /// the circuit unbroken: a main entry anything leads to is led to by a main one. The crusher is optional.
    #[test]
    fn the_main_path_is_marked_and_does_not_break() {
        let j = Journal::parse(&format!("{ROW}main = true\n{}", ROW.replace("\"a\"", "\"b\"")), &ITEMS).unwrap();
        assert_eq!(j.entries.iter().map(|e| e.main).collect::<Vec<_>>(), [true, false]);
        let j = &*JOURNAL;
        let main = |n: &str| j.entries[j.index(n).unwrap_or_else(|| panic!("no entry {n}"))].main;
        assert!(main("flint") && main("circuit") && main("crusher") && !main("sawmill") && !main("chest"));
        assert!(j.entries.iter().filter(|e| e.age == "recipes").all(|e| !e.main));
        for (k, e) in j.entries.iter().enumerate().filter(|(_, e)| e.main) {
            let from: Vec<&Entry> = j.entries.iter().filter(|f| f.points_at.contains(&k)).collect();
            assert!(from.is_empty() || from.iter().any(|f| f.main), "{}: led to by optional entries only", e.name);
        }
    }

    /// The Space Age ends with the landing on Luna; past it each world has a part of its own (the developer's report 39, 2026-12-23), which
    /// a landing there or a thing made for it begins.
    #[test]
    fn space_ends_on_luna_and_each_world_has_its_part() {
        let j = &*JOURNAL;
        let landing = j.index("luna-landing").unwrap();
        assert_eq!((rank("steam"), rank("space"), rank("Luna"), rank("Mars"), rank("recipes")), (Some(0), Some(3), Some(4), Some(4), None));
        assert!(j.entries.iter().filter(|e| e.main && e.age == "space").all(|e| j.index(&e.name).unwrap() <= landing), "Space ends on Luna");
        assert!(j.entries[landing + 1..].iter().filter(|e| e.main).all(|e| world(&e.age).is_some()), "and the worlds follow");
        for e in j.entries.iter().filter(|e| e.name != "luna-landing") {
            if let Some(Place::Body(b)) = e.place() {
                assert_eq!(world(&e.age), Some(b), "{} stands in its world's part", e.name);
            }
        }
        let names: Vec<&str> = worlds().into_iter().map(|b| BODIES[b].name.as_str()).collect();
        assert_eq!(names.len(), BODIES.len());
        let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
        assert!(at("Mercury") < at("Venus") && at("Venus") < at("Terra") && at("Terra") + 1 == at("Luna") && at("Luna") < at("Mars") && at("Mars") < at("Jupiter"), "{names:?}");
    }

    /// A line on a map crosses no node (the book's `wire`): an entry leads to one of its age in its own column
    /// with no entry between them, or to one further right with none on its own row before that one's column.
    #[test]
    fn a_line_on_the_map_crosses_no_node() {
        let j = &*JOURNAL;
        for e in j.entries.iter().filter(|e| e.age != "recipes") {
            for t in e.points_at.iter().map(|&t| &j.entries[t]).filter(|t| t.age == e.age) {
                let between = |o: &&Entry| {
                    if t.at[0] == e.at[0] {
                        o.at[0] == e.at[0] && o.at[1] > e.at[1].min(t.at[1]) && o.at[1] < e.at[1].max(t.at[1])
                    } else {
                        o.at[1] == e.at[1] && o.at[0] > e.at[0] && o.at[0] < t.at[0]
                    }
                };
                assert!(t.at[0] >= e.at[0], "{} leads left to {}", e.name, t.name);
                let hit: Vec<&str> = j.entries.iter().filter(|o| o.age == e.age).filter(between).map(|o| o.name.as_str()).collect();
                assert!(hit.is_empty(), "the line from {} to {} crosses {hit:?}", e.name, t.name);
            }
        }
    }

    /// An entry is done once an ape has one of its `known_by` things (ADR 0405): a new ape has none; a save keeps done
    /// ones by name, not old `noticed` ones nor lost names. No trigger needed (the developer, 2026-11-30: all readable
    /// from the start).
    #[test]
    fn an_entry_is_done_once_an_ape_has_its_thing() {
        let j = &*JOURNAL;
        let mut s = j.fresh();
        assert!(s.iter().all(|t| *t == State::Unknown), "nothing done at the start");
        j.had(&mut s, ITEMS.named("workbench").unwrap());
        let done = vec![("workbench".to_string(), State::Known), ("recipe:workbench".to_string(), State::Known)];
        assert_eq!(j.saved(&s), done);
        let old = vec![("flint".to_string(), State::Noticed), ("gone".to_string(), State::Known)];
        assert_eq!(j.load(&[done, old].concat()), s);
        assert_eq!(Journal::parse(ROW, &ITEMS).expect("no known_by needed").fresh(), [State::Unknown]);
    }

    /// `at:` sends an ape somewhere ([draft]): being there ticks the entry, and only there; `bring` is its packing list.
    #[test]
    fn an_entry_is_done_once_an_ape_is_at_its_place() {
        let row = |name: &str, extra: &str| ROW.replace("\"a\"", &format!("\"{name}\"")) + extra;
        let j = Journal::parse(&(row("up", "known_by = [\"at:space\"]\n") + &row("luna", "known_by = [\"at:Luna\"]\nbring = [[\"oxygen tank\", 4]]\n")), &ITEMS).unwrap();
        let luna = Place::named("Luna").unwrap();
        assert_eq!((j.entries[1].place(), luna.goal().as_str()), (Some(luna), "Land on Luna"));
        assert_eq!(j.entries[1].bring, [(ITEMS.named("oxygen tank").unwrap(), 4)]);
        let mut s = j.fresh();
        j.been(&mut s, Place::Body(0));
        assert_eq!(s, [State::Unknown, State::Unknown], "home sends nobody");
        j.been(&mut s, luna);
        assert_eq!(s, [State::Unknown, State::Known]);
        for bad in ["known_by = [\"at:Nowhere\"]", "known_by = [\"at:Jupiter\"]", "bring = [[\"no such item\", 1]]", "bring = [[\"flint\", 0]]"] {
            assert!(Journal::parse(&row("x", bad), &ITEMS).is_err(), "{bad}");
        }
    }

    /// The guide can be played in its order ([draft]): every main entry with a thing to get has one that only needs worlds
    /// landed on by an entry before it (`costs`), and what it says to bring can be had by then too. The worlds landed on
    /// are the bodies the main path's `at:` entries name, in the file's order.
    #[test]
    fn the_main_path_never_asks_for_a_thing_from_a_world_ahead() {
        let mut been = std::collections::BTreeSet::from([0]);
        for e in JOURNAL.entries.iter().filter(|e| e.main) {
            let ahead = |i: u16| crate::costs::COSTS.worlds(i).map(|w| w.into_iter().filter(|b| !been.contains(b)).map(|b| BODIES[b].name.as_str()).collect::<Vec<_>>());
            let get: Vec<u16> = e.known_by.iter().filter_map(|t| if let Trigger::Have(i) = *t { Some(i) } else { None }).collect();
            assert!(get.is_empty() || get.iter().any(|&i| ahead(i).is_none_or(|w| w.is_empty())), "{}: everything it asks for needs {:?}", e.name, ahead(get[0]));
            for &(i, _) in &e.bring {
                assert!(ahead(i).is_none_or(|w| w.is_empty()), "{}: bring {}, which needs {:?}", e.name, ITEMS.name(i), ahead(i));
            }
            if let Some(Place::Body(b)) = e.place() {
                been.insert(b);
            }
        }
    }

    /// No fire burns off Terra: a page of another world that sends one to a furnace says which one works there, or that it is done at home.
    #[test]
    fn no_page_of_another_world_asks_for_a_fire() {
        let fires = ["bloomery", "any furnace", "in a furnace"];
        let right = ["electric furnace", "needs no air", "at home"];
        let pages = JOURNAL.entries.iter().filter(|e| e.age != "Terra" && e.age.starts_with(char::is_uppercase));
        let wrong: Vec<&str> = pages.filter(|e| fires.iter().any(|f| e.text.contains(f)) && !right.iter().any(|r| e.text.contains(r))).map(|e| &*e.name).collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Every page that sends one to land on a world lists a suit and air for it: with the list in the pack, the goal's card says "Ready".
    #[test]
    fn every_landing_lists_a_suit_and_air() {
        let air = ITEMS.named("oxygen tank").unwrap();
        let suit = |i: u16| ITEMS.get(i).is_some_and(|d| d.suit.is_some());
        let lands: Vec<&Entry> = JOURNAL.entries.iter().filter(|e| e.name.ends_with("-landing")).collect();
        assert!(lands.len() >= 15, "{}", lands.len());
        let short: Vec<&str> = lands.iter().filter(|e| !(e.bring.iter().any(|b| suit(b.0)) && e.bring.iter().any(|b| b.0 == air))).map(|e| &*e.name).collect();
        assert!(short.is_empty(), "{short:?}");
    }

    /// Callisto's page tells how much iridium a fusion engine takes, as its recipes do.
    #[test]
    fn the_iridium_of_a_fusion_engine_is_as_told() {
        let id = |n: &str| ITEMS.named(n).unwrap();
        let takes = |of: &str, what: &str| {
            let w = crate::recipes::RECIPES.works.iter().find(|w| w.out.0 == id(of)).unwrap();
            std::iter::once(w.input).chain(w.with).chain(w.more.iter().copied()).filter(|i| i.0 == id(what)).map(|i| i.1).sum::<u16>()
        };
        let iridium = takes("fusion engine core", "plasma injector") * takes("plasma injector", "iridium");
        let page = JOURNAL.entries.iter().find(|e| e.name == "shocked-iron").unwrap();
        assert!(iridium > 0 && page.text.contains(&format!("fusion engine take {iridium}.")), "{iridium}: {}", page.text);
    }

    /// An entry renamed since the save (`was`) is still ticked.
    #[test]
    fn a_renamed_entry_stays_done() {
        let s = JOURNAL.load(&[("sun-engine".into(), State::Known), ("recipe:sun engine".into(), State::Known)]);
        assert_eq!(JOURNAL.saved(&s), [("solar-dish".to_string(), State::Known), ("recipe:solar dish".to_string(), State::Known)]);
    }

    /// The state's bytes on the wire and on disk (draft ADR journal-data): a change here breaks old saves.
    #[test]
    fn a_state_keeps_its_bytes() {
        assert_eq!(postcard::to_allocvec(&[State::Unknown, State::Noticed, State::Known]).unwrap(), [0, 1, 2]);
        let msg = crate::net::ToClient::Journal(vec![("flint".into(), State::Known)]);
        assert_eq!(postcard::to_allocvec(&msg).unwrap(), [26, 1, 5, b'f', b'l', b'i', b'n', b't', 2]);
    }
}
