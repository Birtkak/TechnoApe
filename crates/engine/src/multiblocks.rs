//! Multiblocks (ADR 0402, 0429): machines built of many blocks, each a row of `data/multiblocks.toml`: layers of letters and a key
//! that names what each cell is placed as and formed into, a port's cell any one of several. Every cell holding a piece it takes,
//! the pieces turn into the formed blocks; one gone, the others turn back into what was placed. The heart's cell carries the
//! machine and the pattern turns with it. Machines side by side may share their wall (ADR 0477): a piece formed in one is as good as
//! placed for the next, and stays formed while either stands. Nothing is saved but the blocks.
//! shortcut: on one face of the planet's grid only, as the shafts are.
use crate::blocks::{Registry, AIR, BLOCKS};
use crate::world::{Block, World};
use glam::IVec3;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// The most cells a pattern is on an axis.
pub const MAX_SIDE: usize = 9;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    multiblock: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    heart: String,
    layers: Vec<String>,
    key: BTreeMap<String, toml::Value>,
    #[serde(default)]
    guide: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPiece {
    placed: String,
    formed: String,
}

/// One way a cell may be: the block placed there and the block it is formed into, each with its turned twins (turn 0 first).
#[derive(Clone, Debug)]
pub struct Piece {
    pub placed: Vec<u16>,
    pub formed: Vec<u16>,
}

impl Piece {
    /// The block placed for a pattern turned `t`: its own twin of that turn, of as many turns as it has.
    pub fn placed(&self, t: usize) -> u16 {
        self.placed[t % self.placed.len()]
    }

    /// The block it is formed into for a pattern turned `t`.
    pub fn formed(&self, t: usize) -> u16 {
        self.formed[t % self.formed.len()]
    }
}

pub struct Pattern {
    pub name: String,
    /// Each cell's step from the heart at turn 0 and the pieces it takes (one, or a port's), the heart's first.
    pub cells: Vec<(IVec3, Vec<Piece>)>,
    /// How it is run, a line a step of its guide once it is built.
    pub guide: Vec<String>,
}

impl Pattern {
    /// Its turns: its heart's placed block and that one's twins.
    pub fn turns(&self) -> usize {
        self.cells[0].1[0].placed.len()
    }

    /// Whether `m` is placed in any of its cells.
    pub fn takes(&self, m: u16) -> bool {
        self.cells.iter().any(|c| c.1.iter().any(|q| q.placed.contains(&m)))
    }

    /// Whether the cell at step `d` (at turn 0) is in an outer face, where two machines may share it (ADR 0477): not shut in on all six sides.
    fn outer(&self, d: IVec3) -> bool {
        [IVec3::X, IVec3::Y, IVec3::Z].iter().any(|a| [d + *a, d - *a].iter().any(|n| !self.cells.iter().any(|c| c.0 == *n)))
    }

    /// The steps from its heart turned `t` to its cells and the pieces each takes, the heart's first.
    pub fn cells(&self, t: usize) -> impl Iterator<Item = (IVec3, &[Piece])> {
        self.cells.iter().map(move |(d, p)| (turn(*d, t), p.as_slice()))
    }
}

/// Step `d` turned `t` quarter turns about the up axis, as `edit::TURNS` turns +i.
fn turn(d: IVec3, t: usize) -> IVec3 {
    let [c, s] = crate::edit::TURNS[t % 4];
    IVec3::new(d.x * c - d.y * s, d.x * s + d.y * c, d.z)
}

pub struct Multiblocks {
    pub rows: Vec<Pattern>,
    /// Every heart's block, placed and formed: its pattern, its turn and whether it is formed.
    hearts: HashMap<u16, (usize, usize, bool)>,
    /// Every formed block: its pattern and the block it turns back into.
    formed: HashMap<u16, (usize, u16)>,
    /// Every formed block but a heart: the turns of its pattern and the steps from the heart at which it stands (asked of every cell beside a belt).
    homes: HashMap<u16, Vec<(usize, IVec3)>>,
    /// Every step from a heart to one of its cells, of every pattern in every turn.
    reach: Vec<IVec3>,
}

impl Multiblocks {
    /// The rows of the file's text, their blocks by name in `blocks`.
    pub fn parse(text: &str, blocks: &Registry) -> Result<Multiblocks, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let id = |n: &str| blocks.placeable().find(|d| d.name == n).map(|d| d.id);
        let twins = |n: &str| id(n).map(|first| std::iter::once(first).chain((1..4).map_while(|t| id(&format!("{n} {t}")))).collect::<Vec<u16>>()).ok_or_else(|| format!("no block '{n}' in data/blocks.toml"));
        let mut out = Multiblocks { rows: Vec::new(), hearts: HashMap::new(), formed: HashMap::new(), homes: HashMap::new(), reach: Vec::new() };
        // (every placed piece, and those of cells that are not a heart)
        let (mut placed, mut others) = (Vec::new(), Vec::new());
        for r in file.multiblock {
            let at = |e: String| format!("multiblock '{}': {e}", r.name);
            if out.rows.iter().any(|p| p.name == r.name) {
                return Err(at("a second row of that name".into()));
            }
            let mut key = BTreeMap::new();
            for (letter, v) in &r.key {
                let c = letter.chars().next().filter(|_| letter.chars().count() == 1 && !letter.trim().is_empty()).ok_or_else(|| at(format!("key '{letter}': one letter a key")))?;
                let raw: Vec<RawPiece> = match v {
                    toml::Value::Array(_) => v.clone().try_into(),
                    _ => v.clone().try_into().map(|p| vec![p]),
                }
                .map_err(|e| at(format!("key {letter}: {e}")))?;
                if raw.is_empty() {
                    return Err(at(format!("key {letter}: a port of no pieces")));
                }
                let mut pieces = Vec::new();
                for p in raw {
                    let piece = Piece { placed: twins(&p.placed).map_err(at)?, formed: twins(&p.formed).map_err(at)? };
                    if let Some(f) = piece.formed.iter().find(|f| blocks.get(**f).and_then(|d| d.drops) != Some(piece.placed[0])) {
                        return Err(at(format!("key {letter}: '{}' does not drop '{}'", blocks.get(*f).unwrap().name, p.placed)));
                    }
                    pieces.push(piece);
                }
                key.insert(c, pieces);
            }
            let grid: Vec<Vec<&str>> = r.layers.iter().map(|l| l.split_whitespace().collect()).collect();
            let (rows, letters) = (grid.first().map_or(0, |l| l.len()), grid.first().and_then(|l| l.first()).map_or(0, |row| row.chars().count()));
            if rows == 0 || letters == 0 || grid.iter().any(|l| l.len() != rows || l.iter().any(|row| row.chars().count() != letters)) {
                return Err(at("every layer must have as many rows, and every row as many letters, and none be empty".into()));
            }
            if [grid.len(), rows, letters].iter().any(|&n| n > MAX_SIDE) {
                return Err(at(format!("{letters} x {rows} x {} cells: at most {MAX_SIDE} an axis", grid.len())));
            }
            let mut cells = Vec::new();
            for (z, l) in grid.iter().enumerate() {
                for (y, row) in l.iter().enumerate() {
                    for (x, c) in row.chars().enumerate() {
                        cells.push((IVec3::new(x as i32, y as i32, z as i32), c));
                    }
                }
            }
            if let Some((_, c)) = cells.iter().find(|(_, c)| !key.contains_key(c)) {
                return Err(at(format!("letter '{c}' is not in its key")));
            }
            if let Some(c) = key.keys().find(|k| !cells.iter().any(|(_, c)| c == *k)) {
                return Err(at(format!("key {c} is in no cell")));
            }
            let h = r.heart.chars().next().filter(|_| r.heart.chars().count() == 1).ok_or_else(|| at(format!("heart '{}': one letter", r.heart)))?;
            let hearts: Vec<IVec3> = cells.iter().filter(|(_, c)| *c == h).map(|(d, _)| *d).collect();
            if hearts.len() != 1 || key[&h].len() != 1 {
                return Err(at(format!("heart '{h}': {} cells and {} pieces, one of each wanted (a heart is no port)", hearts.len(), key.get(&h).map_or(0, |k| k.len()))));
            }
            cells.sort_by_key(|(_, c)| *c != h);
            let p = Pattern { name: r.name.clone(), cells: cells.iter().map(|(d, c)| (*d - hearts[0], key[c].clone())).collect(), guide: r.guide.clone() };
            // the formed blocks, each turning back into one placed block, and the heart's no other cell's
            let k = out.rows.len();
            for (i, (_, pieces)) in p.cells.iter().enumerate() {
                for q in pieces {
                    for (t, &f) in q.formed.iter().enumerate() {
                        let back = q.placed(t);
                        if let Some(was) = out.formed.insert(f, (k, back)).filter(|was| *was != (k, back)) {
                            let (name, other) = (&blocks.get(f).unwrap().name, &out.rows.get(was.0).map_or(&r.name, |p| &p.name));
                            return Err(at(format!("formed '{name}' is in '{other}' too, or turns back into two blocks")));
                        }
                        if i > 0 && p.cells[0].1[0].formed.contains(&f) {
                            return Err(at(format!("its heart's formed '{}' stands in another cell too", blocks.get(f).unwrap().name)));
                        }
                    }
                    placed.extend(q.placed.iter().copied());
                    if i > 0 {
                        others.extend(q.placed.iter().copied());
                    }
                }
            }
            let heart = &p.cells[0].1[0];
            if blocks.get(heart.placed[0]).is_none_or(|d| d.name != format!("{} interface", r.name)) {
                return Err(at(format!("its heart is placed as '{} interface', the one block that is this machine's alone", r.name)));
            }
            for t in 0..p.turns() {
                for (m, formed) in [(heart.placed(t), false), (heart.formed(t), true)] {
                    if out.hearts.insert(m, (k, t, formed)).is_some() {
                        return Err(at(format!("'{}' is the heart of two patterns", blocks.get(m).unwrap().name)));
                    }
                }
                out.reach.extend(p.cells(t).map(|(d, _)| d));
            }
            out.rows.push(p);
        }
        // (else `heart` would take that cell for a second, unformed heart)
        if let Some(m) = others.iter().find(|m| out.hearts.get(m).is_some_and(|h| !h.2)) {
            return Err(format!("'{}' is a pattern's heart: it may not be placed in a cell that is not its heart", blocks.get(*m).unwrap().name));
        }
        if let Some(m) = placed.iter().find(|m| out.formed.contains_key(m)) {
            return Err(format!("'{}' is both placed and formed", blocks.get(*m).unwrap().name));
        }
        for (&m, &(k, _)) in out.formed.iter().filter(|f| !out.hearts.contains_key(f.0)) {
            let p = &out.rows[k];
            let at = (0..p.turns()).flat_map(|t| p.cells(t).filter(|(_, ps)| ps.iter().any(|q| q.formed.contains(&m))).map(move |(d, _)| (t, d))).collect();
            out.homes.insert(m, at);
        }
        out.reach.sort_by_key(|d| d.to_array());
        out.reach.dedup();
        Ok(out)
    }

    /// The pattern by its name.
    pub fn named(&self, name: &str) -> Option<&Pattern> {
        self.rows.iter().find(|p| p.name == name)
    }
}

pub static MULTIBLOCKS: LazyLock<Multiblocks> = LazyLock::new(|| Multiblocks::parse(include_str!("../../../data/multiblocks.toml"), &BLOCKS).unwrap_or_else(|e| panic!("data/multiblocks.toml: {e}")));

/// The pattern block `m` is the heart of, placed or formed: the pattern, the heart's turn and whether it is formed.
pub fn heart(m: u16) -> Option<(&'static Pattern, usize, bool)> {
    MULTIBLOCKS.hearts.get(&m).map(|&(k, t, f)| (&MULTIBLOCKS.rows[k], t, f))
}

/// The block formed block `m` was placed as.
pub fn placed(m: u16) -> Option<u16> {
    MULTIBLOCKS.formed.get(&m).map(|f| f.1)
}

/// The pattern formed block `m` (its heart or any other piece) is of.
pub fn formed(m: u16) -> Option<&'static Pattern> {
    MULTIBLOCKS.formed.get(&m).map(|f| &MULTIBLOCKS.rows[f.0])
}

/// Every step from a heart to one of its cells, of every pattern in every turn: an edit in `b` can touch the hearts at `b` less these.
pub fn reach() -> &'static [IVec3] {
    &MULTIBLOCKS.reach
}

/// The blocks to set for the pattern whose heart is, or was, at `b` to be as it stands: formed when an unformed heart has a piece
/// it takes in every cell, every formed piece left turned back when one is gone; none when nothing changes.
pub fn settle(w: &World, b: Block) -> Vec<(Block, u16)> {
    let at = |c: IVec3| Block { pos: c, ..b };
    settle_in(&|c| w.edit(at(c)).unwrap_or(AIR), b.pos).into_iter().map(|(c, m)| (at(c), m)).collect()
}

/// The same in any grid of cells: `cells` tells the block in each, AIR where there is none.
pub fn settle_in(cells: &dyn Fn(IVec3) -> u16, b: IVec3) -> Vec<(IVec3, u16)> {
    let at = |d: IVec3| b + d;
    let is = |d: IVec3| cells(b + d);
    if let Some((p, t, formed)) = heart(is(IVec3::ZERO)) {
        if !formed {
            let made: Option<Vec<(IVec3, u16)>> = p.cells(t).zip(&p.cells).map(|((d, ps), c)| takes(ps, t, is(d), || p.outer(c.0)).map(|m| (at(d), m))).collect();
            if let Some(made) = made {
                return made;
            }
        } else if p.cells(t).all(|(d, ps)| ps.iter().any(|q| q.formed.contains(&is(d)))) {
            return Vec::new();
        }
    }
    // (another formed machine's pieces stay: a heart put against one or under it, or a wall the two share)
    reach().iter().filter_map(|&d| MULTIBLOCKS.formed.get(&is(d)).map(|f| (at(d), f.1))).filter(|(c, _)| owners_in(cells, *c).all(|h| h == b)).collect()
}

/// What `m` in a cell that takes `pieces` is formed into, in a pattern turned `t`: a placed piece its formed one; in an `outer` cell a piece
/// another machine has formed stays what it is. None when it is no piece of the cell.
fn takes(pieces: &[Piece], t: usize, m: u16, outer: impl Fn() -> bool) -> Option<u16> {
    pieces.iter().find_map(|q| if q.placed(t) == m { Some(q.formed(t)) } else { q.formed.contains(&m).then_some(m) }).filter(|f| *f != m || outer())
}

/// The formed heart the block in `b` is a piece of, itself too: its cell; of a wall two share, the first's. Of a chip fab's body, its fab.
pub fn of(w: &World, b: Block) -> Option<Block> {
    owners(w, b).next().or_else(|| fab_of(w, b))
}

/// The cells of a chip fab `m` at `b`: its own first, then its body, 4 deep along its turn (its front the way the player looked), 4 across
/// (one to its left, two to its right) and 4 high.
pub fn fab_cells(b: Block, m: u16) -> Vec<Block> {
    let [c, s] = crate::edit::TURNS[BLOCKS.get(m).map_or(0, |d| d.turn as usize) % 4];
    let (f, side) = (IVec3::new(c, s, 0), IVec3::new(-s, c, 0));
    let mut v = vec![b];
    for z in 0..4 {
        for i in 0..4 {
            for j in -1..3 {
                let d = f * i + side * j + IVec3::Z * z;
                if d != IVec3::ZERO {
                    v.push(Block { pos: b.pos + d, ..b });
                }
            }
        }
    }
    v
}

/// The chip fab whose body the block in `b` is.
fn fab_of(w: &World, b: Block) -> Option<Block> {
    let named = |c: Block, n: &str| w.edit(c).and_then(|m| BLOCKS.get(m)).is_some_and(|d| d.upright() == BLOCKS.id(n));
    if !named(b, "chip fab body") {
        return None;
    }
    let near = (-3..=0).flat_map(|z| (-3..=3).flat_map(move |y| (-3..=3).map(move |x| Block { pos: b.pos + IVec3::new(x, y, z), ..b })));
    near.filter(|c| named(*c, "chip fab")).find(|c| fab_cells(*c, w.block(*c)).contains(&b))
}

/// Every formed heart the block in `b` is a piece of.
pub fn owners(w: &World, b: Block) -> impl Iterator<Item = Block> + '_ {
    let cells = move |c: IVec3| w.edit(Block { pos: c, ..b }).unwrap_or(AIR);
    owners_in(&cells, b.pos).collect::<Vec<_>>().into_iter().map(move |c| Block { pos: c, ..b })
}

/// The same in any grid of cells.
pub fn owners_in<'a>(cells: &'a dyn Fn(IVec3) -> u16, b: IVec3) -> impl Iterator<Item = IVec3> + 'a {
    let m = Some(cells(b)).filter(|m| MULTIBLOCKS.formed.contains_key(m));
    let own = m.filter(|m| MULTIBLOCKS.hearts.contains_key(m)).map(|_| b);
    // (the cells that take `m` in each turn, their heart that far back formed and turned so)
    let near = m.filter(|_| own.is_none()).into_iter().flat_map(move |m| {
        let k = MULTIBLOCKS.formed[&m].0;
        MULTIBLOCKS.homes[&m].iter().map(move |&(t, d)| (t, b - d)).filter(move |&(t, c)| MULTIBLOCKS.hearts.get(&cells(c)) == Some(&(k, t, true))).map(|(_, c)| c)
    });
    own.into_iter().chain(near)
}

/// The middle cell of the pattern whose heart, placed or formed, is at `b`: where it stands, its heart being in an outer face (ADR 0455).
pub fn middle(w: &World, b: Block) -> Option<Block> {
    let (p, t, _) = heart(w.edit(b)?)?;
    let (lo, hi) = p.cells(t).fold((IVec3::MAX, IVec3::MIN), |(lo, hi), (d, _)| (lo.min(d), hi.max(d)));
    Some(Block { pos: b.pos + (lo + hi) / 2, ..b })
}

/// What a cell of a machine still to form holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Nothing,
    /// A piece it takes.
    Fits,
    /// Anything else: it must go first.
    Wrong,
}

/// The machine whose unformed heart `m` is in, or would go into, cell `b` (ADR 0455): every other cell, the block to place there (a port's
/// first) and what it holds now; a cell past its face's edge is left out. None for any other block.
pub fn plan(w: &World, b: Block, m: u16) -> Vec<(Block, u16, Holds)> {
    let Some((p, t, false)) = heart(m) else { return Vec::new() };
    let holds = |c: Block, ps: &[Piece], outer: bool| match w.block(c) {
        AIR => Holds::Nothing,
        is if takes(ps, t, is, || outer).is_some() => Holds::Fits,
        _ => Holds::Wrong,
    };
    let n = w.bodies[b.body as usize].n;
    p.cells(t).zip(&p.cells).skip(1).map(|((d, ps), c)| (Block { pos: b.pos + d, ..b }, ps, p.outer(c.0))).filter(|(c, ..)| (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y)).map(|(c, ps, outer)| (c, ps[0].placed(t), holds(c, ps, outer))).collect()
}

/// The unformed heart whose `plan` shows with `held` in hand: the first of `at` (the aimed block, then the cell a piece would go into)
/// that is one, whatever is held, or with a piece of its other cells in hand one a cell of which is there (an interface in hand is a machine of its own).
pub fn site(w: &World, held: Option<u16>, at: &[Block]) -> Option<Block> {
    let unformed = |h: &Block| w.edit(*h).and_then(heart).filter(|h| !h.2);
    if let Some(h) = at.first().filter(|h| unformed(h).is_some()) {
        return Some(*h);
    }
    let held = held?;
    if heart(held).is_some() || !MULTIBLOCKS.rows.iter().any(|p| p.takes(held)) {
        return None;
    }
    let near = |b: &Block| reach().iter().map(|d| (d, Block { pos: b.pos - *d, ..*b })).find(|(d, h)| unformed(h).is_some_and(|(p, t, _)| p.takes(held) && p.cells(t).any(|c| c.0 == **d))).map(|f| f.1);
    at.iter().find_map(near)
}

/// The cells of the pattern whose heart, placed or formed, is at `b`, its own first; none for any other block.
pub fn cells_of(w: &World, b: Block) -> Vec<Block> {
    w.edit(b).and_then(heart).map_or(Vec::new(), |(p, t, _)| p.cells(t).map(|(d, _)| Block { pos: b.pos + d, ..b }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owners of a formed piece by its kept steps are those the patterns give looked through one by one, in the same order: every machine in every
    /// turn, a second one beside it that may share its wall.
    #[test]
    fn a_pieces_owners_are_the_patterns() {
        let slow = |cells: &dyn Fn(IVec3) -> u16, b: IVec3| -> Vec<IVec3> {
            let m = cells(b);
            let mut out = Vec::new();
            for (k, p) in MULTIBLOCKS.rows.iter().enumerate() {
                for t in 0..p.turns() {
                    for (d, _) in p.cells(t).filter(|(_, ps)| ps.iter().any(|q| q.formed.contains(&m))) {
                        if MULTIBLOCKS.hearts.get(&cells(b - d)) == Some(&(k, t, true)) {
                            out.push(b - d);
                        }
                    }
                }
            }
            out
        };
        for p in &MULTIBLOCKS.rows {
            for t in 0..p.turns() {
                let mut at: HashMap<IVec3, u16> = HashMap::new();
                let side = 1 + p.cells(t).map(|(d, _)| d.x).max().unwrap() - p.cells(t).map(|(d, _)| d.x).min().unwrap();
                for x in [0, side - 1] {
                    p.cells(t).for_each(|(d, ps)| _ = at.insert(d + IVec3::X * x, ps[ps.len() - 1].formed(t)));
                }
                let cells = |c: IVec3| at.get(&c).copied().unwrap_or(AIR);
                for &b in at.keys().filter(|b| !MULTIBLOCKS.hearts.contains_key(&at[*b])) {
                    assert_eq!(owners_in(&cells, b).collect::<Vec<_>>(), slow(&cells, b), "{} turned {t} at {b}", p.name);
                }
            }
        }
    }

    fn small() -> (World, Block) {
        let w = World::new(768, 256, 7);
        let b = w.block_at(w.bodies[0].centre + glam::DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
        (w, b)
    }

    fn set(w: &mut World, v: &[(Block, u16)]) {
        v.iter().for_each(|&(b, m)| drop(w.set_block(b, m)));
    }

    /// The pieces of pattern `p` turned `t` placed round `b`, each port's `k`th piece (or its last).
    fn placed(p: &Pattern, t: usize, b: Block, k: usize) -> Vec<(Block, u16)> {
        p.cells(t).map(|(d, ps)| (Block { pos: b.pos + d, ..b }, ps[k.min(ps.len() - 1)].placed(t))).collect()
    }

    /// Every pattern of the data file, in each of its turns and with each piece of its ports: every piece placed makes it, one short
    /// does not, one gone (a corner, then the heart) gives back all that was placed but that one, and put back it forms again.
    #[test]
    fn each_pattern_forms_and_comes_apart_in_each_turn() {
        for p in &MULTIBLOCKS.rows {
            let ports = p.cells.iter().map(|c| c.1.len()).max().unwrap();
            for (t, k) in (0..p.turns()).flat_map(|t| (0..ports).map(move |k| (t, k))) {
                let (mut w, b) = small();
                let at = |d: IVec3| Block { pos: b.pos + d, ..b };
                let placed = placed(p, t, b, k);
                let n = placed.len();
                set(&mut w, &placed[..n - 1]);
                assert!(settle(&w, b).is_empty(), "{} turn {t}: a piece short", p.name);
                let left = |w: &World| plan(w, b, w.block(b)).into_iter().filter(|c| c.2 != Holds::Fits).map(|c| c.0).collect::<Vec<_>>();
                assert_eq!(left(&w), vec![placed[n - 1].0]);
                set(&mut w, &placed[n - 1..]);
                assert!(left(&w).is_empty());
                let made = settle(&w, b);
                assert_eq!(made.len(), n);
                set(&mut w, &made);
                assert!(settle(&w, b).is_empty() && left(&w).is_empty(), "whole, it stays");
                for (c, _) in &placed {
                    assert_eq!(of(&w, *c), Some(b), "{} turn {t}: {}", p.name, c.pos - b.pos);
                }
                let far = p.cells(t).map(|(d, _)| d).max_by_key(|d| d.x).unwrap() + IVec3::X;
                assert_eq!(of(&w, at(far)), None);
                for gone in [placed[n - 1].0, b] {
                    w.set_block(gone, AIR);
                    let back = settle(&w, b);
                    assert_eq!(back.len(), n - 1, "{} turn {t}: {}", p.name, gone.pos - b.pos);
                    set(&mut w, &back);
                    assert!(placed.iter().all(|&(c, m)| c == gone || w.block(c) == m));
                    w.set_block(gone, placed.iter().find(|q| q.0 == gone).unwrap().1);
                    let again = settle(&w, b);
                    assert_eq!(again.len(), n);
                    set(&mut w, &again);
                }
            }
        }
    }

    /// A heart put against a formed pattern, or under it, takes none of its pieces.
    #[test]
    fn a_heart_beside_a_formed_one_leaves_it_whole() {
        for p in &MULTIBLOCKS.rows {
            let (mut w, b) = small();
            let made: Vec<(Block, u16)> = p.cells(0).map(|(d, ps)| (Block { pos: b.pos + d, ..b }, ps[0].formed(0))).collect();
            set(&mut w, &made);
            let (lo, hi) = p.cells(0).fold((IVec3::MAX, IVec3::MIN), |(lo, hi), (d, _)| (lo.min(d), hi.max(d)));
            for d in [IVec3::new(hi.x + 1, 0, 0), IVec3::new(0, 0, lo.z - 1), IVec3::new(0, 0, lo.z - 2)] {
                let c = Block { pos: b.pos + d, ..b };
                w.set_block(c, p.cells[0].1[0].placed(0));
                assert!(settle(&w, c).is_empty() && settle(&w, b).is_empty(), "{} {d}", p.name);
            }
        }
    }

    /// The rows' blocks: every piece a block, every formed block dropping its placed piece and no turn of what it drops (so never
    /// placed by a player), no formed block in two patterns or placed in any.
    #[test]
    fn the_rows_pieces_are_blocks_and_formed_ones_drop_what_was_placed() {
        assert!(MULTIBLOCKS.named("steel boiler").is_some());
        let placed: Vec<u16> = MULTIBLOCKS.rows.iter().flat_map(|p| p.cells.iter().flat_map(|c| c.1.iter().flat_map(|q| q.placed.clone()))).collect();
        let mut seen = HashMap::new();
        for (k, p) in MULTIBLOCKS.rows.iter().enumerate() {
            for q in p.cells.iter().flat_map(|c| &c.1) {
                for &f in &q.formed {
                    let d = BLOCKS.get(f).unwrap();
                    assert_eq!(d.drops, Some(q.placed[0]), "{}: {}", p.name, d.name);
                    assert!(!crate::edit::turns_into(q.placed[0], f), "{}: {} could be placed", p.name, d.name);
                    assert!(*seen.entry(f).or_insert(k) == k && !placed.contains(&f), "{}: {}", p.name, d.name);
                }
                assert!(q.placed.iter().chain(&q.formed).all(|m| BLOCKS.get(*m).is_some()));
            }
        }
    }

    /// ADR 0452: every casing of the steel boiler but the one shut in at its core may be any of its parts, each formed into its own
    /// block, and one of each together, wherever, still make it.
    #[test]
    fn any_outer_casing_may_be_any_part() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        let parts = [("safety valve", "boiler valve"), ("boiler intake", "boiler inlet"), ("shaft outlet", "boiler outlet"), ("generator", "boiler generator")].map(|(a, b)| (BLOCKS.id(a), BLOCKS.id(b)));
        let forms = |swap: &[(IVec3, (u16, u16))]| {
            let (mut w, b) = small();
            set(&mut w, &placed(p, 0, b, 0));
            let at = |d: IVec3| Block { pos: b.pos + d, ..b };
            swap.iter().for_each(|(d, m)| drop(w.set_block(at(*d), m.0)));
            let made = settle(&w, b);
            swap.iter().all(|(d, m)| made.contains(&(at(*d), m.1)))
        };
        for (d, _) in p.cells(0).filter(|c| c.0 != IVec3::ZERO) {
            for m in parts {
                assert_eq!(forms(&[(d, m)]), d != p_core(), "{d}");
            }
        }
        assert!(forms(&[(IVec3::new(1, 1, 2), parts[0]), (IVec3::new(0, 1, 0), parts[1]), (IVec3::new(0, -1, 1), parts[2]), (IVec3::new(2, 0, 0), parts[3])]));
    }

    /// The steel boiler's row is today's shape (ADR 0455): its interface in the middle of its front's bottom row, its other cells behind
    /// and over it the way the player who placed it looked, in each of its four turns.
    #[test]
    fn the_steel_boiler_is_three_by_three_by_three_behind_its_interface() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        assert_eq!((p.cells.len(), p.turns()), (27, 4));
        for t in 0..4 {
            let ahead = IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0);
            for (d, ps) in p.cells(t) {
                let (deep, wide) = (d.dot(ahead), d.dot(IVec3::new(-ahead.y, ahead.x, 0)));
                assert!((0..=2).contains(&deep) && (-1..=1).contains(&wide) && (0..=2).contains(&d.z), "turn {t}: {d}");
                let d = BLOCKS.get(ps[0].formed(t)).unwrap();
                assert_eq!(d.name.starts_with("steel boiler"), (deep, wide) == (0, 0) && ps.len() == 1, "{}", d.name);
            }
            let heart = BLOCKS.get(p.cells[0].1[0].placed(t)).unwrap();
            assert_eq!((heart.turn as usize, crate::edit::turned_of(heart.id)), (t, BLOCKS.id("steel boiler interface")));
        }
    }

    /// The ghost (ADR 0455): a held interface plans the whole machine in the cells it would take; placed, each cell says what to place
    /// there and whether what it holds fits: a casing or any part does, ground or any other block does not.
    #[test]
    fn the_plan_tells_empty_fitting_and_wrong_cells() {
        let (mut w, b) = small();
        let at = |d: IVec3| Block { pos: b.pos + d, ..b };
        let (face, casing) = (BLOCKS.id("steel boiler interface"), BLOCKS.id("boiler casing"));
        let all = plan(&w, b, face);
        assert_eq!(all.len(), 26);
        assert!(all.iter().all(|c| (c.1, c.2) == (casing, Holds::Nothing)) && all.iter().all(|c| c.0 != b));
        w.set_block(b, face);
        let core = p_core();
        set(&mut w, &[(at(IVec3::Y), casing), (at(-IVec3::Y), BLOCKS.id("safety valve")), (at(IVec3::X), BLOCKS.id("granite")), (at(core), BLOCKS.id("generator"))]);
        let holds = |d: IVec3| plan(&w, b, face).iter().find(|c| c.0 == at(d)).unwrap().2;
        assert_eq!([IVec3::Y, -IVec3::Y, IVec3::X, core, IVec3::Z].map(holds), [Holds::Fits, Holds::Fits, Holds::Wrong, Holds::Wrong, Holds::Nothing], "no part in the core");
        assert!(plan(&w, b, casing).is_empty() && plan(&w, b, BLOCKS.id("steel boiler")).is_empty());
    }

    /// The steel boiler's one cell shut in on every side.
    fn p_core() -> IVec3 {
        IVec3::new(1, 0, 1)
    }

    /// The machine shown: the interface looked at, whatever is in hand; with a piece in hand, one it goes to from any of its cells, or
    /// from the ground beside it by the cell the piece would go into; none far off, with no piece in hand, or once it is formed.
    #[test]
    fn the_site_is_the_interface_aimed_at_or_near_with_a_piece_in_hand() {
        let (mut w, b) = small();
        let at = |d: IVec3| Block { pos: b.pos + d, ..b };
        let (casing, granite) = (BLOCKS.id("boiler casing"), BLOCKS.id("granite"));
        w.set_block(b, BLOCKS.id("steel boiler interface 2"));
        w.set_block(at(-IVec3::X), casing);
        assert_eq!((site(&w, None, &[b]), site(&w, Some(granite), &[b])), (Some(b), Some(b)));
        assert_eq!(site(&w, Some(casing), &[at(-IVec3::X)]), Some(b), "from a casing of it");
        assert_eq!(site(&w, Some(BLOCKS.id("safety valve")), &[at(IVec3::new(-2, 1, 2))]), Some(b), "from its far top corner");
        let ground = at(IVec3::new(-1, 1, -1));
        assert_eq!((site(&w, Some(casing), &[ground]), site(&w, Some(casing), &[ground, at(IVec3::new(-1, 1, 0))])), (None, Some(b)));
        assert_eq!((site(&w, Some(granite), &[at(-IVec3::X)]), site(&w, None, &[at(-IVec3::X)]), site(&w, Some(casing), &[at(IVec3::new(5, 0, 0))])), (None, None, None));
        // (the cell in front of it is none of its own, as it would be turned the other way; a second interface is no piece of this one)
        assert_eq!(site(&w, Some(casing), &[at(IVec3::X)]), None);
        assert_eq!(site(&w, Some(BLOCKS.id("steel boiler interface")), &[at(-IVec3::X)]), None);
        assert_eq!(middle(&w, b), Some(at(IVec3::new(-1, 0, 1))));
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        set(&mut w, &placed(p, 2, b, 0));
        let made = settle(&w, b);
        set(&mut w, &made);
        assert_eq!((made.len(), site(&w, Some(casing), &[b])), (27, None), "formed");
    }

    /// A boiler formed before 0455, its heart in the middle of its bottom layer, comes apart whole: no formed block stays.
    #[test]
    fn a_boiler_of_the_old_shape_comes_apart_whole() {
        let (mut w, b) = small();
        let cells: Vec<Block> = (0..27).map(|i| Block { pos: b.pos + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9), ..b }).collect();
        for c in &cells {
            w.set_block(*c, BLOCKS.id(if *c == b { "steel boiler" } else { "boiler wall" }));
        }
        let parted = settle(&w, b);
        set(&mut w, &parted);
        assert!(cells.iter().all(|c| w.block(*c) == BLOCKS.id(if *c == b { "steel boiler interface" } else { "boiler casing" })));
    }

    /// What an edit by a heart costs: `settle` on a formed whole boiler (what every edit within its reach runs) and on an interface
    /// one piece short, and the ghost's look-up. `cargo test -p engine --lib --release -- multiblocks::tests::cost --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost() {
        let (mut w, b) = small();
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        let all = placed(p, 0, b, 0);
        set(&mut w, &all[..26]);
        let time = |w: &World, f: &dyn Fn(&World) -> usize| {
            let t = std::time::Instant::now();
            let n: usize = (0..10_000).map(|_| f(w)).sum();
            (t.elapsed().as_secs_f64() * 1e2, n)
        };
        let short = time(&w, &|w| settle(w, b).len());
        let ghost = time(&w, &|w| site(w, Some(all[1].1), &[Block { pos: b.pos + IVec3::X, ..b }]).map_or(0, |h| plan(w, h, w.block(h)).len()));
        let none = time(&w, &|w| site(w, Some(BLOCKS.id("granite")), &[Block { pos: b.pos + IVec3::X, ..b }]).iter().count());
        set(&mut w, &all[26..]);
        let made = settle(&w, b);
        set(&mut w, &made);
        let whole = time(&w, &|w| settle(w, b).len());
        eprintln!("us a call: settle whole {:.2}, settle a piece short {:.2}, ghost by an interface {:.2}, ghost with no piece in hand {:.3}", whole.0, short.0, ghost.0, none.0);
    }

    /// Two formed boilers side by side, three apart along the axle's line and along the other axis: every piece is its own
    /// boiler's, and one piece of the first dug parts the first only.
    #[test]
    fn two_boilers_side_by_side_keep_their_own_pieces() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        for apart in [IVec3::new(3, 0, 0), IVec3::new(0, 3, 0)] {
            let (mut w, a) = small();
            let b = Block { pos: a.pos + apart, ..a };
            for h in [a, b] {
                set(&mut w, &placed(p, 0, h, 0));
                let made = settle(&w, h);
                assert_eq!(made.len(), 27);
                set(&mut w, &made);
            }
            for h in [a, b] {
                for (c, _) in placed(p, 0, h, 0) {
                    assert_eq!(of(&w, c), Some(h), "{apart}: {}", c.pos - h.pos);
                }
            }
            let gone = Block { pos: a.pos + apart.signum() + 2 * IVec3::Z, ..a };
            w.set_block(gone, AIR);
            let back = settle(&w, a);
            assert_eq!(back.len(), 26);
            assert!(back.iter().all(|(c, _)| placed(p, 0, a, 0).iter().any(|q| q.0 == *c)), "{apart}: the first's pieces only");
            assert!(settle(&w, b).is_empty());
        }
    }

    /// Two boilers with one wall between them (ADR 0477), side by side or back to back: the second takes the first's
    /// wall for its own; a wall casing gone parts both; one of the first's own parts the first alone; put back, each
    /// forms again. A machine reaching into another, not only its wall, does not form. (One on the other shares none.)
    #[test]
    fn two_boilers_share_a_wall() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        let step = |a: Block, d: IVec3| Block { pos: a.pos + d, ..a };
        let build = |w: &mut World, h: Block, t: usize, port: usize| {
            for (c, m) in placed(p, t, h, port) {
                if w.block(c) == AIR {
                    w.set_block(c, m);
                }
            }
            let made = settle(w, h);
            set(w, &made);
            made.len()
        };
        for (apart, t) in [(IVec3::new(0, 2, 0), 0), (IVec3::new(4, 0, 0), 2)] {
            // (every kind of piece in the wall)
            for port in 0..p.cells.iter().map(|c| c.1.len()).max().unwrap() {
                let (mut w, a) = small();
                let b = step(a, apart);
                assert_eq!((build(&mut w, a, 0, port), build(&mut w, b, t, port)), (27, 27), "{apart}, piece {port}");
                let whole = |w: &World, h: Block| w.edit(h).and_then(heart).is_some_and(|h| h.2) && settle(w, h).is_empty();
                assert!(whole(&w, a) && whole(&w, b), "{apart}: both stand");
                let (of_a, of_b) = (cells_of(&w, a), cells_of(&w, b));
                let wall = *of_a.iter().find(|c| of_b.contains(c)).unwrap();
                assert_eq!(of_a.iter().filter(|c| of_b.contains(c)).count(), 9);
                let own = *of_a.iter().find(|c| **c != a && !of_b.contains(c)).unwrap();
                // the first's own casing: the second keeps its wall
                let was = w.block(own);
                w.set_block(own, AIR);
                let back = settle(&w, a);
                assert_eq!(back.len(), 17, "{apart}: its 26 left less the wall's 9");
                set(&mut w, &back);
                assert!(whole(&w, b) && !whole(&w, a));
                w.set_block(own, MULTIBLOCKS.formed[&was].1);
                let made = settle(&w, a);
                set(&mut w, &made);
                assert!(whole(&w, a) && whole(&w, b), "{apart}: again");
                // a casing of the wall: both part, and nothing formed is left
                w.set_block(wall, AIR);
                for h in [a, b] {
                    let back = settle(&w, h);
                    set(&mut w, &back);
                }
                assert!(of_a.iter().chain(&of_b).all(|c| formed(w.block(*c)).is_none()), "{apart}: both come apart whole");
            }
        }
        let (mut w, a) = small();
        build(&mut w, a, 0, 0);
        assert_eq!(build(&mut w, step(a, IVec3::new(0, 1, 0)), 0, 0), 0, "one block over is no wall");
        assert!(settle(&w, a).is_empty());
    }

    /// A bad row is refused with a message that names what is wrong.
    #[test]
    fn a_bad_row_is_refused_and_named() {
        let text = include_str!("../../../data/multiblocks.toml");
        let bad = |from: &str, to: &str| {
            assert!(text.contains(from), "{from}");
            Multiblocks::parse(&text.replace(from, to), &BLOCKS).err().unwrap_or_default()
        };
        assert!(Multiblocks::parse(text, &BLOCKS).is_ok());
        assert!(bad("\"CCC HCC CCC\"", "\"CCC HCC CC\"").contains("as many"));
        assert!(bad("\"CCC HCC CCC\"", "\"CCC HXC CCC\"").contains("letter 'X'"));
        assert!(bad("\"CCC HCC CCC\"", "\"CCC HCC CHC\"").contains("heart 'H': 2 cells"));
        assert!(bad("placed = \"steel boiler interface\"", "placed = \"cheese\"").contains("cheese"));
        assert!(bad("placed = \"steel boiler interface\"", "plaed = \"steel boiler interface\"").contains("plaed"), "an unknown key is an error");
        assert!(bad("heart = \"H\"", "hearth = \"H\"").contains("hearth"));
        assert!(bad("formed = \"boiler inlet\"", "formed = \"boiler casing\"").contains("does not drop"));
        assert!(bad("C = [", "B = [").contains("letter 'C'"));
        let twice = format!("{text}\n{}", &text[text.find("[[multiblock]]").unwrap()..].replace("name = \"steel boiler\"", "name = \"other\""));
        assert!(Multiblocks::parse(&twice, &BLOCKS).err().unwrap_or_default().contains("is in 'steel boiler' too"), "no formed block in two patterns");
        let two = |placed: &str, formed: &str| format!("[[multiblock]]\nname = \"steel boiler\"\nheart = \"H\"\nlayers = [\"HC\"]\n[multiblock.key]\nH = {{ placed = \"{placed}\", formed = \"{formed}\" }}\nC = {{ placed = \"steel boiler interface\", formed = \"steel boiler\" }}\n");
        let e = |t: String| Multiblocks::parse(&t, &BLOCKS).err().unwrap_or_default();
        let twin = e(two("steel boiler interface", "steel boiler"));
        assert!(twin.contains("stands in another cell"), "a heart's block in another cell is a second heart: {twin}");
        let plain = e(two("boiler casing", "boiler wall"));
        assert!(plain.contains("'steel boiler interface'"), "a machine's heart is its own interface: {plain}");
    }

    /// [draft] ADR 0506: the aluminium smelter and the arc furnace are multiblocks heated by wire; every wall of each carries power (its
    /// copper bus), so a cable on any wall reaches the heart, whose furnace is powered.
    #[test]
    fn the_smelter_and_the_arc_furnace_are_powered_through_their_walls() {
        use crate::power::{Kind, MACHINES};
        for name in ["aluminium smelter", "arc furnace", "induction furnace", "rocket works"] {
            let p = MULTIBLOCKS.named(name).unwrap_or_else(|| panic!("no row {name}"));
            let heart = p.cells[0].1[0].formed(0);
            assert!(crate::recipes::RECIPES.furnace(heart).is_some_and(|f| f.powered || f.driven), "{name}");
            for (d, ps) in p.cells(0).skip(1) {
                assert!(ps.iter().any(|q| matches!(MACHINES.of(q.formed(0)).map(|m| m.kind), Some(Kind::Wire { .. }))), "{name} {d}: a wall that carries");
            }
        }
    }
}
