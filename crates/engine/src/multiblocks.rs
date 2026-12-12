//! Multiblocks (ADR 0402, 0429): machines built of many blocks, each a row of `data/multiblocks.toml`: layers of letters and a key
//! that names what each cell is placed as and formed into, a port's cell any one of several. Every cell holding a piece it takes,
//! the pieces turn into the formed blocks; one gone, the others turn back into what was placed. The heart's cell carries the
//! machine and the pattern turns with it. Nothing is saved but the blocks.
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
    /// Every step from a heart to one of its cells, of every pattern in every turn.
    reach: Vec<IVec3>,
}

impl Multiblocks {
    /// The rows of the file's text, their blocks by name in `blocks`.
    pub fn parse(text: &str, blocks: &Registry) -> Result<Multiblocks, String> {
        let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
        let id = |n: &str| blocks.placeable().find(|d| d.name == n).map(|d| d.id);
        let twins = |n: &str| id(n).map(|first| std::iter::once(first).chain((1..4).map_while(|t| id(&format!("{n} {t}")))).collect::<Vec<u16>>()).ok_or_else(|| format!("no block '{n}' in data/blocks.toml"));
        let mut out = Multiblocks { rows: Vec::new(), hearts: HashMap::new(), formed: HashMap::new(), reach: Vec::new() };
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
    let at = |d: IVec3| Block { pos: b.pos + d, ..b };
    let is = |d: IVec3| w.edit(at(d)).unwrap_or(AIR);
    if let Some((p, t, formed)) = heart(is(IVec3::ZERO)) {
        if !formed {
            let made: Option<Vec<(Block, u16)>> = p.cells(t).map(|(d, ps)| ps.iter().find(|q| q.placed(t) == is(d)).map(|q| (at(d), q.formed(t)))).collect();
            if let Some(made) = made {
                return made;
            }
        } else if p.cells(t).all(|(d, ps)| ps.iter().any(|q| q.formed(t) == is(d))) {
            return Vec::new();
        }
    }
    // (a heart put against a formed one, or under it, has that one's pieces in its own cells: they stay)
    reach().iter().filter_map(|&d| MULTIBLOCKS.formed.get(&is(d)).map(|f| (at(d), f.1))).filter(|(c, _)| of(w, *c).is_none_or(|h| h == b)).collect()
}

/// The formed heart the block in `b` is a piece of, itself too: its cell.
pub fn of(w: &World, b: Block) -> Option<Block> {
    let m = w.edit(b)?;
    let &(k, _) = MULTIBLOCKS.formed.get(&m)?;
    if MULTIBLOCKS.hearts.contains_key(&m) {
        return Some(b);
    }
    let p = &MULTIBLOCKS.rows[k];
    // (the cells that take `m` in each turn, their heart that far back formed and turned so)
    (0..p.turns())
        .flat_map(|t| p.cells(t).filter(move |(_, ps)| ps.iter().any(|q| q.formed(t) == m)).map(move |(d, _)| (t, Block { pos: b.pos - d, ..b })))
        .find(|&(t, c)| w.edit(c).and_then(|h| MULTIBLOCKS.hearts.get(&h)) == Some(&(k, t, true)))
        .map(|(_, c)| c)
}

/// The cells of the pattern of the unformed heart at `b` that do not hold a piece they take: what is still to place. None for any
/// other block.
pub fn missing(w: &World, b: Block) -> Vec<Block> {
    let Some((p, t, false)) = w.edit(b).and_then(heart) else { return Vec::new() };
    let at = |d: IVec3| Block { pos: b.pos + d, ..b };
    p.cells(t).filter(|(d, ps)| !ps.iter().any(|q| Some(q.placed(t)) == w.edit(at(*d)))).map(|(d, _)| at(d)).collect()
}

/// The ghost's cells (ADR 0429): with `held` in hand a placed piece of a pattern, and the first of `at` (the aimed block, then the
/// cell a piece would go into) that is that pattern's unformed heart or a cell in reach of one, that heart's `missing`; else none.
pub fn to_place(w: &World, held: u16, at: &[Block]) -> Vec<Block> {
    let takes = |k: usize| MULTIBLOCKS.rows[k].cells.iter().any(|c| c.1.iter().any(|q| q.placed.contains(&held)));
    if !(0..MULTIBLOCKS.rows.len()).any(takes) {
        return Vec::new();
    }
    let heart = |h: &Block| w.edit(*h).and_then(|m| MULTIBLOCKS.hearts.get(&m)).is_some_and(|&(k, _, f)| !f && takes(k));
    let near = |b: &Block| std::iter::once(IVec3::ZERO).chain(reach().iter().copied()).map(|d| Block { pos: b.pos - d, ..*b }).find(heart);
    at.iter().find_map(near).map_or(Vec::new(), |h| missing(w, h))
}

/// The cells of the pattern whose heart, placed or formed, is at `b`, its own first; none for any other block.
pub fn cells_of(w: &World, b: Block) -> Vec<Block> {
    w.edit(b).and_then(heart).map_or(Vec::new(), |(p, t, _)| p.cells(t).map(|(d, _)| Block { pos: b.pos + d, ..b }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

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
                assert_eq!(missing(&w, b), vec![placed[n - 1].0]);
                set(&mut w, &placed[n - 1..]);
                assert!(missing(&w, b).is_empty());
                let made = settle(&w, b);
                assert_eq!(made.len(), n);
                set(&mut w, &made);
                assert!(settle(&w, b).is_empty() && missing(&w, b).is_empty(), "whole, it stays");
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

    /// A port takes each of its pieces: the steel boiler's axle ends a casing or a generator (ADR 0434), its two cells over its fire doors a
    /// casing or an intake (ADR 0430), its top middle a casing or a safety valve, each formed into its own block.
    #[test]
    fn a_port_takes_each_of_its_pieces() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        let name = |m: u16| BLOCKS.get(m).unwrap().name.as_str();
        let ports: Vec<(IVec3, Vec<(&str, &str)>)> = p.cells(0).filter(|c| c.1.len() > 1).map(|(d, ps)| (d, ps.iter().map(|q| (name(q.placed(0)), name(q.formed(0)))).collect())).collect();
        let (intake, valve) = (vec![("boiler casing", "boiler wall"), ("boiler intake", "boiler inlet")], vec![("boiler casing", "boiler wall"), ("safety valve", "boiler valve")]);
        let generator = vec![("boiler casing", "boiler axle"), ("generator", "boiler generator")];
        let want = [(IVec3::new(-1, 0, 0), generator.clone()), (IVec3::new(1, 0, 0), generator), (IVec3::new(0, -1, 1), intake.clone()), (IVec3::new(0, 1, 1), intake), (IVec3::new(0, 0, 2), valve)];
        assert_eq!(ports, want);
        for (d, ps) in p.cells(0).filter(|c| c.1.len() > 1) {
            for k in 0..ps.len() {
                let (mut w, b) = small();
                set(&mut w, &placed(p, 0, b, k));
                let made = settle(&w, b);
                let at = Block { pos: b.pos + d, ..b };
                assert_eq!(made.iter().find(|m| m.0 == at).map(|m| m.1), Some(ps[k].formed(0)), "{d}");
            }
        }
    }

    /// The steel boiler's row is today's shape: the firebox in the middle of the bottom layer, the cells along its axle (along the
    /// firebox's turn) its shaft's ends, the top middle its port, walls elsewhere.
    #[test]
    fn the_steel_boiler_is_three_by_three_by_three_round_its_firebox() {
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        assert_eq!((p.cells.len(), p.turns()), (27, 2));
        for t in 0..2 {
            let a = IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0);
            for (d, ps) in p.cells(t) {
                assert!((-1..=1).contains(&d.x) && (-1..=1).contains(&d.y) && (0..=2).contains(&d.z));
                let want = match d {
                    IVec3::ZERO => if t == 0 { "steel boiler" } else { "steel boiler 1" },
                    d if d == IVec3::new(0, 0, 2) => "boiler wall",
                    d if d == a || d == -a => if t == 0 { "boiler axle" } else { "boiler axle 1" },
                    _ => "boiler wall",
                };
                assert_eq!(BLOCKS.get(ps[0].formed(t)).unwrap().name, want, "turn {t}: {d}");
            }
        }
    }

    /// The ghost: a casing in hand by a firebox shows the cells still to place, looked at from the firebox or a casing beside it;
    /// nothing with a block that is no piece, far off, or once it is formed.
    #[test]
    fn the_ghost_is_the_cells_still_missing_with_a_piece_in_hand() {
        let (mut w, b) = small();
        let at = |d: IVec3| Block { pos: b.pos + d, ..b };
        let casing = BLOCKS.id("boiler casing");
        w.set_block(b, BLOCKS.id("steel firebox"));
        w.set_block(at(IVec3::X), casing);
        assert_eq!(to_place(&w, casing, &[b]).len(), 25);
        assert_eq!(to_place(&w, casing, &[at(IVec3::X)]), to_place(&w, casing, &[b]), "from a casing beside it");
        assert!(!to_place(&w, casing, &[b]).contains(&at(IVec3::X)) && !to_place(&w, casing, &[b]).contains(&b));
        assert_eq!(to_place(&w, BLOCKS.id("safety valve"), &[at(IVec3::new(1, 1, 2))]).len(), 25, "a valve is a piece too, its top corner in reach");
        assert!(to_place(&w, BLOCKS.id("granite"), &[b]).is_empty(), "no piece in hand");
        assert!(to_place(&w, casing, &[at(IVec3::new(4, 0, 0))]).is_empty(), "out of reach");
        let p = MULTIBLOCKS.named("steel boiler").unwrap();
        set(&mut w, &placed(p, 0, b, 0));
        let made = settle(&w, b);
        set(&mut w, &made);
        assert!(to_place(&w, casing, &[b]).is_empty(), "formed");
    }

    /// Laying casings the aim is on the ground beside the firebox, outside its pattern: the cell the casing would go into, over
    /// it and in the pattern, finds the heart.
    #[test]
    fn the_ghost_shows_with_the_ground_beside_the_heart_aimed_at() {
        let (mut w, b) = small();
        let at = |d: IVec3| Block { pos: b.pos + d, ..b };
        w.set_block(b, BLOCKS.id("steel firebox"));
        w.set_block(at(IVec3::new(1, 0, -1)), BLOCKS.id("granite"));
        let casing = BLOCKS.id("boiler casing");
        assert!(to_place(&w, casing, &[at(IVec3::new(1, 0, -1))]).is_empty(), "the ground alone is out of reach");
        assert_eq!(to_place(&w, casing, &[at(IVec3::new(1, 0, -1)), at(IVec3::X)]), missing(&w, b));
        assert_eq!(missing(&w, b).len(), 26);
    }

    /// What an edit by a heart costs: `settle` on a formed whole boiler (what every edit within its reach runs) and on a firebox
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
        let ghost = time(&w, &|w| to_place(w, all[1].1, &[Block { pos: b.pos + IVec3::X, ..b }]).len());
        let none = time(&w, &|w| to_place(w, BLOCKS.id("granite"), &[b]).len());
        set(&mut w, &all[26..]);
        let made = settle(&w, b);
        set(&mut w, &made);
        let whole = time(&w, &|w| settle(w, b).len());
        eprintln!("us a call: settle whole {:.2}, settle a piece short {:.2}, ghost by a firebox {:.2}, ghost with no piece in hand {:.3}", whole.0, short.0, ghost.0, none.0);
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
            let gone = Block { pos: a.pos + apart.signum() + IVec3::Z, ..a };
            w.set_block(gone, AIR);
            let back = settle(&w, a);
            assert_eq!(back.len(), 26);
            assert!(back.iter().all(|(c, _)| placed(p, 0, a, 0).iter().any(|q| q.0 == *c)), "{apart}: the first's pieces only");
            assert!(settle(&w, b).is_empty());
        }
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
        assert!(bad("\"CCC AHA CCC\"", "\"CCC AHA CC\"").contains("as many"));
        assert!(bad("\"CCC AHA CCC\"", "\"CCC AXA CCC\"").contains("letter 'X'"));
        assert!(bad("\"CCC AHA CCC\"", "\"CCC AHA CHC\"").contains("heart 'H': 2 cells"));
        assert!(bad("placed = \"steel firebox\"", "placed = \"cheese\"").contains("cheese"));
        assert!(bad("placed = \"steel firebox\"", "plaed = \"steel firebox\"").contains("plaed"), "an unknown key is an error");
        assert!(bad("heart = \"H\"", "hearth = \"H\"").contains("hearth"));
        assert!(bad("formed = \"boiler axle\"", "formed = \"boiler casing\"").contains("does not drop"));
        assert!(bad("A = [{ placed", "B = [{ placed").contains("letter 'A'"));
        let twice = format!("{text}\n{}", &text[text.find("[[multiblock]]").unwrap()..].replace("name = \"steel boiler\"", "name = \"other\""));
        assert!(Multiblocks::parse(&twice, &BLOCKS).err().unwrap_or_default().contains("is in 'steel boiler' too"), "no formed block in two patterns");
        let hearts = "[[multiblock]]\nname = \"x\"\nheart = \"H\"\nlayers = [\"HC\"]\n[multiblock.key]\nH = { placed = \"boiler casing\", formed = \"boiler wall\" }\nC = { placed = \"boiler casing\", formed = \"boiler axle\" }\n";
        let e = Multiblocks::parse(hearts, &BLOCKS).err().unwrap_or_default();
        assert!(e.contains("'boiler casing'") && e.contains("not its heart"), "a heart's placed block in another cell is a second heart: {e}");
    }
}
