//! Blueprints ([draft], the developer, 2026-12-24: "a super nice robust blueprint system like factorio so it's actually useable"): what is built in a
//! box, with what its machines are set to, as a thing of its own: turned, flipped and laid out anywhere as ghosts for robots or hands to
//! build. One in hand is nobody's item. A player's own are kept by its client (`Library`), with books of them, and pass between friends as a
//! line of text (`to_text`), in which blocks go by name. The server copies and lays out (`server::blueprint`); the client shows with the same rules.
use crate::blocks::{AIR, BLOCKS};
use crate::items::{Stack, CHEST_SLOTS, ITEMS};
use crate::mirror::Mirror;
use crate::robots;
use crate::signal::{self, Signal};
use crate::stores::is_chest;
use crate::world::{Block, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::LazyLock;

/// A blueprint's longest side, cells, and its most blocks.
pub const SIDE: i32 = 128;
pub const CELLS: usize = 1 << 15;
/// How far from the player one is laid out or copied, m: ghosts are drawn on what is in sight, not in reach of the hand.
pub const REACH: f64 = 64.0;
/// How far up or down one in hand is shifted by the wheel, cells.
pub const LIFT: i32 = 64;
/// The most letters of a name, blueprints in a book, and books and blueprints in a library.
pub const NAME: usize = 32;
pub const PAGES: usize = 64;
pub const SHELF: usize = 256;
/// The most empty layers between two built ones that a selection still grows over (`grown`): a room's height.
const GAP: i32 = 3;
/// The slots a chest's name takes.
const NAME_SLOTS: usize = crate::stores::NAME.div_ceil(8);
/// A text's most bytes, once read: a line of a few kilobytes could name gigabytes.
const OPEN: u64 = 8 << 20;

/// What a block is set to, beside which way it stands.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Sets {
    /// The recipe an assembler makes.
    pub make: Option<String>,
    /// What is written in it (`written`): the payload in each slot of it. A chest's: its name (`stores::letters`).
    pub text: Vec<(u8, u64)>,
    /// The things that lie in it to say what it is for, by slot: a sorter's filter, what a request chest asks for. Each is a
    /// real one and is brought.
    pub items: Vec<(u8, Stack)>,
    /// What an automatic switch goes by, and the steps to what it is linked to.
    pub signal: Option<Signal>,
}

impl Sets {
    /// These without a chest's name: that is the one chest's own, no setting to give to others.
    pub fn unnamed(self) -> Option<Box<Sets>> {
        Some(Sets { text: Vec::new(), ..self }).filter(|s| !s.none()).map(Box::new)
    }

    pub fn none(&self) -> bool {
        self.make.is_none() && self.text.is_empty() && self.items.is_empty() && self.signal.is_none()
    }
}

/// Whether a setting is written in block `m`'s slots, as stacks that are no things (`signs::is_text`): a sign, a dial.
pub fn written(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.sign.is_some()) || crate::dials::of(m).is_some()
}

/// How many of block `m`'s first slots hold things that set it (`Sets::items`).
pub fn set_slots(m: u16) -> usize {
    match BLOCKS.get(m) {
        Some(d) if crate::belt::runs(m).is_some() && !d.shows.is_empty() => d.shows.len(),
        _ => robots::asks(m),
    }
}

/// One block of a blueprint, from its lowest corner.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cell {
    pub at: [i16; 3],
    pub block: u16,
    pub sets: Option<Box<Sets>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Blueprint {
    pub name: String,
    pub cells: Vec<Cell>,
    /// The pole lines strung between two of its cells.
    pub lines: Vec<(u32, u32)>,
}

impl Blueprint {
    /// One of `cells`, bottom up, moved so that its lowest corner is at 0.
    pub fn of(name: &str, cells: Vec<Cell>, lines: Vec<(u32, u32)>) -> Blueprint {
        let mut b = Blueprint { name: name.into(), cells, lines };
        b.settle();
        b
    }

    /// Of a single block: a ghost in hand.
    pub fn one(m: u16) -> Blueprint {
        Blueprint::of(ITEMS.name(robots::made_of(m)), vec![Cell { at: [0; 3], block: robots::planned(m), sets: None }], Vec::new())
    }

    /// The block it is of alone, when it is a ghost in hand.
    pub fn single(&self) -> Option<u16> {
        (self.cells.len() == 1).then(|| self.cells[0].block)
    }

    fn settle(&mut self) {
        let lo = self.cells.iter().fold([i16::MAX; 3], |a, c| std::array::from_fn(|k| a[k].min(c.at[k])));
        for c in &mut self.cells {
            c.at = std::array::from_fn(|k| c.at[k] - lo[k]);
        }
        // (bottom up, so that one state always gives the same blueprint and nothing hangs while it is built)
        let mut order: Vec<u32> = (0..self.cells.len() as u32).collect();
        order.sort_by_key(|&k| { let a = self.cells[k as usize].at; (a[2], a[1], a[0]) });
        let mut to = vec![0; order.len()];
        order.iter().enumerate().for_each(|(new, old)| to[*old as usize] = new as u32);
        let mut cells: Vec<Option<Cell>> = std::mem::take(&mut self.cells).into_iter().map(Some).collect();
        self.cells = order.iter().map(|k| cells[*k as usize].take().expect("each once")).collect();
        for l in &mut self.lines {
            let (a, b) = (to[l.0 as usize], to[l.1 as usize]);
            *l = (a.min(b), a.max(b));
        }
        self.lines.sort_unstable();
        self.lines.dedup();
    }

    /// Its size, cells.
    pub fn size(&self) -> IVec3 {
        self.cells.iter().fold(IVec3::ZERO, |s, c| s.max(IVec3::from(c.at.map(|v| v as i32)) + 1))
    }

    /// It `k` quarters round, after a flip across the grid's first way with `flip`.
    pub fn turned(&self, k: u8, flip: bool) -> Blueprint {
        if k.is_multiple_of(4) && !flip {
            return self.clone();
        }
        let m = Mirror { at: Block { body: 0, face: 0, pos: IVec3::ZERO }, axis: 0, between: false };
        let mut twins: HashMap<u16, u16> = HashMap::new();
        let cells = self.cells.iter().map(|c| {
            let block = *twins.entry(c.block).or_insert_with(|| robots::turned(if flip { m.block(c.block) } else { c.block }, k));
            let step = |o: IVec3| robots::turned_step(if flip { o.with_x(-o.x) } else { o }, k);
            // (a switch's links turn with it)
            let sets = c.sets.as_ref().map(|s| Box::new(Sets { signal: s.signal.as_ref().map(|g| g.mapped(step)), ..(**s).clone() }));
            Cell { at: step(IVec3::from(c.at.map(|v| v as i32))).to_array().map(|v| v as i16), block, sets }
        });
        Blueprint::of(&self.name, cells.collect(), self.lines.clone())
    }

    /// The cell its lowest corner goes in when its middle is held over cell `to`, `lift` higher.
    pub fn corner(&self, to: Block, lift: i32) -> Block {
        let s = self.size();
        Block { pos: to.pos + IVec3::new(-((s.x - 1) / 2), -((s.y - 1) / 2), lift), ..to }
    }

    /// The cell in the world of its cell `c`, its lowest corner in `o`.
    pub fn place(o: Block, c: &Cell) -> Block {
        Block { pos: o.pos + IVec3::from(c.at.map(|v| v as i32)), ..o }
    }

    /// The items it takes, the most first: its blocks, what they are set with, and a coil a line.
    pub fn takes(&self) -> Vec<(u16, u32)> {
        let mut n: HashMap<u16, u32> = HashMap::new();
        for c in &self.cells {
            *n.entry(robots::made_of(c.block)).or_default() += 1;
            for (_, s) in c.sets.iter().flat_map(|s| &s.items) {
                *n.entry(s.item).or_default() += s.n as u32;
            }
        }
        if let Some(coil) = ITEMS.named(crate::power::COIL).filter(|_| !self.lines.is_empty()) {
            *n.entry(coil).or_default() += self.lines.len() as u32;
        }
        let mut v: Vec<(u16, u32)> = n.into_iter().collect();
        v.sort_by_key(|&(item, n)| (std::cmp::Reverse(n), item));
        v
    }

    /// The item that stands for it: the machine or belt it has most of, before walls and floors.
    pub fn icon(&self) -> u16 {
        let t = self.takes();
        let telling = |item: u16| BLOCKS.get(item).is_some_and(|d| d.window.is_some());
        t.iter().find(|n| telling(n.0)).or(t.iter().find(|n| BLOCKS.get(n.0).is_some_and(|d| d.model.is_some()))).or(t.first()).map_or(AIR, |n| n.0)
    }

    /// Whether it can be held: one from elsewhere (a client, a file) is trusted with nothing.
    pub fn sound(&self) -> bool {
        let n = self.cells.len();
        let cell = |c: &Cell| {
            let known = robots::holds(c.block) && robots::planned(c.block) == c.block && c.at.iter().all(|v| (0..SIDE as i16).contains(v));
            known && c.sets.as_ref().is_none_or(|s| sets_fit(c.block, s))
        };
        (1..=CELLS).contains(&n)
            && self.name.chars().count() <= NAME
            && self.cells.iter().all(cell)
            && self.cells.windows(2).all(|w| { let k = |c: &Cell| (c.at[2], c.at[1], c.at[0]); k(&w[0]) < k(&w[1]) })
            && self.lines.len() <= n * 8
            && self.lines.iter().all(|l| l.0 < l.1 && (l.1 as usize) < n && [l.0, l.1].iter().all(|k| crate::power::is_pole(self.cells[*k as usize].block)))
    }
}

/// Whether block `m` can be set to `s`.
pub fn sets_fit(m: u16, s: &Sets) -> bool {
    let slots = set_slots(m);
    s.make.as_ref().is_none_or(|n| n.len() <= 64 && crate::recipes::RECIPES.furnace(m).is_some_and(|f| f.assembles))
        && s.text.len() <= if written(m) { CHEST_SLOTS } else if is_chest(m) { NAME_SLOTS } else { 0 }
        && s.text.iter().all(|t| (t.0 as usize) < CHEST_SLOTS && t.1 != 0)
        && s.signal.as_ref().is_none_or(|g| signal::of(m).is_some() && g.sound())
        && s.items.len() <= slots
        && s.items.iter().all(|(k, st)| (*k as usize) < slots && ITEMS.known(st.item) && st.n > 0 && st.n <= ITEMS.stack(st.item))
}

/// Whether block `m` is one that can be set at all.
pub fn settable(m: u16) -> bool {
    written(m) || set_slots(m) > 0 || signal::of(m).is_some() || crate::recipes::RECIPES.furnace(m).is_some_and(|f| f.assembles)
}

/// Whether what block `a` is set to, `s`, says the same on block `b`: another of its kind, any assembler for a recipe.
pub fn alike(a: u16, b: u16, s: &Sets) -> bool {
    let recipe = s.make.is_some() && s.text.is_empty() && s.items.is_empty() && s.signal.is_none();
    (recipe || robots::made_of(a) == robots::made_of(b)) && sets_fit(b, s)
}

/// A name as it is kept: printable, no longer than `NAME`.
pub fn named(s: &str) -> String {
    s.chars().filter(|c| (' '..='~').contains(c)).take(NAME).collect::<String>().trim().to_string()
}

/// What a player asks of the server with blueprints.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Order {
    /// What is built between two corners copied into the hand (`ToClient::Copied`); `cut`: and marked to be taken away.
    Copy { a: Block, b: Block, cut: bool },
    /// What is built or laid out between them taken away.
    Clear { a: Block, b: Block },
    /// What is built between them swapped for its better kind (`better`), or with `down` for the plainer one.
    Upgrade { a: Block, b: Block, down: bool },
    /// This one in hand: what `Stamp` lays out.
    Hold(Blueprint),
    /// It laid out over cell `to`, as `turned` and `corner` say; `force`: what stands in the way goes first.
    Stamp { to: Block, turn: u8, flip: bool, lift: i32, force: bool },
    /// The ghost in this cell built by hand, out of the pack; or let go.
    Fill(Block),
    Drop(Block),
    /// The last of these taken back, or done again.
    Undo,
    Redo,
    /// What the machine or ghost in this cell is set to kept by the server for whoever asks; or (`put`) that given to this one.
    Sets { at: Block, put: bool },
}

/// The box between corners `a` and `b` grown up and down over what is built there: down as far as it is built layer on layer, up over rooms too.
/// None across two faces or bodies, or with too long a side.
pub fn grown(w: &World, a: Block, b: Block) -> Option<(Block, Block)> {
    let (lo, hi) = (a.pos.min(b.pos), a.pos.max(b.pos));
    if (a.body, a.face) != (b.body, b.face) || (hi - lo).max_element() >= SIDE {
        return None;
    }
    let cells = w.built_between(Block { pos: lo.with_z((lo.z - SIDE).max(0)), ..a }, Block { pos: hi.with_z(hi.z + SIDE), ..a });
    let layers: std::collections::HashSet<i32> = cells.into_iter().filter(|c| robots::holds(c.1)).map(|c| c.0.pos.z).collect();
    let built = |z: i32| layers.contains(&z);
    let (mut low, mut high, mut z) = (lo.z, hi.z, hi.z + 1);
    while z <= high + GAP + 1 && z - low < SIDE {
        if built(z) {
            high = z;
        }
        z += 1;
    }
    while low > 0 && high - low + 1 < SIDE && built(low - 1) {
        low -= 1;
    }
    Some((Block { pos: lo.with_z(low), ..a }, Block { pos: hi.with_z(high), ..a }))
}

/// The kinds of one thing from the plainest to the best (data/upgrades.toml), by the item.
static LADDERS: LazyLock<Vec<Vec<u16>>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        ladder: Vec<Vec<String>>,
    }
    let f: File = toml::from_str(include_str!("../../../data/upgrades.toml")).expect("data/upgrades.toml");
    f.ladder.iter().map(|l| l.iter().map(|n| BLOCKS.id(n)).collect()).collect()
});

/// The next better kind of block `m`, or the plainer one with `down`, standing as it does; None where there is none.
pub fn better(m: u16, down: bool) -> Option<u16> {
    let (l, k) = LADDERS.iter().find_map(|l| Some((l, l.iter().position(|b| *b == robots::made_of(m))?)))?;
    let to = *l.get(if down { k.checked_sub(1)? } else { k + 1 })?;
    let turn = BLOCKS.get(robots::planned(m)).map_or(0, |d| d.turn);
    Some(robots::twin(to, to, turn))
}

/// Whether what block `a` holds may stay as block `b` takes its place: the same block or one of the same ladder.
pub fn akin(a: u16, b: u16) -> bool {
    let (a, b) = (robots::made_of(a), robots::made_of(b));
    a == b || LADDERS.iter().any(|l| l.contains(&a) && l.contains(&b))
}

/// What a text holds: a blueprint or a book of them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Item {
    One(Blueprint),
    Book(Book),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Book {
    pub name: String,
    pub pages: Vec<Blueprint>,
}

impl Item {
    /// Whether one player may give it to the others; Err: why not.
    pub fn may_pass(&self) -> Result<(), &'static str> {
        let n = self.pages().len();
        if n == 0 {
            return Err("That book is empty.");
        }
        if n > PAGES || self.pages().iter().map(|p| p.cells.len()).sum::<usize>() > CELLS {
            return Err("Too big to share at once. Share its pages.");
        }
        if self.pages().iter().all(Blueprint::sound) && self.name().chars().count() <= NAME { Ok(()) } else { Err("This blueprint is damaged.") }
    }

    /// It as it is given (`may_pass`), its names as they are kept.
    pub fn passed(mut self) -> Result<Item, &'static str> {
        match &mut self {
            Item::One(b) => b.name = named(&b.name),
            Item::Book(k) => {
                k.name = named(&k.name);
                k.pages.iter_mut().for_each(|b| b.name = named(&b.name));
            }
        }
        self.may_pass().map(|_| self)
    }

    pub fn name(&self) -> &str {
        match self {
            Item::One(b) => &b.name,
            Item::Book(b) => &b.name,
        }
    }
    pub fn rename(&mut self, s: &str) {
        let name = named(s);
        match self {
            Item::One(b) => b.name = name,
            Item::Book(b) => b.name = name,
        }
    }
    pub fn pages(&self) -> &[Blueprint] {
        match self {
            Item::One(b) => std::slice::from_ref(b),
            Item::Book(b) => &b.pages,
        }
    }
}

/// How each text starts, its version with it.
const HEAD: &str = "TechnoApe1:";

/// A blueprint in a text: its blocks and items by name, so that it outlives a change of their numbers.
#[derive(Serialize, Deserialize)]
struct Page {
    name: String,
    names: Vec<String>,
    cells: Vec<([i16; 3], u16)>,
    makes: Vec<(u32, String)>,
    texts: Vec<(u32, Vec<(u8, u64)>)>,
    /// (slot, name, how many, payload)
    items: Vec<(u32, Vec<(u8, u16, u16, u64)>)>,
    /// A switch's: (it starts, (name, stacks), links)
    signals: Vec<(u32, bool, Vec<(u16, u16)>, Vec<IVec3>)>,
    lines: Vec<(u32, u32)>,
}

#[derive(Serialize, Deserialize)]
struct Text {
    /// A book's name.
    book: Option<String>,
    pages: Vec<Page>,
}

impl Page {
    fn of(b: &Blueprint) -> Page {
        let mut names: Vec<String> = Vec::new();
        let mut known: HashMap<String, u16> = HashMap::new();
        let mut name = |s: &str| *known.entry(s.to_string()).or_insert_with(|| { names.push(s.to_string()); names.len() as u16 - 1 });
        let mut p = Page { name: b.name.clone(), names: Vec::new(), cells: Vec::new(), makes: Vec::new(), texts: Vec::new(), items: Vec::new(), signals: Vec::new(), lines: b.lines.clone() };
        for (k, c) in b.cells.iter().enumerate() {
            p.cells.push((c.at, name(&BLOCKS.get(c.block).expect("a known block").name)));
            let Some(s) = &c.sets else { continue };
            p.makes.extend(s.make.iter().map(|m| (k as u32, m.clone())));
            if !s.text.is_empty() {
                p.texts.push((k as u32, s.text.clone()));
            }
            if !s.items.is_empty() {
                p.items.push((k as u32, s.items.iter().map(|(j, st)| (*j, name(ITEMS.name(st.item)), st.n, st.payload)).collect()));
            }
            if let Some(g) = &s.signal {
                p.signals.push((k as u32, g.starts, g.goods.iter().map(|&(i, n)| (name(ITEMS.name(i)), n)).collect(), g.links.clone()));
            }
        }
        p.names = names;
        p
    }

    /// It as a blueprint, and how many of its blocks this game does not know: those are left out.
    fn read(self) -> Option<(Blueprint, usize)> {
        let block: Vec<Option<u16>> = self.names.iter().map(|n| BLOCKS.placeable().find(|d| d.name == *n).map(|d| d.id)).collect();
        let item: Vec<Option<u16>> = self.names.iter().map(|n| ITEMS.named(n)).collect();
        let mut sets: HashMap<u32, Sets> = HashMap::new();
        self.makes.into_iter().for_each(|(k, m)| sets.entry(k).or_default().make = Some(m));
        self.texts.into_iter().for_each(|(k, t)| sets.entry(k).or_default().text = t);
        for (k, v) in self.items {
            sets.entry(k).or_default().items = v.into_iter().filter_map(|(j, n, many, payload)| Some((j, Stack { n: many, payload, ..Stack::new((*item.get(n as usize)?)?, 1) }))).collect();
        }
        for (k, starts, goods, links) in self.signals {
            let goods = goods.into_iter().filter_map(|(n, many)| Some(((*item.get(n as usize)?)?, many))).collect();
            sets.entry(k).or_default().signal = Some(Signal { starts, goods, links });
        }
        let all = self.cells.len();
        if all > CELLS {
            return None;
        }
        let (mut cells, mut at) = (Vec::new(), HashMap::new());
        for (k, (p, n)) in self.cells.into_iter().enumerate() {
            let Some(m) = block.get(n as usize).copied().flatten().map(robots::planned).filter(|m| robots::holds(*m)) else { continue };
            if p.iter().any(|v| !(0..SIDE as i16).contains(v)) {
                return None;
            }
            at.insert(k as u32, cells.len() as u32);
            cells.push(Cell { at: p, block: m, sets: sets.remove(&(k as u32)).filter(|s| !s.none() && sets_fit(m, s)).map(Box::new) });
        }
        let lines = self.lines.iter().filter_map(|l| Some((*at.get(&l.0)?, *at.get(&l.1)?))).filter(|l| l.0 != l.1).collect();
        let lost = all - cells.len();
        Some((Blueprint::of(&named(&self.name), cells, lines), lost)).filter(|b| b.0.sound())
    }
}

/// `it` as one line of text for a friend, a chat or a file.
pub fn to_text(it: &Item) -> String {
    let book = if let Item::Book(b) = it { Some(b.name.clone()) } else { None };
    let bytes = postcard::to_allocvec(&Text { book, pages: it.pages().iter().map(Page::of).collect() }).expect("a blueprint serialises");
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&bytes).expect("into memory");
    HEAD.to_string() + &base64(&z.finish().expect("into memory"))
}

/// The blueprint or book in `text`, and how many blocks of it this game does not know; Err: why it is none.
pub fn from_text(text: &str) -> Result<(Item, usize), String> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let rest = text.strip_prefix(HEAD).ok_or("That text is no blueprint.")?;
    let broken = || "That blueprint is cut off or damaged.".to_string();
    let mut bytes = Vec::new();
    flate2::read::DeflateDecoder::new(&unbase64(rest).ok_or_else(broken)?[..]).take(OPEN).read_to_end(&mut bytes).map_err(|_| broken())?;
    let t: Text = postcard::from_bytes(&bytes).map_err(|_| broken())?;
    if t.pages.len() > PAGES {
        return Err(broken());
    }
    let mut lost = 0;
    let mut pages = Vec::new();
    for p in t.pages {
        let all = p.cells.len();
        match p.read() {
            Some((b, n)) => {
                lost += n;
                pages.push(b);
            }
            None => lost += all,
        }
    }
    match t.book {
        Some(name) => Ok((Item::Book(Book { name: named(&name), pages }), lost)),
        None => pages.pop().map(|b| (Item::One(b), lost)).ok_or_else(broken),
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (c.get(1).copied().unwrap_or(0) as u32) << 8 | c.get(2).copied().unwrap_or(0) as u32;
        (0..=c.len()).for_each(|k| out.push(LETTERS[(v >> (18 - 6 * k)) as usize & 63] as char));
    }
    out
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let v: Vec<u32> = s.bytes().map(|b| LETTERS.iter().position(|l| *l == b).map(|k| k as u32)).collect::<Option<_>>()?;
    for c in v.chunks(4) {
        if c.len() < 2 {
            return None;
        }
        let v = c.iter().enumerate().fold(0, |a, (k, l)| a | l << (18 - 6 * k));
        out.extend((0..c.len() - 1).map(|k| (v >> (16 - 8 * k)) as u8));
    }
    Some(out)
}

/// The blueprints a player keeps, as its client's file holds them: a text a line, the newest first.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Library {
    pub items: Vec<Item>,
}

impl Library {
    /// Read from its file: a line that does not read is kept as it is in the second, so that a newer game's are not lost by an older one.
    pub fn read(file: &str) -> (Library, Vec<String>) {
        let (mut items, mut odd) = (Vec::new(), Vec::new());
        for l in file.lines().filter(|l| !l.trim().is_empty()) {
            match from_text(l) {
                Ok((i, 0)) => items.push(i),
                _ => odd.push(l.to_string()),
            }
        }
        (Library { items }, odd)
    }
    pub fn text(&self, odd: &[String]) -> String {
        self.items.iter().map(to_text).chain(odd.iter().cloned()).map(|l| l + "\n").collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: &str) -> u16 {
        BLOCKS.id(n)
    }
    fn cell(at: [i16; 3], n: &str) -> Cell {
        Cell { at, block: id(n), sets: None }
    }

    /// What one player may give another: whole, of blocks there are, its names cleaned, and not an endless book.
    #[test]
    fn only_a_sound_blueprint_is_passed_on() {
        let one = |n: &str| Blueprint { name: n.into(), ..Blueprint::one(id("chest")) };
        assert_eq!(Item::One(one("a\nb")).passed(), Ok(Item::One(one("ab"))));
        let book = |pages| Item::Book(Book { name: "k\t".into(), pages });
        assert_eq!(book(vec![one("a")]).passed().unwrap().name(), "k");
        assert!(book(Vec::new()).passed().is_err());
        assert!(book(vec![one("a"); PAGES + 1]).passed().is_err());
        let big = Blueprint::of("big", (0..CELLS as i32 / 2 + 1).map(|k| Cell { at: [(k % 128) as i16, (k / 128 % 128) as i16, (k / 16384) as i16], block: id("chest"), sets: None }).collect(), Vec::new());
        assert!(Item::One(big.clone()).passed().is_ok() && book(vec![big; 2]).passed().is_err());
        assert!(Item::One(Blueprint { cells: vec![Cell { at: [0; 3], block: u16::MAX, sets: None }], ..one("x") }).passed().is_err());
    }

    /// A line of belts with a filtered sorter into a chest, an assembler set to a recipe, a sign and two poles with a line.
    fn plant() -> Blueprint {
        let mut v = vec![cell([4, 7, 1], "conveyor"), cell([5, 7, 1], "conveyor"), cell([6, 7, 1], "sorter"), cell([6, 8, 1], "chest"), cell([4, 9, 1], "assembler"), cell([5, 9, 1], "wooden sign"), cell([4, 9, 2], "wooden power pole"), cell([9, 9, 1], "wooden power pole")];
        v[2].sets = Some(Box::new(Sets { items: vec![(0, Stack::new(id("planks"), 1))], ..Default::default() }));
        v[4].sets = Some(Box::new(Sets { make: Some("chest".into()), ..Default::default() }));
        v[5].sets = Some(Box::new(Sets { text: vec![(0, 0x4142)], ..Default::default() }));
        Blueprint::of("Plant", v, vec![(6, 7)])
    }

    #[test]
    fn a_blueprint_starts_at_its_corner_bottom_up_with_its_lines() {
        let b = plant();
        assert!(b.sound());
        assert_eq!((b.size(), b.cells[0].at), (IVec3::new(6, 3, 2), [0, 0, 0]));
        assert_eq!(b.cells.last().unwrap().block, id("wooden power pole"));
        let (p, q) = b.lines[0];
        assert_eq!([p, q].map(|k| b.cells[k as usize].at), [[5, 2, 0], [0, 2, 1]]);
        // (another order gives the same one)
        let mut v = b.cells.clone();
        v.reverse();
        let n = v.len() as u32 - 1;
        assert_eq!(Blueprint::of("Plant", v, vec![(n - q, n - p)]), b);
    }

    /// Four quarters, or two flips, are no change; a belt still runs to the cell it ran to; a turn and a flip keep every block and setting.
    #[test]
    fn it_turns_and_flips_whole() {
        let b = plant();
        assert_eq!((0..4).fold(b.clone(), |b, _| b.turned(1, false)), b);
        assert_eq!(b.turned(0, true).turned(0, true), b);
        assert_eq!(b.turned(3, false).turned(1, false), b);
        for (k, flip) in [(1, false), (2, false), (3, false), (0, true), (1, true), (2, true), (3, true)] {
            let t = b.turned(k, flip);
            assert!(t.sound(), "{k} {flip}");
            assert_eq!((t.takes(), t.lines.len()), (b.takes(), 1));
            let find = |n: u16| t.cells.iter().filter(move |c| robots::made_of(c.block) == n);
            let sorter = find(id("sorter")).next().unwrap();
            assert!(sorter.sets.is_some());
            // the line runs into the sorter
            for c in find(id("conveyor")) {
                let to = IVec3::from(c.at.map(|v| v as i32)) + crate::belt::runs(c.block).unwrap();
                assert!(t.cells.iter().any(|o| IVec3::from(o.at.map(|v| v as i32)) == to && crate::belt::runs(o.block) == crate::belt::runs(c.block)), "{k} {flip}");
            }
        }
    }

    #[test]
    fn it_is_held_by_its_middle() {
        let w = Block { body: 0, face: 2, pos: IVec3::new(50, 60, 7) };
        let b = plant();
        assert_eq!(b.corner(w, 2).pos, IVec3::new(48, 59, 9));
        assert_eq!(Blueprint::one(id("chest")).corner(w, 0), w);
    }

    /// A blueprint and a book come back from their text as they were; a text cut, changed or of nothing we know is refused in words.
    #[test]
    fn a_text_holds_it_all() {
        let b = plant();
        let one = Item::One(b.clone());
        let text = to_text(&one);
        assert!(text.len() < 400, "{}", text.len());
        assert_eq!(from_text(&text), Ok((one, 0)));
        // (broken over lines by a chat, too)
        let split: String = text.as_bytes().chunks(40).map(|c| format!("{}\n ", std::str::from_utf8(c).unwrap())).collect();
        assert_eq!(from_text(&split).unwrap().1, 0);
        let book = Item::Book(Book { name: "Metal".into(), pages: vec![b.clone(), b.turned(1, false)] });
        assert_eq!(from_text(&to_text(&book)), Ok((book, 0)));
        for bad in ["", "hello", HEAD, "TechnoApe1:!!!!", &text[..text.len() / 2]] {
            assert!(from_text(bad).is_err(), "{bad}");
        }
        // (whatever is done to a text, nothing comes of it that cannot be held)
        for k in HEAD.len()..text.len() {
            let mut t = text.clone().into_bytes();
            t[k] = if t[k] == b'A' { b'z' } else { b'A' };
            if let Ok((i, _)) = from_text(&String::from_utf8(t).unwrap()) {
                assert!(i.pages().iter().all(Blueprint::sound));
            }
        }
    }

    #[test]
    fn a_block_unknown_here_is_left_out() {
        let mut p = Page::of(&plant());
        let k = p.names.iter().position(|n| n == "chest").unwrap();
        p.names[k] = "quantum chest".into();
        let (b, lost) = p.read().unwrap();
        assert_eq!((b.cells.len(), lost, b.lines.len()), (7, 1, 1));
        assert!(b.sound());
    }

    #[test]
    fn what_cannot_be_is_not_sound() {
        let with = |f: &dyn Fn(&mut Blueprint)| { let mut b = plant(); f(&mut b); b.sound() };
        assert!(with(&|_| {}));
        assert!(!with(&|b| b.cells.clear()));
        assert!(!with(&|b| b.cells[0].at[0] = SIDE as i16));
        assert!(!with(&|b| b.cells[0].block = 4095));
        assert!(!with(&|b| b.cells[0].block = AIR));
        assert!(!with(&|b| b.cells[1] = b.cells[0].clone()));
        assert!(!with(&|b| b.lines[0].1 = 99));
        assert!(!with(&|b| b.lines[0] = (0, 1)), "belts carry no line");
        assert!(!with(&|b| b.cells[0].sets = Some(Box::new(Sets { items: vec![(0, Stack::new(id("planks"), 1))], ..Default::default() }))), "a belt has no filter");
        assert!(!with(&|b| b.name = "x".repeat(NAME + 1)));
    }

    #[test]
    fn a_library_keeps_what_it_cannot_read() {
        let l = Library { items: vec![Item::One(plant()), Item::Book(Book { name: "Empty".into(), pages: vec![] })] };
        let odd = vec!["TechnoApe2:later".to_string()];
        assert_eq!(Library::read(&l.text(&odd)), (l, odd));
    }

    /// A selection of a floor takes what stands on it, a roof over a room too, and the base under a machine clicked at its top; not what is far over it.
    #[test]
    fn a_selection_grows_over_what_is_built() {
        let mut w = World::new(256, 32, 1);
        let g = w.air_over_ground(0, w.bodies[0].spawn);
        let at = |x: i32, y: i32, z: i32| Block { pos: g.pos + IVec3::new(x, y, z), ..g };
        for (p, n) in [((0, 0, 0), "chest"), ((0, 0, 1), "chest"), ((2, 2, 5), "planks"), ((1, 1, 10), "planks")] {
            w.set_block(at(p.0, p.1, p.2), id(n));
        }
        let z = |a, b| grown(&w, a, b).map(|(l, h)| (l.pos.z - g.pos.z, h.pos.z - g.pos.z));
        assert_eq!(z(at(0, 0, -1), at(3, 3, -1)), Some((-1, 5)));
        assert_eq!(z(at(0, 0, 1), at(3, 3, 1)), Some((0, 5)));
        assert_eq!(z(at(0, 0, 0), at(SIDE, 0, 0)), None);
        assert_eq!(z(at(0, 0, 0), Block { face: (g.face + 1) % 6, ..g }), None);
    }

    /// Each rung is of its own ladder alone, stands as the one before it, and a machine's better kind makes all that it made.
    #[test]
    fn the_better_kind_does_what_the_plainer_did() {
        use crate::recipes::RECIPES;
        let (mut seen, mut less) = (std::collections::HashSet::new(), Vec::new());
        for l in LADDERS.iter() {
            for p in l.windows(2) {
                let (a, b) = (p[0], p[1]);
                assert_eq!((better(a, false), better(b, true)), (Some(b), Some(a)));
                assert_eq!((robots::holds(b), robots::has_turns(a)), (true, robots::has_turns(b)), "{}", ITEMS.name(b));
                assert_eq!(RECIPES.furnace(a).map(|f| f.assembles), RECIPES.furnace(b).map(|f| f.assembles), "{}", ITEMS.name(b));
                let makes = |m: u16| RECIPES.works_of(Some(m)).map(|w| w.out.0).collect::<std::collections::HashSet<_>>();
                less.extend(makes(a).difference(&makes(b)).map(|m| format!("{} makes no {}", ITEMS.name(b), ITEMS.name(*m))));
            }
            assert!(l.iter().all(|b| seen.insert(*b)) && better(*l.last().unwrap(), false).is_none() && better(l[0], true).is_none());
        }
        assert!(less.is_empty(), "{less:?}");
    }
}
