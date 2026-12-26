//! Blueprints in the player's hands ([draft], `engine::blueprint`): two corners picked to copy, cut, take away or swap for better; one in hand
//! shown where it would stand and laid out with a click; ghosts filled or let go by hand; and the window (L) that keeps blueprints and books of them,
//! and has every block as a ghost. This client keeps them, in `blueprints.txt` beside the settings; the server copies and lays out (`server::blueprint`).
use super::*;
use crate::hud::{Paint, CYAN};
use crate::modes::Of;
use engine::blueprint::{self, from_text, to_text, Blueprint, Book, Cell, Item, Library, Order, PAGES, SHELF};
use engine::items::{self, Stack, ITEMS};
use engine::multiblocks::Holds;
use engine::notice::{Notice, Tone};
use engine::robots;
use glam::IVec3;

/// Ghosts of the one in hand shown at once, and cells in the way outlined: the nearest.
const SHOWN: usize = 1200;
const WRONG: usize = 60;
/// How long what a preview found of the world stands, s, and between two ghosts filled with the button held.
const FRESH: f64 = 0.4;
const FILL_S: f64 = 0.15;
/// How far a ghost is filled from, m.
const HAND: f64 = 6.0;

const WHITE: [f32; 4] = [1.0; 4];
const DIM: [f32; 4] = [0.76, 0.81, 0.88, 1.0];
const AMBER: [f32; 4] = [1.0, 0.75, 0.3, 1.0];
const RED: [f32; 4] = [1.0, 0.45, 0.38, 1.0];
const PX: f32 = hud::PX;

/// What two corners are picked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Tool {
    Copy,
    Cut,
    Clear,
    Upgrade,
    /// Swapped for the plainer kind.
    Down,
}

impl Tool {
    fn of(s: &str) -> Option<Tool> {
        Some(match s {
            "copy" => Tool::Copy,
            "cut" => Tool::Cut,
            "clear" => Tool::Clear,
            "upgrade" => Tool::Upgrade,
            "down" => Tool::Down,
            _ => return None,
        })
    }
    fn words(self) -> (&'static str, [u8; 4]) {
        match self {
            Tool::Copy => ("Copy", [110, 190, 255, 255]),
            Tool::Cut => ("Cut", [255, 160, 60, 255]),
            Tool::Clear => ("Take away", [255, 60, 45, 255]),
            Tool::Upgrade => ("Swap for better", [70, 235, 90, 255]),
            Tool::Down => ("Swap for plainer", [235, 220, 80, 255]),
        }
    }
}

/// Two corners being picked.
struct Select {
    tool: Tool,
    from: Option<Block>,
    /// The other corner: where the aim is.
    to: Option<Block>,
    /// The first was set by this press: let go elsewhere, that is the second.
    pressed: bool,
    /// Layers more over and under what the box grew to.
    more: (i32, i32),
    grown: Option<((Block, Block), f64, Option<(Block, Block)>)>,
}

/// A blueprint in hand.
struct Hand {
    print: Blueprint,
    turn: u8,
    flip: bool,
    lift: i32,
    /// The book it is a page of, by the library's places.
    page: Option<(usize, usize)>,
    /// The server has it.
    told: bool,
    takes: Vec<(u16, u32)>,
    /// A single block: the cell the button went down on, drawn out into a row.
    drag: Option<Block>,
    /// The blueprint as it was last turned and mirrored.
    turned: Option<(u8, bool, Blueprint)>,
    seen: Option<Seen>,
    /// The next look, half done.
    look: Option<Seen>,
}

/// Cells of the one in hand looked at in a frame: a big one takes some frames.
const LOOKS: usize = 4096;

/// Where the one in hand would stand, as last looked at.
struct Seen {
    /// Its cells looked at so far.
    upto: usize,
    of: (Block, Option<Block>, u8, bool, i32, u16),
    at: f64,
    ghosts: Vec<(Block, u16, Holds)>,
    wrong: Vec<Block>,
    blocked: usize,
    /// How many of those can be built over: not the rock of the ground, nor a piece of the BlockCutter (`server::blueprint`).
    over: usize,
    ends: (Block, Block),
}

/// What is chosen in the window.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sel {
    /// The last copy, kept nowhere yet.
    Last,
    Item(usize),
    Page(usize, usize),
}

/// What a click in the window does.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Do {
    Tab(bool),
    Tool(&'static str),
    Row(Sel),
    Open(usize),
    Back,
    Take,
    Keep,
    Name,
    Share,
    /// Given to everyone playing.
    Friends,
    Delete,
    Move,
    NewBook,
    Paste,
    Find,
    Ghost(u16),
}

#[derive(Default)]
struct Window {
    /// The blocks' page, not the blueprints'.
    blocks: bool,
    book: Option<usize>,
    sel: Option<Sel>,
    scroll: usize,
    find: String,
    /// The chosen one's name, while it is typed.
    name: Option<String>,
    sure: bool,
    moving: bool,
    /// What the last press came to.
    note: String,
}

#[derive(Default)]
pub(crate) struct Prints {
    file: String,
    lib: Library,
    /// Lines of the file that did not read.
    odd: Vec<String>,
    last: Option<Blueprint>,
    hand: Option<Hand>,
    select: Option<Select>,
    ui: Window,
    /// The ghost looked at, and when the next is filled while the button is held.
    aimed: Option<(Block, u16)>,
    fill: Option<f64>,
    /// While the key that gives the copied settings is held: the machine that got them last.
    sweep: Option<Option<Block>>,
    /// The key that did something here and is still held: its repeats do nothing else.
    key: Option<KeyCode>,
    /// What the window shows of each blueprint, worked out once (`Facts`), by where its cells lie.
    facts: std::cell::RefCell<std::collections::HashMap<(usize, usize), std::rc::Rc<Facts>>>,
    /// Outlines were drawn last frame.
    pub(crate) lined: bool,
    changed: bool,
}

/// What a blueprint comes to, for its row and its card.
struct Facts {
    size: IVec3,
    icon: u16,
    takes: Vec<(u16, u32)>,
    /// From above: how many squares wide and high, and each run of one colour: its column, its row, its length.
    wide: (i32, i32),
    runs: Vec<(i32, i32, i32, [f32; 4])>,
}

impl Facts {
    fn of(b: &Blueprint) -> Facts {
        let s = b.size();
        // (a very wide one by every other cell)
        let by = s.x.max(s.y) / 64 + 1;
        let wide = ((s.x - 1) / by + 1, (s.y - 1) / by + 1);
        let mut top: std::collections::BTreeMap<(i32, i32), (i16, u16)> = Default::default();
        for c in &b.cells {
            let t = top.entry((c.at[1] as i32 / by, c.at[0] as i32 / by)).or_insert((c.at[2], c.block));
            if c.at[2] >= t.0 {
                *t = (c.at[2], c.block);
            }
        }
        let mut runs: Vec<(i32, i32, i32, [f32; 4])> = Vec::new();
        for ((y, x), (z, m)) in top {
            // (the lower ones darker)
            let k = (0.55 + 0.45 * (z as f32 + 1.0) / s.z as f32) * 1.15;
            let c = BLOCKS.get(m).map_or([0.5; 3], |d| d.colour).map(|v| (v * k).min(1.0));
            let c = [c[0], c[1], c[2], 1.0];
            match runs.last_mut() {
                // (a small one shows its single blocks)
                Some(r) if wide.0.max(wide.1) > 48 && r.1 == y && r.0 + r.2 == x && r.3 == c => r.2 += 1,
                _ => runs.push((x, y, 1, c)),
            }
        }
        Facts { size: s, icon: b.icon(), takes: b.takes(), wide, runs }
    }
}

impl Prints {
    fn fact(&self, b: &Blueprint) -> std::rc::Rc<Facts> {
        self.facts.borrow_mut().entry((b.cells.as_ptr() as usize, b.cells.len())).or_insert_with(|| Facts::of(b).into()).clone()
    }

    /// Something was kept, moved, named or taken away.
    fn touch(&mut self) {
        self.changed = true;
        self.facts.borrow_mut().clear();
    }

    /// The button is up, or something else has the hands.
    pub(crate) fn let_go(&mut self) {
        (self.fill, self.sweep) = (None, None);
        if let Some(h) = self.hand.as_mut() {
            h.drag = None;
        }
    }

    /// None kept yet: the window shows every block there is.
    pub(crate) fn or_blocks(&mut self) {
        self.ui.blocks |= self.lib.items.is_empty() && self.last.is_none();
    }

    pub(crate) fn load(file: String) -> Prints {
        let (lib, odd) = Library::read(&std::fs::read_to_string(&file).unwrap_or_default());
        Prints { file, lib, odd, ..Default::default() }
    }

    /// Something is in hand or being picked: the hands do nothing else.
    pub(crate) fn busy(&self) -> bool {
        self.hand.is_some() || self.select.is_some()
    }

    fn get(&self, s: Sel) -> Option<&Item> {
        if let Sel::Item(k) = s { self.lib.items.get(k) } else { None }
    }
    /// The blueprint `s` names; none for a book.
    fn print(&self, s: Sel) -> Option<&Blueprint> {
        match s {
            Sel::Last => self.last.as_ref(),
            Sel::Item(_) => match self.get(s)? { Item::One(b) => Some(b), Item::Book(_) => None },
            Sel::Page(k, j) => self.get(Sel::Item(k))?.pages().get(j),
        }
    }
    fn name(&self, s: Sel) -> String {
        match (self.print(s), self.get(s)) {
            (Some(b), _) => b.name.clone(),
            (_, Some(i)) => i.name().to_string(),
            _ => String::new(),
        }
    }
    fn rename(&mut self, s: Sel, n: &str) {
        match s {
            Sel::Last => _ = self.last.as_mut().map(|b| b.name = blueprint::named(n)),
            Sel::Item(k) => _ = self.lib.items.get_mut(k).map(|i| i.rename(n)),
            Sel::Page(k, j) => {
                if let Some(Item::Book(b)) = self.lib.items.get_mut(k) {
                    _ = b.pages.get_mut(j).map(|p| p.name = blueprint::named(n));
                }
            }
        }
        self.touch();
    }
    fn remove(&mut self, s: Sel) {
        match s {
            Sel::Last => self.last = None,
            Sel::Item(k) if k < self.lib.items.len() => _ = self.lib.items.remove(k),
            Sel::Page(k, j) => {
                if let Some(Item::Book(b)) = self.lib.items.get_mut(k).filter(|b| j < b.pages().len()) {
                    b.pages.remove(j);
                }
            }
            _ => {}
        }
        self.ui.sel = None;
        self.touch();
    }
    /// `i` kept, the newest first; false when the shelf is full.
    fn keep(&mut self, i: Item) -> bool {
        if self.lib.items.len() >= SHELF {
            self.ui.note = format!("Full: {SHELF} at most. Use books.");
            return false;
        }
        self.lib.items.insert(0, i);
        (self.ui.sel, self.ui.book) = (Some(Sel::Item(0)), None);
        self.touch();
        true
    }
    /// One a friend gives, put at the top of the list with what is open and chosen left as it was; false: there is no room. `shown`: the window
    /// is open, whose rows stay where they are, so a click still meets the one it was meant for.
    /// (One that is there already is not kept twice.)
    fn take_shared(&mut self, i: Item, shown: bool) -> bool {
        if self.lib.items.contains(&i) {
            return true;
        }
        if self.lib.items.len() >= SHELF {
            return false;
        }
        self.lib.items.insert(0, i);
        self.ui.sel = self.ui.sel.map(|s| match s {
            Sel::Last => s,
            Sel::Item(k) => Sel::Item(k + 1),
            Sel::Page(k, j) => Sel::Page(k + 1, j),
        });
        if shown && self.ui.book.is_none() && !self.ui.blocks {
            self.ui.scroll += 1;
        }
        self.ui.book = self.ui.book.map(|k| k + 1);
        if let Some(p) = self.hand.as_mut().and_then(|h| h.page.as_mut()) {
            p.0 += 1;
        }
        self.touch();
        true
    }
    /// The chosen blueprint into book `k`, or out of its book.
    fn move_to(&mut self, s: Sel, book: Option<usize>) {
        let Some(p) = self.print(s).cloned() else { return };
        match book {
            Some(k) => {
                let Some(Item::Book(b)) = self.lib.items.get_mut(k) else { return };
                if b.pages.len() >= PAGES {
                    self.ui.note = format!("That book is full: {PAGES} at most.");
                    return;
                }
                b.pages.push(p);
                self.ui.note = format!("Now in {}", b.name);
                self.remove(s);
            }
            None => {
                if self.lib.items.len() < SHELF {
                    self.remove(s);
                }
                self.keep(Item::One(p));
            }
        }
    }

    /// The text the keys type into: the search, or the chosen one's name.
    pub(crate) fn field(&mut self) -> Option<&mut String> {
        let u = &mut self.ui;
        if u.blocks {
            u.scroll = 0;
            Some(&mut u.find)
        } else {
            u.name.as_mut()
        }
    }

    /// The file written by a worker when something changed.
    fn save(&mut self) {
        if !std::mem::take(&mut self.changed) || self.file.is_empty() {
            return;
        }
        // (one after the other, and only the newest of those waiting)
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let (lib, odd, file) = (self.lib.clone(), self.odd.clone(), self.file.clone());
        std::thread::spawn(move || {
            let _one = ONE.lock();
            if NEXT.load(std::sync::atomic::Ordering::SeqCst) == n {
                let new = format!("{file}.new");
                if let Err(e) = std::fs::write(&new, lib.text(&odd)).and_then(|_| std::fs::rename(&new, &file)) {
                    eprintln!("[technoape] the blueprints were not saved: {e}");
                }
            }
        });
    }
}

/// Whether `p` can't be mirrored: a sorter gives to its left alone, and would turn its back on its machine.
fn lefts(p: &Blueprint) -> bool {
    p.single().is_none() && p.cells.iter().any(|c| ITEMS.name(robots::made_of(c.block)) == "sorter")
}

impl Hand {
    fn new(print: Blueprint, told: bool) -> Hand {
        Hand { takes: print.takes(), print, turn: 0, flip: false, lift: 0, page: None, told, drag: None, turned: None, seen: None, look: None }
    }
}

/// Block `m` from `a` to `b` as one goes: a row along the longer way, a belt round the corner to there, of a belt tunnel its two ends (as far apart as
/// it reaches); from its lowest corner.
fn row(m: u16, a: Block, b: Block) -> (Block, Blueprint) {
    let d = (b.pos - a.pos).clamp(IVec3::splat(1 - blueprint::SIDE / 2), IVec3::splat(blueprint::SIDE / 2 - 1));
    let axis = |v: IVec3| (0..3).max_by_key(|k| (v[*k].abs(), -(*k as i32))).unwrap_or(0);
    let first = axis(d);
    if engine::belt::tunnel(m).is_some() && first < 2 && d[first] != 0 {
        let mut step = IVec3::ZERO;
        step[first] = d[first].signum();
        let end = a.pos + step * d[first].abs().min(engine::belt::REACH);
        let lo = a.pos.min(end);
        let part = |out: bool, p: IVec3| Cell { at: (p - lo).to_array().map(|v| v as i16), block: engine::belt::tunnel_block(out, step), sets: None };
        let cells = vec![part(false, a.pos), part(true, end)];
        return (Block { pos: lo, ..a }, Blueprint::of(ITEMS.name(robots::made_of(m)), cells, Vec::new()));
    }
    let mut legs = vec![first];
    let belt = engine::belt::runs(m).is_some() && engine::belt::tunnel(m).is_none();
    if belt && first < 2 && d[1 - first] != 0 {
        legs.push(1 - first);
    }
    let mut at = vec![(a.pos, None)];
    for k in legs {
        let mut step = IVec3::ZERO;
        step[k] = d[k].signum();
        // (the corner runs on the new way already)
        at.last_mut().expect("the first").1 = (step != IVec3::ZERO).then_some(step);
        for _ in 0..d[k].abs() {
            let p = at.last().expect("the first").0 + step;
            at.push((p, Some(step)));
        }
    }
    let lo = at.iter().fold(a.pos, |l, p| l.min(p.0));
    let way = |s: Option<IVec3>| {
        let turn = s.and_then(|s| edit::TURNS.iter().position(|t| (t[0], t[1], 0) == (s.x, s.y, s.z)));
        turn.filter(|_| belt).map_or(m, |t| robots::twin(edit::turned_of(m), m, t as u8))
    };
    let cells = at.into_iter().map(|(p, s)| Cell { at: (p - lo).to_array().map(|v| v as i16), block: way(s), sets: None }).collect();
    (Block { pos: lo, ..a }, Blueprint::of(ITEMS.name(robots::made_of(m)), cells, Vec::new()))
}

/// The cell to hold blueprint `p` over so that its lowest corner is `lo` (`Blueprint::corner`).
fn held_over(p: &Blueprint, lo: Block) -> Block {
    let s = p.size();
    Block { pos: lo.pos + IVec3::new((s.x - 1) / 2, (s.y - 1) / 2, 0), ..lo }
}

/// Every block there is a ghost of, one of each kind, by name; those with `find` in it.
fn all_blocks(find: &str) -> Vec<u16> {
    static ALL: std::sync::LazyLock<Vec<u16>> = std::sync::LazyLock::new(|| {
        let mut v: Vec<u16> = BLOCKS.placeable().map(|d| d.id).filter(|m| robots::holds(*m) && robots::made_of(*m) == *m && robots::planned(*m) == *m && engine::recipes::RECIPES.making(*m).is_some()).collect();
        // (machines first: what one looks for)
        v.sort_by_key(|m| { let d = BLOCKS.get(*m).expect("a block"); (d.model.is_none(), d.name.clone()) });
        v
    });
    let f = find.trim().to_lowercase();
    ALL.iter().copied().filter(|m| ITEMS.name(*m).to_lowercase().contains(&f)).collect()
}

/// The keys of what is in hand (`of`: a blueprint, a book's page or a ghost of one block), a line each: all of them while they are `full`, else how one
/// puts it away. `key`: the one that shows and folds them, None of who has bound none; `kept`: it showed them. `over`: some of what is in the way can
/// be built over, which is said as long as it is so; None: Shift does not do that here.
fn hand_keys(of: Of, flips: bool, over: Option<bool>, (full, kept): (bool, bool), key: Option<&str>) -> Vec<String> {
    let line = |l: &[Option<&str>]| l.iter().flatten().copied().collect::<Vec<_>>().join("   ");
    let more = key.map(|k| crate::modes::rest(k, full));
    let build = Some("Shift+click: build over it").filter(|_| over == Some(true));
    if !full {
        return vec![line(&[build, Some("Esc: stop"), more.as_deref()])];
    }
    let wheel = match of {
        Of::Page => "Wheel: height   Shift+wheel: next page",
        Of::Ghost => "Drag: a row   Wheel: height",
        _ => "Wheel: height",
    };
    // (of a blueprint it is among its keys, needed now or not)
    let build = build.or(Some("Shift+click: over what is there").filter(|_| of == Of::Print && over.is_some()));
    vec![line(&[Some("Click: lay out   R: turn"), Some("F: flip").filter(|_| flips), Some("Esc: stop")]), line(&[build, Some(wheel), more.as_deref().filter(|_| kept)])]
}

/// What the mirror's key does next, by where its middle is now.
fn mirror_words(between: bool) -> &'static str {
    if between { "{mirror}: turn it off" } else { "{mirror}: middle between two blocks   {mirror} twice: turn it off" }
}

fn inside(b: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= b[0] && y >= b[1] && x < b[0] + b[2] && y < b[1] + b[3]
}

/// `s` cut to `w` pixels.
fn fit(s: &str, w: f32) -> String {
    s.chars().take((w / (hud::ADV * PX)).max(0.0) as usize).collect()
}

impl App {
    /// What this act does with blueprints; false: it is for something else.
    pub(crate) fn print_act(&mut self, a: &str) -> bool {
        if a == "prints" {
            match self.menu {
                Some(Menu::Prints) if self.lay_choosing() => self.lay_back(None),
                Some(Menu::Prints) => self.set_menu(None),
                None if self.home() != Menu::Title && self.dead.is_none() => self.prints_open(),
                _ => {}
            }
            return true;
        }
        // (the window's other page, for films)
        if a == "prints:blocks" {
            self.blue.ui.blocks = true;
            return true;
        }
        if let Some(what) = a.strip_prefix("bp:") {
            if self.dead.is_none() && !self.spectator {
                self.print_tool(what);
            }
            return true;
        }
        if a == "r" {
            self.blue.fill = None;
        }
        if a == "setput-" {
            self.blue.sweep = None;
            return true;
        }
        if self.menu.is_some() || self.texting() {
            return false;
        }
        if a == "sets" && !self.hands_away() {
            if let Some((at, _)) = self.settable_aimed() {
                self.link.send(ToServer::Plan(Order::Sets { at, put: false }));
                self.audio.play("ui.pick", None, 1.0, 1.0, false);
            }
            return true;
        }
        // (`print_frame` gives them, to each it is held over)
        if a == "setput" && !self.hands_away() {
            self.blue.sweep = Some(None);
            return true;
        }
        if a == "pick" {
            return self.pick_ghost();
        }
        let now = self.start.elapsed().as_secs_f64();
        if !self.blue.busy() {
            // the ghost looked at, built out of the pack or let go
            return match (a, self.blue.aimed) {
                ("R", Some(_)) if self.can_fill() => {
                    self.blue.fill = Some(now);
                    true
                }
                ("L", Some((b, _))) if self.world.block(b) == AIR => {
                    self.link.send(ToServer::Plan(Order::Drop(b)));
                    self.audio.play("ui.pick", None, 1.0, 0.8, false);
                    true
                }
                _ => false,
            };
        }
        match a {
            "esc" => (self.blue.hand, self.blue.select) = (None, None),
            "L" | "R" => self.print_press(),
            "l" | "r" => self.print_let_go(),
            "up" | "down" => self.print_wheel(if a == "up" { 1 } else { -1 }),
            // (another thing in hand, a menu: it is put away, and the key does what it does)
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "h" | "drop" => {
                (self.blue.hand, self.blue.select) = (None, None);
                return a == "drop";
            }
            // (the zoom's key let go is seen: it may have been held before a blueprint came into the hand)
            "offhand" | "zoom" => {}
            _ => return false,
        }
        true
    }

    /// A key in the world, before the bindings: Ctrl's letters, and those that turn what is in hand. True when it was one.
    pub(crate) fn print_key(&mut self, code: KeyCode, letter: Option<char>) -> bool {
        if self.run != "play" || self.menu.is_some() || self.texting() || !self.spawned || self.helm.is_some() || self.rover_in().is_some() || self.photo.is_some() {
            return false;
        }
        use crate::settings::Act;
        // (Ctrl is the sprint: who runs copies nothing)
        let runs = [Act::Forward, Act::Back, Act::Left, Act::Right].iter().any(|a| self.settings.held(&self.keys, *a));
        let a = match letter {
            Some('c') if self.ctrl && !runs => "bp:copy",
            Some('x') if self.ctrl && !runs => "bp:cut",
            Some('v') if self.ctrl && !runs => "bp:paste",
            Some('z') if self.ctrl && self.shift && !runs => "bp:redo",
            Some('z') if self.ctrl && !runs => "bp:undo",
            Some('y') if self.ctrl && !runs => "bp:redo",
            Some('u') if self.ctrl && self.shift && !runs => "bp:down",
            Some('u') if self.ctrl && !runs => "bp:upgrade",
            Some('r') if self.blue.hand.is_some() && self.shift => "bp:back",
            Some('r') if self.blue.hand.is_some() => "bp:turn",
            Some('f') if self.blue.hand.is_some() => "bp:flip",
            _ if code == KeyCode::Delete => "bp:clear",
            _ => return false,
        };
        self.blue.key = Some(code);
        self.act(a);
        true
    }

    /// A key held on sends repeats, which the bindings take for a press of their own: those of a key that did something here stay quiet.
    pub(crate) fn print_repeat(&mut self, code: KeyCode, down: bool, repeat: bool) -> bool {
        let ours = self.blue.key == Some(code);
        if ours && !(down && repeat) {
            self.blue.key = None;
        }
        ours && down && repeat
    }

    fn print_tool(&mut self, what: &str) {
        self.hands_off();
        if let Some(tool) = Tool::of(what) {
            self.blue.hand = None;
            self.blue.select = Some(Select { tool, from: None, to: None, pressed: false, more: (0, 0), grown: None });
            return;
        }
        match what {
            "paste" => match self.blue.last.clone() {
                Some(p) => self.take_print(p, false),
                None => self.notice(Notice::new(Tone::Care, "blueprint", "Nothing copied yet", "Ctrl+C, then click two corners")),
            },
            "undo" => self.link.send(ToServer::Plan(Order::Undo)),
            "redo" => self.link.send(ToServer::Plan(Order::Redo)),
            _ => {}
        }
        if what == "flip" && self.blue.hand.as_ref().is_some_and(|h| lefts(&h.print)) {
            self.notice(Notice::new(Tone::Care, "blueprint", "Sorters can't be flipped", "They only give to their left. Turn it instead"));
            return;
        }
        if let Some(h) = self.blue.hand.as_mut() {
            match what {
                // (a mirrored one turns the other way about on the screen: it is flipped first, `Blueprint::turned`)
                "turn" => h.turn = (h.turn + 1) % 4,
                "back" => h.turn = (h.turn + 3) % 4,
                "flip" => (h.flip, h.turn) = (!h.flip, (4 - h.turn) % 4),
                _ => {}
            }
        }
        // (one kept, for films: `bp:use:0`, the first in the window)
        if let Some(k) = what.strip_prefix("use:").and_then(|k| k.parse().ok()) {
            self.prints_take(Sel::Item(k));
        }
        // (a block of any kind as a ghost, for films: `bp:ghost:conveyor`)
        if let Some(m) = what.strip_prefix("ghost:").and_then(|n| BLOCKS.placeable().find(|d| d.name == n)).map(|d| d.id) {
            self.take_print(Blueprint::one(m), false);
        }
    }

    /// `p` in hand; `told`: the server has it already.
    fn take_print(&mut self, p: Blueprint, told: bool) {
        self.hands_off();
        self.hammer = false;
        self.blue.select = None;
        self.blue.hand = Some(Hand::new(p, told));
        self.audio.play("ui.pick", None, 1.0, 1.1, false);
    }

    /// A blueprint or a book from a friend: kept, and the player told where it is.
    pub(crate) fn print_shared(&mut self, by: String, item: Item) {
        let name = fit(item.name(), 28.0 * hud::ADV * PX);
        let shown = self.menu == Some(Menu::Prints);
        let key = self.settings.binds[Act::Prints as usize].iter().flatten().next().map(|b| b.label());
        let (tone, todo) = if self.blue.take_shared(item, shown) {
            (Tone::Info, match key.filter(|_| !shown) {
                Some(k) => format!("{name}: {k} opens your blueprints"),
                None => format!("{name}: it is at the top of your list"),
            })
        } else {
            (Tone::Care, format!("No room for {name}: delete one of your {SHELF}"))
        };
        self.blue.save();
        self.audio.play("ui.ping", None, 1.0, 0.8, false);
        self.notice(Notice::new(tone, "shared", format!("Blueprint from {by}"), todo));
    }

    /// What this player copied, from the server.
    pub(crate) fn print_copied(&mut self, p: Blueprint) {
        self.blue.last = Some(p.clone());
        self.blue.facts.borrow_mut().clear();
        self.take_print(p, true);
    }

    /// One made here (`engine::lineup`): in hand, and what the paste key takes, as a copied one is.
    pub(crate) fn print_made(&mut self, p: Blueprint) {
        self.blue.last = Some(p.clone());
        self.blue.facts.borrow_mut().clear();
        self.take_print(p, false);
    }

    fn print_press(&mut self) {
        let Some(s) = self.blue.select.as_mut() else { return self.print_lay(true) };
        match (s.from, s.to) {
            (None, Some(b)) => (s.from, s.pressed) = (Some(b), true),
            (Some(_), Some(_)) => self.print_select(),
            _ => {}
        }
    }

    fn print_let_go(&mut self) {
        if let Some(s) = self.blue.select.as_mut() {
            // (dragged from corner to corner; a click alone sets the first)
            if std::mem::take(&mut s.pressed) && s.to.is_some() && s.to != s.from {
                self.print_select();
            }
        } else {
            self.print_lay(false);
        }
    }

    fn print_wheel(&mut self, d: i32) {
        let shift = self.shift;
        if let Some(s) = self.blue.select.as_mut() {
            // (before the first corner there is no box to make higher)
            if s.from.is_none() {
                return;
            }
            if shift { s.more.1 = (s.more.1 + d).clamp(-64, 64) } else { s.more.0 = (s.more.0 + d).clamp(-64, 64) }
            return;
        }
        let page = self.blue.hand.as_ref().and_then(|h| h.page).filter(|_| shift);
        if let Some((k, j)) = page {
            let n = self.blue.lib.items.get(k).map_or(0, |b| b.pages().len());
            if n > 0 {
                let j = (j as i32 - d).rem_euclid(n as i32) as usize;
                let p = self.blue.lib.items[k].pages()[j].clone();
                self.take_print(p, false);
                self.blue.hand.as_mut().expect("just taken").page = Some((k, j));
            }
        } else if let Some(h) = self.blue.hand.as_mut() {
            h.lift = (h.lift + d).clamp(-blueprint::LIFT, blueprint::LIFT);
        }
    }

    /// The box between the corners picked, as it is sent.
    fn print_box(&mut self) -> Option<(Block, Block)> {
        let now = self.start.elapsed().as_secs_f64();
        let s = self.blue.select.as_mut()?;
        let ends = (s.from.or(s.to)?, s.to.or(s.from)?);
        if s.grown.as_ref().is_none_or(|g| g.0 != ends || now - g.1 > FRESH) {
            s.grown = Some((ends, now, blueprint::grown(&self.world, ends.0, ends.1)));
        }
        let (lo, hi) = s.grown.as_ref()?.2?;
        let top = self.world.bodies[lo.body as usize].layers - 1;
        let (a, b) = ((lo.pos.z - s.more.1).clamp(0, top), (hi.pos.z + s.more.0).clamp(0, top));
        Some((Block { pos: lo.pos.with_z(a.min(b)), ..lo }, Block { pos: hi.pos.with_z(b.max(a)), ..hi }))
    }

    fn print_select(&mut self) {
        let (Some((a, b)), Some(s)) = (self.print_box(), self.blue.select.as_ref()) else {
            return self.notice(Notice::new(Tone::Care, "blueprint", "Cannot take this box", format!("At most {} blocks a side, on one side of the world", blueprint::SIDE)));
        };
        let o = match s.tool {
            Tool::Copy | Tool::Cut => Order::Copy { a, b, cut: s.tool == Tool::Cut },
            Tool::Clear => Order::Clear { a, b },
            Tool::Upgrade | Tool::Down => Order::Upgrade { a, b, down: s.tool == Tool::Down },
        };
        // (those that change the world go on, corner by corner; a copy is in hand next)
        let again = !matches!(s.tool, Tool::Copy | Tool::Cut);
        self.blue.select = again.then_some(Select { tool: s.tool, from: None, to: None, pressed: false, more: (0, 0), grown: None });
        self.link.send(ToServer::Plan(o));
        self.audio.play("ui.pick", None, 1.0, 1.0, false);
    }

    /// The button went down (`press`) or up with a blueprint in hand: it is laid out; a single block's row is, as the button is let go.
    fn print_lay(&mut self, press: bool) {
        // (that key sinks a camera drone)
        let force = self.shift && self.drone.is_none();
        let Some(to) = self.print_aim() else { return };
        let one = self.blue.hand.as_ref().and_then(|h| h.print.single());
        let Some(m) = one.map(|m| self.print_way(m, to)) else {
            let Some(h) = self.blue.hand.as_mut().filter(|_| press) else { return };
            if !std::mem::replace(&mut h.told, true) {
                self.link.send(ToServer::Plan(Order::Hold(h.print.clone())));
            }
            h.seen = None;
            self.link.send(ToServer::Plan(Order::Stamp { to, turn: h.turn, flip: h.flip, lift: h.lift, force }));
            self.audio.play("ui.pick", None, 1.0, 1.0, false);
            return;
        };
        let h = self.blue.hand.as_mut().expect("a block in hand");
        if press {
            h.drag = Some(to);
            return;
        }
        let Some(from) = h.drag.take() else { return };
        let (lo, p) = row(m, from, to);
        h.seen = None;
        let over = held_over(&p, lo);
        let lift = h.lift;
        self.link.send(ToServer::Plan(Order::Hold(p)));
        self.link.send(ToServer::Plan(Order::Stamp { to: over, turn: 0, flip: false, lift, force }));
        self.audio.play("ui.pick", None, 1.0, 1.0, false);
    }

    /// The cell the one in hand is held over: before the block looked at; a row stays on its first cell's level.
    fn print_aim(&self) -> Option<Block> {
        let (eye, fwd) = self.print_eye;
        let (_, before) = edit::aim(&self.world, eye, fwd, blueprint::REACH)?;
        let from = self.blue.hand.as_ref().and_then(|h| h.drag);
        let up = from.map(|f| before.pos - f.pos).filter(|d| d.z != 0 && d.z.abs() <= d.x.abs().max(d.y.abs()));
        Some(match (from, up) {
            (Some(f), Some(_)) => Block { pos: before.pos.with_z(f.pos.z), ..before },
            _ => before,
        }).filter(|b| from.is_none_or(|f| (f.body, f.face) == (b.body, b.face)))
    }

    /// Block `m` as it would stand at `b`: by the look, and as it was turned in hand.
    fn print_way(&self, m: u16, b: Block) -> u16 {
        let turn = self.blue.hand.as_ref().map_or(0, |h| h.turn);
        // (a belt tunnel's end finds the other one planned, too)
        if engine::belt::tunnel(m).is_some() {
            let at = |c: Block| self.robots.laid_at(c).unwrap_or_else(|| self.world.block(c));
            return robots::turned(engine::belt::lay_tunnel(&at, b, edit::look_turn(&self.world, b, self.print_fwd())), turn);
        }
        robots::turned(robots::planned(edit::facing(&self.world, b, robots::made_of(m), self.print_fwd(), None)), turn)
    }

    /// The block or ghost looked at, as a ghost in hand; false: the pick is another's (creative's own takes the block itself).
    fn pick_ghost(&mut self) -> bool {
        if self.spectator || self.dead.is_some() {
            return false;
        }
        let m = match (self.blue.aimed, self.aim) {
            (Some((_, m)), _) => m,
            (None, Some((hit, _))) if !self.creative || self.shift => self.world.block(hit),
            _ => {
                let busy = self.blue.busy();
                (self.blue.hand, self.blue.select) = (None, None);
                return busy;
            }
        };
        // (one's own first, out of the pack too; Shift is always the ghost)
        if !self.creative && !self.shift && self.pick_own(m) {
            (self.blue.hand, self.blue.select) = (None, None);
            return true;
        }
        if !robots::holds(robots::planned(m)) {
            return true;
        }
        let item = robots::made_of(m);
        match (0..items::HOTBAR).find(|k| self.inv.get(*k).copied().flatten().is_some_and(|s| s.item == item)).filter(|_| !self.shift) {
            Some(k) => self.slot = k,
            None => self.take_print(Blueprint::one(m), false),
        }
        true
    }

    /// Whether the ghost looked at is built by the place button: its item is in the pack; over another block only with it in hand.
    fn can_fill(&self) -> bool {
        let Some((b, m)) = self.blue.aimed else { return false };
        let item = robots::made_of(m);
        if self.world.block(b) != AIR {
            return self.inv.get(self.slot).copied().flatten().is_some_and(|s| s.item == item);
        }
        self.creative || items::count(&self.inv, item) > 0
    }

    /// Nothing can be placed or dug now: dead, a spectator, at a console, a helm or a wheel, or in photo mode.
    pub(crate) fn hands_away(&self) -> bool {
        self.drone.is_some() || self.no_prints()
    }

    /// Nothing can be laid out now: as `hands_away`, but looking through a camera drone one still can.
    fn no_prints(&self) -> bool {
        self.dead.is_some() || self.spectator || self.helm.is_some() || self.photo.is_some() || self.rover_in().is_some()
    }

    /// The way the one who lays out looks, level: the player, or the camera drone they look through.
    fn print_fwd(&self) -> DVec3 {
        self.drone.as_ref().map_or(self.me.fwd, |v| v.flight.fwd)
    }

    /// The mirror's plane while it can be built with: neither it nor its panel stands before a pilot (the review).
    pub(crate) fn mirror_shown(&self) -> Option<engine::mirror::Mirror> {
        self.mirror.filter(|_| !self.hands_away())
    }

    /// Each frame: where the corners or the one in hand are, the ghost looked at, and the button held on ghosts.
    pub(crate) fn print_frame(&mut self, eye: DVec3, fwd: DVec3) {
        self.print_eye = (eye, fwd);
        if self.no_prints() {
            (self.blue.hand, self.blue.select, self.blue.aimed, self.blue.fill, self.blue.sweep) = (None, None, None, None, None);
            return;
        }
        if self.menu != Some(Menu::Prints) {
            self.blue.ui.name = None;
            self.blue.save();
        } else if let (Some(s), Some(n)) = (self.blue.ui.sel, self.blue.ui.name.clone()) {
            // (as it is typed)
            if blueprint::named(&n) != self.blue.name(s) {
                self.blue.rename(s, &n);
            }
            if !self.search_on {
                self.blue.ui.name = None;
            }
        }
        let now = self.start.elapsed().as_secs_f64();
        if self.blue.select.is_some() {
            let hit = edit::aim(&self.world, eye, fwd, blueprint::REACH).map(|a| a.0);
            let s = self.blue.select.as_mut().expect("just seen");
            // (looking at the sky keeps the last)
            s.to = hit.filter(|b| s.from.is_none_or(|f| (f.body, f.face) == (b.body, b.face))).or(s.to);
        } else if self.blue.hand.is_some() {
            self.print_look(now);
        }
        self.blue.aimed = if self.blue.busy() || self.menu.is_some() || self.drone.is_some() { None } else { self.ghost_aimed(eye, fwd) };
        if self.menu.is_some() || self.texting() {
            (self.blue.fill, self.blue.sweep) = (None, None);
        }
        if let Some(last) = self.blue.sweep {
            if let Some((at, _)) = self.settable_aimed().filter(|(b, m)| Some(*b) != last && blueprint::settable(*m)) {
                self.blue.sweep = Some(Some(at));
                self.link.send(ToServer::Plan(Order::Sets { at, put: true }));
                self.audio.play("ui.pick", None, 1.0, 0.9, false);
            }
        }
        if self.blue.fill.is_some_and(|t| now >= t) && self.can_fill() {
            let (b, _) = self.blue.aimed.expect("one to fill");
            self.link.send(ToServer::Plan(Order::Fill(b)));
            self.blue.fill = Some(now + FILL_S);
            self.swung(now, engine::hand::Swing::Place);
        }
    }

    /// The machine or ghost looked at, and its block: whose settings are copied, or set.
    fn settable_aimed(&self) -> Option<(Block, u16)> {
        self.blue.aimed.or_else(|| self.aim.map(|(b, _)| (b, self.world.block(b))))
    }

    /// The first ghost along the look, nearer than what stands there; or that over the block looked at.
    fn ghost_aimed(&self, eye: DVec3, fwd: DVec3) -> Option<(Block, u16)> {
        if self.robots.none_laid() {
            return None;
        }
        let stop = self.aim.map(|a| a.0);
        let mut last = None;
        for k in 0..(HAND * 10.0) as i32 {
            let b = self.world.block_at(eye + fwd * k as f64 * 0.1);
            if last == Some(b) {
                continue;
            }
            last = Some(b);
            if let Some(m) = self.robots.laid_at(b).filter(|m| *m != AIR && robots::planned(self.world.block(b)) != *m) {
                return Some((b, m));
            }
            if stop == Some(b) {
                return None;
            }
        }
        None
    }

    /// Where the one in hand would stand, looked at again as it moves and a few times a second.
    fn print_look(&mut self, now: f64) {
        let Some(to) = self.print_aim() else {
            self.blue.hand.as_mut().expect("in hand").seen = None;
            return;
        };
        let one = self.blue.hand.as_ref().and_then(|h| h.print.single()).map(|m| self.print_way(m, to));
        let h = self.blue.hand.as_mut().expect("in hand");
        let of = (to, h.drag, h.turn, h.flip, h.lift, one.unwrap_or(0));
        // (one half done goes on, where it was when it began: a big one follows the hand some frames behind)
        let of = h.look.as_ref().map_or(of, |l| l.of);
        let (to, one) = (of.0, one.map(|_| of.5));
        if h.look.is_none() && h.seen.as_ref().is_some_and(|s| s.of == of && now - s.at < FRESH) {
            return;
        }
        let a_row;
        let (lo, p) = match one {
            Some(m) => {
                let (lo, r) = row(m, of.1.unwrap_or(to), to);
                a_row = r;
                (Block { pos: lo.pos + IVec3::Z * of.4, ..lo }, &a_row)
            }
            None => {
                if h.turned.as_ref().is_none_or(|t| (t.0, t.1) != (of.2, of.3)) {
                    h.turned = Some((of.2, of.3, h.print.turned(of.2, of.3)));
                }
                let p = &h.turned.as_ref().expect("just turned").2;
                (p.corner(to, of.4), p)
            }
        };
        let w = &self.world;
        let body = &w.bodies[to.body as usize];
        let (n, layers) = (body.n, body.layers);
        let ends = (lo, Block { pos: lo.pos + p.size() - 1, ..lo });
        let mut l = h.look.take().unwrap_or(Seen { of, at: now, upto: 0, ghosts: Vec::new(), wrong: Vec::new(), blocked: 0, over: 0, ends });
        let Seen { upto, ghosts, wrong, blocked, over, .. } = &mut l;
        let from = *upto;
        *upto = p.cells.len().min(from + LOOKS);
        for c in &p.cells[from..*upto] {
            let b = Blueprint::place(lo, c);
            let on = (0..n).contains(&b.pos.x) && (0..n).contains(&b.pos.y) && (0..layers).contains(&b.pos.z);
            let was = if on { w.block(b) } else { AIR };
            if !on || was != AIR && robots::planned(was) != c.block && (BLOCKS.solid(was) || w.edit(b).is_some()) {
                *blocked += 1;
                if on {
                    let rock = w.edit(b).is_none() && BLOCKS.get(was).is_none_or(|r| r.tool.as_deref() == Some("pick"));
                    *over += (!rock && !engine::cut::is(was)) as usize;
                    wrong.push(b);
                }
            } else if was == AIR || robots::planned(was) != c.block {
                ghosts.push((b, c.block, Holds::Nothing));
            }
        }
        let near = |b: &Block| (b.pos - to.pos).as_i64vec3().length_squared();
        if ghosts.len() > SHOWN {
            ghosts.select_nth_unstable_by_key(SHOWN, |g| near(&g.0));
            ghosts.truncate(SHOWN);
        }
        wrong.sort_unstable_by_key(near);
        wrong.truncate(WRONG);
        // (shown whole, not growing)
        if l.upto < p.cells.len() {
            h.look = Some(l);
        } else {
            l.at = now;
            h.seen = Some(l);
        }
    }

    /// The ghosts of the one in hand, drawn with those laid out.
    pub(crate) fn print_ghosts(&self) -> &[(Block, u16, Holds)] {
        self.blue.hand.as_ref().and_then(|h| h.seen.as_ref()).map_or(&[], |s| &s.ghosts)
    }

    /// Outlines: the box picked or in hand, what is in its way, the ghost looked at.
    pub(crate) fn print_lines(&mut self) -> Vec<hud::GhostVert> {
        let ends = self.print_box();
        let w = &self.world;
        if let Some(s) = self.blue.select.as_ref() {
            let c = s.tool.words().1;
            return match (ends, s.from) {
                (Some((a, b)), Some(_)) => hud::box_ghost(w, a, b, c),
                _ => s.to.map_or(Vec::new(), |b| hud::ghost(w, &Shape::one(b), c)),
            };
        }
        if let Some(s) = self.blue.hand.as_ref().and_then(|h| h.seen.as_ref()) {
            let mut v = hud::box_ghost(w, s.ends.0, s.ends.1, [110, 190, 255, 255]);
            v.extend(s.wrong.iter().flat_map(|b| hud::ghost(w, &Shape::one(*b), [255, 60, 45, 255])));
            return v;
        }
        self.blue.aimed.map_or(Vec::new(), |(b, _)| hud::ghost(w, &Shape::one(b), [110, 190, 255, 255]))
    }

    /// Whether the keys of the panel `of` stand in full in this frame, counted as read; always for who has no key (`has`) that shows them again.
    fn keys_told(&self, of: Of, has: bool) -> bool {
        let full = self.keys_shown.full(of) || !has;
        if full && self.typing.is_none() {
            self.keys_shown.stood(of, Instant::now());
        }
        full
    }

    /// The panel over the hotbar while a blueprint or corners are in hand: what it is, what it takes, the keys.
    pub(crate) fn print_draw(&self, p: &mut Paint, season: (f64, f64)) -> Option<(f32, f32)> {
        if self.menu.is_some() {
            return None;
        }
        let (title, note, takes, keys): (String, (String, [f32; 4]), &[(u16, u32)], Vec<String>) = if let Some(s) = self.blue.select.as_ref() {
            let size = s.from.and(s.grown.as_ref()).and_then(|g| g.2).map(|(a, b)| b.pos - a.pos + 1 + IVec3::Z * (s.more.0 + s.more.1));
            let note = match (s.from, size) {
                (None, _) => "Click the first corner".to_string(),
                (_, None) => "Too big, or another side of the world".to_string(),
                (_, Some(d)) => format!("{} x {} x {}: click the other corner", d.x, d.y, d.z.max(1)),
            };
            (s.tool.words().0.to_string(), (note, DIM), &[], vec![if s.from.is_some() { "Wheel: higher   Shift+wheel: deeper   Esc: stop" } else { "Esc: stop" }.to_string()])
        } else if let Some(h) = self.blue.hand.as_ref() {
            let d = h.print.size();
            let blocked = h.seen.as_ref().map_or(0, |s| s.blocked);
            let lift = if h.lift == 0 { String::new() } else { format!("   Height {:+}", h.lift) };
            let note = if blocked > 0 { (format!("{blocked} in the way{lift}"), RED) } else if h.print.single().is_some() { (format!("Ghost{lift}"), DIM) } else { (format!("{} x {} x {}{lift}", d.x, d.y, d.z), DIM) };
            let of = if h.print.single().is_some() { Of::Ghost } else if h.page.is_some() { Of::Page } else { Of::Print };
            let key = self.guide_key_only();
            let full = self.keys_told(of, key.is_some());
            // (through a camera drone that key sinks it: `print_lay`)
            let over = self.drone.is_none().then(|| h.seen.as_ref().is_some_and(|s| s.over > 0));
            let keys = hand_keys(of, of != Of::Ghost && !lefts(&h.print), over, (full, self.keys_shown.kept()), key.as_deref());
            // (in creative they stand at once and take nothing)
            (h.print.name.clone(), note, if self.creative { &[] } else { &h.takes }, keys)
        } else if let Some((_, m)) = self.blue.aimed {
            let have = items::count(&self.inv, robots::made_of(m));
            let note = if self.creative || have > 0 { ("Place: build it   Dig: let it go".to_string(), DIM) } else { ("You have none   Dig: let it go".to_string(), AMBER) };
            (format!("Ghost: {}", ITEMS.name(robots::made_of(m))), note, &[], Vec::new())
        } else if let Some(m) = self.mirror_shown() {
            let keys = crate::guide::keyed(mirror_words(m.between), &self.settings);
            ("Mirror building".to_string(), (String::new(), DIM), &[], vec!["Blocks you place go on both sides".to_string(), keys])
        } else {
            return None;
        };
        let adv = hud::ADV * PX;
        let long = |s: &str| s.chars().count() as f32 * adv;
        let icons = takes.len().min(8);
        let wide = keys.iter().map(|k| long(k)).chain([long(&title) + long(&note.0) + 3.0 * adv, icons as f32 * 62.0]).fold(0.0, f32::max) + 24.0;
        let high = 14.0 + hud::LINE + if icons > 0 { 44.0 } else { 0.0 } + keys.len() as f32 * hud::LINE;
        let (x, y) = (((p.w - wide) / 2.0).floor(), p.h - 150.0 - high);
        hud::glass(p, x, y, wide, high);
        p.text_px(x + 12.0, y + 8.0, &title, WHITE, PX);
        p.text_px(x + wide - 12.0 - long(&note.0), y + 8.0, &note.0, note.1, PX);
        let mut at = y + 8.0 + hud::LINE;
        for (k, (item, n)) in takes.iter().take(8).enumerate() {
            let ix = x + 12.0 + k as f32 * 62.0;
            self.look_of(p, Stack::new(*item, 1), ix, at, 30.0, season);
            let have = items::count(&self.inv, *item) >= *n;
            p.text_px(ix + 2.0, at + 26.0, &if *n > 9999 { format!("{}k", n / 1000) } else { n.to_string() }, if have { WHITE } else { AMBER }, PX);
        }
        at += if icons > 0 { 44.0 } else { 0.0 };
        for (k, s) in keys.iter().enumerate() {
            p.text_px(x + 12.0, at + k as f32 * hud::LINE, s, DIM, PX);
        }
        Some((x, p.h - y))
    }
}

fn blocks(n: usize) -> String {
    format!("{n} block{}", if n == 1 { "" } else { "s" })
}

/// The window's boxes and what each does.
struct Layout {
    panel: [f32; 4],
    /// Each with its label and whether it is on.
    buttons: Vec<([f32; 4], Do, String, bool)>,
    list: [f32; 4],
    card: [f32; 4],
}

const ROW: f32 = 26.0;
const SQUARE: f32 = 46.0;

/// What the list shows: each row, its words, and the blueprint in it, or how many a book has.
fn rows(p: &Prints) -> Vec<(Do, String, Result<&Blueprint, String>)> {
    match p.ui.book.and_then(|k| Some((k, p.lib.items.get(k)?))) {
        Some((k, i)) => [(Do::Back, format!("< {}", i.name()), Err(String::new()))].into_iter().chain(i.pages().iter().enumerate().map(|(j, b)| (Do::Row(Sel::Page(k, j)), b.name.clone(), Ok(b)))).collect(),
        None => p.last.iter().map(|b| (Do::Row(Sel::Last), format!("Last copy: {}", b.name), Ok(b))).chain(p.lib.items.iter().enumerate().map(|(k, i)| match i {
            Item::One(b) => (Do::Row(Sel::Item(k)), b.name.clone(), Ok(b)),
            Item::Book(b) => (Do::Row(Sel::Item(k)), format!("[Book] {}", b.name), Err(b.pages.len().to_string())),
        })).collect(),
    }
}

fn layout(p: &Prints, lw: f32, lh: f32) -> Layout {
    let (w, h) = ((lw - 32.0).min(940.0).floor(), (lh - 32.0).min(600.0).floor());
    let (x, y) = (((lw - w) / 2.0).floor(), ((lh - h) / 2.0).floor());
    let mut buttons = Vec::new();
    let adv = hud::ADV * PX;
    let mut button = |x: f32, y: f32, d: Do, s: &str, on: bool| -> f32 {
        let bw = s.chars().count() as f32 * adv + 18.0;
        buttons.push(([x, y, bw, 26.0], d, s.to_string(), on));
        x + bw + 8.0
    };
    let next = button(x + 210.0, y + 12.0, Do::Tab(false), "Blueprints", !p.ui.blocks);
    button(next, y + 12.0, Do::Tab(true), "All blocks", p.ui.blocks);
    let (top, foot) = (y + 84.0, y + h - 46.0);
    if p.ui.blocks {
        let find = [x + 16.0, y + 48.0, w - 32.0, 26.0];
        let list = [x + 16.0, top, w - 32.0, foot - top + 8.0];
        let per = ((list[2] / SQUARE) as usize).max(1);
        let lines = (list[3] / SQUARE) as usize;
        for (k, m) in all_blocks(&p.ui.find).into_iter().skip(p.ui.scroll * per).take(per * lines).enumerate() {
            buttons.push(([list[0] + (k % per) as f32 * SQUARE, list[1] + (k / per) as f32 * SQUARE, SQUARE - 4.0, SQUARE - 4.0], Do::Ghost(m), String::new(), false));
        }
        buttons.push((find, Do::Find, String::new(), false));
        return Layout { panel: [x, y, w, h], buttons, list, card: [0.0; 4] };
    }
    let mut bx = x + 16.0;
    for (d, s) in [("copy", "Copy"), ("cut", "Cut"), ("upgrade", "Upgrade"), ("clear", "Take away"), ("undo", "Undo")] {
        bx = button(bx, y + 48.0, Do::Tool(d), s, false);
    }
    let list = [x + 16.0, top, (w * 0.42).floor(), foot - top - 8.0];
    let card = [list[0] + list[2] + 16.0, top, w - list[2] - 48.0, foot - top - 8.0];
    let mut bx = x + 16.0;
    bx = button(bx, foot, Do::NewBook, "New book", false);
    button(bx, foot, Do::Paste, "Paste text", false);
    if let Some(s) = p.ui.sel {
        let one = p.print(s).is_some();
        let mut bx = card[0];
        if one {
            bx = button(bx, foot, Do::Take, "Use", false);
        } else if let Sel::Item(k) = s {
            bx = button(bx, foot, Do::Open(k), "Open", false);
        }
        if s == Sel::Last {
            bx = button(bx, foot, Do::Keep, "Keep", false);
        } else {
            if one {
                bx = button(bx, foot, Do::Move, if matches!(s, Sel::Page(..)) { "Take out" } else { "Into book" }, p.ui.moving);
            }
            bx = button(bx, foot, Do::Delete, if p.ui.sure { "Sure?" } else { "Delete" }, p.ui.sure);
        }
        bx = button(bx, foot, Do::Share, "Copy text", false);
        button(bx, foot, Do::Friends, "Share", false);
        buttons.push(([card[0], card[1], card[2], 26.0], Do::Name, String::new(), p.ui.name.is_some()));
    }
    for (k, (d, ..)) in rows(p).into_iter().skip(p.ui.scroll).take((list[3] / ROW) as usize).enumerate() {
        let on = matches!(d, Do::Row(s) if p.ui.sel == Some(s));
        buttons.push(([list[0], list[1] + k as f32 * ROW, list[2], ROW - 2.0], d, String::new(), on));
    }
    Layout { panel: [x, y, w, h], buttons, list, card }
}

/// `f`'s blueprint from above in box `at`.
fn picture(p: &mut Paint, f: &Facts, at: [f32; 4]) {
    let (nx, ny) = f.wide;
    let px = (at[2] / nx as f32).min(at[3] / ny as f32).min(16.0).floor().max(1.0);
    let (x0, y0) = (at[0] + ((at[2] - nx as f32 * px) / 2.0).floor(), at[1] + ((at[3] - ny as f32 * px) / 2.0).floor());
    let gap = if px > 5.0 { 1.0 } else { 0.0 };
    for (x, y, n, c) in &f.runs {
        p.rect(x0 + *x as f32 * px, y0 + (ny - 1 - y) as f32 * px, *n as f32 * px - gap, px - gap, *c, 0);
    }
}

impl App {
    pub(crate) fn prints_open(&mut self) {
        (self.blue.hand, self.blue.select) = (None, None);
        self.search_on = false;
        let u = &mut self.blue.ui;
        (u.name, u.sure, u.moving, u.note) = (None, false, false, String::new());
        if self.blue.last.is_some() {
            (self.blue.ui.sel, self.blue.ui.book, self.blue.ui.scroll) = (Some(Sel::Last), None, 0);
        }
        if self.blue.ui.sel.is_none() && self.blue.ui.book.is_none() && !self.blue.lib.items.is_empty() {
            self.blue.ui.sel = Some(Sel::Item(0));
        }
        self.set_menu(Some(Menu::Prints));
    }

    /// Enter in the window's search or a name.
    pub(crate) fn prints_enter(&mut self) {
        if let Some(m) = Some(all_blocks(&self.blue.ui.find)).filter(|_| self.blue.ui.blocks).and_then(|v| v.first().copied()) {
            self.prints_out(Blueprint::one(m));
        }
    }

    /// `p` taken out of the window: into the hand, or over the map it was opened from.
    fn prints_out(&mut self, p: Blueprint) {
        if self.lay_choosing() {
            return self.lay_back(Some(p));
        }
        self.set_menu(None);
        self.take_print(p, false);
    }

    pub(crate) fn prints_click(&mut self) {
        let (lw, lh) = self.ui_size();
        let l = layout(&self.blue, lw, lh);
        let hit = l.buttons.iter().find(|b| inside(b.0, self.pointer)).map(|b| b.1);
        self.search_on = false;
        self.blue.ui.name = None;
        let Some(d) = hit else { return };
        self.audio.play("ui.pick", None, 1.0, 1.0, false);
        let laying = self.lay_choosing();
        let pr = &mut self.blue;
        let sure = std::mem::take(&mut pr.ui.sure);
        let moving = std::mem::take(&mut pr.ui.moving);
        pr.ui.note.clear();
        match d {
            Do::Tab(b) => (pr.ui.blocks, pr.ui.scroll, self.search_on) = (b, 0, b),
            Do::Find => self.search_on = true,
            // (there is nothing to pick corners on)
            Do::Tool(_) if laying => self.blue.ui.note = "Not on the map".into(),
            Do::Tool(t) => {
                self.set_menu(None);
                self.act(&format!("bp:{t}"));
            }
            Do::Ghost(m) => {
                self.prints_out(Blueprint::one(m));
            }
            Do::Row(s) => match (s, pr.ui.sel) {
                (Sel::Item(k), Some(from)) if moving && matches!(pr.lib.items.get(k), Some(Item::Book(_))) => pr.move_to(from, Some(k)),
                // (a second click takes it, or opens the book)
                _ if pr.ui.sel == Some(s) && pr.print(s).is_some() => self.prints_take(s),
                (Sel::Item(k), Some(on)) if on == s => (pr.ui.book, pr.ui.sel, pr.ui.scroll) = (Some(k), None, 0),
                _ => pr.ui.sel = Some(s),
            },
            Do::Open(k) => (pr.ui.book, pr.ui.sel, pr.ui.scroll) = (Some(k), None, 0),
            Do::Back => (pr.ui.sel, pr.ui.book, pr.ui.scroll) = (pr.ui.book.map(Sel::Item), None, 0),
            Do::Take => {
                if let Some(s) = pr.ui.sel {
                    self.prints_take(s);
                }
            }
            Do::Keep => {
                if let Some(b) = pr.last.clone() {
                    if pr.keep(Item::One(b)) {
                        self.blue.last = None;
                        self.prints_name();
                    }
                }
            }
            Do::Name => self.prints_name(),
            Do::Friends => {
                let it = pr.ui.sel.and_then(|s| pr.print(s).map(|b| Item::One(b.clone())).or(pr.get(s).cloned()));
                match it.map(Item::passed) {
                    Some(Ok(i)) => self.link.send(ToServer::SharePlan(i)),
                    Some(Err(why)) => pr.ui.note = why.into(),
                    None => {}
                }
            }
            Do::Share => {
                let it = pr.ui.sel.and_then(|s| pr.print(s).map(|b| Item::One(b.clone())).or(pr.get(s).cloned()));
                if let Some(i) = it {
                    crate::textedit::set_clipboard(&to_text(&i));
                    self.blue.ui.note = "Its text is copied. Send it to a friend.".into();
                }
            }
            Do::Paste => match crate::textedit::clipboard().ok_or("Nothing is copied.".to_string()).and_then(|t| from_text(&t)) {
                Ok((i, lost)) => {
                    if pr.keep(i) && lost > 0 {
                        pr.ui.note = format!("{lost} blocks this game doesn't know are left out.");
                    }
                }
                Err(why) => pr.ui.note = why,
            },
            Do::NewBook => {
                if pr.keep(Item::Book(Book { name: "New book".into(), pages: Vec::new() })) {
                    self.prints_name();
                }
            }
            Do::Move => match pr.ui.sel {
                Some(s @ Sel::Page(..)) => pr.move_to(s, None),
                _ if !pr.lib.items.iter().any(|i| matches!(i, Item::Book(_))) => pr.ui.note = "Make a book first.".into(),
                _ => (pr.ui.moving, pr.ui.note) = (true, "Click the book it goes in.".into()),
            },
            Do::Delete => match pr.ui.sel {
                Some(s) if sure => pr.remove(s),
                _ => pr.ui.sure = true,
            },
        }
        self.blue.save();
    }

    /// The chosen one's name takes the keys.
    fn prints_name(&mut self) {
        if let Some(s) = self.blue.ui.sel {
            self.blue.ui.name = Some(self.blue.name(s));
            self.search_on = true;
        }
    }

    fn prints_take(&mut self, s: Sel) {
        let Some(p) = self.blue.print(s).cloned() else { return };
        self.prints_out(p);
        if let (Sel::Page(k, j), Some(h)) = (s, self.blue.hand.as_mut()) {
            h.page = Some((k, j));
        }
    }

    pub(crate) fn prints_scroll(&mut self, d: i32) {
        let (lw, lh) = self.ui_size();
        let l = layout(&self.blue, lw, lh);
        let most = if self.blue.ui.blocks {
            all_blocks(&self.blue.ui.find).len().div_ceil(((l.list[2] / SQUARE) as usize).max(1)).saturating_sub((l.list[3] / SQUARE) as usize)
        } else {
            rows(&self.blue).len().saturating_sub((l.list[3] / ROW) as usize)
        };
        self.blue.ui.scroll = (self.blue.ui.scroll as i32 + d).clamp(0, most as i32) as usize;
    }

    pub(crate) fn prints_draw(&self, p: &mut Paint, season: (f64, f64)) {
        let marks = |q: &str| self.search_marks(q);
        let said = self.notices.said("shared", std::time::Instant::now()).map(|s| s.0);
        draw(&self.blue, p, self.pointer, said, &|i| self.creative || items::count(&self.inv, i) > 0, &marks, &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season));
    }
}

fn draw(b: &Prints, p: &mut Paint, pointer: (f32, f32), said: Option<String>, has: &dyn Fn(u16) -> bool, marks: &dyn Fn(&str) -> Option<hud::Marks>, look: &mut dyn FnMut(&mut Paint, u16, f32, f32, f32)) {
    let l = layout(b, p.w, p.h);
    let [x, y, w, h] = l.panel;
    p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.03, 0.35], 0);
    hud::cut(p, x, y, w, h, [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0]);
    hud::glass(p, x, y, w, h);
    hud::brackets(p, [x - 4.0, y - 4.0, w + 8.0, h + 8.0], 14.0, false, CYAN);
    p.rect(x + 16.0, y + 12.0, 3.0, 24.0, CYAN, 0);
    p.text_px(x + 28.0, y + 16.0, "BLUEPRINTS", WHITE, PX);
    let adv = hud::ADV * PX;
    let mut over = None;
    let list = rows(b);
    for (r, d, s, on) in &l.buttons {
        let lit = inside(*r, pointer);
        let back = if *on { [0.17, 0.27, 0.38, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] };
        match d {
            Do::Find => crate::inventory::search_field(p, *r, &b.ui.find, marks(&b.ui.find)),
            Do::Ghost(m) => {
                p.rect(r[0], r[1], r[2], r[3], back, 0);
                look(p, *m, r[0] + 5.0, r[1] + 5.0, r[2] - 10.0);
                // (a tick on what is in the pack)
                if has(*m) {
                    p.rect(r[0] + r[2] - 7.0, r[1] + 3.0, 4.0, 4.0, [0.4, 0.9, 0.5, 1.0], 0);
                }
                if lit {
                    over = Some(*m);
                }
            }
            Do::Name => {
                let name = b.ui.name.clone().unwrap_or_else(|| b.ui.sel.map_or(String::new(), |s| b.name(s)));
                match b.ui.name.as_ref() {
                    Some(n) => crate::inventory::search_field(p, *r, n, marks(n).or_else(|| marks(""))),
                    None => {
                        p.rect(r[0], r[1], r[2], r[3], if lit { back } else { [0.0; 4] }, 0);
                        p.text_px(r[0] + 8.0, r[1] + 5.0, &fit(&name, r[2] - 8.0 * adv), WHITE, PX);
                        if lit {
                            p.text_px(r[0] + r[2] - 6.5 * adv, r[1] + 5.0, "Rename", DIM, PX);
                        }
                    }
                }
            }
            Do::Row(_) | Do::Back => {
                p.rect(r[0], r[1], r[2], r[3], back, 0);
                if let Some((_, s, n)) = list.iter().find(|q| q.0 == *d) {
                    let n = match n {
                        Ok(one) => {
                            let f = b.fact(one);
                            look(p, f.icon, r[0] + 3.0, r[1] + 1.0, 22.0);
                            format!("{} x {}", f.size.x, f.size.y)
                        }
                        Err(n) => n.clone(),
                    };
                    let nw = n.chars().count() as f32 * adv;
                    p.text_px(r[0] + 32.0, r[1] + 5.0, &fit(s, r[2] - 48.0 - nw), if *on || lit { WHITE } else { DIM }, PX);
                    p.text_px(r[0] + r[2] - nw - 6.0, r[1] + 5.0, &n, DIM, PX);
                }
            }
            _ => {
                p.rect(r[0], r[1], r[2], r[3], back, 0);
                crate::inventory::edge(p, *r, if *on { CYAN } else { [1.0, 1.0, 1.0, 0.16] });
                p.text_px(r[0] + 9.0, r[1] + 5.0, s, if *on || lit { WHITE } else { DIM }, PX);
            }
        }
    }
    let foot = y + h - 16.0;
    if b.ui.blocks {
        if all_blocks(&b.ui.find).is_empty() {
            p.text_px(l.list[0] + 8.0, l.list[1] + 8.0, &fit(&format!("Nothing named '{}'", b.ui.find.trim()), l.list[2] - 16.0), DIM, PX);
        }
        let s = over.map_or("Click one: its ghost is in your hand.".to_string(), |m| ITEMS.name(m).to_string());
        p.text_px(x + 16.0, y + h - 30.0, &s, if over.is_some() { WHITE } else { DIM }, PX);
        return;
    }
    if list.is_empty() {
        for (k, s) in ["Nothing kept yet.", "Ctrl+C, then two corners", "of something you built."].iter().enumerate() {
            p.text_px(l.list[0] + 8.0, l.list[1] + 8.0 + k as f32 * hud::LINE, s, DIM, PX);
        }
    }
    let [cx, cy, cw, ch] = l.card;
    if let Some(one) = b.ui.sel.and_then(|s| b.print(s)) {
        let f = b.fact(one);
        let (d, takes) = (f.size, &f.takes);
        p.text_px(cx + 8.0, cy + 32.0, &format!("{} x {} x {}, {}", d.x, d.y, d.z, blocks(one.cells.len())), DIM, PX);
        let per = ((cw / 62.0) as usize).max(1);
        let lines = takes.len().min(2 * per).div_ceil(per);
        let top = cy + ch - lines as f32 * 48.0;
        picture(p, &f, [cx + 8.0, cy + 58.0, cw - 16.0, top - cy - 66.0]);
        for (k, (item, n)) in takes.iter().take(2 * per).enumerate() {
            let (ix, iy) = (cx + 8.0 + (k % per) as f32 * 62.0, top + (k / per) as f32 * 48.0);
            look(p, *item, ix, iy, 28.0);
            p.text_px(ix + 2.0, iy + 27.0, &n.to_string(), if has(*item) { WHITE } else { AMBER }, PX);
        }
    } else if let Some(Item::Book(k)) = b.ui.sel.and_then(|s| b.get(s)) {
        p.text_px(cx + 8.0, cy + 32.0, &format!("{} blueprints", k.pages.len()), DIM, PX);
        for (j, one) in k.pages.iter().take(((ch - 60.0) / ROW) as usize).enumerate() {
            look(p, b.fact(one).icon, cx + 8.0, cy + 58.0 + j as f32 * ROW, 22.0);
            p.text_px(cx + 38.0, cy + 62.0 + j as f32 * ROW, &fit(&one.name, cw - 46.0), DIM, PX);
        }
    }
    // (what a card says of sharing: the window stands over the cards)
    let note = if b.ui.note.is_empty() { said.unwrap_or_default() } else { b.ui.note.clone() };
    if !note.is_empty() {
        let note = fit(&note, w - 32.0);
        p.text_px(x + w - 16.0 - note.chars().count() as f32 * adv, foot - 54.0, &note, AMBER, PX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: &str) -> u16 {
        BLOCKS.id(n)
    }
    fn some(n: &str) -> Blueprint {
        Blueprint { name: n.into(), ..Blueprint::one(id("chest")) }
    }

    /// All keys while they are read; then how one puts it away, with what to do about what is in the way.
    #[test]
    fn the_keys_of_one_in_hand_fold() {
        let (g, fresh, kept, folded) = (Some("G"), (true, false), (true, true), (false, false));
        assert_eq!(hand_keys(Of::Print, true, Some(false), fresh, g), ["Click: lay out   R: turn   F: flip   Esc: stop", "Shift+click: over what is there   Wheel: height"]);
        assert_eq!(hand_keys(Of::Print, true, None, kept, g)[1], "Wheel: height   G: fewer keys", "through a drone Shift sinks it");
        assert_eq!(hand_keys(Of::Print, true, Some(false), folded, g), ["Esc: stop   G: all keys"]);
        for of in [Of::Print, Of::Page, Of::Ghost] {
            assert_eq!(hand_keys(of, true, Some(true), folded, g), ["Shift+click: build over it   Esc: stop   G: all keys"]);
            assert!(hand_keys(of, true, Some(true), fresh, g)[1].starts_with("Shift+click: build over it   "));
        }
        assert_eq!(hand_keys(Of::Page, true, Some(false), fresh, g)[1], "Wheel: height   Shift+wheel: next page");
        assert_eq!(hand_keys(Of::Ghost, false, Some(false), fresh, None), ["Click: lay out   R: turn   Esc: stop", "Drag: a row   Wheel: height"]);
    }

    /// While the mirror is on its panel names the way out, by the key it is bound to.
    #[test]
    fn the_mirror_says_how_to_turn_it_off() {
        let s = crate::settings::Settings::default();
        assert_eq!(crate::guide::keyed(mirror_words(true), &s), "N: turn it off");
        assert_eq!(crate::guide::keyed(mirror_words(false), &s), "N: middle between two blocks   N twice: turn it off");
    }

    /// A row of belts runs along the way it is drawn, round its corner, and any other block stays as it stands.
    #[test]
    fn a_drawn_row_of_belts_runs_to_its_end() {
        let a = Block { body: 0, face: 0, pos: IVec3::new(10, 10, 5) };
        for to in [IVec3::new(14, 10, 5), IVec3::new(4, 13, 5), IVec3::new(10, 2, 5), IVec3::new(12, 19, 5), IVec3::new(9, 10, 5)] {
            let (lo, p) = row(id("conveyor"), a, Block { pos: to, ..a });
            assert!(p.sound());
            let at: std::collections::HashMap<IVec3, u16> = p.cells.iter().map(|c| (Blueprint::place(lo, c).pos, c.block)).collect();
            let mut q = a.pos;
            for _ in 1..at.len() {
                q += engine::belt::runs(at[&q]).unwrap();
            }
            assert_eq!(q, to);
            assert_eq!(p.corner(held_over(&p, lo), 0), lo);
        }
        let (_, p) = row(id("chest"), a, Block { pos: IVec3::new(12, 30, 6), ..a });
        assert_eq!((p.cells.len(), p.size()), (21, IVec3::new(1, 21, 1)));
        assert_eq!(row(id("conveyor"), a, a).1.cells.len(), 1);
        // a belt tunnel: its two ends
        for (to, far, way) in [(IVec3::new(5, 10, 5), 5, -IVec3::X), (IVec3::new(11, 30, 5), 8, IVec3::Y)] {
            let (lo, p) = row(id("belt tunnel"), a, Block { pos: to, ..a });
            let mut at: Vec<_> = p.cells.iter().map(|c| (engine::belt::tunnel(c.block), engine::belt::runs(c.block), Blueprint::place(lo, c).pos)).collect();
            at.sort_by_key(|c| c.0);
            assert_eq!(at, [(Some(false), Some(way), a.pos), (Some(true), Some(way), a.pos + way * far)]);
        }
    }

    #[test]
    fn books_take_blueprints_and_give_them_back() {
        let mut p = Prints::default();
        p.last = Some(some("A"));
        assert!(p.keep(Item::One(some("A"))) && p.keep(Item::Book(Book { name: "B".into(), pages: vec![] })));
        p.move_to(Sel::Item(1), Some(0));
        assert_eq!((p.lib.items.len(), p.lib.items[0].pages().len()), (1, 1));
        p.rename(Sel::Page(0, 0), "C");
        assert_eq!(p.name(Sel::Page(0, 0)), "C");
        p.move_to(Sel::Page(0, 0), None);
        assert_eq!(p.lib.items.iter().map(Item::name).collect::<Vec<_>>(), ["C", "B"]);
        p.remove(Sel::Item(0));
        assert_eq!(p.lib.items.len(), 1);
        // (places that are not there do nothing)
        p.remove(Sel::Page(7, 7));
        p.move_to(Sel::Item(9), Some(3));
        assert_eq!((p.print(Sel::Page(0, 4)), p.lib.items.len()), (None, 1));
    }

    /// A friend's blueprint comes in on top while the window is open: what is chosen, open and in hand stays the same one.
    #[test]
    fn a_friends_blueprint_moves_nothing_under_the_pointer() {
        let mut p = Prints::default();
        let book = Item::Book(Book { name: "B".into(), pages: vec![some("P")] });
        assert!(p.keep(Item::One(some("A"))) && p.keep(book));
        (p.ui.sel, p.ui.book, p.hand) = (Some(Sel::Page(0, 0)), Some(0), Some(Hand { page: Some((0, 0)), ..Hand::new(some("P"), false) }));
        assert!(p.take_shared(Item::One(some("F")), true));
        assert_eq!(p.lib.items.iter().map(Item::name).collect::<Vec<_>>(), ["F", "B", "A"]);
        assert_eq!((p.name(p.ui.sel.unwrap()), p.ui.book, p.hand.as_ref().unwrap().page), ("P".to_string(), Some(1), Some((1, 0))));
        // the list open: each row stays where it was
        (p.ui.sel, p.ui.book, p.ui.scroll) = (None, None, 0);
        let row = |p: &Prints| rows(p).into_iter().skip(p.ui.scroll).map(|r| r.1).collect::<Vec<_>>();
        let was = row(&p);
        assert!(p.take_shared(Item::One(some("G")), true) && row(&p) == was);
        p.remove(Sel::Item(0));
        // the same again is not kept twice, and a full shelf takes none
        assert!(p.take_shared(Item::One(some("F")), false) && p.lib.items.len() == 3);
        while p.lib.items.len() < SHELF {
            let n = format!("{}", p.lib.items.len());
            assert!(p.take_shared(Item::One(some(&n)), false));
        }
        assert!(!p.take_shared(Item::One(some("one more")), false) && p.lib.items.len() == SHELF);
    }

    #[test]
    fn every_kind_of_block_is_in_the_list_once() {
        let all = all_blocks("");
        assert!(all.len() > 200, "{}", all.len());
        for n in ["conveyor", "sorter", "chest", "assembler", "wooden power pole", "copper cable"] {
            assert_eq!(all.iter().filter(|m| ITEMS.name(**m) == n).count(), 1, "{n}");
            assert!(all_blocks(n).contains(&id(n)));
        }
        assert!(all.iter().all(|m| Blueprint::one(*m).sound()));
        assert!(all_blocks("no such block").is_empty());
    }

    /// The window's boxes lie in it and apart, its words in them, at every size of the screen.
    #[test]
    fn the_window_fits_every_screen() {
        for (_, _, _, lw, lh) in crate::ui_fit::ui_sizes() {
            let mut p = Prints { last: Some(some("x")), ..Default::default() };
            (0..40).for_each(|k| _ = p.keep(if k % 5 == 0 { Item::Book(Book { name: "W".repeat(32), pages: vec![some("y"); 3] }) } else { Item::One(some(&"W".repeat(32))) }));
            for (blocks, book, sel) in [(true, None, None), (false, None, Some(Sel::Last)), (false, None, Some(Sel::Item(0))), (false, None, Some(Sel::Item(1))), (false, Some(4), Some(Sel::Page(4, 1)))] {
                (p.ui.blocks, p.ui.book, p.ui.sel, p.ui.moving) = (blocks, book, sel, true);
                let l = layout(&p, lw, lh);
                let [x, y, w, h] = l.panel;
                for (k, a) in l.buttons.iter().enumerate() {
                    let r = a.0;
                    assert!(r[0] >= x && r[1] >= y && r[0] + r[2] <= x + w && r[1] + r[3] <= y + h, "{:?} {r:?} in {:?} at {lw} x {lh}", a.1, l.panel);
                    for b in &l.buttons[..k] {
                        let o = b.0;
                        assert!(r[0] >= o[0] + o[2] || o[0] >= r[0] + r[2] || r[1] >= o[1] + o[3] || o[1] >= r[1] + r[3], "{:?} on {:?} at {lw} x {lh}", a.1, b.1);
                    }
                }
                let mut out = Paint::new(lw, lh);
                draw(&p, &mut out, (0.0, 0.0), Some("W".repeat(90)), &|_| false, &|_| None, &mut |_, _, _, _, _| {});
                assert!(!out.out.is_empty());
            }
        }
    }
}
