//! The journal's book, a quest book (docs/design/journal.md, "The book"; ADR 0151, ADR 0403): a tab an
//! age, each a map of its entries as nodes (the entry's item drawn as the inventory draws it, in a gold frame on
//! the main path and a grey one off it, ADR 0408) joined by the lines of `points_at`; the chosen entry's page at
//! the right, the things it is about as slots that open the recipe window, a button for each guide. Every entry
//! is readable from the start (ADR 0302): nothing is locked; a done one is ticked (ADR 0405) and the strip under
//! the map names what to do next (ADR 0407). One entry is the goal (ADR 0410, docs/research/journal-ui.md): the
//! main path's next or a tracked one, on the HUD as a card (`card`) and where the book opens. The layout is in named rects; the drawing and the clicks read the
//! same placed parts (`Book::targets`).
use crate::app::App;
use crate::boosts::Opens;
use crate::hud;
use crate::inventory::{cap, edge, Card};
use crate::menu::Menu;
use engine::bodies::BODIES;
use engine::guides::Guides;
use engine::items::{Stack, ITEMS};
use engine::journal::{world, worlds, Entry, Trigger, JOURNAL};
use engine::recipes::RECIPES;

const MARGIN: f32 = 24.0;
const MAX_W: f32 = 1100.0;
const MAX_H: f32 = 680.0;
const PAD: f32 = 22.0;
const TITLE_H: f32 = 50.0;
const TABS_H: f32 = 36.0;
const HINT_H: f32 = 28.0;
const GAP: f32 = 20.0;
/// HUD text at a whole number of screen pixels a font pixel; titles a step larger (3 px a font px).
pub(crate) const TEXT: f32 = hud::PX;
const BIG: f32 = hud::PX * 1.5;
pub(crate) const LINE_H: f32 = hud::LINE;
/// Map cell, node frame, page slot, page head frame; an icon is whole 16 px units its frame holds.
const PITCH: f32 = 64.0;
const NODE: f32 = 44.0;
const SLOT: f32 = 40.0;
/// Seconds each of several things that do as well is shown in a recipe's slot.
const TURN_S: f32 = 1.5;
const BIG_NODE: f32 = 56.0;
const HEAD_H: f32 = 66.0;
/// The strip at the map's foot (what to do next); the page's least width (24 characters a line).
const STRIP_H: f32 = 24.0;
const PAGE_MIN: f32 = 288.0;
/// The worlds' list: its width (a moon's name and count, indented) and the height of a row.
const WORLDS_W: f32 = 184.0;
const WORLD_H: f32 = 26.0;
/// How many of the worlds' list's rows its room holds.
fn list_room(l: &Layout) -> usize {
    ((l.worlds[3] / WORLD_H).floor() as usize).max(1)
}
/// A found entry's row (`Book::found_rows`).
const FOUND_H: f32 = 26.0;
const HINT: &str = "Click: open   Drag: move   Wheel: scroll";
pub(crate) const HINT_ITEM: &str = "Click: recipes   Right click: uses";
const HINT_PONDER: &str = "Click: open this guide";
const HINT_TRACK: &str = "Click: keep this goal on the HUD";
/// How long the goal's card on the HUD shows an entry just done before it names the next goal.
pub(crate) const FRESH_S: f32 = 5.0;
/// The goal's card on the HUD: three lines of text beside a node, the main path's progress along its foot.
pub(crate) const CARD: (f32, f32) = (360.0, 76.0);
/// The most `zoom` gives.
const ZOOM: f32 = 1.5;
const GOLD: [f32; 4] = [1.0, 0.82, 0.35, 1.0];
/// The colour of an entry done: its tick and the word on its page.
pub(crate) const DONE: [f32; 4] = [0.45, 0.93, 0.52, 1.0];
/// The frame of a page's slot (a thing, no entry) and of an optional entry (`rim`).
const SLOT_INK: [f32; 4] = [0.52, 0.58, 0.66, 1.0];

/// Where the book's parts lie in UI pixels, and how much text fits in them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub panel: [f32; 4],
    /// The title row's text; the tabs' row under it (a tab an age).
    pub title: [f32; 4],
    pub tabs: [f32; 4],
    /// The worlds' list left of the field, while a world's part is shown (`with_worlds`); else no width.
    pub worlds: [f32; 4],
    /// The search field, in the title row.
    pub find: [f32; 4],
    /// Map left: nodes, strip of what's next. Page right: head (icon, title) over `body`; hint under both.
    pub map: [f32; 4],
    pub field: [f32; 4],
    pub strip: [f32; 4],
    pub page: [f32; 4],
    pub head: [f32; 4],
    pub body: [f32; 4],
    pub hint: [f32; 4],
    /// Characters a line of the page, and of its title.
    pub cols: usize,
    pub head_cols: usize,
}

/// Book's draw zoom on `lw` x `lh` at `ui`: most, up to `ZOOM`, keeping layout no smaller than a 1280 x 720 UI's and
/// text on whole screen pixels (1.5 at scale 1, 4/3 at 1.5); else 1 (2026-12-09).
pub(crate) fn zoom(lw: f32, lh: f32, ui: f32) -> f32 {
    let step = 1.0 / (hud::PX * ui);
    let first = (hud::PX * ui).floor() as u32 + 1;
    // (half a pixel's leave: a 2560 wide window at scale 1.5 is a 1706.67 wide UI, 1280 at 4/3 but for rounding)
    (first..=first * 2).map(|n| n as f32 * step).take_while(|&k| k <= ZOOM + 1e-4 && lw / k >= 1279.5 && lh / k >= 719.5).last().unwrap_or(1.0)
}

/// The book on a `lw` x `lh` UI: a window in the middle, as large as fits up to `MAX_W` x `MAX_H`.
pub(crate) fn layout(lw: f32, lh: f32) -> Layout {
    let (w, h) = ((lw - 2.0 * MARGIN).min(MAX_W), (lh - 2.0 * MARGIN).min(MAX_H));
    let (x, y) = (((lw - w) / 2.0).floor(), ((lh - h) / 2.0).floor());
    let (y0, ih) = (y + TITLE_H + TABS_H, h - TITLE_H - TABS_H - HINT_H - PAD / 2.0);
    let inner = w - 2.0 * PAD - GAP;
    let page_w = (inner * 0.36).floor().max(PAGE_MIN);
    let map = [x + PAD, y0, inner - page_w, ih];
    let page = [map[0] + map[2] + GAP, y0, page_w, ih];
    let adv = |px: f32| hud::ADV * px;
    Layout {
        panel: [x, y, w, h],
        title: [x + PAD, y + 13.0, w - 2.0 * PAD, 24.0],
        tabs: [x + PAD, y + TITLE_H, w - 2.0 * PAD, TABS_H - 8.0],
        worlds: [map[0], map[1], 0.0, ih - STRIP_H],
        find: [x + PAD + 14.0 + 8.0 * adv(BIG) + 12.0, y + 11.0, 260.0, 28.0],
        map,
        field: [map[0], map[1], map[2], ih - STRIP_H],
        strip: [map[0], map[1] + ih - STRIP_H, map[2], STRIP_H],
        page,
        head: [page[0], page[1], page[2], HEAD_H],
        body: [page[0], page[1] + HEAD_H, page[2], ih - HEAD_H],
        hint: [x + PAD, y + h - HINT_H - PAD / 2.0, w - 2.0 * PAD, HINT_H],
        cols: (page_w / adv(TEXT)).floor() as usize,
        head_cols: ((page_w - BIG_NODE - 12.0) / adv(BIG)).floor() as usize,
    }
}

impl Layout {
    /// This layout with the worlds' list beside a narrower field: a world's part of the journal shown.
    pub fn with_worlds(mut self) -> Layout {
        self.worlds[2] = WORLDS_W;
        (self.field[0], self.field[2]) = (self.map[0] + WORLDS_W, self.map[2] - WORLDS_W);
        self
    }
}

pub(crate) fn inside(b: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]
}

/// `a` lies wholly in `b`.
fn within(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[0] + a[2] <= b[0] + b[2] && a[1] + a[3] <= b[1] + b[3]
}

/// The part of `a` in `b`.
fn clip(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

/// `s` cut to `cols` characters, ".." at its end when it was longer.
pub(crate) fn fit(s: &str, cols: usize) -> String {
    if s.chars().count() <= cols {
        return s.to_string();
    }
    let t: String = s.chars().take(cols.saturating_sub(2)).collect();
    // ("Clay,.." read as a slip)
    format!("{}..", t.trim_end_matches([' ', ',', '.', ':', ';']))
}

#[test]
fn a_cut_line_ends_clean() {
    assert_eq!(fit("Clay, a pick and more", 7), "Clay..");
    assert_eq!(fit("Clay, a pick", 8), "Clay..");
    assert_eq!(fit("Clay", 4), "Clay");
}

/// Wraps text to `cols` by word, splitting long words, keeping blank lines; inventory `wrap` unchanged.
pub(crate) fn wrap(s: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(1);
    let mut out: Vec<String> = Vec::new();
    for (k, para) in s.replace("\r\n", "\n").split("\n\n").map(str::trim).filter(|p| !p.is_empty()).enumerate() {
        if k > 0 {
            out.push(String::new());
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            let mut w: Vec<char> = word.chars().collect();
            if !line.is_empty() && line.chars().count() + 1 + w.len() <= cols {
                line.push(' ');
                line.extend(&w);
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            while w.len() > cols {
                out.push(w.drain(..cols).collect());
            }
            line = w.into_iter().collect();
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}

/// An age's heading (progression.md's names).
fn age_head(age: &str) -> String {
    match age {
        "recipes" => "RECIPES".into(),
        "worlds" => "WORLDS".into(),
        "upgrades" => "UPGRADES".into(),
        w if world(w).is_some() => w.to_uppercase(),
        a => format!("THE {} AGE", a.to_uppercase()),
    }
}

/// The ages and worlds that have entries, in the journal's order: the maps `Book::tab` counts. The worlds' stand behind one tab.
pub(crate) fn ages() -> &'static [&'static str] {
    static AGES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
        let mut ages: Vec<&str> = Vec::new();
        for e in &JOURNAL.entries {
            if !ages.contains(&e.age.as_str()) {
                ages.push(&e.age);
            }
        }
        ages
    });
    &AGES
}

/// The worlds' list, planets from the sun outwards with their moons after them: each one's map and whether it is a moon.
static WORLDS: std::sync::LazyLock<Vec<(usize, bool)>> = std::sync::LazyLock::new(|| {
    let of = |b: usize| Some((ages().iter().position(|a| *a == BODIES[b].name)?, BODIES[b].parent.is_some()));
    worlds().into_iter().filter_map(of).collect()
});

/// Per entry: the entries of its age leading to it (a world's: of any part, so nothing there is next before the way to it is done), and whether its age has leads; built once for `Book::stage`.
static LEADS: std::sync::LazyLock<Vec<(Vec<usize>, bool)>> = std::sync::LazyLock::new(|| {
    let es = &JOURNAL.entries;
    let same = |k: usize| es.iter().enumerate().filter(move |(_, f)| f.age == es[k].age);
    (0..es.len()).map(|k| (es.iter().enumerate().filter(|(_, f)| (f.age == es[k].age || world(&es[k].age).is_some()) && f.points_at.contains(&k)).map(|(f, _)| f).collect(), same(k).any(|(_, f)| !f.points_at.is_empty()))).collect()
});

/// An entry's group's colour (the tint inside its node, its group's name on its page), the HUD's accent without one.
fn colour(e: &Entry) -> [f32; 4] {
    e.group.map_or(hud::CYAN, |g| {
        let c = JOURNAL.groups[g].colour;
        [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]
    })
}

/// Entry frame colour (ADR 0408): gold on its age's main path, grey if optional (2026-12-09).
fn rim(e: &Entry) -> [f32; 4] {
    if e.main {
        GOLD
    } else {
        SLOT_INK
    }
}

/// Entry's things: `known_by` (to make or find: page slots) and `noticed_by` (to look for), none twice.
fn things(e: &Entry) -> (Vec<u16>, Vec<u16>) {
    let id = |t: &Trigger| match *t {
        Trigger::Look(i) | Trigger::Have(i) => Some(i),
        Trigger::At(_) => None,
    };
    let (mut made, mut found): (Vec<u16>, Vec<u16>) = (Vec::new(), Vec::new());
    for i in e.known_by.iter().filter_map(id) {
        if !made.contains(&i) {
            made.push(i);
        }
    }
    for i in e.noticed_by.iter().filter_map(id) {
        if !made.contains(&i) && !found.contains(&i) {
            found.push(i);
        }
    }
    (made, found)
}

/// How `item` is made, for the goal's card and its page: the grid's recipe, else the furnace work. A recipe that only packs what the item splits
/// into (nine nuggets, an ingot) is not how one is come by: then the first work that melts something else.
fn way(item: u16) -> (Option<&'static engine::recipes::Recipe>, Option<&'static engine::recipes::Work>) {
    let of = |r: &engine::recipes::Recipe, i: u16| r.cells.iter().flatten().any(|c| c.contains(&i));
    let grid = RECIPES.making(item);
    let bit = |i: u16| RECIPES.making(i).is_some_and(|r| of(r, item));
    if grid.is_some_and(|r| r.cells.iter().flatten().flatten().all(|&i| bit(i))) {
        if let Some(w) = RECIPES.works.iter().find(|w| w.out.0 == item && !w.inputs().any(|i| bit(i.0))) {
            return (None, Some(w));
        }
    }
    (grid, if grid.is_some() { None } else { RECIPES.work_making(item).map(of_ore) })
}

/// The work that makes the same as `w` of the least of one thing, when `w` takes several of what lies loose: a pebble is a crumb of the ore a
/// hammer finds, and few lie about (tin's and lead's).
fn of_ore(w: &'static engine::recipes::Work) -> &'static engine::recipes::Work {
    let loose = w.input.1 > 1 && w.with.is_none() && engine::clutter::CLUTTER.iter().any(|r| r.gives.as_ref().is_some_and(|g| g.0 == ITEMS.name(w.input.0)));
    alike(w).filter(|_| loose).min_by_key(|v| v.input.1).unwrap_or(w)
}

/// The works that make the same as `w` in the same place, each of one thing alone; none for a `w` that takes two, or a mould.
pub(crate) fn alike(w: &'static engine::recipes::Work) -> impl Iterator<Item = &'static engine::recipes::Work> {
    let one = |v: &engine::recipes::Work| v.with.is_none() && v.more.is_empty() && v.mould.is_none();
    RECIPES.works.iter().filter(move |v| one(w) && one(v) && v.out.0 == w.out.0 && (v.machine, v.crucible) == (w.machine, w.crucible))
}

/// The two works in the same fire that end in what `w` makes by way of bits, which it splits back into: gravel or bog iron into nuggets, and
/// nuggets into the ingot.
pub(crate) fn by_bits(w: &'static engine::recipes::Work) -> impl Iterator<Item = (&'static engine::recipes::Work, &'static engine::recipes::Work)> {
    let one = |u: &engine::recipes::Work| u.with.is_none() && u.more.is_empty() && u.mould.is_none();
    let bit = |v: &engine::recipes::Work| RECIPES.making(v.input.0).is_some_and(|r| r.cells.iter().flatten().all(|c| c.contains(&v.out.0)));
    alike(w).filter(move |v| bit(v)).flat_map(move |v| {
        RECIPES.works.iter().filter(move |u| one(u) && u.out.0 == v.input.0 && u.input.0 != v.out.0 && (u.machine, u.crucible) == (v.machine, v.crucible)).map(move |u| (u, v))
    })
}

/// Whether the ore `raw` is what to look for with what is `held`: a flint pick finds it, and there is no tool that finds every ore.
pub(crate) fn finds_only(raw: u16, held: &dyn Fn(u16) -> u32) -> bool {
    static SEEK: std::sync::LazyLock<Vec<(u16, &'static engine::items::Tool)>> =
        std::sync::LazyLock::new(|| ITEMS.all().filter_map(|i| ITEMS.get(i)?.tool.as_ref().filter(|t| t.prospects().is_some()).map(|t| (i, t))).collect());
    let kinds = |t: &engine::items::Tool| t.seeks.iter().any(|n| engine::ore::MINERALS.kinds.iter().any(|k| k.name == *n && k.block == raw));
    let mut have = SEEK.iter().filter(|t| held(t.0) > 0).peekable();
    have.peek().is_some() && have.all(|t| kinds(t.1))
}

/// What may stand beside `w`'s input, any one of them: the partners of all works that make the same of the same input (glass's lime is
/// limestone, marble or shells), one that lies on the ground first, as the easiest to come by; none when it has no partner.
fn partners(w: &engine::recipes::Work) -> Option<(Vec<u16>, u16)> {
    let (first, n) = w.with?;
    let like = RECIPES.works.iter().filter(|v| v.out.0 == w.out.0 && v.input == w.input && v.machine == w.machine).filter_map(|v| v.with).filter(|v| v.1 == n);
    let mut any: Vec<u16> = std::iter::once(first).chain(like.map(|v| v.0)).fold(Vec::new(), |mut a, i| { if !a.contains(&i) { a.push(i) } a });
    any.sort_by_key(|&i| !engine::clutter::CLUTTER.iter().any(|r| r.gives.as_ref().is_some_and(|g| g.0 == ITEMS.name(i))));
    Some((any, n))
}

/// Making `item` takes: each thing, count and `held`: grid recipe's, else furnace input, partner, mould. Any-of cells
/// show the one held, counting all (review: oak and birch are two logs); staying tools count once; found-only: none.
pub(crate) fn needs(item: u16, held: &dyn Fn(u16) -> u32) -> Vec<(u16, u32, u32)> {
    let Some(card) = way_card(item) else { return Vec::new() };
    // (what is in the pack already does as well: four pebbles, or the gravel of a stream)
    if let Card::Work(k) = card {
        if let Some(w) = alike(&RECIPES.works[k]).find(|w| held(w.input.0) >= w.input.1 as u32) {
            return vec![(w.input.0, w.input.1 as u32, held(w.input.0))];
        }
        // (else by way of bits, of the ore that is begun on or that the pick in the pack finds: so much of it as the bits held leave short)
        if held(RECIPES.works[k].input.0) == 0 {
            let all = || by_bits(&RECIPES.works[k]);
            if let Some((u, v)) = all().find(|(u, _)| held(u.input.0) > 0).or_else(|| all().find(|(u, _)| finds_only(u.input.0, held))) {
                let short = (v.input.1 as u32).saturating_sub(held(v.input.0));
                return vec![(u.input.0, short.div_ceil(u.out.1 as u32) * u.input.1 as u32, held(u.input.0))];
            }
        }
    }
    needs_of(card, 1, held)
}

/// The recipe `way` gives, as a card of the recipe window.
pub(crate) fn way_card(item: u16) -> Option<Card> {
    let (grid, work) = way(item);
    let grid = grid.and_then(|r| RECIPES.rows.iter().position(|x| std::ptr::eq(x, r))).map(Card::Craft);
    grid.or_else(|| RECIPES.works.iter().position(|w| work.is_some_and(|x| std::ptr::eq(x, w))).map(Card::Work))
}

/// What a recipe takes in one place: any one of `any`, `n` of it a make; `once`: a tool or mould, needed but not used up.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Take {
    pub any: Vec<u16>,
    pub n: u32,
    pub once: bool,
}

/// What `makes` makes of one recipe take, alike places together.
pub(crate) fn takes_of(card: Card, makes: u32) -> Vec<Take> {
    let mut v: Vec<Take> = Vec::new();
    let mut add = |any: &[u16], n: u32, once: bool| match v.iter_mut().find(|x| x.any == any) {
        Some(x) if !once => x.n += n * makes,
        Some(_) => {}
        None => v.push(Take { any: any.to_vec(), n: if once { n } else { n * makes }, once }),
    };
    match card {
        Card::Craft(k) => {
            let r = &RECIPES.rows[k];
            for (c, kept) in r.cells.iter().zip(&r.kept) {
                if let Some(c) = c.as_ref().filter(|c| !c.is_empty()) {
                    add(c, 1, *kept);
                }
            }
        }
        Card::Work(k) => {
            let w = &RECIPES.works[k];
            let beside = partners(w);
            for (i, n) in w.inputs() {
                match &beside {
                    Some((any, k)) if w.with == Some((i, n)) => add(any, *k as u32, false),
                    _ => add(&[i], n as u32, false),
                }
            }
            if let Some(m) = w.mould {
                add(&[m], 1, true);
            }
        }
    }
    v
}

/// `needs` of `makes` makes of one recipe.
pub(crate) fn needs_of(card: Card, makes: u32, held: &dyn Fn(u16) -> u32) -> Vec<(u16, u32, u32)> {
    takes_of(card, makes).into_iter().map(|t| (t.any.iter().copied().find(|i| held(*i) > 0).unwrap_or(t.any[0]), t.n, t.any.iter().map(|i| held(*i)).sum())).collect()
}

/// "any log" for a cell that takes one of many alike, by the last word most of them share; None: few enough to name, or not alike.
fn any_of(ids: &[u16]) -> Option<String> {
    let word = |id: &u16| ITEMS.name(*id).rsplit(' ').next().unwrap_or_default();
    let kind = word(ids.first()?);
    let alike = ids.iter().filter(|id| word(id) == kind).count();
    let kind = match kind {
        // (an ore's rubble and a stained rock's do not go; stone itself does)
        "rubble" => "plain rock rubble",
        // (the trip hammer is a machine)
        "hammer" => "hand hammer",
        k => k,
    };
    (ids.len() > 3 && alike + 1 >= ids.len()).then(|| format!("any {kind}"))
}

/// What the pointer reads on a take: "bronze ingot", "log or oak log", "any knife (not used up)".
fn take_name(t: &Take) -> String {
    let name = any_of(&t.any).unwrap_or_else(|| t.any.iter().map(|id| ITEMS.name(*id)).collect::<Vec<_>>().join(" or "));
    name + if t.once { " (not used up)" } else { "" }
}

/// Short recipe from the crafting and furnace rows (stays current): what it takes, and one line on where it is made and how many come out.
/// The things are named under the pointer alone: a second list of them in words was clutter (the developer, 2026-12-26).
fn live_recipe(item: u16) -> Option<(Vec<Take>, String)> {
    let first = way_card(item)?;
    // (with what does as well in it, the one the goal's card asks for first)
    Some(joined(std::iter::once(first).chain(cards_of(item).filter(|c| *c != first)), item).swap_remove(0))
}

/// Every recipe that makes `item`, what comes out beside another thing too.
fn cards_of(item: u16) -> impl Iterator<Item = Card> {
    let grid = (0..RECIPES.rows.len()).filter(move |&k| RECIPES.rows[k].out.0 == item).map(Card::Craft);
    grid.chain((0..RECIPES.works.len()).filter(move |&k| RECIPES.works[k].outputs().any(|o| o.0 == item)).map(Card::Work))
}

/// Recipes for `item` as `live_recipe` says one. Those made in the same place, as hot and as many, that differ only in one thing are one, any
/// of those things; no more than three, unless one word names them all: the pointer names each.
fn joined(cards: impl Iterator<Item = Card>, item: u16) -> Vec<(Vec<Take>, String)> {
    let mut all: Vec<(Vec<Take>, String)> = Vec::new();
    'next: for card in cards {
        let (takes, at) = recipe_of(card, item);
        for (t, _) in all.iter_mut().filter(|(t, a)| *a == at && t.len() == takes.len()) {
            let other: Vec<usize> = (0..t.len()).filter(|&i| t[i] != takes[i]).collect();
            let [i] = other[..] else {
                if other.is_empty() {
                    continue 'next;
                }
                continue;
            };
            let mut any = t[i].any.clone();
            any.extend(takes[i].any.iter().filter(|x| !t[i].any.contains(x)));
            if t[i].n == takes[i].n && !t[i].once && !takes[i].once && (any.len() <= 3 || any_of(&any).is_some()) {
                t[i].any = any;
                continue 'next;
            }
        }
        all.push((takes, at));
    }
    all
}

/// One recipe for `item`: what it takes, and where it is made, how many come out and which tool or mould is left.
fn recipe_of(card: Card, item: u16) -> (Vec<Take>, String) {
    // (a work's own second thing, not all that do in some work like it: what comes out and how hot differ by it)
    let takes = match card {
        Card::Craft(_) => takes_of(card, 1),
        Card::Work(k) => {
            let w = &RECIPES.works[k];
            let of = |(i, n): (u16, u16)| Take { any: vec![i], n: n as u32, once: false };
            w.inputs().map(of).chain(w.mould.map(|m| Take { any: vec![m], n: 1, once: true })).collect()
        }
    };
    let (mut at, n) = match card {
        Card::Craft(k) => {
            let r = &RECIPES.rows[k];
            let at = if r.assembler { "Assembler" } else if r.bench() { "Workbench" } else { "By hand" };
            (at.to_string(), r.out.1)
        }
        Card::Work(k) => {
            let w = &RECIPES.works[k];
            let station = if let Some(id) = w.machine {
                ITEMS.name(id)
            } else if w.crucible {
                "campfire crucible"
            } else {
                // (a machine is no fire: the fuel works of Titan is cooler than a campfire and cures no rubber; one that burns before an electric
                // one, which a player may not have yet)
                let fires: Vec<_> = crate::inventory::fires().iter().map(|&f| &RECIPES.furnaces[f]).collect();
                let hot = |wire: bool| fires.iter().find(|f| f.powered == wire && f.top >= w.heat);
                hot(false).or_else(|| hot(true)).map_or("furnace", |f| ITEMS.name(f.block))
            };
            let heat = if w.heats() { format!(", {} \u{b0}C", w.heat as u32) } else { String::new() };
            (cap(station.trim_end_matches(" interface")) + &heat, w.outputs().find(|o| o.0 == item).map_or(1, |o| o.1))
        }
    };
    if n > 1 {
        at += &format!(", makes {n}");
    }
    // (else a saw beside a log looks spent)
    for t in takes.iter().filter(|t| t.once) {
        at += &format!(", {} kept", ITEMS.name(t.any[0]).rsplit(' ').next().unwrap_or_default());
    }
    (takes, at)
}

/// Whether `item` is made (in the grid or a furnace) rather than found.
fn made(item: u16) -> bool {
    RECIPES.making(item).is_some() || RECIPES.work_making(item).is_some()
}

/// Where `item` is made, for the goal card of an age: "By hand", "At a workbench", or in the coolest fire or the machine that does it. On
/// Terra a fire that burns, as the electric ones come later; on the other worlds' pages an electric one, as nothing burns there.
fn station(item: u16, age: &str) -> Option<String> {
    station_of(way_card(item)?, ["steam", "electric", "compute", "space", "Terra"].contains(&age))
}

/// "a bloomery", "an assembler"; a large machine by its name, not its interface block's.
fn a_thing(name: &str) -> String {
    let n = name.trim_end_matches(" interface");
    format!("{} {n}", if n.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" })
}

/// Where a recipe is made, in words: the coolest station that does it, one that burns with `fire`, else an electric one, where there is such a one.
pub(crate) fn station_of(card: Card, fire: bool) -> Option<String> {
    use crate::inventory::{cat_of, catalysts, Cat};
    let cat = cat_of(card);
    let at = |i: &u16| a_thing(ITEMS.name(*i));
    Some(match cat {
        Cat::Hand => "By hand".into(),
        Cat::Bench => "At a workbench".into(),
        c => {
            let all = catalysts(c);
            // (the crucible itself is no furnace: it stands in either)
            let fits = |i: &&u16| RECIPES.furnace(**i).is_none_or(|f| f.powered != fire);
            format!("In {}", at(all.iter().find(fits).or(all.first())?))
        }
    })
}

/// Journal entry for `item`: one showing it or making/finding it, else one seeking it, else its recipe page.
pub(crate) fn entry_of(item: u16) -> Option<usize> {
    let es = &JOURNAL.entries;
    es.iter()
        .position(|e| e.age != "recipes" && (e.icon == Some(item) || things(e).0.contains(&item)))
        .or_else(|| es.iter().position(|e| e.explains.contains(&item)))
        .or_else(|| es.iter().position(|e| things(e).1.contains(&item)))
        .or_else(|| es.iter().position(|e| e.icon == Some(item)))
}

/// A part of the page, one under the other.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    /// A line of the entry's text.
    Text(String),
    /// A section's heading.
    Label(&'static str),
    /// A row of things, each a slot: a click its recipes, a right click its uses.
    Items(Vec<u16>),
    /// A row of things with how many of each: what a recipe takes, or what to bring.
    Takes(Vec<Take>),
    /// A row of entries as nodes: a click goes there.
    Leads(Vec<usize>),
    /// A guide (ADR 0239) of a thing of the page: a click plays it. `title`: its name, where that is not the page's own.
    Ponder { guide: String, title: Option<String> },
    /// The button that keeps this entry on the HUD as the goal (ADR 0410).
    Track(usize),
    Gap,
}

impl Part {
    fn h(&self) -> f32 {
        match self {
            Part::Text(_) | Part::Label(_) => LINE_H,
            Part::Items(_) | Part::Takes(_) => SLOT + 6.0,
            Part::Leads(_) => NODE + 6.0,
            Part::Ponder { .. } | Part::Track(_) => 34.0,
            Part::Gap => 8.0,
        }
    }
}

/// The i-th frame of `size` in a row of the page.
pub(crate) fn cell(row: [f32; 4], i: usize, size: f32) -> [f32; 4] {
    [row[0] + i as f32 * (size + 6.0), row[1] + 3.0, size, size]
}

/// How many frames of `size` a row `w` wide holds.
fn per_row(w: f32, size: f32) -> usize {
    (((w + 6.0) / (size + 6.0)).floor() as usize).max(1)
}

/// The chosen entry's picture in the page's head.
fn head_node(l: &Layout) -> [f32; 4] {
    [l.head[0], l.head[1], BIG_NODE, BIG_NODE]
}

fn ponder_box(row: [f32; 4]) -> [f32; 4] {
    [row[0], row[1] + 3.0, row[2], 28.0]
}

/// What a click in the book lands on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    Tab(usize),
    Entry(usize),
    Item(u16),
    /// A guide, by its name.
    Ponder(String),
    /// The page's button that tracks its entry.
    Track(usize),
    /// An upgrade's button: its next step.
    Boost(engine::boosts::Kind),
}

/// Entry state (ADR 0410): done, next (nothing leads to it left), later, or open on a no-lead tab (recipes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stage {
    Done,
    Next,
    Later,
    Open,
}

/// Line `a` to `b`, 2 px rects: straight in a column; else out a's side, along the gap by b, into b's side.
pub(crate) fn wire(a: [f32; 4], b: [f32; 4]) -> Vec<[f32; 4]> {
    let h = |x0: f32, x1: f32, y: f32| [x0.min(x1), y, (x1 - x0).abs(), 2.0];
    let v = |x: f32, y0: f32, y1: f32| [x, y0.min(y1), 2.0, (y1 - y0).abs() + 2.0];
    if a[0] == b[0] {
        let (up, low) = if a[1] < b[1] { (a, b) } else { (b, a) };
        return vec![[a[0] + NODE / 2.0 - 1.0, up[1] + NODE, 2.0, low[1] - up[1] - NODE]];
    }
    let (ay, by) = (a[1] + NODE / 2.0 - 1.0, b[1] + NODE / 2.0 - 1.0);
    let gap = (PITCH - NODE) / 2.0;
    if b[0] > a[0] {
        let ex = b[0] - gap - 1.0;
        vec![h(a[0] + NODE, ex + 2.0, ay), v(ex, ay, by), h(ex, b[0], by)]
    } else {
        let ex = b[0] + NODE + gap - 1.0;
        vec![h(ex, a[0], ay), v(ex, ay, by), h(b[0] + NODE, ex + 2.0, by)]
    }
}

/// The book's own state (not saved).
#[derive(Default)]
pub(crate) struct Book {
    pub sel: Option<usize>,
    /// Which of several things that do as well a recipe's slot shows now, counting up: seen, named and opened are one.
    pub turn_now: std::cell::Cell<usize>,
    /// The tab shown, by its index in `ages`.
    pub tab: usize,
    /// Map pan and page scroll in px, via `Book::pans` and `Book::placed`, held to what overruns the room.
    pub pan: (f32, f32),
    pub page_scroll: f32,
    /// The worlds' list's first row, once the wheel or a click in it held it; None: it shows the world open.
    list: Option<usize>,
    /// What is typed in the search: with any, the map's place lists the entries of every age it finds.
    pub find: String,
    /// The first found row shown.
    pub found_from: usize,
    /// Where the pointer was while the map is dragged.
    pub drag: Option<(f32, f32)>,
    /// The entries done, by index (the ticks, ADR 0405): what the server said (`take`).
    pub done: std::collections::HashSet<usize>,
    /// The entry the ape tracks as its goal (the page's button), instead of the main path's next.
    /// shortcut: not saved, a restart goes back to the main path's next; keep it with the settings when that is missed.
    pub pin: Option<usize>,
    /// The entry done last in play and when: the goal's card shows it for `FRESH_S`.
    pub fresh: Option<(usize, std::time::Instant)>,
    /// The server's first word since the join came (`news`): the ticks a save brings.
    pub joined: bool,
    /// The entry done in play that ended an age, and when: the age-over pop-up shows for `OVER_S` ([draft]).
    pub over: Option<(usize, std::time::Instant)>,
    /// The upgrades the player made for itself, as last told; None: not yet (what counts now is `App::own`).
    pub boosts: Option<engine::boosts::Boosts>,
    /// The first row of upgrades shown, where they are more than the tab's room (`boosts`).
    pub boosts_from: usize,
    /// The steps the journal's key has opened the upgrades for, each its kind and how many of it were made (`opens`).
    pub told: Vec<(engine::boosts::Kind, u8)>,
    /// The book was opened on the upgrades by that, not by a click.
    pub jumped: bool,
}

impl Book {
    /// The entries of the tab shown, in the journal's order.
    pub fn shown(&self) -> impl Iterator<Item = usize> {
        let age = ages().get(self.tab).copied().unwrap_or("");
        (0..JOURNAL.entries.len()).filter(move |&k| JOURNAL.entries[k].age == age)
    }

    /// Applies `ToClient::Journal`: ticks known entries, returns newly done ones. A tracked place is untracked; a tracked thing only once the
    /// player holds it (`holds`): a friend's making it ticks the page too, and who wants one still does.
    pub fn take(&mut self, v: &[(String, engine::journal::State)]) -> Vec<usize> {
        // (an entry open again: a playtest's /start of an earlier age)
        for k in v.iter().filter(|(_, s)| *s != engine::journal::State::Known).filter_map(|(n, _)| JOURNAL.index(n)) {
            self.done.remove(&k);
        }
        let known = v.iter().filter(|(_, s)| *s == engine::journal::State::Known).filter_map(|(n, _)| JOURNAL.index(n));
        let new: Vec<usize> = known.filter(|k| self.done.insert(*k)).collect();
        if self.pin.is_some_and(|k| self.done.contains(&k) && JOURNAL.entries[k].place().is_some()) {
            self.pin = None;
        }
        new
    }

    /// The player holds `items`: a tracked entry about one of them is tracked no longer.
    pub fn holds(&mut self, items: impl Iterator<Item = u16>) {
        let Some(k) = self.pin else { return };
        let mut had = JOURNAL.fresh();
        items.for_each(|i| JOURNAL.had(&mut had, i));
        if had[k] == engine::journal::State::Known {
            self.pin = None;
        }
    }

    /// Of entries done at once, the one the card shows: the one that leads to the goal, else the last of the main path, else the last (a
    /// playtest's /start ticks whole ages); recipes are none.
    pub fn latest(&self, new: &[usize]) -> Option<usize> {
        let (es, goal) = (&JOURNAL.entries, self.goal());
        let told = || new.iter().copied().filter(|&k| es[k].age != "recipes");
        told().filter(|&k| goal.is_some_and(|g| es[k].points_at.contains(&g))).last().or_else(|| told().filter(|&k| es[k].main).last()).or_else(|| told().last())
    }

    /// `take` (play): join's first message is no news; else new done entries; an age ender starts the [draft] pop-up.
    pub fn news(&mut self, v: &[(String, engine::journal::State)]) -> Vec<usize> {
        let new = self.take(v);
        if !std::mem::replace(&mut self.joined, true) {
            return Vec::new();
        }
        // (the last of them: a /start past several ages says the one that begins)
        if let Some(&k) = new.iter().rfind(|&&k| JOURNAL.entries[k].age_over.is_some()) {
            self.over = Some((k, std::time::Instant::now()));
        }
        new
    }

    /// How entry k stands (`Stage`): by what leads to it on its own age's map.
    pub fn stage(&self, k: usize) -> Stage {
        let (from, leads) = &LEADS[k];
        if self.done.contains(&k) {
            Stage::Done
        } else if !leads {
            Stage::Open
        } else if from.iter().all(|f| self.done.contains(f)) {
            Stage::Next
        } else {
            Stage::Later
        }
    }

    /// The goal (ADR 0410): the tracked entry, else the main path's first entry to do next (a loop or
    /// main entry behind an optional one: its first undone, review); none once main is done.
    pub fn goal(&self) -> Option<usize> {
        let main = |want: Option<Stage>| (0..JOURNAL.entries.len()).find(|&k| JOURNAL.entries[k].main && !self.done.contains(&k) && want.is_none_or(|s| self.stage(k) == s));
        self.pin.or_else(|| main(Some(Stage::Next))).or_else(|| main(None))
    }

    /// The page's button: entry k tracked, or no longer when it was.
    pub fn track(&mut self, k: usize) {
        self.pin = if self.pin == Some(k) { None } else { Some(k) };
    }

    /// The main path's entries done, and how many it has.
    pub fn main_done(&self) -> (usize, usize) {
        let main = |k: &usize| JOURNAL.entries[*k].main;
        (self.done.iter().filter(|k| main(k)).count(), (0..JOURNAL.entries.len()).filter(main).count())
    }

    /// Goal card's words on the HUD: the entry, heading, title, a line. For `FRESH_S` after play finishes an entry, it
    /// shows that entry done and what's next; else the goal and what to get; none without a goal.
    pub fn card(&self) -> Option<(usize, &'static str, String, String)> {
        let es = &JOURNAL.entries;
        let goal = self.goal();
        if let Some((k, _)) = self.fresh.filter(|f| f.1.elapsed().as_secs_f32() < FRESH_S) {
            return Some((k, "DONE", es[k].title.clone(), goal.map_or("The main path is done".into(), |g| format!("Next: {}", es[g].title))));
        }
        let g = goal?;
        let track = if self.pin == Some(g) { "TRACKED" } else { "GOAL" };
        if let Some(p) = es[g].place() {
            // (a title that is the goal itself is not said twice)
            let line = match p.goal() {
                l if l != es[g].title => l,
                _ if es[g].bring.is_empty() => String::new(),
                _ => "Take with you:".into(),
            };
            return Some((g, track, es[g].title.clone(), line));
        }
        let get = things(&es[g]).0;
        // (a large machine by its name, not its interface block's)
        let names: Vec<&str> = get.iter().map(|i| ITEMS.name(*i).trim_end_matches(" interface")).collect();
        let verb = if get.first().is_some_and(|i| made(*i)) { "Make" } else { "Find" };
        // (of things to make the first alone, whose parts the card counts; of things to find, whichever turns up,
        // as many as the line holds)
        let mut line = format!("{verb}: {}", names.first().unwrap_or(&""));
        for n in names.iter().skip(1).filter(|_| verb == "Find") {
            if line.chars().count() + 4 + n.chars().count() > card_cols() {
                break;
            }
            line = format!("{line} or {n}");
        }
        Some((g, track, es[g].title.clone(), line))
    }

    /// Strip under the map (ADR 0407; 2026-12-09): the shown tab's entries to do next, in journal order: not done, with
    /// all leading to them done; none on a no-lead tab (recipes).
    pub fn next(&self) -> Vec<usize> {
        let mut next: Vec<usize> = self.shown().filter(|&k| self.stage(k) == Stage::Next).collect();
        // the main path's before the optional ones (ADR 0408), each in the journal's order
        next.sort_by_key(|&k| !JOURNAL.entries[k].main);
        next
    }

    /// A tab's words: its age's heading and how many of its entries are done.
    pub fn tab_label(&self, tab: usize) -> String {
        self.tab_words(tab, 0)
    }

    /// Tab words by length: 0 heading and count, 1 name and count, 2 name only (the bar says how far), 3 the longest names cut short.
    fn tab_words(&self, tab: usize, short: usize) -> String {
        let ((n, of), age) = (self.tab_count(tab), ages().get(tab).copied().unwrap_or("upgrades"));
        let age = if world(age).is_some() { "worlds" } else { age };
        match short {
            0 => format!("{}  {n}/{of}", age_head(age)),
            1 => format!("{}  {n}/{of}", age.to_uppercase()),
            2 => age.to_uppercase(),
            _ => match age {
                "electric" => "ELEC".into(),
                "compute" => "COMP".into(),
                a => a.to_uppercase(),
            },
        }
    }

    /// The tab of the upgrades ([draft], `boosts`), after the ages'.
    pub fn upgrades() -> usize {
        ages().len()
    }

    /// Whether the upgrades are shown: a search shows what it finds in their place.
    pub fn on_upgrades(&self) -> bool {
        self.tab == Book::upgrades() && self.find.trim().is_empty()
    }

    /// Whether the map shown is a world's part.
    pub fn on_world(&self) -> bool {
        ages().get(self.tab).is_some_and(|a| world(a).is_some())
    }

    /// The tabs in their row: an age each, and one for all worlds (where the first stands), which opens the world shown, else the
    /// goal's, else the first in the journal; the upgrades' last.
    fn row(&self) -> Vec<usize> {
        let ages = ages();
        let is = |k: &usize| world(ages[*k]).is_some();
        let goal = self.goal().and_then(|g| ages.iter().position(|a| *a == JOURNAL.entries[g].age)).filter(is);
        let open = Some(self.tab).filter(|_| self.on_world()).or(goal);
        let first = (0..ages.len()).find(is);
        (0..ages.len()).filter(|k| !is(k) || Some(*k) == first).map(|k| if is(&k) { open.unwrap_or(k) } else { k }).chain([Book::upgrades()]).collect()
    }

    /// The worlds' list's first row shown: where the wheel or a click left it, else round the world open.
    fn list_from(&self, l: &Layout) -> usize {
        let at = WORLDS.iter().position(|w| w.0 == self.tab).unwrap_or(0);
        self.list.unwrap_or(at.saturating_sub(list_room(l) / 2)).min(WORLDS.len().saturating_sub(list_room(l)))
    }

    /// The worlds' list, the planets from the sun outwards with their moons under them: each row's rect, map and whether it is a moon.
    /// Where it is longer than its room the wheel moves it (`list`).
    pub fn world_rows(&self, l: &Layout) -> Vec<([f32; 4], usize, bool)> {
        if l.worlds[2] <= 0.0 {
            return Vec::new();
        }
        let from = self.list_from(l);
        WORLDS.iter().skip(from).take(list_room(l)).enumerate()
            .map(|(n, &(k, moon))| ([l.worlds[0], l.worlds[1] + n as f32 * WORLD_H, l.worlds[2] - 6.0, WORLD_H - 2.0], k, moon)).collect()
    }

    /// The tabs' words: the longest form in which all of them fit the tabs' row.
    pub fn tab_labels(&self, l: &Layout) -> Vec<String> {
        let words = |short| self.row().into_iter().map(|k| self.tab_words(k, short)).collect::<Vec<_>>();
        let fits = |v: &Vec<String>| v.iter().map(|s| s.chars().count() as f32 * hud::ADV * TEXT + 30.0).sum::<f32>() <= l.tabs[2];
        // (round each word at least `tabs`' four, and six between two)
        let least = |v: &Vec<String>| v.iter().map(|s| s.chars().count() as f32 * hud::ADV * TEXT + 10.0).sum::<f32>() <= l.tabs[2];
        (0..2).map(words).find(fits).unwrap_or_else(|| words(if least(&words(2)) { 2 } else { 3 }))
    }

    /// A tab's entries done, and how many it has; the worlds' tab counts them all.
    pub fn tab_count(&self, tab: usize) -> (usize, usize) {
        if tab == Book::upgrades() {
            return self.boosts.unwrap_or_default().count();
        }
        let age = ages().get(tab).copied().unwrap_or("");
        let on = world(age).is_some();
        let of = |k: &usize| if on { world(&JOURNAL.entries[*k].age).is_some() } else { JOURNAL.entries[*k].age == age };
        (self.done.iter().filter(|k| of(k)).count(), (0..JOURNAL.entries.len()).filter(of).count())
    }

    /// The tabs: an age each, its words' width and what is left of the row round them (24 at most, for the small window 14 or so).
    pub fn tabs(&self, l: &Layout) -> Vec<([f32; 4], usize)> {
        let mut x = l.tabs[0];
        let labels = self.tab_labels(l);
        let words: f32 = labels.iter().map(|s| s.chars().count() as f32 * hud::ADV * TEXT).sum();
        let round = ((l.tabs[2] - words) / labels.len().max(1) as f32 - 6.0).floor().clamp(4.0, 24.0);
        labels
            .iter()
            .zip(self.row())
            .map(|(s, k)| {
                let w = s.chars().count() as f32 * hud::ADV * TEXT + round;
                x += w + 6.0;
                ([x - w - 6.0, l.tabs[1], w, l.tabs[3]], k)
            })
            .collect()
    }

    /// A world's entries done, and how many it has.
    fn world_count(&self, tab: usize) -> (usize, usize) {
        let age = ages().get(tab).copied().unwrap_or("");
        let of = |k: &usize| JOURNAL.entries[*k].age == age;
        (self.done.iter().filter(|k| of(k)).count(), (0..JOURNAL.entries.len()).filter(of).count())
    }

    /// The shown map's size: its columns and rows of `PITCH`.
    fn extent(&self) -> (f32, f32) {
        let most = |axis: usize| self.shown().map(|k| JOURNAL.entries[k].at[axis] + 1).max().unwrap_or(0) as f32 * PITCH;
        (most(0), most(1))
    }

    /// The map's move as shown: held to what runs over the field (none where the map fits).
    pub fn pans(&self, l: &Layout) -> (f32, f32) {
        let (w, h) = self.extent();
        (self.pan.0.clamp(0.0, (w - l.field[2]).max(0.0)), self.pan.1.clamp(0.0, (h - l.field[3]).max(0.0)))
    }

    /// Cell (0, 0)'s start: centred on each axis the map fits, else moved by the pan on the axis it overruns.
    fn origin(&self, l: &Layout) -> (f32, f32) {
        let (size, pan) = (self.extent(), self.pans(l));
        let o = |from: f32, room: f32, size: f32, pan: f32| (from + if size <= room { (room - size) / 2.0 } else { -pan }).floor();
        (o(l.field[0], l.field[2], size.0, pan.0), o(l.field[1], l.field[3], size.1, pan.1))
    }

    /// Every node of the tab shown: its frame (in the field or not) and its entry.
    pub fn nodes(&self, l: &Layout) -> Vec<([f32; 4], usize)> {
        let (ox, oy) = self.origin(l);
        let inset = (PITCH - NODE) / 2.0;
        self.shown()
            .map(|k| {
                let at = JOURNAL.entries[k].at;
                ([ox + at[0] as f32 * PITCH + inset, oy + at[1] as f32 * PITCH + inset, NODE, NODE], k)
            })
            .collect()
    }

    /// Chosen entry's page, parts stacked: its text; the things to make, find or look for; a guide of any; the entries
    /// it leads to and comes from. None chosen: a line saying what to do.
    pub fn parts(&self, l: &Layout, guides: &Guides) -> Vec<Part> {
        // (a column short of the page: its scroll bar stands on the last one)
        let text = |s: &str| wrap(s, l.cols.saturating_sub(1).max(1)).into_iter().map(Part::Text);
        let Some((k, e)) = self.sel.and_then(|k| Some((k, JOURNAL.entries.get(k)?))) else {
            return text("Choose an entry on the map.").collect();
        };
        let (made, found) = things(e);
        let takes = |items: &[Take]| items.chunks(per_row(l.body[2], SLOT)).map(|c| Part::Takes(c.to_vec())).collect::<Vec<_>>();
        let slots = |items: &[u16]| items.chunks(per_row(l.body[2], SLOT)).map(|c| Part::Items(c.to_vec())).collect::<Vec<_>>();
        // the goal first (ADR 0410): what ticks the entry, any one of them, and the button that tracks it
        let goal = e.age != "recipes" && !made.is_empty();
        // (the page's head shows the thing already where the entry is the thing itself)
        let named = |s: &str| {
            let plain = |s: &str| s.to_lowercase().trim_start_matches("the ").trim_end_matches(" interface").to_string();
            plain(s) == plain(&e.title) || e.age == "recipes" && e.icon.is_some_and(|i| plain(s) == plain(ITEMS.name(i)))
        };
        let is_it = |i: u16| e.icon == Some(i) && named(ITEMS.name(i));
        let page_of_one = e.age == "recipes";
        let headed = page_of_one || matches!(made[..], [i] if is_it(i));
        let mut v: Vec<Part> = Vec::new();
        if goal {
            if !headed {
                v.push(Part::Label(if made.len() > 1 { "GOAL: GET ONE OF THESE" } else { "GOAL: GET THIS" }));
                v.extend(slots(&made));
            }
            // (one a friend did, tracked still, can be let go)
            if !self.done.contains(&k) || self.pin == Some(k) {
                v.push(Part::Track(k));
            }
            if !v.is_empty() {
                v.push(Part::Gap);
            }
        }
        // a place to go (`at:`) is a goal of words; what to have along is a row of things, each with how many
        if let Some(p) = e.place() {
            // (unless the title says it)
            if !p.goal().eq_ignore_ascii_case(&e.title) {
                v.push(Part::Label("GOAL: GO THERE"));
                v.extend(text(&p.goal()));
            }
            if !self.done.contains(&k) {
                v.push(Part::Track(k));
            }
            if !v.is_empty() {
                v.push(Part::Gap);
            }
        }
        if !e.bring.is_empty() {
            v.push(Part::Label("BRING"));
            v.extend(takes(&e.bring.iter().map(|&(i, n)| Take { any: vec![i], n: n as u32, once: false }).collect::<Vec<_>>()));
            v.push(Part::Gap);
        }
        // (a recipe's own page is every way to make the thing; its words, the same again, are for the search)
        let recipes = if page_of_one { made.iter().flat_map(|&i| joined(cards_of(i), i).into_iter().map(move |w| (i, w))).collect() } else {
            v.extend(text(&e.text));
            made.iter().find_map(|&i| Some((i, live_recipe(i)?))).into_iter().collect::<Vec<_>>()
        };
        for (n, (of, (items, at))) in recipes.into_iter().enumerate() {
            if !v.is_empty() {
                v.push(Part::Gap);
            }
            if n == 0 && !page_of_one {
                v.push(Part::Label("RECIPE"));
            }
            v.extend(takes(&items));
            // (of a page's several things, or one that is not in its head: which this makes)
            let which = if page_of_one || e.icon == Some(of) && made.len() == 1 { String::new() } else { format!(": {}", ITEMS.name(of)) };
            v.extend(text(&(at + &which)));
        }
        for (label, items) in [("THE ITEM", &made), ("LOOK FOR", &found)] {
            if !items.is_empty() && !((goal || headed) && label == "THE ITEM") {
                v.extend([Part::Gap, Part::Label(label)]);
                v.extend(slots(items));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for g in e.icon.iter().chain(&made).chain(&found).filter_map(|i| guides.of(ITEMS.name(*i))) {
            if !seen.contains(&g.name.as_str()) {
                if seen.is_empty() {
                    v.push(Part::Gap);
                }
                seen.push(&g.name);
                v.push(Part::Ponder { guide: g.name.clone(), title: (!named(&g.title)).then(|| g.title.clone()) });
            }
        }
        let from: Vec<usize> = (0..JOURNAL.entries.len()).filter(|&o| JOURNAL.entries[o].points_at.contains(&k)).collect();
        for (label, list) in [("LEADS TO", &e.points_at), ("COMES FROM", &from)] {
            if !list.is_empty() {
                v.extend([Part::Gap, Part::Label(label)]);
                v.extend(list.chunks(per_row(l.body[2], NODE)).map(|c| Part::Leads(c.to_vec())));
            }
        }
        v
    }

    /// Page parts wholly in the room, each with rect; total height and scroll (held to what overruns).
    pub fn placed(&self, l: &Layout, guides: &Guides) -> (Vec<([f32; 4], Part)>, f32, f32) {
        let parts = self.parts(l, guides);
        let total: f32 = parts.iter().map(Part::h).sum();
        let scroll = self.page_scroll.clamp(0.0, (total - l.body[3]).max(0.0));
        let mut y = l.body[1] - scroll;
        let mut out = Vec::new();
        for part in parts {
            let h = part.h();
            if y >= l.body[1] && y + h <= l.body[1] + l.body[3] {
                out.push(([l.body[0], y, l.body[2], h], part));
            }
            y += h;
        }
        (out, total, scroll)
    }

    /// The entries the search finds: those whose title has it, then those whose icon's name or text does.
    pub fn found(&self) -> Vec<usize> {
        let find = self.find.trim().to_lowercase();
        if find.is_empty() {
            return Vec::new();
        }
        let has = |s: &str| s.to_lowercase().contains(&find);
        let by = |k: &usize| {
            let e = &JOURNAL.entries[*k];
            if has(&e.title) { 0 } else if e.icon.is_some_and(|i| has(engine::items::ITEMS.name(i))) { 1 } else if has(&e.text) { 2 } else { 3 }
        };
        let mut v: Vec<usize> = (0..JOURNAL.entries.len()).filter(|k| by(k) < 3).collect();
        v.sort_by_key(by);
        v
    }

    /// The found entries' rows in the map's place, as many as fit.
    fn found_rows(&self, l: &Layout) -> Vec<([f32; 4], usize)> {
        let most = (l.field[3] / FOUND_H).floor() as usize;
        self.found().into_iter().skip(self.found_from).take(most).enumerate().map(|(i, k)| ([l.field[0] + 4.0, l.field[1] + i as f32 * FOUND_H, l.field[2] - 8.0, FOUND_H], k)).collect()
    }

    /// Everything clickable with its rect: tabs, field nodes, page slots, leads and guides in view.
    pub fn targets(&self, l: &Layout, guides: &Guides) -> Vec<([f32; 4], Target)> {
        let mut v: Vec<_> = self.tabs(l).into_iter().map(|(r, k)| (r, Target::Tab(k))).collect();
        if self.on_upgrades() {
            v.extend(crate::boosts::targets(self, l));
            return v;
        }
        v.extend(self.world_rows(l).into_iter().map(|(r, k, _)| (r, Target::Tab(k))));
        if self.find.trim().is_empty() {
            v.extend(self.nodes(l).into_iter().filter(|n| within(n.0, l.field)).map(|(r, k)| (r, Target::Entry(k))));
        } else {
            v.extend(self.found_rows(l).into_iter().map(|(r, k)| (r, Target::Entry(k))));
        }
        // (the thing in the page's head, as any slot)
        if let Some(i) = self.sel.and_then(|k| JOURNAL.entries.get(k)?.icon) {
            v.push((head_node(l), Target::Item(i)));
        }
        for (r, part) in self.placed(l, guides).0 {
            match part {
                Part::Items(items) => v.extend(items.iter().enumerate().map(|(i, &it)| (cell(r, i, SLOT), Target::Item(it)))),
                Part::Takes(takes) => v.extend(takes.iter().enumerate().map(|(i, t)| (cell(r, i, SLOT), Target::Item(t.any[self.turn_now.get() % t.any.len()])))),
                Part::Leads(ks) => v.extend(ks.iter().enumerate().map(|(i, &k)| (cell(r, i, NODE), Target::Entry(k)))),
                Part::Ponder { guide, .. } => v.push((ponder_box(r), Target::Ponder(guide))),
                Part::Track(k) => v.push((ponder_box(r), Target::Track(k))),
                _ => {}
            }
        }
        v
    }

    pub fn hit(&self, l: &Layout, guides: &Guides, at: (f32, f32)) -> Option<Target> {
        self.targets(l, guides).into_iter().find(|t| inside(t.0, at)).map(|t| t.1)
    }

    /// Tab `t` shown, its map from its start.
    pub fn turn(&mut self, t: usize) {
        if t != self.tab {
            (self.tab, self.pan, self.list) = (t, (0.0, 0.0), None);
        }
    }

    /// Chooses entry k: its page from the top, on its age's tab.
    pub fn select(&mut self, k: usize) {
        self.turn(ages().iter().position(|a| *a == JOURNAL.entries[k].age).unwrap_or(0));
        self.sel = Some(k);
        self.page_scroll = 0.0;
    }

    /// Chooses entry k, centring its node if off-field (lead followed, inventory key, script).
    pub fn go(&mut self, l: &Layout, k: usize) {
        self.select(k);
        if !self.nodes(l).iter().any(|n| n.1 == k && within(n.0, l.field)) {
            let at = JOURNAL.entries[k].at;
            self.pan = ((at[0] as f32 + 0.5) * PITCH - l.field[2] / 2.0, (at[1] as f32 + 0.5) * PITCH - l.field[3] / 2.0);
            self.pan = self.pans(l);
        }
    }

    /// Wheel `d` rows: map if `at` is over it (cell a row), else page (line a row), only as far as it overruns.
    pub fn scroll(&mut self, l: &Layout, guides: &Guides, at: (f32, f32), d: i32) {
        if self.on_upgrades() {
            self.boosts_from = crate::boosts::rows(l, self.boosts_from.saturating_add_signed(d as isize)).0;
        } else if inside(l.worlds, at) {
            self.list = Some(self.list_from(l).saturating_add_signed(3 * d as isize));
            self.list = Some(self.list_from(l));
        } else if inside(l.map, at) && !self.find.trim().is_empty() {
            let most = self.found().len().saturating_sub((l.field[3] / FOUND_H).floor() as usize);
            self.found_from = (self.found_from as i32 + d).clamp(0, most as i32) as usize;
        } else if inside(l.map, at) {
            self.pan = self.pans(l);
            self.pan.1 += d as f32 * PITCH;
            self.pan = self.pans(l);
        } else {
            let (_, total, scroll) = self.placed(l, guides);
            self.page_scroll = (scroll + d as f32 * LINE_H).clamp(0.0, (total - l.body[3]).max(0.0));
        }
    }

    /// The pointer moved to `p` with the map held: the map follows it, as far as it runs over.
    pub fn drag_to(&mut self, l: &Layout, p: (f32, f32)) {
        if let Some(from) = self.drag {
            let pan = self.pans(l);
            self.pan = (pan.0 - (p.0 - from.0), pan.1 - (p.1 - from.1));
            self.pan = self.pans(l);
            self.drag = Some(p);
        }
    }
}

impl App {
    /// Book key: opens or closes it; over an item in the inventory or recipe window, opens that item's entry.
    pub(crate) fn toggle_book(&mut self) {
        match self.menu {
            Some(Menu::Book) => self.set_menu(None),
            Some(Menu::Inventory) if self.lifted.is_none() && !self.search_on => {
                if let Some(k) = self.hovered_item().and_then(entry_of) {
                    self.set_menu(Some(Menu::Book));
                    self.book.drag = None;
                    self.book_go(k);
                }
            }
            None if self.home() != Menu::Title && self.dead.is_none() => {
                self.book.drag = None;
                self.set_menu(Some(Menu::Book));
                let held = (self.goal_shown() && self.may_boost()).then_some(&self.inv[..]);
                match self.book.opens(held) {
                    Opens::Upgrades => {
                        self.book.find.clear();
                        self.book.turn(Book::upgrades());
                    }
                    Opens::Entry(k) => self.book_go(k),
                    Opens::Left => {}
                }
            }
            _ => {}
        }
    }

    /// The book's layout: of the UI made `zoom` times smaller, which it is then drawn that much larger over.
    pub(crate) fn book_layout(&self) -> Layout {
        let ((lw, lh), k) = (self.ui_size(), self.book_zoom());
        let l = layout(lw / k, lh / k);
        if self.book.on_world() { l.with_worlds() } else { l }
    }

    /// `zoom` of the UI as it is now.
    fn book_zoom(&self) -> f32 {
        let (lw, lh) = self.ui_size();
        zoom(lw, lh, self.ui())
    }

    /// A point of the UI in the book's layout (`book_layout`).
    fn book_point(&self, p: (f32, f32)) -> (f32, f32) {
        let k = self.book_zoom();
        (p.0 / k, p.1 / k)
    }

    /// Entry k chosen and in view (`entry:<name>` of a script, the inventory's key).
    pub(crate) fn book_go(&mut self, k: usize) {
        // (its tab first: a world's part has a narrower field)
        self.book.select(k);
        let l = self.book_layout();
        self.book.go(&l, k);
    }

    /// Click (`right` for right button): tab, entry, recipes (right: uses), guide; bare map grabs.
    pub(crate) fn book_click(&mut self, right: bool) {
        let (l, at) = (self.book_layout(), self.book_point(self.pointer));
        self.search_on = inside(l.find, at);
        let thing = if self.book.on_upgrades() { self.boost_thing(&l, at).map(Target::Item) } else { None };
        match thing.or_else(|| self.book.hit(&l, &self.guide.guides, at)) {
            Some(Target::Tab(t)) => {
                // a click in the worlds' list leaves its rows where they are
                let list = inside(l.worlds, at).then(|| self.book.list_from(&l));
                self.book.find.clear();
                self.book.turn(t);
                self.book.list = list;
            }
            Some(Target::Entry(k)) => {
                self.book.find.clear();
                self.book_go(k);
            }
            Some(Target::Item(i)) => {
                self.lifted = None;
                self.set_menu(Some(Menu::Inventory));
                self.recipe_view.show(i, right);
                self.recipe_view.lent = true;
            }
            Some(Target::Ponder(g)) => self.guide_open(&g),
            Some(Target::Track(k)) => self.book.track(k),
            Some(Target::Boost(k)) => self.boost_press(k),
            None if self.book.on_upgrades() => {}
            None if !right && inside(l.map, at) && !inside(l.worlds, at) && self.book.find.is_empty() => self.book.drag = Some(at),
            None => {}
        }
    }

    pub(crate) fn book_move(&mut self, p: (f32, f32)) {
        if self.book.drag.is_some() {
            let l = self.book_layout();
            self.book.drag_to(&l, self.book_point(p));
        }
    }

    pub(crate) fn book_scroll(&mut self, d: i32) {
        let l = self.book_layout();
        self.book.scroll(&l, &self.guide.guides, self.book_point(self.pointer), d);
    }

    pub(crate) fn book_draw(&self, p: &mut hud::Paint, season: (f64, f64)) {
        // drawn on a UI `zoom` times smaller: its rects are in clip space, so they come out that much larger on `p`
        let k = self.book_zoom();
        let mut q = hud::Paint::new(p.w / k, p.h / k);
        self.book.turn_now.set((self.start.elapsed().as_secs_f32() / TURN_S) as usize);
        draw(&self.book, &self.book_layout(), &mut q, &self.guide.guides, self.book_point(self.pointer), self.start.elapsed().as_secs_f32(), &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season));
        if self.book.on_upgrades() {
            self.boosts_draw(&mut q, &self.book_layout(), self.book_point(self.pointer), season);
        }
        crate::inventory::search_field(&mut q, self.book_layout().find, &self.book.find, self.search_marks(&self.book.find));
        p.out.append(&mut q.out);
    }

    /// Goal card (ADR 0410) and the pinned recipes under it: survival only, unless off; under them what the ghosts near take and the player's own notes; age-over pop-up mid-screen in any mode ([draft]).
    pub(crate) fn goal_draw(&self, p: &mut hud::Paint, season: (f64, f64)) {
        let over = age_over(&self.book, p);
        let mut foot = 124.0;
        if self.goal_shown() {
            let held = |i: u16| self.inv.iter().flatten().filter(|s| s.item == i).map(|s| s.n as u32).sum();
            foot = card(&self.book, p, &self.journal_key().unwrap_or_default(), &held, &mut |p, item, x, y, size| self.look_of(p, Stack::new(item, 1), x, y, size, season)).map_or(foot, |r| r[1] + r[3] + 8.0);
            foot = self.boost_strip(p, foot);
        }
        let foot = self.pins_draw(p, foot, season);
        // (the pop-up reaches under them on a narrow window)
        if !over {
            let foot = self.unbuilt_draw(p, foot, season);
            self.notes_draw(p, foot);
        }
    }

    /// Whether the goal's card stands on the screen, and with it what is under it.
    fn goal_shown(&self) -> bool {
        !self.side_taken && self.spawned && self.dead.is_none() && !self.creative && !self.spectator && self.settings.on(crate::settings::S::Goal)
    }

    /// The journal's key as its label.
    pub(crate) fn journal_key(&self) -> Option<String> {
        crate::settings::ACTS.iter().position(|d| d.key == "journal").and_then(|k| self.settings.binds[k].iter().flatten().next().map(|b| b.label()))
    }

    /// The inventory's tooltip line for an item the journal has an entry about.
    pub(crate) fn book_tip(&self, item: u16) -> Option<String> {
        if self.search_on {
            return None;
        }
        entry_of(item)?;
        Some(format!("{}: journal", self.journal_key()?))
    }
}

/// Node: item as `look` draws it, in a `c` cut-corner frame; lit under the pointer, bracketed if chosen.
pub(crate) fn node(p: &mut hud::Paint, r: [f32; 4], c: [f32; 4], tint: [f32; 4], icon: Option<u16>, lit: bool, on: bool, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) {
    let [x, y, s, _] = r;
    hud::cut(p, x + 2.0, y + 3.0, s, s, [0.0, 0.0, 0.0, 0.3]);
    hud::cut(p, x, y, s, s, [c[0], c[1], c[2], if on || lit { 1.0 } else { 0.78 }]);
    hud::cut(p, x + 2.0, y + 2.0, s - 4.0, s - 4.0, [0.04, 0.06, 0.09, 1.0]);
    hud::cut(p, x + 2.0, y + 2.0, s - 4.0, s - 4.0, [tint[0], tint[1], tint[2], if on { 0.3 } else if lit { 0.2 } else { 0.09 }]);
    let i = ((s - 4.0) / 16.0).floor() * 16.0;
    match icon {
        Some(item) => look(p, item, x + (s - i) / 2.0, y + (s - i) / 2.0, i),
        None => p.text_px(x + (s - hud::ADV * BIG) / 2.0, y + (s - 8.0 * BIG) / 2.0, "?", c, BIG),
    }
    if on {
        hud::brackets(p, [x - 4.0, y - 4.0, s + 8.0, s + 8.0], 10.0, true, [1.0; 4]);
    }
}

/// The mark of an entry done, on the lower right corner of its node `r`: a green tick on a dark square.
fn tick(p: &mut hud::Paint, r: [f32; 4]) {
    let (x, y) = (r[0] + r[2] - 12.0, r[1] + r[2] - 12.0);
    p.rect(x, y, 16.0, 16.0, DONE, 0);
    p.rect(x + 1.0, y + 1.0, 14.0, 14.0, [0.03, 0.09, 0.05, 1.0], 0);
    // the short stroke down to the right, the long one up
    for (col, row) in [(0.0, 2.0), (1.0, 3.0), (2.0, 2.0), (3.0, 1.0), (4.0, 0.0)] {
        p.rect(x + 3.0 + col * 2.0, y + 3.0 + row * 2.0, 2.0, 4.0, DONE, 0);
    }
}

/// Draws the named rects: tabs, map (chosen entry's lines lit), next strip, page, the pointer's hint and name.
pub(crate) fn draw(b: &Book, l: &Layout, p: &mut hud::Paint, guides: &Guides, pointer: (f32, f32), t: f32, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) {
    let [x, y, w, h] = l.panel;
    let cyan = hud::CYAN;
    let dim = [0.76, 0.81, 0.88, 1.0];
    let faint = |c: [f32; 4], a: f32| [c[0], c[1], c[2], a];
    // text in the middle of its row, at the size it is drawn
    let ty = |r: [f32; 4], px: f32| r[1] + ((r[3] - 8.0 * px) / 2.0).floor();
    let es = &JOURNAL.entries;
    p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.03, 0.35], 0);
    hud::cut(p, x, y, w, h, [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0]);
    hud::glass(p, x, y, w, h);
    hud::brackets(p, [x - 4.0, y - 4.0, w + 8.0, h + 8.0], 14.0, false, cyan);
    p.rect(l.title[0], l.title[1], 3.0, 24.0, cyan, 0);
    p.text_px(l.title[0] + 14.0, l.title[1], "JOURNAL", [1.0; 4], BIG);
    // how far along the main path is, right of the title: its count over a bar
    let bar = |p: &mut hud::Paint, r: [f32; 4], n: usize, of: usize, c: [f32; 4]| {
        p.rect(r[0], r[1], r[2], r[3], [0.0, 0.0, 0.0, 0.55], 0);
        p.rect(r[0], r[1], (r[2] * n as f32 / of.max(1) as f32).floor(), r[3], c, 0);
    };
    let (n, of) = b.main_done();
    if of > 0 {
        let s = format!("MAIN PATH  {n}/{of}");
        let tw = s.chars().count() as f32 * hud::ADV * TEXT;
        let tx = l.title[0] + l.title[2] - tw;
        p.text_px(tx, l.title[1], &s, GOLD, TEXT);
        bar(p, [tx, l.title[1] + 20.0, tw - 2.0, 4.0], n, of, GOLD);
    }
    let targets = b.targets(l, guides);
    let over = targets.iter().find(|t| inside(t.0, pointer));
    let over_is = |t: Target| over.is_some_and(|o| o.1 == t);

    let labels = b.tab_labels(l);
    for ((r, k), label) in b.tabs(l).into_iter().zip(&labels) {
        let (on, lit) = (k == b.tab, over_is(Target::Tab(k)));
        p.rect(r[0], r[1], r[2], r[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] }, 0);
        if on {
            p.rect(r[0], r[1] + r[3] - 2.0, r[2], 2.0, cyan, 0);
        }
        p.text_px((r[0] + (r[2] - label.chars().count() as f32 * hud::ADV * TEXT) / 2.0).floor(), r[1] + 3.0, label, if on || lit { [1.0; 4] } else { dim }, TEXT);
        // its entries done, as a bar under its words
        let (n, of) = b.tab_count(k);
        bar(p, [r[0] + 12.0, r[1] + r[3] - 7.0, r[2] - 24.0, 3.0], n, of, DONE);
    }
    p.rect(l.tabs[0], l.tabs[1] + l.tabs[3], l.tabs[2], 1.0, faint(cyan, 0.28), 0);

    // (the upgrades in place of map and page: `boosts::draw`)
    if b.on_upgrades() {
        return;
    }
    // the map: a sunk field with a dot at every cell's corner, so a drag is seen to move it
    p.rect(l.map[0], l.map[1], l.map[2], l.map[3], [0.0, 0.0, 0.0, 0.3], 0);
    edge(p, l.map, faint(cyan, 0.16));
    // the worlds' list, a moon set in under its planet, each with its entries done as a bar
    for (r, k, moon) in b.world_rows(l) {
        let (on, lit) = (k == b.tab, over_is(Target::Tab(k)));
        p.rect(r[0], r[1], r[2], r[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] }, 0);
        if on {
            p.rect(r[0], r[1], 2.0, r[3], cyan, 0);
        }
        let (n, of) = b.world_count(k);
        let (c, s) = (if on || lit { [1.0; 4] } else { dim }, format!("{n}/{of}"));
        let x = r[0] + if moon { 22.0 } else { 10.0 };
        let room = r[0] + r[2] - 8.0 - s.chars().count() as f32 * hud::ADV * TEXT;
        p.text_px(x, r[1] + 2.0, &fit(ages()[k], ((room - x) / (hud::ADV * TEXT)).floor() as usize - 1), c, TEXT);
        p.text_px(room, r[1] + 2.0, &s, if n == of { DONE } else { c }, TEXT);
        bar(p, [x, r[1] + r[3] - 4.0, r[0] + r[2] - 8.0 - x, 2.0], n, of, DONE);
    }
    // where it is longer than its room, how far down it stands
    let (rows, all) = (list_room(l), WORLDS.len());
    if l.worlds[2] > 0.0 && all > rows {
        let k = l.worlds[3] / all as f32;
        p.rect(l.worlds[0] + l.worlds[2] - 5.0, l.worlds[1] + b.list_from(l) as f32 * k, 2.0, rows as f32 * k, faint(cyan, 0.6), 0);
    }

    let (ox, oy) = b.origin(l);
    let first = |o: f32, from: f32| o + ((from - o) / PITCH).ceil() * PITCH;
    let (mut dx, f) = (first(ox, l.field[0] + 2.0), l.field);
    while dx < f[0] + f[2] - 2.0 {
        let mut dy = first(oy, f[1] + 2.0);
        while dy < f[1] + f[3] - 2.0 {
            p.rect(dx - 1.0, dy - 1.0, 2.0, 2.0, [1.0, 1.0, 1.0, 0.09], 0);
            dy += PITCH;
        }
        dx += PITCH;
    }
    let finding = !b.find.trim().is_empty();
    let rows = if finding { b.found_rows(l) } else { Vec::new() };
    for &(r, k) in &rows {
        if over_is(Target::Entry(k)) {
            hud::cut(p, r[0], r[1], r[2], r[3], [1.0, 1.0, 1.0, 0.08]);
        }
        if let Some(i) = es[k].icon {
            look(p, i, r[0] + 6.0, r[1] + 5.0, 16.0);
        }
        let age = age_head(&es[k].age);
        let aw = age.chars().count() as f32 * hud::ADV * TEXT;
        let cols = ((r[2] - 46.0 - aw) / (hud::ADV * TEXT)).max(0.0) as usize;
        p.text_px(r[0] + 32.0, ty(r, TEXT), &fit(&es[k].title, cols), if b.done.contains(&k) { DONE } else { [0.97, 0.98, 0.99, 1.0] }, TEXT);
        p.text_px(r[0] + r[2] - aw - 6.0, ty(r, TEXT), &age, dim, TEXT);
    }
    let all = if finding { b.found().len() } else { 0 };
    if all > rows.len() {
        let of = |n: usize| f[3] * n as f32 / all as f32;
        p.rect(f[0] + f[2] - 3.0, f[1] + of(b.found_from), 3.0, of(rows.len()), faint(cyan, 0.5), 0);
    }
    if finding && rows.is_empty() {
        p.text_px(l.field[0] + 10.0, l.field[1] + 10.0, "Nothing found", dim, TEXT);
    }
    let nodes = if finding { Vec::new() } else { b.nodes(l) };
    let frame = |k: usize| nodes.iter().find(|n| n.1 == k).map(|n| n.0);
    // the chosen entry's lines over the others'
    for lit in [false, true] {
        for &(r, k) in &nodes {
            for &t in &es[k].points_at {
                let Some(to) = frame(t).filter(|_| (b.sel == Some(k) || b.sel == Some(t)) == lit) else { continue };
                for s in wire(r, to).into_iter().filter_map(|s| clip(s, l.field)) {
                    // the main path's line gold, a line to or from an optional entry grey
                    let (c, quiet) = if es[k].main && es[t].main { (GOLD, 0.6) } else { (SLOT_INK, 0.4) };
                    p.rect(s[0], s[1], s[2], s[3], faint(c, if lit { 1.0 } else { quiet }), 0);
                }
            }
        }
    }
    // Next entry breathes (soft ring, goal's wider); done is ticked; later ones under a veil (ADR 0410).
    let goal = b.goal();
    for &(r, k) in nodes.iter().filter(|n| within(n.0, l.field)) {
        let stage = b.stage(k);
        if stage == Stage::Next {
            let (g, a) = if goal == Some(k) { (6.0, 0.5) } else { (3.0, 0.3) };
            hud::cut(p, r[0] - g, r[1] - g, r[2] + 2.0 * g, r[3] + 2.0 * g, faint(rim(&es[k]), a * (0.7 + 0.3 * (t * 3.0).sin())));
        }
        node(p, r, rim(&es[k]), colour(&es[k]), es[k].icon, over_is(Target::Entry(k)), b.sel == Some(k), look);
        match stage {
            Stage::Done => tick(p, r),
            Stage::Later if b.sel != Some(k) && !over_is(Target::Entry(k)) => hud::cut(p, r[0], r[1], r[2], r[3], [0.02, 0.03, 0.05, 0.5]),
            _ => {}
        }
    }
    // a thin bar along an edge the map runs over
    let (ex, pan) = (b.extent(), b.pans(l));
    if ex.1 > f[3] && !finding {
        p.rect(f[0] + f[2] - 3.0, f[1] + f[3] * pan.1 / ex.1, 3.0, f[3] * f[3] / ex.1, faint(cyan, 0.5), 0);
    }
    if ex.0 > f[2] && !finding {
        p.rect(f[0] + f[2] * pan.0 / ex.0, f[1] + f[3] - 3.0, f[2] * f[2] / ex.0, 3.0, faint(cyan, 0.5), 0);
    }
    // the strip on a band of its own, so that a line cut off at the map's foot does not run into its words
    p.rect(l.strip[0], l.strip[1], l.strip[2], l.strip[3], [0.07, 0.1, 0.15, 1.0], 0);
    p.rect(l.strip[0], l.strip[1], l.strip[2], 1.0, faint(cyan, 0.28), 0);
    // the strip: what to do next on this map, as many titles as fit (a group's name stands on its entries' pages)
    let next = b.next();
    let cols = ((l.strip[2] - 16.0) / (hud::ADV * TEXT)).floor() as usize;
    if !next.is_empty() && cols > 12 {
        // the goal by name first, when it is on this map, then what else can be done now
        let mut at = 0;
        for (label, c, ks) in [("GOAL", GOLD, next.iter().copied().filter(|k| goal == Some(*k)).collect::<Vec<_>>()), ("NEXT", cyan, next.iter().copied().filter(|k| goal != Some(*k)).collect())] {
            let room = cols.saturating_sub(at + label.len() + 2);
            if ks.is_empty() || room < 6 {
                continue;
            }
            let titles = fit(&ks.iter().map(|&k| es[k].title.as_str()).collect::<Vec<_>>().join(", "), room);
            let x = l.strip[0] + 8.0 + at as f32 * hud::ADV * TEXT;
            p.text_px(x, ty(l.strip, TEXT), label, c, TEXT);
            p.text_px(x + (label.len() + 2) as f32 * hud::ADV * TEXT, ty(l.strip, TEXT), &titles, [0.97, 0.98, 0.99, 1.0], TEXT);
            at += label.len() + 2 + titles.chars().count() + 3;
        }
    } else if next.is_empty() && cols > 12 && b.shown().all(|k| b.done.contains(&k)) {
        p.text_px(l.strip[0] + 8.0, ty(l.strip, TEXT), "ALL DONE", DONE, TEXT);
    }

    // the page: the chosen entry large in its frame, its title and its group's name in its colour
    if let Some((k, e)) = b.sel.and_then(|k| Some((k, es.get(k)?))) {
        let c = colour(e);
        node(p, head_node(l), rim(e), c, e.icon, inside(head_node(l), pointer), false, look);
        if b.done.contains(&k) {
            tick(p, [l.head[0], l.head[1], BIG_NODE, BIG_NODE]);
        }
        let tx = l.head[0] + BIG_NODE + 12.0;
        // a title too long for the large size stands at the text's, whole
        if e.title.chars().count() <= l.head_cols {
            p.text_px(tx, l.head[1] + 3.0, &e.title, [1.0; 4], BIG);
        } else {
            p.text_px(tx, l.head[1] + 8.0, &fit(&e.title, (l.head_cols as f32 * BIG / TEXT) as usize), [1.0; 4], TEXT);
        }
        let tag = e.group.map_or(age_head(&e.age), |g| JOURNAL.groups[g].title.to_uppercase());
        p.rect(tx, l.head[1] + 35.0, 10.0, 10.0, c, 0);
        p.text_px(tx + 16.0, l.head[1] + 32.0, &tag, faint(c, 0.95), TEXT);
        if b.done.contains(&k) && tag.chars().count() + 8 <= l.head_cols {
            p.text_px(tx + 16.0 + (tag.chars().count() + 2) as f32 * hud::ADV * TEXT, l.head[1] + 32.0, "DONE", DONE, TEXT);
        }
        p.rect(l.head[0], l.head[1] + l.head[3] - 3.0, l.head[2], 1.0, faint(cyan, 0.28), 0);
    }
    let (placed, total, scroll) = b.placed(l, guides);
    for (r, part) in &placed {
        match part {
            Part::Text(t) => p.text_px(r[0], ty(*r, TEXT), t, [0.97, 0.98, 0.99, 1.0], TEXT),
            Part::Label(t) => {
                let tw = t.len() as f32 * hud::ADV * TEXT + 8.0;
                p.text_px(r[0], ty(*r, TEXT), t, cyan, TEXT);
                p.rect(r[0] + tw, r[1] + (r[3] / 2.0).floor(), (r[2] - tw - 6.0).max(0.0), 1.0, faint(cyan, 0.2), 0);
            }
            Part::Items(items) => {
                for (i, &it) in items.iter().enumerate() {
                    node(p, cell(*r, i, SLOT), SLOT_INK, SLOT_INK, Some(it), over_is(Target::Item(it)), false, look);
                }
            }
            Part::Takes(takes) => {
                for (i, t) in takes.iter().enumerate() {
                    let bx = cell(*r, i, SLOT);
                    // (several that do as well: each in its turn)
                    node(p, bx, SLOT_INK, SLOT_INK, Some(t.any[b.turn_now.get() % t.any.len()]), inside(bx, pointer), false, look);
                    if t.n > 1 {
                        let n = t.n.to_string();
                        let (w, h) = (n.len() as f32 * hud::ADV * TEXT, 8.0 * TEXT);
                        let (x, y) = (bx[0] + bx[2] - w - 1.0, bx[1] + bx[3] - h - 1.0);
                        p.rect(x - 2.0, y - 1.0, w + 2.0, h + 1.0, [0.04, 0.06, 0.09, 0.85], 0);
                        p.text_px(x, y, &n, [1.0; 4], TEXT);
                    }
                }
            }
            Part::Leads(ks) => {
                for (i, &k) in ks.iter().enumerate() {
                    node(p, cell(*r, i, NODE), rim(&es[k]), colour(&es[k]), es[k].icon, over_is(Target::Entry(k)), false, look);
                    if b.done.contains(&k) {
                        tick(p, cell(*r, i, NODE));
                    }
                }
            }
            Part::Ponder { guide, title } => {
                let bx = ponder_box(*r);
                let lit = over_is(Target::Ponder(guide.clone()));
                p.rect(bx[0], bx[1], bx[2], bx[3], if lit { [0.22, 0.17, 0.06, 1.0] } else { [0.10, 0.08, 0.04, 1.0] }, 0);
                edge(p, bx, faint(GOLD, if lit { 1.0 } else { 0.55 }));
                p.text_px(bx[0] + 10.0, ty(bx, TEXT), &fit(&title.as_ref().map_or("PONDER".into(), |t| format!("PONDER: {t}")), l.cols.saturating_sub(2)), GOLD, TEXT);
            }
            Part::Track(k) => {
                let bx = ponder_box(*r);
                let (lit, on) = (over_is(Target::Track(*k)), b.pin == Some(*k));
                p.rect(bx[0], bx[1], bx[2], bx[3], if on { [0.05, 0.17, 0.22, 1.0] } else if lit { [0.08, 0.14, 0.2, 1.0] } else { [0.04, 0.07, 0.1, 1.0] }, 0);
                edge(p, bx, faint(cyan, if lit || on { 1.0 } else { 0.55 }));
                let s = if on { "TRACKED: CLICK TO STOP" } else if goal == Some(*k) { "YOUR GOAL ON THE HUD" } else { "TRACK ON THE HUD" };
                p.text_px(bx[0] + 10.0, ty(bx, TEXT), &fit(s, l.cols.saturating_sub(2)), cyan, TEXT);
            }
            Part::Gap => {}
        }
    }
    if total > l.body[3] {
        p.rect(l.body[0] + l.body[2] - 3.0, l.body[1] + l.body[3] * scroll / total, 3.0, l.body[3] * l.body[3] / total, faint(cyan, 0.5), 0);
    }
    p.rect(l.page[0] - GAP / 2.0, l.page[1], 1.0, l.page[3], faint(cyan, 0.25), 0);

    // the hint says what a click on the thing under the pointer does; its name stands beside the pointer
    let (hint, name) = match over.map(|o| &o.1) {
        Some(Target::Item(i)) => {
            // (a recipe's slot says what else does)
            let take = placed.iter().filter(|(r, _)| inside(*r, pointer)).find_map(|(r, part)| match part {
                Part::Takes(ts) => ts.iter().enumerate().find(|(i, _)| inside(cell(*r, *i, SLOT), pointer)).map(|t| take_name(t.1)),
                _ => None,
            });
            (HINT_ITEM, cap(&take.unwrap_or_else(|| ITEMS.name(*i).to_string())))
        }
        Some(Target::Ponder(_)) => (HINT_PONDER, String::new()),
        Some(Target::Track(_)) => (HINT_TRACK, String::new()),
        // an entry off the main path of a tab that has one says so (ADR 0408)
        Some(Target::Entry(k)) => {
            let mut s = es[*k].title.clone();
            if !es[*k].main && es.iter().any(|e| e.main && e.age == es[*k].age) {
                s += " (optional)";
            }
            // one for later says what it waits for (ADR 0410)
            if b.stage(*k) == Stage::Later {
                let wait: Vec<&str> = LEADS[*k].0.iter().filter(|f| !b.done.contains(f)).map(|f| es[*f].title.as_str()).collect();
                s += &format!(": after {}", wait.join(", "));
            }
            (HINT, s)
        }
        _ => (HINT, String::new()),
    };
    hint_draw(p, l, hint, &name, pointer);
}

/// The hint at the book's foot, and the name of what is under the pointer beside it.
pub(crate) fn hint_draw(p: &mut hud::Paint, l: &Layout, hint: &str, name: &str, pointer: (f32, f32)) {
    p.text_px(l.hint[0], l.hint[1] + ((l.hint[3] - 8.0 * TEXT) / 2.0).floor(), hint, [0.76, 0.81, 0.88, 1.0], TEXT);
    if !name.is_empty() {
        let tw = name.chars().count() as f32 * hud::ADV * TEXT + 20.0;
        let (tx, ty) = ((pointer.0 + 14.0).min(p.w - tw - 4.0), if pointer.1 + 46.0 > p.h { pointer.1 - 30.0 } else { pointer.1 + 20.0 });
        hud::glass(p, tx, ty, tw, 26.0);
        p.rect(tx, ty, 2.0, 26.0, hud::CYAN, 0);
        p.text_px(tx + 10.0, ty + 5.0, name, [0.97, 0.97, 0.97, 1.0], TEXT);
    }
}

/// Seconds the age-over pop-up shows, its last fading.
const OVER_S: f32 = 6.0;

/// Age-over pop-up ([draft]): mid-screen, the age ended large, next below, gold rim; `OVER_S`, fading last second. True while it shows.
pub(crate) fn age_over(b: &Book, p: &mut hud::Paint) -> bool {
    let Some((k, t)) = b.over else { return false };
    let (Some((ended, next)), s) = (&JOURNAL.entries[k].age_over, t.elapsed().as_secs_f32()) else { return false };
    if s >= OVER_S {
        return false;
    }
    let a = (OVER_S - s).min(1.0);
    let (big, small) = (3.0 * TEXT, 1.5 * TEXT);
    let (top, under) = (format!("The {ended} is over"), format!("The {next} begins"));
    let width = |t: &str, px: f32| t.chars().count() as f32 * hud::ADV * px;
    // (a line is ten font pixels high, as `hud::LINE`)
    let (w, h) = (width(&top, big).max(width(&under, small)) + 64.0, 18.0 + 10.0 * big + 12.0 + 10.0 * small + 18.0);
    let x = ((p.w - w) / 2.0).floor();
    // (on a narrow window under the goal card, which would lie over its words)
    let card = if x + w > p.w - CARD.0 - 12.0 { 124.0 + CARD.1 + 30.0 + LINE_H + 12.0 } else { 0.0 };
    let y = (p.h * 0.28).max(card).floor();
    hud::glass(p, x, y, w, h);
    let gold = [0.98, 0.80, 0.33, a];
    p.rect(x, y, w, 3.0, gold, 0);
    p.rect(x, y + h - 3.0, w, 3.0, gold, 0);
    p.text_px(x + (w - width(&top, big)) / 2.0, y + 18.0, &top, gold, big);
    p.text_px(x + (w - width(&under, small)) / 2.0, y + 18.0 + 10.0 * big + 12.0, &under, [0.95, 0.95, 0.95, a], small);
    true
}

/// Whether the goal card's `line` only names again what its `title` does: "Find: flint" under "Flint", "Make: workbench" under "Workbench".
fn said_twice(line: &str, title: &str) -> bool {
    ["Find: ", "Make: ", "Ready: "].iter().find_map(|v| line.strip_prefix(v)).is_some_and(|l| l.eq_ignore_ascii_case(title))
}

/// The letters a line beside the goal card's picture holds.
fn card_cols() -> usize {
    ((CARD.0 - 10.0 - (14.0 + NODE + 12.0)) / (hud::ADV * TEXT)).floor() as usize
}

/// Goal card (ADR 0410) on the HUD at right edge below the top rows (below fps, compass, ground name, hint, looked-at
/// panel ending 116 down): node, heading (journal key beside), title, what to make or find; what making it takes, each
/// with `held` of how many, green once held ("Ready"); main path's progress along its foot; green when just done.
/// Returns its rect or None.
pub(crate) fn card(b: &Book, p: &mut hud::Paint, key: &str, held: &dyn Fn(u16) -> u32, look: &mut dyn FnMut(&mut hud::Paint, u16, f32, f32, f32)) -> Option<[f32; 4]> {
    let (k, head, title, mut line) = b.card()?;
    let e = &JOURNAL.entries[k];
    let done = head == "DONE";
    // (a place's or a packed goal's list before a recipe's)
    let need = match (done, e.bring.is_empty()) {
        (true, _) => Vec::new(),
        (_, false) => e.bring.iter().map(|&(i, n)| (i, n as u32, held(i))).collect(),
        _ => things(e).0.first().map_or(Vec::new(), |i| needs(*i, held)),
    };
    // (where its first thing is made, the one whose things the row counts)
    let at = if need.is_empty() || !e.bring.is_empty() { None } else { things(e).0.first().and_then(|i| station(*i, &e.age)) };
    let ready = !need.is_empty() && need.iter().all(|n| n.2 >= n.1);
    // (or where a thing to find lies: the goal itself, or what making it still lacks)
    let at = Some(e.lies.clone()).filter(|l| !done && !ready && !l.is_empty()).or(at);
    if ready {
        line = line.replacen("Make", "Ready", 1);
    }
    let (w, tx) = (CARD.0, 14.0 + NODE + 12.0);
    let cols = card_cols();
    // (what is named already in the title: where it lies or is made stands in that line's place)
    let there = at.as_ref().filter(|_| said_twice(&line, &title)).map(|at| if ready { format!("Ready: {}{}", at[..1].to_lowercase(), &at[1..]) } else { at.clone() });
    let at = match there.filter(|t| t.chars().count() <= cols) {
        Some(there) => {
            line = there;
            None
        }
        None => at,
    };
    let h = CARD.1 + if need.is_empty() { 0.0 } else { 30.0 } + if at.is_some() { LINE_H } else { 0.0 };
    let (x, y) = (p.w - w - 12.0, 124.0);
    let accent = if done { DONE } else { rim(e) };
    hud::glass(p, x, y, w, h);
    if let Some(a) = b.fresh.filter(|_| done).map(|f| 1.0 - f.1.elapsed().as_secs_f32()).filter(|a| *a > 0.0) {
        p.rect(x, y, w, h, [DONE[0], DONE[1], DONE[2], 0.3 * a], 0);
    }
    p.rect(x, y, 3.0, h, accent, 0);
    // (beside the three lines, clear of the row of what it takes under them: the review)
    let nr = [x + 14.0, y + ((CARD.1 - NODE) / 2.0).floor() - 2.0, NODE, NODE];
    node(p, nr, rim(e), colour(e), e.icon, false, false, look);
    if done {
        tick(p, nr);
    }
    let tx = x + tx;
    p.text_px(tx, y + 7.0, head, accent, TEXT);
    if !key.is_empty() {
        let s = format!("[{key}]");
        p.text_px(x + w - 10.0 - s.chars().count() as f32 * hud::ADV * TEXT, y + 7.0, &s, [0.76, 0.81, 0.88, 1.0], TEXT);
    }
    p.text_px(tx, y + 7.0 + LINE_H, &fit(&title, cols), [1.0; 4], TEXT);
    p.text_px(tx, y + 7.0 + 2.0 * LINE_H, &fit(&line, cols), if ready { DONE } else { [0.76, 0.81, 0.88, 1.0] }, TEXT);
    let row = y + CARD.1 + if at.is_some() { LINE_H } else { 0.0 };
    if let Some(at) = &at {
        p.text_px(x + 14.0, y + CARD.1 - 4.0, &fit(at, ((w - 24.0) / (hud::ADV * TEXT)).floor() as usize), [0.76, 0.81, 0.88, 1.0], TEXT);
    }
    // what it takes: each thing's picture, how many are held of how many
    let mut cx = x + 14.0;
    for &(item, n, have) in &need {
        let s = format!("{have}/{n}");
        let tw = s.chars().count() as f32 * hud::ADV * TEXT;
        // shortcut: what does not fit the card's width is left out, the recipe window shows all; widen when a goal takes more
        if cx + 28.0 + tw > x + w - 8.0 {
            break;
        }
        look(p, item, cx, row - 4.0, 24.0);
        p.text_px(cx + 28.0, row, &s, if have >= n { DONE } else { [1.0; 4] }, TEXT);
        cx += 28.0 + tw + 14.0;
    }
    let (n, of) = b.main_done();
    p.rect(x + 3.0, y + h - 3.0, w - 3.0, 3.0, [0.0, 0.0, 0.0, 0.55], 0);
    p.rect(x + 3.0, y + h - 3.0, ((w - 3.0) * n as f32 / of.max(1) as f32).floor(), 3.0, GOLD, 0);
    Some([x, y, w, h])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(name: &str) -> usize {
        JOURNAL.index(name).unwrap()
    }

    fn guides() -> Guides {
        let (gs, errs) = Guides::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/guides"), &engine::blocks::BLOCKS);
        assert!(errs.is_empty(), "{errs:?}");
        gs
    }

    fn mid(r: [f32; 4]) -> (f32, f32) {
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    }

    fn item(name: &str) -> u16 {
        ITEMS.named(name).unwrap()
    }

    /// The recipes' tab.
    fn recipes() -> usize {
        ages().iter().position(|a| *a == "recipes").unwrap()
    }

    /// Whether a node lies in the field's width (the Steam Age's map is as wide as the field and runs over downwards).
    fn across(n: [f32; 4], f: [f32; 4]) -> bool {
        n[0] >= f[0] && n[0] + n[2] <= f[0] + f[2]
    }

    /// Book parts at 1280 x 720, 1920 x 1080 and the smallest UI at scale 2 (1280 x 720): inside panel and screen, tabs
    /// over map beside page, no overlap, head over parts, hint under, text at HUD's whole size.
    #[test]
    fn the_books_parts_lie_apart_inside_the_panel_at_both_sizes() {
        assert!(TEXT.fract() == 0.0 && BIG.fract() == 0.0, "whole screen pixels a font pixel");
        assert!(LINE_H >= 8.0 * TEXT + 4.0 && HEAD_H >= BIG_NODE + 6.0 && TABS_H - 8.0 >= 8.0 * TEXT + 8.0, "rooms as tall as what they hold");
        for (lw, lh) in [(1280.0, 720.0), (1920.0, 1080.0), (640.0, 360.0)] {
            let l = layout(lw, lh);
            assert!(within(l.panel, [0.0, 0.0, lw, lh]), "{lw}: the panel on screen");
            for (name, r) in [("title", l.title), ("tabs", l.tabs), ("map", l.map), ("page", l.page), ("hint", l.hint)] {
                assert!(within(r, l.panel), "{lw}: {name} {r:?} in {:?}", l.panel);
            }
            assert!(within(l.head, l.page) && within(l.body, l.page) && l.head[1] + l.head[3] <= l.body[1], "{lw}: the page's head over its parts");
            assert!(within(l.field, l.map) && within(l.strip, l.map) && l.field[1] + l.field[3] <= l.strip[1], "{lw}: the field over the strip");
            assert!(l.map[0] + l.map[2] < l.page[0], "{lw}: the map left of the page");
            assert!(l.title[1] + l.title[3] <= l.tabs[1] && l.tabs[1] + l.tabs[3] <= l.map[1] && l.map[1] + l.map[3] <= l.hint[1], "{lw}: title, tabs, map and page, hint");
            assert!(l.field[2] >= 2.0 * PITCH && l.field[3] >= 2.0 * PITCH && l.body[3] >= 5.0 * LINE_H && l.cols >= 24, "{lw}: room: field {:?}, body {:?}, {} columns", l.field, l.body, l.cols);
            for h in [HINT, HINT_ITEM, HINT_PONDER] {
                assert!(h.len() as f32 * hud::ADV * TEXT <= l.hint[2], "{lw}: the hint fits: {h}");
            }
            let b = Book::default();
            assert!(b.tabs(&l).iter().all(|t| within(t.0, l.tabs)), "{lw}: the tabs in their row");
        }
        assert_eq!(layout(1920.0, 1080.0).panel[2], MAX_W, "a large screen: the book at its width");
        assert_eq!(layout(1280.0, 720.0).panel[2], MAX_W, "at 1280 x 720 too");
    }

    /// Every entry is a node from the start (ADR 0302) on its age's tab, ages in journal order; at 1280 x 720 the whole
    /// Steam Age width fits the field (overruns downwards; wheel moves it), no nodes overlap.
    #[test]
    fn every_entry_is_a_node_on_its_ages_tab() {
        let l = layout(1280.0, 720.0);
        let mut b = Book::default();
        assert_eq!(ages()[..5], ["steam", "electric", "compute", "space", "Luna"]);
        assert_eq!(ages().last(), Some(&"recipes"));
        assert_eq!(age_head(ages()[1]), "THE ELECTRIC AGE");
        assert_eq!(age_head(ages()[0]), "THE STEAM AGE");
        let mut n = 0;
        for t in 0..ages().len() {
            b.turn(t);
            let nodes = b.nodes(&l);
            assert!(nodes.iter().all(|x| JOURNAL.entries[x.1].age == ages()[t]));
            n += nodes.len();
        }
        assert_eq!(n, JOURNAL.entries.len());
        b.turn(0);
        let nodes = b.nodes(&l);
        assert!(nodes.iter().all(|x| across(x.0, l.field)), "the Steam Age is no wider than its field");
        for (i, a) in nodes.iter().enumerate() {
            assert!(nodes[..i].iter().all(|o| clip(a.0, o.0).is_none()), "{} lies on another node", JOURNAL.entries[a.1].name);
        }
    }

    /// The worlds stand behind one tab, which lists them beside a narrower field: a row each inside the list, the one open among them however
    /// small the window, a click on one opens it, and every world's nodes keep off the list.
    #[test]
    fn the_worlds_share_a_tab_and_have_a_list() {
        let gs = guides();
        let mut b = Book::default();
        let of = |b: &Book, l: &Layout| b.tabs(l).len();
        for (w, h) in [(1280.0, 720.0), (640.0, 360.0)] {
            let plain = layout(w, h);
            b.turn(0);
            assert!(b.world_rows(&plain).is_empty(), "no list on an age");
            assert_eq!(of(&b, &plain), 7, "four ages, the worlds, the recipes, the upgrades");
            for t in (0..ages().len()).filter(|t| world(ages()[*t]).is_some()) {
                b.turn(t);
                let l = plain.clone().with_worlds();
                let rows = b.world_rows(&l);
                assert!(rows.iter().any(|r| r.1 == t) && rows.iter().all(|r| within(r.0, l.map) && clip(r.0, l.field).is_none()), "{w}: {}", ages()[t]);
                assert_eq!(of(&b, &plain), 7);
                assert!(b.tabs(&l).iter().any(|x| x.1 == t), "its tab is lit");
                for r in &rows {
                    assert_eq!(b.hit(&l, &gs, mid(r.0)), Some(Target::Tab(r.1)));
                }
            }
        }
        b.turn(1);
        let luna = ages().iter().position(|a| *a == "Luna").unwrap();
        assert!(b.tabs(&layout(1280.0, 720.0)).iter().any(|x| x.1 == luna), "the tab opens the first world");
    }

    /// Nothing on a world is next before the way to it is done, and the wheel moves a list longer than its room.
    #[test]
    fn a_world_waits_for_the_way_to_it_and_a_long_list_scrolls() {
        let at = |n: &str| JOURNAL.index(n).unwrap();
        for (k, e) in JOURNAL.entries.iter().enumerate().filter(|(_, e)| world(&e.age).is_some() && e.at[1] < 100) {
            assert!(JOURNAL.entries.iter().any(|f| f.points_at.contains(&k)), "{}: nothing leads to it", e.name);
        }
        assert!(LEADS[at("silicon")].0.contains(&at("luna-landing")) && LEADS[at("mars-landing")].0.contains(&at("huge-ship")));
        let mut b = Book::default();
        b.select(at("mars-landing"));
        let mut l = layout(1280.0, 720.0).with_worlds();
        l.worlds[3] = WORLD_H * 2.0;
        assert!(WORLDS.len() > 2 && b.world_rows(&l).len() == 2 && b.world_rows(&l).iter().any(|r| r.1 == b.tab));
        let first = |b: &Book| b.world_rows(&l)[0].1;
        for (d, k) in [(-99, 0), (99, WORLDS.len() - 2)] {
            b.scroll(&l, &guides(), mid(l.worlds), d);
            assert_eq!(first(&b), WORLDS[k].0);
        }
    }

    /// Page: entry's text; things to make, find or look for as slots; a guide of one; a lead to each entry it points at
    /// and from each pointing at it; none chosen: a line saying what to do; lines wrapped.
    #[test]
    fn a_page_shows_its_text_its_things_its_guide_and_every_lead() {
        let (l, gs) = (layout(1280.0, 720.0), guides());
        let mut b = Book::default();
        assert!(matches!(&b.parts(&l, &gs)[0], Part::Text(t) if t.starts_with("Choose an entry")));
        b.select(k("copper"));
        let parts = b.parts(&l, &gs);
        let text: Vec<&str> = parts.iter().filter_map(|x| if let Part::Text(t) = x { Some(t.as_str()) } else { None }).collect();
        assert!(text.join(" ").contains("Smelt malachite rubble"), "{text:?}");
        assert!(text.iter().all(|t| t.chars().count() <= l.cols), "wrapped to the page");
        let items: Vec<u16> = parts.iter().flat_map(|x| match x { Part::Items(v) => v.clone(), Part::Takes(v) => v.iter().map(|t| t.any[0]).collect(), _ => vec![] }).collect();
        assert_eq!(items[0], item("copper ingot"), "what it makes first");
        assert!(items.contains(&item("malachite")) && items.contains(&item("copper nugget")), "what to look for: {items:?}");
        assert_eq!(items.len(), 5, "what it makes, its recipe's nugget, and three things to look for, each once: {items:?}");
        let leads: Vec<&Vec<usize>> = parts.iter().filter_map(|x| if let Part::Leads(v) = x { Some(v) } else { None }).collect();
        assert_eq!(leads, [&JOURNAL.entries[k("copper")].points_at, &vec![k("crucible")]], "every lead on, and what leads to copper");
        b.select(k("crucible"));
        let parts = b.parts(&l, &gs);
        assert!(parts.contains(&Part::Ponder { guide: "crucible".into(), title: None }), "named by the page itself: {parts:?}");
        assert!(parts.contains(&Part::Label("COMES FROM")) && parts.contains(&Part::Leads(vec![k("clay")])), "{parts:?}");
        // a recipe's page: the item it makes, as a slot
        b.select(k("recipe:workbench"));
        assert_eq!(b.tab, ages().iter().position(|a| *a == "recipes").unwrap(), "on the recipes' tab");
        let parts = b.parts(&l, &gs);
        assert!(!parts.contains(&Part::Items(vec![item("workbench")])), "the head shows it: {parts:?}");
        assert!(matches!(&parts[..], [Part::Takes(_), Part::Text(at)] if at == "By hand"), "and no words that say the recipe again: {parts:?}");
        // every way there is stands under its own place, heat and number, none left out and none twice
        for e in JOURNAL.entries.iter().filter(|e| e.age == "recipes") {
            let out = e.icon.unwrap();
            let all = joined(cards_of(out), out);
            let fits = |c: Card| {
                let (takes, at) = recipe_of(c, out);
                all.iter().filter(|(t, a)| *a == at && t.len() == takes.len() && t.iter().zip(&takes).all(|(a, b)| a.n == b.n && b.any.iter().all(|i| a.any.contains(i)))).count()
            };
            assert!(cards_of(out).count() > 0 && cards_of(out).all(|c| fits(c) == 1), "{}: {all:?}", e.name);
        }
        // (what goes beside the sand says how hot and how many: shells make fewer, only soda melts it at 1000)
        let glass = joined(cards_of(item("glass")), item("glass"));
        let with = |n: &str| glass.iter().filter(|(t, _)| t[1].any.contains(&item(n))).map(|w| w.1.as_str()).collect::<Vec<_>>();
        assert_eq!((with("shells"), with("limestone rubble")), (vec!["Bloomery, 1400 \u{b0}C, makes 2"], vec!["Bloomery, 1400 \u{b0}C, makes 3"]));
        // a tool that stays says so; of several things, the one the recipe makes is named
        assert!(live_recipe(item("iron pick")).unwrap().1.ends_with(", hammer kept"));
        b.select(k("shafts"));
        assert!(b.parts(&l, &gs).iter().any(|x| matches!(x, Part::Text(t) if t.contains("makes 2: wooden shaft"))), "{:?}", b.parts(&l, &gs));
        // what a recipe takes stands once, as pictures with their numbers; under them only where it is made
        b.select(entry_of(item("portable boiler")).unwrap());
        let parts = b.parts(&l, &gs);
        let takes = parts.iter().position(|x| matches!(x, Part::Takes(_))).unwrap();
        assert!(matches!(&parts[takes], Part::Takes(t) if t.iter().map(|t| t.n).collect::<Vec<_>>() == [3, 1, 3]), "{parts:?}");
        assert_eq!(parts[takes + 1], Part::Text("Workbench".into()));
        assert!(!parts.iter().any(|x| matches!(x, Part::Label(t) if t.starts_with("GOAL"))), "the head is the goal: {parts:?}");
    }

    /// Book wrap: between words, blank lines kept, long words split; inventory `wrap` unchanged.
    #[test]
    fn the_books_text_keeps_its_paragraphs_and_long_words() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("first part.\n\nsecond\npart.", 20), ["first part.", "", "second part."]);
        assert_eq!(wrap("ab abcdefghij", 4), ["ab", "abcd", "efgh", "ij"]);
        assert_eq!(wrap("  \n\n ", 10), Vec::<String>::new());
    }

    /// A click hits a tab, node, page slot (its recipes open), lead or guide button; bare map: nothing.
    #[test]
    fn a_click_lands_on_what_is_under_it() {
        let (l, gs) = (layout(1280.0, 720.0), guides());
        let mut b = Book::default();
        assert_eq!(b.hit(&l, &gs, mid(b.tabs(&l)[1].0)), Some(Target::Tab(1)));
        let flint = b.nodes(&l).into_iter().find(|n| n.1 == k("flint")).unwrap().0;
        assert_eq!(b.hit(&l, &gs, mid(flint)), Some(Target::Entry(k("flint"))));
        assert_eq!(b.hit(&l, &gs, (l.field[0] + 3.0, l.field[1] + 3.0)), None, "the bare map");
        b.select(k("crucible"));
        assert_eq!(b.hit(&l, &gs, mid(head_node(&l))), Some(Target::Item(item("crucible"))));
        let spot = |b: &Book, want: &dyn Fn(&Part) -> bool, size: f32| {
            let (r, _) = b.placed(&l, &gs).0.into_iter().find(|x| want(&x.1)).expect("the part in view");
            mid(if size > 0.0 { cell(r, 0, size) } else { ponder_box(r) })
        };
        assert_eq!(b.hit(&l, &gs, spot(&b, &|x| matches!(x, Part::Takes(_)), SLOT)), Some(Target::Item(live_recipe(item("crucible")).unwrap().0[0].any[0])));
        assert_eq!(b.hit(&l, &gs, spot(&b, &|x| matches!(x, Part::Ponder { .. }), 0.0)), Some(Target::Ponder("crucible".into())));
        assert_eq!(b.hit(&l, &gs, spot(&b, &|x| matches!(x, Part::Leads(_)), NODE)), Some(Target::Entry(k("copper"))), "the first it leads to");
    }

    #[test]
    fn the_search_finds_entries_of_every_age() {
        let l = layout(1280.0, 720.0);
        let mut b = Book { find: "CHEST".into(), ..Default::default() };
        assert_eq!(b.found().first(), Some(&k("chest")), "a title first");
        let r = b.found_rows(&l)[0].0;
        assert_eq!(b.hit(&l, &guides(), mid(r)), Some(Target::Entry(k("chest"))));
        b.find = "power pole".into();
        assert!(b.found().contains(&k("power-lines")), "of another tab than the one shown");
        // more than fit are reached by the wheel
        b.find = "power".into();
        let (all, first) = (b.found().len(), b.found_rows(&l).len());
        assert!(all > first, "{all} found, {first} fit");
        b.scroll(&l, &guides(), mid(l.map), 1000);
        assert_eq!(b.found_rows(&l).last().map(|r| r.1), b.found().last().copied());
        b.find = " ".into();
        assert!(b.found().is_empty() && b.hit(&l, &guides(), mid(r)) != Some(Target::Entry(k("chest"))));
        // the field lies clear of the main path's count
        assert!(l.find[0] + l.find[2] < l.title[0] + l.title[2] - 20.0 * hud::ADV * TEXT);
    }

    /// Journal key on an item: its entry (by what makes, shows or seeks it), else its recipe page.
    #[test]
    fn an_item_finds_its_entry() {
        assert_eq!(entry_of(item("copper ingot")), Some(k("copper")));
        assert_eq!(entry_of(item("malachite")), Some(k("copper")), "what copper has looked for");
        assert_eq!(entry_of(item("flint knife")), Some(k("flint-tools")));
        let made = JOURNAL.entries.iter().position(|e| e.age == "recipes" && entry_of(e.icon.unwrap()).is_some_and(|x| JOURNAL.entries[x].age == "recipes")).expect("an item only its recipe's page is about");
        assert_eq!(entry_of(JOURNAL.entries[made].icon.unwrap()), Some(made));
        assert_eq!(entry_of(item("granite")), None, "nothing about granite");
    }

    /// Line: straight in a column; else three touching pieces out one side and into the other, turning in the gap.
    #[test]
    fn a_line_joins_two_nodes_by_their_sides() {
        let at = |c: f32, r: f32| [c * PITCH + 10.0, r * PITCH + 10.0, NODE, NODE];
        assert_eq!(wire(at(1.0, 0.0), at(1.0, 2.0)), [[10.0 + PITCH + NODE / 2.0 - 1.0, 10.0 + NODE, 2.0, 2.0 * PITCH - NODE]]);
        assert_eq!(wire(at(1.0, 2.0), at(1.0, 0.0)), wire(at(1.0, 0.0), at(1.0, 2.0)), "up as down");
        for (a, b) in [(at(0.0, 0.0), at(2.0, 1.0)), (at(2.0, 1.0), at(0.0, 0.0)), (at(0.0, 3.0), at(1.0, 0.0)), (at(0.0, 0.0), at(1.0, 0.0))] {
            let w = wire(a, b);
            assert_eq!(w.len(), 3);
            let grown = |r: [f32; 4]| [r[0] - 0.5, r[1] - 0.5, r[2] + 1.0, r[3] + 1.0];
            assert!(clip(grown(w[0]), a).is_some() && clip(grown(w[2]), b).is_some(), "ends on the nodes: {w:?}");
            assert!(clip(grown(w[0]), w[1]).is_some() && clip(grown(w[1]), w[2]).is_some(), "the pieces touch: {w:?}");
            assert!(clip(w[1], a).is_none() && clip(w[1], b).is_none(), "the turn in the gap: {w:?}");
            assert!(w.iter().all(|s| s[2] >= 0.0 && s[3] >= 0.0), "{w:?}");
        }
    }

    /// Moving: a map that fits stays; one that overruns (recipes, small screen) follows wheel and drag to its end;
    /// going to an entry off-field brings its node in; page scrolls only when it overruns.
    #[test]
    fn the_map_and_the_page_move_as_far_as_they_run_over() {
        let (l, gs) = (layout(1280.0, 720.0), guides());
        let mut b = Book::default();
        let on_map = (l.field[0] + 5.0, l.field[1] + 5.0);
        b.turn(1);
        b.scroll(&l, &gs, on_map, 10);
        assert_eq!(b.pans(&l), (0.0, 0.0), "the Electric age fits: it stays");
        b.turn(recipes());
        let most = b.extent().1 - l.field[3];
        assert!(most > 0.0, "the recipes run over");
        b.scroll(&l, &gs, on_map, 1);
        assert_eq!(b.pans(&l), (0.0, PITCH));
        b.scroll(&l, &gs, on_map, 10_000);
        assert_eq!(b.pans(&l), (0.0, most), "to its end");
        b.drag = Some((300.0, 300.0));
        b.drag_to(&l, (300.0, 300.0 + PITCH));
        assert_eq!((b.pans(&l), b.drag), ((0.0, most - PITCH), Some((300.0, 300.0 + PITCH))), "a drag down shows what is above");
        b.drag_to(&l, (300.0, 100_000.0));
        assert_eq!(b.pans(&l), (0.0, 0.0));
        let last = b.shown().last().unwrap();
        assert!(!b.nodes(&l).iter().any(|n| n.1 == last && within(n.0, l.field)), "the last recipe is out of the field");
        b.go(&l, last);
        assert!(b.nodes(&l).iter().any(|n| n.1 == last && within(n.0, l.field)), "gone to: in the field");
        // a small screen: the Steam Age runs over both ways, and an entry gone to comes into the field
        let s = layout(640.0, 360.0);
        b.go(&s, k("chest"));
        assert!(b.pans(&s).0 > 0.0 && b.nodes(&s).iter().any(|n| n.1 == k("chest") && within(n.0, s.field)));
        // the page: tin's fits at 1280 x 720 and stays; on the small screen copper's scrolls to its end
        b.select(k("tin"));
        let on_page = (l.body[0] + 5.0, l.body[1] + 5.0);
        b.scroll(&l, &gs, on_page, 5);
        assert_eq!(b.placed(&l, &gs).2, 0.0, "a page that fits stays");
        b.select(k("copper"));
        let on_page = (s.body[0] + 5.0, s.body[1] + 5.0);
        b.scroll(&s, &gs, on_page, 10_000);
        let (placed, total, scroll) = b.placed(&s, &gs);
        assert!(scroll > 0.0 && scroll == total - s.body[3] && placed.iter().all(|x| within(x.0, s.body)), "to its end, whole parts only");
    }

    /// Open book's frame-thread cost: copper's page at 1920 x 1080 (rects made and time; an icon is one rect, the game
    /// uses the inventory's kept look); `--profile play` for the number.
    #[test]
    fn the_open_book_costs_little_a_frame() {
        let gs = guides();
        let mut b = Book::default();
        b.select(k("copper"));
        let l = layout(1920.0, 1080.0);
        let n = 1000;
        let t0 = std::time::Instant::now();
        let mut rects = 0;
        for _ in 0..n {
            let mut p = hud::Paint::new(1920.0, 1080.0);
            draw(&b, &l, &mut p, &gs, mid(b.nodes(&l)[0].0), 0.0, &mut |p, _, x, y, s| p.rect(x, y, s, s, [1.0; 4], 0));
            rects = p.out.len();
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / n as f64;
        eprintln!("the open book: {us:.1} us a frame, {rects} rects");
        // 120 us in the play build and 1.3 to 1.7 ms in a debug one alone (2026-12-09, the Steam Age's 51 entries,
        // 1442 rects); a debug build beside the whole workspace's tests was seen at 2.7 ms, so its bound is loose
        let limit = if cfg!(debug_assertions) { 6000.0 } else { 500.0 };
        assert!(us < limit, "{us} us");
    }

    /// Book drawn larger where there is room (2026-12-09), at any interface scale: 1920 x 1080 at 1, 2560 x 1440 at 1.5
    /// (UI 1707 x 960, where a UI-size rule drew it no larger), 3840 x 2160 at 2 filling most of the screen with the
    /// whole Steam Age width; smaller windows keep plain size.
    #[test]
    fn the_book_is_drawn_larger_where_there_is_room() {
        // a window and its interface scale: the UI is the window over the scale
        let z = |w: f32, h: f32, ui: f32| zoom(w / ui, h / ui, ui);
        assert_eq!((z(1920.0, 1080.0, 1.0), z(3840.0, 2160.0, 2.0)), (1.5, 1.5));
        assert!((z(2560.0, 1440.0, 1.5) - 4.0 / 3.0).abs() < 1e-4, "{}", z(2560.0, 1440.0, 1.5));
        assert_eq!((z(1919.0, 1080.0, 1.0), z(1920.0, 1000.0, 1.0), z(1280.0, 720.0, 1.0), z(640.0, 360.0, 0.5)), (1.0, 1.0, 1.0, 1.0));
        let b = Book::default();
        for (w, h, ui) in [(1920.0, 1080.0, 1.0), (2560.0, 1440.0, 1.5), (3840.0, 2160.0, 2.0)] {
            let k = z(w, h, ui);
            let l = layout(w / ui / k, h / ui / k);
            assert!(l.panel[2] * k * ui >= 0.85 * w && l.panel[3] * k * ui >= 0.9 * h, "{w}: {:?}", l.panel);
            assert!(b.nodes(&l).iter().all(|n| across(n.0, l.field)), "{w}: the Steam Age's whole width");
            let px = TEXT * k * ui;
            assert!((px - px.round()).abs() < 1e-3 && px > TEXT * ui, "{w}: {px} screen pixels a font pixel");
        }
    }

    /// Main path (ADR 0408): gold frame, others grey; the strip lists main-path next entries first.
    #[test]
    fn the_main_path_is_gold_and_comes_first() {
        let es = &JOURNAL.entries;
        assert_eq!((rim(&es[k("flint")]), rim(&es[k("sawmill")]), rim(&es[k("recipe:workbench")])), (GOLD, SLOT_INK, SLOT_INK));
        let next = Book::default().next();
        let optional = next.iter().position(|&k| !es[k].main).expect("an optional entry to start on");
        assert!(optional > 0 && next[optional..].iter().all(|&k| !es[k].main), "{next:?}");
    }

    /// Strip: next = entries nothing leads to, or whose leads are all done; never done; none on no-lead tabs.
    #[test]
    fn the_strip_under_the_map_names_what_comes_next() {
        let es = &JOURNAL.entries;
        let from = |k: usize| (0..es.len()).filter(|&f| es[f].points_at.contains(&k)).count();
        let mut b = Book::default();
        let first = b.next();
        assert!(first.contains(&k("flint")) && first.iter().all(|&k| from(k) == 0), "{first:?}");
        let tools = k("flint-tools");
        assert_eq!(from(tools), 2, "the workbench and plant fibre lead to flint tools");
        b.done.insert(k("workbench"));
        assert!(!b.next().contains(&tools) && !b.next().contains(&k("workbench")));
        b.done.insert(k("plant-fibre"));
        assert!(b.next().contains(&tools));
        b.turn(recipes());
        assert!(b.next().is_empty(), "the recipes have no leads");
    }

    /// Ticks (ADR 0405): entries the server names known are ticked, counted on their age's tab and marked on the node;
    /// entries only noticed (saves from before ADR 0302) and unknown names are not.
    #[test]
    fn the_book_ticks_what_the_server_says_is_done() {
        use engine::journal::State;
        let (l, gs) = (layout(1280.0, 720.0), guides());
        let rects = |b: &Book| {
            let mut p = hud::Paint::new(1280.0, 720.0);
            draw(b, &l, &mut p, &gs, (0.0, 0.0), 0.0, &mut |_, _, _, _, _| {});
            p.out.len()
        };
        let mut b = Book::default();
        let steam = b.shown().count();
        assert_eq!(b.tab_label(0), format!("THE STEAM AGE  0/{steam}"));
        let plain = rects(&b);
        let new = b.take(&[("copper".into(), State::Known), ("flint".into(), State::Noticed), ("gone".into(), State::Known), ("recipe:workbench".into(), State::Known)]);
        assert_eq!(new, [k("copper"), k("recipe:workbench")], "what it did not know done");
        assert_eq!(b.done, [k("copper"), k("recipe:workbench")].into_iter().collect());
        assert_eq!(b.tab_label(0), format!("THE STEAM AGE  1/{steam}"));
        assert!(b.tab_label(recipes()).starts_with("RECIPES  1/"), "{}", b.tab_label(recipes()));
        assert!(rects(&b) > plain, "a mark on copper's node");
        // every tab still stands inside the panel with its count, at the smallest window too
        for (w, h) in [(1280.0, 720.0), (640.0, 360.0)] {
            let l = layout(w, h);
            assert!(b.tabs(&l).iter().all(|t| within(t.0, l.tabs)), "{w} x {h}");
        }
    }

    /// A page's recipe names the fire that does it, never a machine that has works of its own, and a machine's degrees only where it heats.
    #[test]
    fn a_recipe_line_names_a_fire_or_the_works_own_machine() {
        let line = |n: &str| live_recipe(ITEMS.named(n).unwrap()).unwrap().1;
        let takes = |n: &str| live_recipe(ITEMS.named(n).unwrap()).unwrap().0.iter().map(|t| (t.n, take_name(t))).collect::<Vec<_>>();
        assert_eq!((line("rubber").as_str(), takes("rubber")), ("Campfire, 120 \u{b0}C", vec![(2, "latex".to_string())]));
        assert_eq!((line("iron plate").as_str(), takes("iron plate")), ("Trip hammer", vec![(1, "iron ingot".to_string())]), "a hammer heats nothing");
        assert_eq!((line("diesel").as_str(), takes("diesel")), ("Refinery column, 350 \u{b0}C", vec![(1, "crude oil bucket".to_string())]), "what comes out beside another thing");
        assert_eq!(station(ITEMS.named("diesel").unwrap(), "steam").as_deref(), Some("In a refinery column"));
        // one of many alike is one word and one picture (the portable boiler took 29 kinds of rubble, each named)
        assert_eq!(takes("portable boiler"), [(3, "bronze ingot".to_string()), (1, "bucket".to_string()), (3, "any plain rock rubble".to_string())]);
        for (cell, name) in [("oak log", "any log"), ("iron hammer", "any hand hammer"), ("iron knife", "any knife"), ("slate rubble", "any plain rock rubble")] {
            let id = ITEMS.named(cell).unwrap();
            let many: Vec<_> = RECIPES.rows.iter().flat_map(|r| r.cells.iter().flatten()).filter(|c| c.len() > 3 && c.contains(&id)).collect();
            assert!(!many.is_empty() && many.iter().all(|c| any_of(c).as_deref() == Some(name)), "{cell}: {many:?}");
        }
        // (and few enough are named one by one)
        assert_eq!(any_of(&[ITEMS.named("oak log").unwrap(), ITEMS.named("log").unwrap()]), None);
        assert!(line("sulfuric acid").starts_with("Chemical reactor, ") && line("sulfuric acid").contains(" \u{b0}C"));
        for w in RECIPES.works.iter().filter(|w| w.machine.is_none() && !w.crucible && RECIPES.making(w.out.0).is_none()) {
            let l = live_recipe(w.out.0).unwrap().1;
            let at = ITEMS.named(&l.split(',').next().unwrap().to_lowercase());
            assert!(RECIPES.work_making(w.out.0).unwrap().machine.is_some() || at.is_some_and(|m| !RECIPES.machine(m)), "{l}");
        }
    }

    /// Goal (ADR 0410): main path's first entry to do next, moving on as they finish; a tracked entry instead while
    /// undone (a second click or its being done stops it); none once main is done.
    #[test]
    fn the_goal_is_the_main_paths_next_entry_or_the_tracked_one() {
        use engine::journal::State;
        let es = &JOURNAL.entries;
        let mut b = Book::default();
        let first = b.goal().expect("a goal on a new world");
        assert!(es[first].main && b.next().contains(&first), "{}", es[first].name);
        b.done.insert(first);
        let second = b.goal().unwrap();
        assert!(second != first && es[second].main);
        b.track(k("chest"));
        assert_eq!((b.goal(), b.pin), (Some(k("chest")), Some(k("chest"))), "an optional entry tracked");
        b.track(k("chest"));
        assert_eq!((b.goal(), b.pin), (Some(second), None), "a second click stops it");
        b.track(k("chest"));
        assert_eq!(b.take(&[("chest".into(), State::Known)]), [k("chest")]);
        assert_eq!((b.goal(), b.pin), (Some(k("chest")), Some(k("chest"))), "a friend made one: it is tracked still");
        b.holds([ITEMS.named("flint").unwrap()].into_iter());
        assert_eq!(b.pin, Some(k("chest")));
        b.holds([ITEMS.named("chest").unwrap()].into_iter());
        assert_eq!((b.goal(), b.pin), (Some(second), None), "in hand, it is tracked no longer");
        assert!(b.take(&[("chest".into(), State::Known)]).is_empty(), "told twice, new once");
        b.done.extend((0..es.len()).filter(|&k| es[k].main));
        assert_eq!(b.goal(), None);
    }

    /// Age-over pop-up ([draft]): an age-ending entry done in play shows once; not if told again or in join ticks.
    #[test]
    fn an_age_ends_once_in_play_and_not_on_a_load() {
        use engine::journal::State;
        let k = |n: &str| JOURNAL.index(n).unwrap();
        let circuit = [("circuit".to_string(), State::Known)];
        let mut b = Book::default();
        assert!(b.news(&[]).is_empty() && b.over.is_none(), "the join: nothing done");
        assert_eq!(b.news(&circuit), [k("circuit")]);
        assert_eq!(b.over.map(|o| o.0), Some(k("circuit")), "the Steam Age is over");
        assert_eq!(JOURNAL.entries[k("circuit")].age_over.as_ref().map(|a| a.1.as_str()), Some("Electric Age"));
        b.over = None;
        assert!(b.news(&circuit).is_empty() && b.over.is_none(), "told twice, once");
        let mut loaded = Book::default();
        assert!(loaded.news(&circuit).is_empty() && loaded.over.is_none(), "a load's ticks are no news");
        assert!(loaded.done.contains(&k("circuit")));
        assert!(loaded.news(&[("compute-box".to_string(), State::Known)]) == [k("compute-box")] && loaded.over.map(|o| o.0) == Some(k("compute-box")));
    }

    /// After each start of `data/starts.toml` the card shows a page that leads to the goal, not the first it ticked.
    #[test]
    fn a_start_past_several_pages_tells_the_last() {
        for s in engine::starts::STARTS.iter().filter(|s| !s.done.is_empty()) {
            let mut b = Book::default();
            b.done.extend(&s.done);
            let (k, g) = (b.latest(&s.done).unwrap(), b.goal().unwrap());
            println!("{}: {} -> {}", s.name, JOURNAL.entries[k].name, JOURNAL.entries[g].name);
            assert!(k != JOURNAL.index("flint").unwrap() && JOURNAL.entries[k].main, "{}", s.name);
        }
        let b = Book::default();
        assert_eq!(b.latest(&[k("chest")]), Some(k("chest")), "one done in play is the one");
        assert_eq!(b.latest(&[k("recipe:workbench")]), None);
    }

    /// Map marks done, next, later entries; no-lead recipes tab: neither next nor later. Later ones get a veil.
    #[test]
    fn the_map_tells_done_next_and_later_apart() {
        let mut b = Book::default();
        assert_eq!((b.stage(k("flint")), b.stage(k("flint-tools")), b.stage(k("recipe:workbench"))), (Stage::Next, Stage::Later, Stage::Open));
        b.done.insert(k("flint"));
        assert_eq!(b.stage(k("flint")), Stage::Done);
        assert_eq!(b.main_done(), (1, JOURNAL.entries.iter().filter(|e| e.main).count()));
    }

    /// Page opens with its goal (slots) and a HUD-track button; none on done entries; recipes get neither.
    #[test]
    fn a_page_starts_with_its_goal_and_the_button_that_tracks_it() {
        let (l, gs) = (layout(1280.0, 720.0), guides());
        let mut b = Book::default();
        b.select(k("copper"));
        let parts = b.parts(&l, &gs);
        assert!(matches!(&parts[..3], [Part::Label(t), Part::Items(i), Part::Track(c)] if t.starts_with("GOAL") && i[0] == item("copper ingot") && *c == k("copper")), "{:?}", &parts[..3]);
        let at = b.targets(&l, &gs).into_iter().find(|t| t.1 == Target::Track(k("copper"))).expect("the button can be clicked").0;
        assert!(within(at, l.body));
        b.done.insert(k("copper"));
        assert!(!b.parts(&l, &gs).iter().any(|x| matches!(x, Part::Track(_))), "done: nothing to track");
        b.select(k("recipe:workbench"));
        assert!(!b.parts(&l, &gs).iter().any(|x| matches!(x, Part::Track(_)) || matches!(x, Part::Label(t) if t.starts_with("GOAL"))));
    }

    /// Goal card on HUD: "GOAL" or "TRACKED", title, what to get; for `FRESH_S` after a play-done entry, that entry
    /// done and what's next; inside the screen, clear of the compass (560 wide); none without a goal.
    #[test]
    fn the_hud_card_names_the_goal_and_what_was_just_done() {
        let now = std::time::Instant::now;
        let mut b = Book::default();
        let g = b.goal().unwrap();
        let (e, head, title, line) = b.card().unwrap();
        assert_eq!((e, head, title.as_str()), (g, "GOAL", JOURNAL.entries[g].title.as_str()));
        assert_eq!(line, "Find: flint", "a thing found, not made");
        b.track(k("chest"));
        assert_eq!(b.card().unwrap().1, "TRACKED");
        b.track(k("chest"));
        b.done.insert(g);
        b.fresh = Some((g, now()));
        let (e, head, _, line) = b.card().unwrap();
        assert_eq!((e, head, line), (g, "DONE", format!("Next: {}", JOURNAL.entries[b.goal().unwrap()].title)));
        b.fresh = Some((g, now() - std::time::Duration::from_secs_f32(FRESH_S + 1.0)));
        assert_eq!(b.card().unwrap().1, "GOAL");
        // inside the screen at the right edge, under every row of the top middle (the looked-at panel ends at 116)
        for (w, h) in [(1024.0, 600.0), (1707.0, 960.0)] {
            let mut p = hud::Paint::new(w, h);
            let r = card(&b, &mut p, "J", &|_| 0, &mut |_, _, _, _, _| {}).unwrap();
            assert!(within(r, [0.0, 0.0, w, h]) && r[1] >= 116.0 && r[0] + r[2] > w - 20.0 && !p.out.is_empty(), "{w} x {h}: {r:?}");
        }
        b.done.extend(0..JOURNAL.entries.len());
        b.fresh = None;
        assert!(b.card().is_none() && card(&b, &mut hud::Paint::new(1024.0, 600.0), "J", &|_| 0, &mut |_, _, _, _, _| {}).is_none());
    }

    /// A main thing to find says on the card where to look, in words that fit its line.
    #[test]
    fn the_card_says_where_a_thing_to_find_lies() {
        let cols = ((CARD.0 - 24.0) / (hud::ADV * TEXT)).floor() as usize;
        for (n, e) in JOURNAL.entries.iter().enumerate() {
            assert!(e.lies.chars().count() <= cols, "{}: {} is cut", e.name, e.lies);
            let found = things(e).0.first().is_some_and(|i| !made(*i) && RECIPES.works.iter().all(|w| w.out.0 != *i));
            assert!(!(e.main && e.age == "steam" && found) || !e.lies.is_empty(), "{} (entry {n}): where?", e.name);
        }
        // (where that stands in place of a title said twice, the line is shorter by the picture)
        let beside = ((CARD.0 - 24.0 - NODE - 12.0) / (hud::ADV * TEXT)).floor() as usize;
        for e in JOURNAL.entries.iter().filter(|e| things(e).0.first().is_some_and(|i| !made(*i) && ITEMS.name(*i).eq_ignore_ascii_case(&e.title))) {
            assert!(e.lies.chars().count() <= beside, "{}: {} does not fit beside the picture", e.name, e.lies);
        }
        let h = |b: &Book| card(b, &mut hud::Paint::new(1707.0, 960.0), "J", &|_| 0, &mut |_, _, _, _, _| {}).unwrap()[3];
        let mut b = Book::default();
        // (its title names it: its place stands where "Find: flint" would, on no line of its own)
        let (at, _, title, line) = b.card().unwrap();
        assert!(at == k("flint") && said_twice(&line, &title) && !said_twice("Find: flint", "First tools") && said_twice("Make: workbench", "Workbench") && !said_twice("Next: flint", "Flint"));
        assert_eq!(h(&b), CARD.1);
        b.done.insert(k("flint"));
        b.fresh = Some((k("flint"), std::time::Instant::now()));
        assert_eq!(h(&b), CARD.1, "found, it is not said any more");
    }

    /// What making a thing takes: its recipe's things with counts and held; found-only takes nothing. A made goal's
    /// card is taller by that row, and says "Ready" once all are held.
    #[test]
    fn the_card_says_what_the_goal_takes_and_what_is_held() {
        let bench = item("workbench");
        let none = needs(bench, &|_| 0);
        assert!(!none.is_empty() && none.iter().all(|n| n.1 >= 1 && n.2 == 0), "{none:?}");
        let cells = RECIPES.making(bench).unwrap().cells.iter().flatten().count() as u32;
        assert_eq!(none.iter().map(|n| n.1).sum::<u32>(), cells, "a thing a cell");
        // a cell that takes any of several things counts all of them held: one of each is two
        let alts = RECIPES.making(bench).unwrap().cells.iter().flatten().map(|c| c.len() as u32).max().unwrap();
        assert!(needs(bench, &|_| 1).iter().map(|n| n.2).max() == Some(alts), "{:?}", needs(bench, &|_| 1));
        assert!(needs(item("flint"), &|_| 0).is_empty());
        let mut b = Book::default();
        b.track(k("workbench"));
        let draw = |b: &Book, held: u32| {
            let mut p = hud::Paint::new(1707.0, 960.0);
            let mut pictures = 0;
            let r = card(b, &mut p, "J", &|_| held, &mut |_, _, _, _, s| pictures += (s == 24.0) as usize).unwrap();
            (r[3], pictures)
        };
        assert_eq!(b.card().unwrap().3, "Make: workbench");
        // one thing to make, the one whose parts are counted; of things to find as many as fit
        for (e, says) in [("rubber", "Make: rubber"), ("methalox", "Make: methalox propellant"), ("refinery-column", "Make: refinery column"), ("iron-ore", "Find: bog iron")] {
            b.track(k(e));
            assert_eq!(b.card().unwrap().3, says);
        }
        b.track(k("workbench"));
        // a landing's title says the goal itself: the line under it leads to what to pack
        for e in ["luna-landing", "mars-landing"] {
            b.track(k(e));
            let (_, _, title, line) = b.card().unwrap();
            assert_ne!(title, line, "{e}: said twice");
        }
        b.track(k("workbench"));
        // (nine nuggets make an ingot, but no one comes by one so)
        assert_eq!(station(item("copper ingot"), "steam").as_deref(), Some("In a crucible"));
        assert_eq!(needs(item("copper ingot"), &|_| 0), [(item("malachite rubble"), 1, 0)]);
        assert_eq!(station(item("glass"), "steam").as_deref(), Some("In a bloomery"));
        // (any lime does, and what lies on the ground is asked for; where that lies, until all of it is held)
        let lime = |name: &'static str| needs(item("glass"), &move |i| if i == item(name) { 4 } else { 0 })[1];
        assert_eq!((lime("sand"), lime("marble rubble"), lime("limestone rubble")), ((item("shells"), 1, 0), (item("marble rubble"), 1, 4), (item("limestone rubble"), 1, 4)));
        assert_eq!(station(item("crucible"), "steam").as_deref(), Some("In a campfire"));
        assert_eq!(station(item("iron pick"), "steam").as_deref(), Some("At a workbench"));
        // (a fire before an electric oven, which the first rubber is long before)
        assert_eq!(station(item("rubber"), "steam").as_deref(), Some("In a campfire"));
        assert_eq!(station(item("sulfur"), "Io").as_deref(), Some("In an electric oven"), "nothing burns there");
        assert_eq!(station(item("glass"), "Luna").as_deref(), Some("In an electric furnace"), "nor there");
        assert_eq!(station(item("glass"), "compute").as_deref(), Some("In a bloomery"));
        // (and the ore a hammer finds, not the few pebbles that lie far apart)
        for (metal, ore) in [("tin ingot", "cassiterite rubble"), ("lead ingot", "galena rubble"), ("iron ingot", "hematite rubble")] {
            assert_eq!(needs(item(metal), &|_| 0), vec![(item(ore), 1, 0)], "{metal}");
            assert_eq!(live_recipe(item(metal)).unwrap().0.last().unwrap().any[0], item(ore), "{metal}");
        }
        // (with a flint pick and no hammer the ore that it finds; and what was begun on is gone on with)
        let with = |metal: &str, all: &[(&str, u32)]| {
            let all: Vec<_> = all.iter().map(|(n, k)| (item(n), *k)).collect();
            needs(item(metal), &|i| all.iter().find(|x| x.0 == i).map_or(0, |x| x.1))
        };
        let pick = ("flint pick", 1);
        assert_eq!(with("copper ingot", &[pick]), [(item("copper gravel"), 9, 0)]);
        assert_eq!(with("iron ingot", &[pick]), [(item("bog iron"), 3, 0)]);
        assert_eq!(with("tin ingot", &[pick]), [(item("cassiterite rubble"), 1, 0)], "it finds none");
        assert_eq!(with("iron ingot", &[pick, ("copper hammer", 1)]), [(item("hematite rubble"), 1, 0)]);
        assert_eq!(with("iron ingot", &[("copper hammer", 1), ("bog iron", 2)]), [(item("bog iron"), 3, 2)]);
        assert_eq!(with("iron ingot", &[("bog iron", 2), ("iron nugget", 4)]), [(item("bog iron"), 2, 2)], "what the nuggets leave short");
        assert_eq!(with("copper ingot", &[pick, ("copper nugget", 1)]), [(item("copper gravel"), 8, 0)]);
        assert_eq!(with("copper ingot", &[("copper hammer", 1), ("copper nugget", 1)]), [(item("malachite rubble"), 1, 0)]);
        assert_eq!(with("steel ingot", &[("hematite rubble", 1)]), with("steel ingot", &[]), "an ingot is no bit of steel");
        assert_eq!(with("copper ingot", &[pick, ("malachite rubble", 1)]), [(item("malachite rubble"), 1, 1)]);
        // (but what is held already will do)
        for (n, of) in [(4, "tin pebble"), (2, "tin gravel")] {
            assert_eq!(needs(item("tin ingot"), &|i| if i == item(of) { n } else { 0 }), vec![(item(of), n, n)]);
        }
        assert_eq!(needs(item("tin ingot"), &|i| (i == item("tin pebble")) as u32), vec![(item("cassiterite rubble"), 1, 0)]);
        assert_eq!(station(item("flint"), "steam"), None);
        assert_eq!(draw(&b, 0), (CARD.1 + 30.0, none.len()), "where it is made beside the picture, and a row of what it takes");
        assert_eq!(draw(&b, 9), (CARD.1 + 30.0, none.len()), "\"Ready: \" and where, in the same line");
        b.pin = None;
        assert_eq!(draw(&b, 0), (CARD.1, 0), "flint is found: where it lies, and no row");
    }
}
