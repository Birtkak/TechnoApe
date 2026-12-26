//! The inventory screens (ADR 0075), Minecraft's: the inventory key (E) opens the ape's slots. Survival shows
//! the hotbar, the worn pack's slot and the rows it opens, and the pile at the feet; creative shows every block
//! and item in a grid with tabs and a search over the hotbar. A click lifts a stack (a right click half of it)
//! and the next puts it down (a right click one of it); shift-click sends it across; a click outside the
//! panel throws it. Every move is one `ToServer::Items`, predicted here with the server's rule (ADR 0074).
use super::*;
use engine::items::{self, Holder, Slot, Stack, CRAFT, CRAFT_AT, ITEMS, TABS};
use engine::recipes::{fill_most, fill_plan, Recipe, RECIPES};

const SIZE: f32 = 52.0;
const GAP: f32 = 6.0;
const COLS: usize = 9;
/// Rows of creative's grid in view; the wheel scrolls it.
pub(crate) const GRID_ROWS: usize = 6;
/// The search tab, after `items::TABS`: its field on the title row.
pub(crate) const SEARCH: usize = TABS.len();
/// Creative's categories: a list down the grid's left, a row an icon and a name (`SIDE_ICON` px, `SIDE_ROW` high,
/// `SIDE_STEP` apart: the twelve as tall as the grid and the hotbar under it).
const SIDE_W: f32 = 176.0;
const SIDE_GAP: f32 = 12.0;
const SIDE_ROW: f32 = 32.0;
const SIDE_STEP: f32 = 36.0;
const SIDE_ICON: f32 = 26.0;
/// The things `now` holds that `was` did not and how many, item by item: what was picked up between the two. One thing
/// turned into another where it lay (a worn out pick's stick, an empty tank) is not.
pub(crate) fn gains(was: &[Option<Stack>], now: &[Option<Stack>]) -> std::collections::BTreeMap<u16, u32> {
    let mut n: std::collections::BTreeMap<u16, i64> = Default::default();
    now.iter().flatten().for_each(|s| *n.entry(s.item).or_default() += s.n as i64);
    was.iter().flatten().for_each(|s| *n.entry(s.item).or_default() -= s.n as i64);
    for (a, b) in was.iter().zip(now) {
        if let (Some(a), Some(b)) = (a, b) {
            if a.item != b.item && (a.n, b.n) == (1, 1) {
                *n.entry(b.item).or_default() -= 1;
            }
        }
    }
    n.into_iter().filter(|v| v.1 > 0).map(|(i, n)| (i, n as u32)).collect()
}

/// The items one may have of block `m`, the likest first: what it was built of, itself, what it drops.
fn had_as(m: u16) -> [u16; 3] {
    [engine::robots::made_of(engine::robots::planned(m)), m, BLOCKS.get(m).and_then(|d| d.drops).unwrap_or(m)]
}

/// Pick block in survival: the hotbar slot to hold for the first of `like` the slots have, and the pack's slot and count to bring there first;
/// into the slot in hand when it is empty, else the first empty one, else in exchange for what is in hand.
pub(crate) fn picked(inv: &[Slot], hand: usize, like: &[u16]) -> Option<(usize, Option<(usize, u16)>)> {
    let of = |k: &usize, i: u16| inv.get(*k).copied().flatten().is_some_and(|s| s.item == i);
    like.iter().find_map(|&i| {
        if let Some(k) = std::iter::once(hand).chain(0..items::HOTBAR).find(|k| of(k, i)) {
            return Some((k, None));
        }
        let from = (items::ROWS_AT..items::open(inv)).find(|k| of(k, i))?;
        let to = std::iter::once(hand).chain(0..items::HOTBAR).find(|&k| inv[k].is_none()).unwrap_or(hand);
        Some((to, Some((from, inv[from]?.n))))
    })
}

#[test]
fn pick_block_takes_from_the_hotbar_then_the_pack() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s: Vec<Slot> = vec![None; items::SLOTS];
    s[4] = Some(Stack::new(id("planks"), 3));
    s[items::ROWS_AT + 2] = Some(Stack::new(id("stone"), 9));
    assert_eq!(picked(&s, 0, &[id("planks")]), Some((4, None)));
    assert_eq!(picked(&s, 0, &[id("stone")]), Some((0, Some((items::ROWS_AT + 2, 9)))), "into the empty hand");
    assert_eq!(picked(&s, 4, &[id("stone")]), Some((0, Some((items::ROWS_AT + 2, 9)))), "into an empty slot, what is in hand kept");
    (0..items::HOTBAR).for_each(|k| s[k] = Some(Stack::new(id("planks"), 1)));
    assert_eq!(picked(&s, 4, &[id("stone")]), Some((4, Some((items::ROWS_AT + 2, 9)))), "in exchange");
    assert_eq!(picked(&s, 4, &[id("flint"), id("stone")]).unwrap().0, 4, "the next of what it is like");
    assert_eq!(picked(&s, 4, &[id("flint")]), None);
    // a block turned another way is had as the one it was built of
    let turned = (0..4096).filter_map(|m| BLOCKS.get(m)).find(|d| d.turn != 0 && engine::robots::made_of(d.id) != d.id && ITEMS.known(engine::robots::made_of(d.id))).expect("a turned block");
    s[items::ROWS_AT] = Some(Stack::new(engine::robots::made_of(turned.id), 1));
    assert_eq!(picked(&s, 4, &had_as(turned.id)), Some((4, Some((items::ROWS_AT, 1)))));
}

/// The card for a tool in the hotbar that comes down to a tenth of its uses (twenty at the most) between `was` and `now`: once, as it passes
/// that mark, so there is time to make the next. More uses gone at once is another tool in that slot (a drone's hotbar for one's own),
/// and so it is when the tool that lay there is still held (the pack's rows turned).
pub(crate) fn wearing(was: &[Slot], now: &[Slot]) -> Option<engine::notice::Notice> {
    use engine::notice::{Notice, Tone};
    (0..items::HOTBAR.min(was.len()).min(now.len())).find_map(|k| {
        let (before, after) = (items::left(was[k])?, items::left(now[k])?);
        let held = |s: &[Slot], t: Slot| s.iter().filter(|&&x| x == t).count();
        let item = now[k]?.item;
        let mark = (items::tool(now[k])?.uses / 10).min(20);
        let passed = was[k]?.item == item && before > mark && (1..=mark).contains(&after) && before - after < 5 && held(now, was[k]) < held(was, was[k]);
        passed.then(|| Notice::new(Tone::Care, "wear", "A tool is almost worn out", format!("{}: {after} use{} left, make another", cap(ITEMS.name(item)), if after == 1 { "" } else { "s" })))
    })
}

#[test]
fn a_tool_says_once_that_it_is_almost_worn_out() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let pick = id("copper pick");
    let uses = items::tool(Some(Stack::new(pick, 1))).unwrap().uses;
    let at = |left: u16| {
        let mut s = items::ape();
        s[2] = Some(Stack { payload: (uses - left) as u64, ..Stack::new(pick, 1) });
        s
    };
    let mark = (uses / 10).min(20);
    assert!(wearing(&at(uses), &at(mark + 1)).is_none());
    let said = wearing(&at(mark + 1), &at(mark)).unwrap();
    assert_eq!(said.todo, format!("Copper pick: {mark} uses left, make another"));
    assert!(wearing(&at(mark), &at(mark - 1)).is_none(), "once");
    // put away and taken up again, or swapped for a worn one: nothing wore
    assert!(wearing(&items::ape(), &at(3)).is_none());
    let mut other = at(uses);
    other[2] = Some(Stack::new(id("flint pick"), 1));
    assert!(wearing(&other, &at(3)).is_none());
    assert!(wearing(&at(uses), &at(3)).is_none(), "another pick");
    // the rows turned: the pick that lay there is still held, below
    let (mut up, mut down) = (at(mark + 1), at(mark));
    up[items::ROWS_AT] = at(mark)[2];
    down[items::ROWS_AT] = at(mark + 1)[2];
    assert!(wearing(&up, &down).is_none(), "turned");
    // the longest name a tool has fits the card
    for d in ITEMS.all().filter_map(|i| ITEMS.get(i)).filter(|d| d.tool.is_some()) {
        assert!(d.name.chars().count() + ": 20 uses left, make another".len() <= 60, "{}", d.name);
    }
}

/// The moves (from, to, how many) that fill the hotbar's slots used up between `was` and `now` with the next stack of the same out of
/// the pack's rows: the last block put down, the last bite eaten, a tool broken (what its last use leaves goes back in its place).
/// A stack only moved about, all of it still held, fills nothing.
pub(crate) fn refills(was: &[Slot], now: &[Slot]) -> Vec<(usize, usize, u16)> {
    let mut taken = Vec::new();
    for to in 0..items::HOTBAR.min(was.len()).min(now.len()) {
        let Some(w) = was[to] else { continue };
        let tool = items::tool(Some(w));
        let left = |s: Stack| tool.as_ref().is_some_and(|t| t.leaves == Some(s.item));
        let held = |s: &[Slot]| s.iter().flatten().filter(|s| s.item == w.item).map(|s| s.n as u32).sum::<u32>();
        if now[to].is_some_and(|s| !left(s)) || held(now) >= held(was) {
            continue;
        }
        let same = |s: Stack| s.item == w.item && (tool.is_some() || s.payload == w.payload);
        let next = (items::ROWS_AT..items::open(now).min(items::APE_SLOTS).min(now.len())).find_map(|k| now[k].filter(|s| same(*s) && !taken.iter().any(|t: &(usize, usize, u16)| t.0 == k)).map(|s| (k, to, s.n)));
        taken.extend(next);
    }
    taken
}

#[test]
fn a_used_up_slot_takes_the_next_stack_of_the_same_from_the_pack() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let s = |n: &str, k: u16| Some(Stack::new(id(n), k));
    let mut was: Vec<Slot> = vec![None; items::SLOTS];
    (was[2], was[12], was[15]) = (s("torch", 1), s("stick", 9), s("torch", 40));
    let mut now = was.clone();
    now[2] = None;
    assert_eq!(refills(&was, &now), [(15, 2, 40)], "the last torch put down");
    // two left of three: nothing yet
    let mut some = was.clone();
    some[2] = s("torch", 3);
    assert!(refills(&some, &was).is_empty());
    // moved within the pack, not used
    let mut moved = now.clone();
    moved[20] = s("torch", 1);
    assert!(refills(&was, &moved).is_empty());
    // none left in the pack
    now[15] = None;
    assert!(refills(&was, &now).is_empty());
    // a broken tool leaves its stick where it was: the next takes its place, the stick goes into the pack, however worn the next is
    let pick = id("copper pick");
    let leaves = items::tool(Some(Stack::new(pick, 1))).unwrap().leaves.expect("a copper tool leaves its stick");
    let mut was: Vec<Slot> = vec![None; items::SLOTS];
    (was[0], was[11]) = (Some(Stack::new(pick, 1)), Some(Stack { payload: 7, ..Stack::new(pick, 1) }));
    let mut now = was.clone();
    now[0] = Some(Stack::new(leaves, 1));
    let moves = refills(&was, &now);
    assert_eq!(moves, [(11, 0, 1)]);
    assert!(items::shift(&mut now, 11, None, 0, 1) && now[0].unwrap().item == pick && now[11].unwrap().item == leaves);
    // another thing picked up into the emptied slot stays
    let mut other = was.clone();
    other[0] = s("flint", 2);
    assert!(refills(&was, &other).is_empty());
}

/// The sound of `n` things picked up at once: one knock, two or three, or a rattle of them.
pub(crate) fn pickup_sound(n: u32) -> &'static str {
    match n {
        0..=1 => "pickup",
        2..=7 => "pickup.few",
        _ => "pickup.many",
    }
}

#[test]
fn a_gain_is_heard_by_its_size_and_a_move_is_not() {
    let gained = |was: &[Option<Stack>], now: &[Option<Stack>]| gains(was, now).values().sum::<u32>();
    let st = |n: &str, k| Some(Stack::new(ITEMS.named(n).unwrap(), k));
    assert_eq!(gained(&[st("stick", 3), None], &[None, st("stick", 3)]), 0, "moved, not gained");
    assert_eq!(gained(&[st("stick", 3), st("flint", 2)], &[st("stick", 5), st("flint", 1)]), 2, "a flint less hides no stick more");
    assert_eq!(gained(&[st("flint pick", 1)], &[st("stick", 1)]), 0, "a worn out tool's stick is no pick-up");
    assert_eq!([1, 2, 7, 8, 64].map(pickup_sound), ["pickup", "pickup.few", "pickup.few", "pickup.many", "pickup.many"]);
    let rows = include_str!("../../../data/sounds.toml");
    assert!(["pickup", "pickup.few", "pickup.many"].iter().all(|n| rows.contains(&format!("name = \"{n}\""))));
}

/// The block or item drawn on each of `items::TABS` (one of that tab; its first where the name is gone).
const TAB_ICONS: [&str; TABS.len()] = ["grass", "oak sapling", "granite", "malachite", "planks", "armchair", "torch", "gearbox", "flint pick", "berries", "hide pack", "copper ingot"];
fn tab_icon(k: usize) -> u16 {
    ITEMS.named(TAB_ICONS[k]).filter(|i| ITEMS.tabs[k].contains(i)).unwrap_or(ITEMS.tabs[k][0])
}

#[test]
fn every_tab_draws_an_item_of_its_own() {
    for k in 0..TABS.len() {
        assert_eq!(Some(tab_icon(k)), ITEMS.named(TAB_ICONS[k]), "{}: '{}' is not in it", TABS[k], TAB_ICONS[k]);
    }
}
/// A pile within this of the feet is shown beside the slots (the server's reach for one).
const PILE_SHOWN: f64 = 4.0;
/// The window's margin, its title row, a section's heading over its slots (ADR 0113).
const PAD: f32 = 22.0;
const TITLE_H: f32 = 50.0;
const HEAD: f32 = 24.0;
/// The list's title as a picture, where its word has no room.
const TITLE_PIC: f32 = 24.0;
/// Room between the inventory's columns.
const SEP: f32 = 20.0;
/// Survival's column of the ape: its picture's inset.
// (the worn slots in a column each side of the ape, four high: ADR 0479)
const APE_W: f32 = 2.0 * (SIZE + GAP) + 100.0;
const APE_H: f32 = 4.0 * (SIZE + GAP) - GAP;
/// The hints' text size, and each screen's (short enough to fit its window).
const HINT_PX: f32 = hud::SMALL;
const HINT_SURVIVAL: &str = "Click: lift, put, swap   Right: half, put one   Shift: across (held: every slot passed)   Wheel: one across   Q: drop   Del: bin";
/// Over the empty bin.
const BIN_SAYS: &str = "Bin: throw a stack away";
/// Over what lies in it.
const BIN_HOLDS: &str = "Gone when something else goes in";
const HINT_BLOCK: &str = "Click: lift, put  Right: half, put one  Shift: across  Wheel: one across";
/// The crafting grid's room with its arrow and output: the workbench's 3 x 3 (also a furnace's top part's
/// width), the inventory's 2 x 2.
const CRAFT_W: f32 = 3.0 * (SIZE + GAP) - GAP + 34.0 + SIZE;
const CRAFT2_W: f32 = 2.0 * (SIZE + GAP) - GAP + 34.0 + SIZE;
/// The recipe viewer, docked at the screen's right edge: its items' squares, how many a row and how many rows
/// in view (the wheel scrolls them), the squares of the recipe's pattern, the lines of text under it.
const VSIZE: f32 = 40.0;
const VGAP: f32 = 4.0;
pub(crate) const VROWS: usize = 7;
const PSIZE: f32 = 36.0; // its icon 2 px in: 32 px, from where a cube shows its whole painting
const VPAD: f32 = 16.0;
/// The viewer's width for `cols` items a row (the Item list width setting; bugs/2026-11-26_15-02-59).
fn dock_w(cols: usize) -> f32 {
    cols as f32 * (VSIZE + VGAP) - VGAP + 2.0 * VPAD
}
/// The columns a viewer whose left edge is dragged to `x` holds, its right edge at `right` (the grip's drag).
pub(crate) fn viewer_cols(right: f32, x: f32) -> f64 {
    ((right - x - 2.0 * VPAD + VGAP) / (VSIZE + VGAP)).round() as f64
}
/// The favourites' columns the list leaves room for, where the window does.
const FAVS_LEAST: usize = 2;
/// The favourites' dock: its margin when it is one item wide (else the list's).
const FPAD: f32 = 4.0;
fn fav_w(cols: usize) -> f32 {
    cols as f32 * (VSIZE + VGAP) - VGAP + 2.0 * if cols > 1 { VPAD } else { FPAD }
}
/// The recipe window's largest size.
const WIN_W: f32 = 680.0;
const WIN_H: f32 = 640.0;
/// The small text of the window's tabs, pages and Back.
const CARD_PX: f32 = hud::SMALL;
/// The Sort button's name.
const SORT: &str = "Sort";
/// The button that shows all a machine makes.
const MAKES: &str = "Recipes";
/// The button that puts the pack's rows away into the chests round about.
const STASH: &str = "Stack nearby";
/// Two clicks on a slot this close (s) are a double-click.
pub(crate) const DOUBLE_S: f32 = 0.35;
/// The hotbar's keys, slot 1 to 9: over a slot of the inventory's screen one swaps it with that hotbar slot.
const HOTBAR_KEYS: [crate::settings::Act; 9] = {
    use crate::settings::Act::*;
    [Slot1, Slot2, Slot3, Slot4, Slot5, Slot6, Slot7, Slot8, Slot9]
};
/// A chest's quick-stack button's name.
const STACK: &str = "Stack";
const TEXT_LH: f32 = 18.0;
/// A block window: the room between its own part's inset and the player's slots under it.
const OWN_GAP: f32 = 12.0;
/// The dark inset behind a block window's own part, and how far it reaches round it.
const INSET: [f32; 4] = [0.0, 0.01, 0.03, 0.45];
const INSET_PAD: f32 = 4.0;
const HINT_CREATIVE: &str = "Click: stack, put  Right: one, put one  Shift: hotbar  Wheel: more";

/// A furnace's crucible slot (ADR 0324): none (bloomery: in, fuel, out), empty (campfire: those plus crucible), or a
/// crucible holding things (second input, mould). Full while the second input or mould holds something. Driven machines
/// (a crusher on a shaft): in and out alone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pot {
    None,
    Empty,
    Full,
    Driven,
    /// A driven or wired machine with works that mix two inputs (the arc furnace's quartz and coke): its second input shows.
    DrivenTwo,
    /// No crucible, but works that mix two inputs (the bloomery's glass): the second input shows.
    Two,
    /// A formed steel boiler: its fuel only, its water comes by pipe (ADR 0430).
    Steel,
}

/// Whether the driven machine `d` runs by wire, not off a shaft (the vacuum pump).
fn by_wire(d: &engine::recipes::FurnaceDef) -> bool {
    engine::power::MACHINES.of(d.block).is_some()
}

/// What the mouse does in the cutter's view.
const CUT_HINT: &str = "Drag: look  Click: cut  Shift: layer";

/// Letters a line beside the cutter's slot has before the view begins.
fn cutter_words(l: &Layout) -> usize {
    ((l.cut_view[0] - 4.0 - (l.craft[0] + SIZE + 8.0)) / (hud::ADV * hud::SMALL)) as usize
}

/// "Put a block in" ran under the cutter's view, and the view's own hints over the shape.
#[test]
fn the_cutters_words_stand_clear_of_its_view() {
    let l = layout(1280.0, 720.0, Screen::Cutter(Block { body: 0, face: 0, pos: glam::IVec3::ZERO }), (&[], 0), (&[], 0, 8), &[], items::APE_SLOTS, None);
    let (from, right) = (l.craft[0] + SIZE + 8.0, l.cut_btns[0][0] + l.cut_btns[0][2]);
    for say in ["Put a block in", "Not a block to cut", "Granite cobble"] {
        let lines = wrap(say, cutter_words(&l));
        assert!(lines.len() <= 3 && lines.iter().all(|t| from + hud::text_width(t) < l.cut_view[0]), "{lines:?}");
    }
    let head = l.craft[0] + hud::text_width("BLOCK");
    assert!(right - hud::text_width(CUT_HINT) > head, "the hint beside the heading");
}

/// What drives a machine with no fire, for its window while it stands empty.
fn runs_on(d: &engine::recipes::FurnaceDef) -> &'static str {
    match (by_wire(d), engine::shaft::SHAFTS.of(d.block).is_some()) {
        _ if d.suns > 0.0 => "Runs on sunlight",
        _ if d.stands == Some(engine::recipes::Stands::Geyser) => "Runs on a geyser's jet",
        (true, true) => "Runs on a shaft or by wire",
        (true, false) => "Runs by wire",
        _ => "Runs on a turning shaft",
    }
}

/// A crusher and a saw mill are built long before the first power line, and their window said only "Runs by wire"; a plume catcher's spoke of a
/// shaft it does not have.
#[test]
fn a_machine_with_a_shaft_and_a_wire_names_both() {
    let of = |n: &str| runs_on(&RECIPES.furnaces[RECIPES.furnaces.iter().position(|f| ITEMS.name(f.block) == n).unwrap()]);
    assert_eq!((of("crusher"), of("plume catcher"), of("solar furnace")), ("Runs on a shaft or by wire", "Runs on a geyser's jet", "Runs on sunlight"));
    for d in RECIPES.furnaces.iter().filter(|d| d.driven || d.powered) {
        let (said, name) = (runs_on(d), ITEMS.name(d.block));
        assert!(!said.contains("shaft") || engine::shaft::SHAFTS.of(d.block).is_some(), "{name}: {said}");
        assert!(!said.contains("wire") || by_wire(d), "{name}: {said}");
    }
}

/// The room over a holder's window for the line that says how it does, two rows of it, and a row's height.
const DOING_H: f32 = 2.0 * DOING_ROW + 14.0;
const DOING_ROW: f32 = 20.0;

/// `line` in rows as wide as the window `panel`, and the box they stand in, on top of it.
fn doing_box(panel: [f32; 4], line: &str) -> (Vec<String>, [f32; 4]) {
    let rows = hud::wrap(line, ((panel[2] - 24.0) / (hud::ADV * hud::SMALL)) as usize);
    let h = rows.len() as f32 * DOING_ROW + 10.0;
    (rows, [panel[0], panel[1] - h - 4.0, panel[2], h])
}

#[test]
fn how_a_holder_does_stands_over_its_window_on_every_screen() {
    let at = Block { body: 0, face: 0, pos: glam::IVec3::ONE };
    for (w, h) in [(800.0, 600.0), (1280.0, 720.0), (1920.0, 1080.0)] {
        for open in [items::ROWS_AT, items::APE_SLOTS] {
            let l = layout(w, h, Screen::Chest(at), (&[], 0), (&[], 0, 8), &[], open, None);
            let (rows, b) = doing_box(l.panel, "Needs a cargo catcher with power, on another world or a ship over this one");
            assert!(rows.len() == 2 && b[1] >= 0.0 && b[1] + b[3] <= l.panel[1], "{w} x {h}, {open} slots: {rows:?} {b:?} over {:?}", l.panel);
            assert!((l.panel[1] + l.panel[3]) * l.k <= h, "{w} x {h}, {open} slots: the window off the screen");
        }
    }
}

/// The heading over what a chest or the like holds: what goes in one that is for something, in the room left of its buttons.
fn holds(m: u16) -> &'static str {
    match BLOCKS.get(m).and_then(|d| BLOCKS.get(d.upright())).map_or("", |d| d.name.as_str()) {
        "launch gantry" => "Rocket parts, fuel, cargo",
        "landing pad" => "What the pods bring",
        "robot station" => "Robots go in here",
        "charging bench" => "Tools and suits to charge",
        "fuel loader" => "Fuel for the ship",
        "cargo loader" => "Cargo for the ship",
        "cargo unloader" => "Cargo off the ship",
        "pod pad" => "One of each thing you want",
        "balloon burner" => "Wood, charcoal or coal",
        "hydrogen valve" => "Full hydrogen tanks",
        "supply chest" => "Robots take from here",
        "request chest" => "Top row: one of what you want",
        "storage chest" => "Robots take and bring",
        "cargo catcher" => "What the mass driver throws",
        "mass driver" => "Cargo to throw",
        "airship engine" => "Wood, charcoal or coal",
        "ship life support" | "habitat air unit" => "Oxygen tanks",
        "space elevator" => "What it needs, and cargo",
        // (a chest: its slots show it)
        _ => "",
    }
}

#[test]
fn a_window_says_what_goes_in() {
    for n in ["launch gantry", "landing pad", "robot station", "charging bench", "fuel loader", "cargo loader", "cargo unloader", "pod pad", "balloon burner", "hydrogen valve", "supply chest", "request chest", "storage chest", "cargo catcher", "mass driver", "airship engine", "ship life support", "habitat air unit", "space elevator"] {
        let m = BLOCKS.id(n);
        assert_ne!(holds(m), "", "{n}");
        // (turned too, and left of the buttons)
        let l = layout(1280.0, 720.0, Screen::Chest(Block { body: 0, face: 0, pos: glam::IVec3::ONE }), (&[], 0), (&[], 0, 8), &[], items::SLOTS, None);
        assert!(l.craft[0] + hud::text_width(holds(m)) < l.chest_sort[0] - 6.0, "{n}: {}", holds(m));
    }
    assert_eq!(holds(BLOCKS.id("chest")), "");
}

/// The slots the window of the furnace `f` (its row `d`) shows.
fn pot(d: &engine::recipes::FurnaceDef, f: &engine::furnace::Furnace) -> Pot {
    use engine::furnace::{IN, IN2, MOULD, OUT};
    // a slot that holds something always shows, so nothing is ever out of reach (the review: the crucible
    // taken out, or a save from before ADR 0324 with things there)
    let held = f.slots[IN2].is_some() || f.slots[MOULD].is_some();
    match (d.crucible.is_some(), f.crucible(d)) {
        _ if (d.driven || d.powered) && f.mixes(d, &RECIPES, None) => Pot::DrivenTwo,
        _ if d.driven || d.powered => Pot::Driven,
        // (a generator takes fuel alone; what a fuel leaves shows its slot: [draft])
        _ if (engine::boiler::formed(d.block) || d.generates) && !held && f.slots[IN].or(f.slots[OUT]).is_none() => Pot::Steel,
        (true, true) => Pot::Full,
        (false, _) if f.slots[MOULD].is_none() && f.mixes(d, &RECIPES, None) => Pot::Two,
        _ if held => Pot::Full,
        (true, false) => Pot::Empty,
        _ => Pot::None,
    }
}

/// The inputs and outputs the window of the furnace `f` (its row `d`) shows ([draft]): as many as a work it can run
/// takes and gives, and any slot that holds something, so nothing is ever out of reach.
fn more(d: &engine::recipes::FurnaceDef, f: &engine::furnace::Furnace) -> (u8, u8) {
    use engine::furnace::{INS, OUT2, OUT3};
    let (i, o) = f.needs(d, &RECIPES);
    let held = |k: usize| f.slots.get(k).copied().flatten().is_some();
    let o = if held(OUT3) { 3 } else if held(OUT2) { o.max(2) } else { o };
    (INS.iter().rposition(|&k| held(k)).map_or(i, |p| i.max(p + 1)) as u8, o as u8)
}

/// Which window is open: creative's grid, survival's own inventory, or a block's window (the developer,
/// 2026-11-17: a block's window apart from the inventory). A block's window is its own top part over the pack's
/// rows and the hotbar; a new kind adds a variant, its arm in `top`, and its drawing in `App::top_draw`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Screen {
    Creative,
    Inventory,
    Bench,
    /// A furnace (ADR 0141): its block, its crucible (ADR 0324), which says which slots it shows, and how many inputs and
    /// outputs its works take ([draft]: `more`), which says whether the third input and the second and third out show.
    Furnace(Block, Pot, (u8, u8)),
    /// A chest (lane C): its `items::CHEST_SLOTS` slots in rows of nine.
    Chest(Block),
    /// A BlockCutter (ADR 0420): its input slot (the crafting grid's first cell), the presets and designs, the view
    /// of the shape, its buttons and the design's name.
    Cutter(Block),
}

/// The cutter's rows of presets and designs shown at once, a row's height, the view's side.
pub(crate) const CUT_ROWS: usize = 5;
const CUT_ROW_H: f32 = 40.0;
const CUT_VIEW: f32 = 240.0;

/// Screen parts in UI pixels: each slot with its holder and index (creative's grid: item id), the tabs (an icon each),
/// the panel; a click outside the panel and the viewer closes.
#[derive(Default, Clone)]
pub(crate) struct Layout {
    pub spots: Vec<(Holder, u16, [f32; 4])>,
    pub tabs: Vec<[f32; 4]>,
    pub panel: [f32; 4],
    /// The line of hints under the slots, as wide as its text.
    pub hint: [f32; 4],
    /// The inventory and creative: the ape's picture, its clothes under it.
    pub ape: [f32; 4],
    /// Survival: the pack's rows (three rows' room); creative: the grid and its scrollbar.
    pub rows: [f32; 4],
    /// The inventory: the pile's room. All: the hotbar's row.
    pub ground: [f32; 4],
    pub hot: [f32; 4],
    /// The crafting grid's room (cells are spots of `items::CRAFT_AT`) and the output square; a furnace's top part.
    pub craft: [f32; 4],
    pub out: [f32; 4],
    /// A block window: the inset behind its own part.
    pub own: [f32; 4],
    /// The item list docked right (JEI's ingredient list): its room, its search field at the foot, each item in
    /// view with its square, the room they fill, and the pages' arrows (before, next) in its title row.
    pub dock: [f32; 4],
    pub search: [f32; 4],
    pub list: Vec<(u16, [f32; 4])>,
    pub view: [f32; 4],
    pub list_pages: [[f32; 4]; 2],
    /// The list's title, where the room beside the pages' arrows holds it (none four items wide).
    pub list_title: [f32; 4],
    /// The list's rows of items in view, its items a row, and the grip on its left edge that drags its width.
    pub vrows: usize,
    pub cols: usize,
    pub grip: [f32; 4],
    /// The favourites docked left (JEI's bookmarks): its room, its items a row, each favourite in view.
    pub fav_dock: [f32; 4],
    pub fcols: usize,
    pub favs: Vec<(u16, [f32; 4])>,
    /// The recipe window in the middle (`win_layout`; JEI's recipe screen): room, item icon in the header, Recipes and
    /// Uses tabs, Back, close, category tabs along the top, catalysts down the left, name line with page arrows, rows'
    /// room with scrollbar, row height, rows that fit.
    pub win: [f32; 4],
    pub win_icon: [f32; 4],
    pub win_tabs: [[f32; 4]; 3],
    /// The Plan's buttons for less and more a minute, and the room of the amount between them.
    pub plan_by: [[f32; 4]; 3],
    pub win_back: [f32; 4],
    pub win_close: [f32; 4],
    pub cat_tabs: Vec<[f32; 4]>,
    pub catalysts: Vec<[f32; 4]>,
    pub win_name: [f32; 4],
    pub win_pages: [[f32; 4]; 2],
    pub body: [f32; 4],
    pub bar: [f32; 4],
    pub row_h: f32,
    pub fit: usize,
    /// A furnace's window (ADR 0141), in its top part: its heat bar, the line of what its mould casts under it (its
    /// slots are spots of `Holder::Furnace`, the output's at `out`).
    pub heat: [f32; 4],
    /// The Sort button at the right end of the pack's heading (the developer, 2026-11-30); none in creative.
    pub sort: [f32; 4],
    /// "Stack nearby", left of Sort, in the inventory alone (`App::stash`).
    pub stash: [f32; 4],
    /// A chest's Sort, left of its Stack (bugs/2026-11-30_20-24-43).
    pub chest_sort: [f32; 4],
    /// A chest's Name button at the right end of the title row, and the field its name is typed into, left of it.
    pub name: [f32; 4],
    pub name_field: [f32; 4],
    /// A chest's Stack button at the right end of its heading: the pack's items it holds moved in (2026-11-30).
    pub stack: [f32; 4],
    /// A machine's Recipes button at the right end of its title: all it makes (`App::makes`).
    pub makes: [f32; 4],
    /// A cutter's rows of presets and designs, its view, its buttons (`cutter::BUTTONS`) and its name field.
    pub cut_rows: Vec<[f32; 4]>,
    pub cut_view: [f32; 4],
    pub cut_btns: Vec<[f32; 4]>,
    pub cut_name: [f32; 4],
    /// UI pixels a pixel of this layout: below 1 where the window would not fit the UI, so the whole screen is
    /// drawn smaller (every part above is in the layout's pixels; the pointer is divided by it).
    pub k: f32,
}

/// Whether the wheel turned up over slot `into` takes from slot `from`, whose shift-click goes to `across`: from
/// where a shift-click would send `into`'s kind of slot (the same holder; of the ape's, the hotbar or the rows as
/// `into` is), and a crafting cell from the ape's hotbar and rows.
fn wheel_pulls(from: (Holder, u16), across: Option<(Holder, u16)>, into: (Holder, u16)) -> bool {
    let hot = |s: (Holder, u16)| (s.1 as usize) < items::HOTBAR;
    let cell = |s: (Holder, u16)| s.0 == Holder::Ape && s.1 as usize >= CRAFT_AT;
    if cell(into) {
        return from.0 == Holder::Ape && !cell(from);
    }
    across.is_some_and(|to| to.0 == into.0 && !cell(to) && (into.0 != Holder::Ape || hot(to) == hot(into)))
}

#[test]
fn the_wheel_pulls_from_where_a_shift_click_would_send() {
    let (ape, b) = (Holder::Ape, Block { body: 0, face: 0, pos: glam::IVec3::ZERO });
    let (hot, row, cell) = ((ape, 2), (ape, items::ROWS_AT as u16 + 3), (ape, CRAFT_AT as u16));
    // into the hotbar from the rows, whose shift-click goes to the hotbar; not from another hotbar slot
    assert!(wheel_pulls(row, Some((ape, 0)), hot));
    assert!(!wheel_pulls((ape, 5), Some(row), hot));
    // into a crafting cell from the pack, whatever its shift-click does; never from another cell
    assert!(wheel_pulls(row, None, cell) && wheel_pulls(hot, Some(row), cell));
    assert!(!wheel_pulls((ape, CRAFT_AT as u16 + 1), Some(hot), cell));
    // into a chest from the ape, into the ape from the chest
    assert!(wheel_pulls(row, Some((Holder::Chest(b), 4)), (Holder::Chest(b), 0)));
    assert!(wheel_pulls((Holder::Chest(b), 4), Some(row), (ape, items::ROWS_AT as u16)));
    assert!(!wheel_pulls((Holder::Chest(b), 4), Some(row), hot));
}

pub(crate) fn inside(b: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]
}

/// A block window's own part at (x, y), its slots and boxes put in `l`; its width and height.
fn top(screen: Screen, x: f32, y: f32, l: &mut Layout) -> (f32, f32) {
    let step = SIZE + GAP;
    let y0 = y + HEAD;
    match screen {
        Screen::Bench => {
            l.craft = [x, y0, 3.0 * step - GAP, 3.0 * step - GAP];
            for k in 0..items::CRAFT {
                l.spots.push((Holder::Ape, (items::CRAFT_AT + k) as u16, [x + (k % 3) as f32 * step, y0 + (k / 3) as f32 * step, SIZE, SIZE]));
            }
            l.out = [x + 3.0 * step - GAP + 34.0, y0 + (l.craft[3] - SIZE) / 2.0, SIZE, SIZE];
            (CRAFT_W, HEAD + l.craft[3])
        }
        Screen::Furnace(b, pot, (ins, outs)) => {
            use engine::furnace::{CRUCIBLE, FUEL, IN, IN2, IN3, IN4, IN5, IN6, MOULD, OUT, OUT2, OUT3};
            l.craft = [x, y0, CRAFT_W, 3.0 * step - GAP];
            // (three inputs side by side leave the arrow no room)
            l.out = [x + CRAFT_W - SIZE + if ins >= 3 { 30.0 } else { 0.0 }, y0, SIZE, SIZE];
            // the two inputs side by side, the arrow to the out slot; the fuel under them; the crucible right of the out
            // and the mould under it, beside the fuel (the second input and the mould only with a crucible in: ADR 0324).
            // The row between them is free for the line that says what the machine does or lacks.
            let full = pot == Pot::Full;
            let pots = !matches!(pot, Pot::None | Pot::Driven | Pot::DrivenTwo | Pot::Two | Pot::Steel);
            // (clear of Out by its heading, wider than the slot)
            let pot_x = l.out[0] + SIZE + 34.0;
            for (k, at, shown) in [(IN, [x, y0], pot != Pot::Steel), (IN2, [x + step, y0], full || matches!(pot, Pot::Two | Pot::DrivenTwo)), (CRUCIBLE, [pot_x, y0], pots), (MOULD, [pot_x, y0 + 2.0 * step], full), (FUEL, [x, y0 + 2.0 * step], !matches!(pot, Pot::Driven | Pot::DrivenTwo)), (OUT, [l.out[0], l.out[1]], pot != Pot::Steel),
                // ([draft] several inputs and outputs: the third input beside the second, the second and third out right of
                // the first, where a machine shows no crucible. shortcut: a crucible's fire with several outputs would
                // lay them over it; none has any)
                (IN3, [x + 2.0 * step, y0], ins >= 3),
                // (an assembler's fourth to sixth under the first three)
                (IN4, [x, y0 + step], ins >= 4),
                (IN5, [x + step, y0 + step], ins >= 5),
                (IN6, [x + 2.0 * step, y0 + step], ins >= 6),
                (OUT2, [l.out[0] + step, y0], outs >= 2),
                (OUT3, [l.out[0] + 2.0 * step, y0], outs >= 3)] {
                if shown {
                    l.spots.push((Holder::Furnace(b), k as u16, [at[0], at[1], SIZE, SIZE]));
                }
            }
            let w = if pots { pot_x + SIZE + 44.0 } else { l.out[0] + SIZE + (outs.max(1) - 1) as f32 * step } - x;
            l.heat = [x, y0 + 3.0 * step - GAP + 14.0, w, 10.0];
            // and the mould's cast's line under it (ADR 0323: the mould is the shape, nothing to choose)
            (w, l.heat[1] + 40.0 - y)
        }
        Screen::Chest(b) => {
            l.craft = [x, y0, COLS as f32 * step - GAP, (items::CHEST_SLOTS / COLS) as f32 * step - GAP];
            for k in 0..items::CHEST_SLOTS {
                l.spots.push((Holder::Chest(b), k as u16, [x + (k % COLS) as f32 * step, y0 + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            let w = STACK.len() as f32 * hud::ADV * CARD_PX + 16.0;
            l.stack = [l.craft[0] + l.craft[2] - w, y0 - HEAD, w, 20.0];
            let sw = SORT.len() as f32 * hud::ADV * CARD_PX + 16.0;
            l.chest_sort = [l.stack[0] - 8.0 - sw, y0 - HEAD, sw, 20.0];
            (l.craft[2], HEAD + l.craft[3])
        }
        Screen::Cutter(_) => {
            // Input over the list at the left, the view in the middle with its name under it, buttons down the right.
            let w = COLS as f32 * step - GAP;
            let h = CUT_VIEW + 8.0 + 24.0;
            l.craft = [x, y0, w, h];
            l.spots.push((Holder::Ape, CRAFT_AT as u16, [x, y0, SIZE, SIZE]));
            let lw = 150.0;
            let ly = y0 + SIZE + 10.0;
            l.cut_rows = (0..CUT_ROWS).map(|k| [x, ly + k as f32 * CUT_ROW_H, lw, CUT_ROW_H - 4.0]).collect();
            l.cut_view = [x + lw + 12.0, y0, CUT_VIEW, CUT_VIEW];
            l.cut_name = [l.cut_view[0], y0 + CUT_VIEW + 8.0, CUT_VIEW, 24.0];
            let bx = l.cut_view[0] + CUT_VIEW + 12.0;
            let bh = (h + 4.0) / crate::cutter::BUTTONS.len() as f32;
            l.cut_btns = (0..crate::cutter::BUTTONS.len()).map(|k| [bx, y0 + k as f32 * bh, x + w - bx, bh - 4.0]).collect();
            (w, HEAD + h)
        }
        Screen::Creative | Screen::Inventory => (0.0, 0.0),
    }
}

/// Screen on a `lw` x `lh` UI: recipe viewer docked right (`dock`'s items), the window in the room left of it.
/// Creative: title, ape over clothes, Pack slot and offhand | categories | `grid`'s items with a scrollbar over the
/// worn pack's rows and hotbar. Else the inventory: ape over worn slot | rows the worn pack opens (`open`,
/// `items::open`) over the hotbar | a pile's 4 slots over the 2 x 2 and output; a block's window, its own part (`top`)
/// over pack rows and hotbar.
pub(crate) fn layout(lw: f32, lh: f32, screen: Screen, (grid, scroll): (&[u16], usize), (dock, dock_scroll, cols): (&[u16], usize, usize), favs: &[u16], open: usize, pile: Option<Block>) -> Layout {
    let step = SIZE + GAP;
    let wide = COLS as f32 * step - GAP;
    let vstep = VSIZE + VGAP;
    let mut l = Layout::default();
    // the ape's rows and a frame pack's (five rows' room, ADR 0288) over the hotbar
    let most = ((items::APE_SLOTS - items::ROWS_AT) / COLS) as f32;
    let pack_h = HEAD + most * step - GAP + 20.0 + HEAD + SIZE;
    let (tw, th) = top(screen, 0.0, 0.0, &mut Layout::default());
    // a block's window shows only the rows the worn pack opens (none: the hotbar alone under the block's part)
    let n_rows = open.saturating_sub(items::ROWS_AT).div_ceil(COLS) as f32;
    let rows_h = if n_rows == 0.0 { 0.0 } else { HEAD + n_rows * step - GAP + 20.0 };
    // the content's width and height under the title row (the hint's line under that)
    let (iw, ih) = match screen {
        Screen::Creative => (APE_W + SEP + SIDE_W + SIDE_GAP + wide + 14.0, GRID_ROWS as f32 * step - GAP + 40.0 + rows_h + SIZE),
        Screen::Inventory => (APE_W + SEP + wide + SEP + CRAFT2_W, pack_h),
        _ => (wide, INSET_PAD + th + INSET_PAD + OWN_GAP + rows_h + HEAD + SIZE),
    };
    // (room for the mouse's outline only: its hints show over it on hover)
    let (pw, ph) = (iw + 2.0 * PAD, TITLE_H + ih + 18.0 + 20.0 + 10.0);
    // Item list width and height its parts need: as many items a row as asked, as many as fit beside the window, at
    // least 4 (the setting's least); the window is never drawn smaller for the list.
    let cols = cols.min(((lw - pw - 16.0 - fav_w(FAVS_LEAST) - 2.0 * VPAD + VGAP) / vstep).floor().max(4.0) as usize);
    let (dw, dh) = (dock_w(cols), TITLE_H + VROWS as f32 * vstep - VGAP + 8.0 + 30.0 + VPAD);
    // a UI too small for the window (a small window at a large interface scale) draws all of it smaller, so every
    // slot stays on the screen and takes its click
    // (over a holder's window two lines' room for how it does)
    let band = if matches!(screen, Screen::Chest(_)) { DOING_H } else { 0.0 };
    l.k = (lw / (pw + 16.0 + dw + fav_w(1))).min(lh / ((ph + band).max(dh) + 16.0)).min(1.0);
    let (lw, lh) = (lw / l.k, lh / l.k);
    // the favourites as wide as the list, or as the room left of the window lets them
    let fcols = (1..=cols).rev().find(|&c| fav_w(c) <= lw - pw - 16.0 - dw).unwrap_or(1);
    let fw = fav_w(fcols);
    // the window in the middle of the room between the favourites and the list
    let (left, top_y) = ((fw + (lw - dw - fw - pw) / 2.0).floor(), ((lh - ph - band) / 2.0).max(8.0).floor() + band);
    l.panel = [left, top_y, pw, ph];
    if matches!(screen, Screen::Furnace(..)) {
        let w = MAKES.len() as f32 * hud::ADV * CARD_PX + 16.0;
        l.makes = [left + pw - PAD - w, top_y + 15.0, w, 20.0];
    }
    if matches!(screen, Screen::Chest(_)) {
        let w = crate::labels::BUTTON.len() as f32 * hud::ADV * CARD_PX + 16.0;
        l.name = [left + pw - PAD - w, top_y + 15.0, w, 20.0];
        l.name_field = [left + PAD + 8.0, top_y + 11.0, l.name[0] - 8.0 - (left + PAD + 8.0), 28.0];
    }
    let (x0, ct) = (left + PAD, top_y + TITLE_H);
    let (hx, hot_y);
    match screen {
        Screen::Creative => {
            // the ape over its clothes, the Pack slot and the offhand in a column at the left, as the inventory's
            // (the developer, 2026-12-09: down the grid's side they were not seen; bugs/2026-11-26_14-45-38,
            // bugs/2026-12-08_21-01-40 and ADR 0321 put them in creative)
            l.ape = [x0, ct + HEAD, APE_W, APE_H];
            // the categories: a row each down the grid's left (the developer, 2026-12-09: bare icons over the grid
            // were "not the best")
            let sx = x0 + APE_W + SEP;
            l.tabs = (0..TABS.len()).map(|k| [sx, ct + k as f32 * SIDE_STEP, SIDE_W, SIDE_ROW]).collect();
            // (the grid and its scrollbar)
            let mx = sx + SIDE_W + SIDE_GAP;
            l.rows = [mx, ct, wide + 14.0, GRID_ROWS as f32 * step - GAP];
            for (k, id) in grid.iter().skip(scroll * COLS).take(GRID_ROWS * COLS).enumerate() {
                l.spots.push((Holder::Grid, *id, [mx + (k % COLS) as f32 * step, ct + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            // the worn pack's rows under it and the hotbar under those
            let pack_y = ct + l.rows[3] + 40.0;
            for k in 0..open.saturating_sub(items::ROWS_AT) {
                l.spots.push((Holder::Ape, (items::ROWS_AT + k) as u16, [mx + (k % COLS) as f32 * step, pack_y + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            (hx, hot_y) = (mx, pack_y + rows_h);
        }
        Screen::Inventory => {
            l.ape = [x0, ct + HEAD, APE_W, APE_H];
            let mx = x0 + APE_W + SEP;
            l.rows = [mx, ct + HEAD, wide, most * step - GAP];
            (hx, hot_y) = (mx, l.rows[1] + l.rows[3] + 20.0 + HEAD);
            // the pile over the 2 x 2
            let cx = mx + wide + SEP;
            l.ground = [cx, ct + HEAD, 2.0 * step - GAP, 2.0 * step - GAP];
            if let Some(b) = pile {
                for k in 0..items::PILE_SLOTS {
                    l.spots.push((Holder::Pile(b), k as u16, [l.ground[0] + (k % 2) as f32 * step, l.ground[1] + (k / 2) as f32 * step, SIZE, SIZE]));
                }
            }
            l.craft = [cx, l.ground[1] + l.ground[3] + 20.0 + HEAD, 2.0 * step - GAP, 2.0 * step - GAP];
            for (n, k) in (0..items::CRAFT).filter(|&k| items::in_two(k)).enumerate() {
                l.spots.push((Holder::Ape, (items::CRAFT_AT + k) as u16, [cx + (n % 2) as f32 * step, l.craft[1] + (n / 2) as f32 * step, SIZE, SIZE]));
            }
            l.out = [cx + 2.0 * step - GAP + 34.0, l.craft[1] + (l.craft[3] - SIZE) / 2.0, SIZE, SIZE];
            // the bin in the corner under the output, level with the hotbar
            l.spots.push((Holder::Bin, 0, [l.out[0], hot_y, SIZE, SIZE]));
        }
        _ => {
            top(screen, x0 + ((wide - tw) / 2.0).floor(), ct + INSET_PAD, &mut l);
            l.own = [x0, ct, wide, INSET_PAD + th + INSET_PAD];
            let under = ct + l.own[3] + OWN_GAP;
            l.rows = [x0, under + HEAD, wide, (n_rows * step - GAP).max(0.0)];
            (hx, hot_y) = (x0, under + rows_h + HEAD);
        }
    }
    // what is worn round the ape (ADR 0298, 0479, 0481; the developer's picture, 2026-12-17): the clothes down its left, head to feet,
    // the armour down its right level with what it goes over; the pack under the armour, the offhand left of the hotbar (the developer,
    // 2026-12-17), the readings under the clothes
    if l.ape[2] > 0.0 {
        // (in creative level with the hotbar but in the ape's column: left of it are the categories)
        let ox = if screen == Screen::Creative { x0 } else { hx - SEP - SIZE };
        l.spots.push((Holder::Ape, items::OFFHAND as u16, [ox, hot_y, SIZE, SIZE]));
        let right = x0 + APE_W - SIZE;
        for k in 0..items::WEAR.len() {
            let (x, row) = if k < 4 { (x0, k) } else { (right, [1, 2, 0, 3][k - 4]) };
            l.spots.push((Holder::Ape, items::wear_slot(k) as u16, [x, l.ape[1] + row as f32 * step, SIZE, SIZE]));
        }
        l.spots.push((Holder::Ape, items::WORN as u16, [right, l.ape[1] + l.ape[3] + 24.0, SIZE, SIZE]));
    }
    if screen != Screen::Creative {
        for k in 0..open.saturating_sub(items::ROWS_AT) {
            l.spots.push((Holder::Ape, (items::ROWS_AT + k) as u16, [l.rows[0] + (k % COLS) as f32 * step, l.rows[1] + (k / COLS) as f32 * step, SIZE, SIZE]));
        }
        if open > items::ROWS_AT {
            let w = SORT.len() as f32 * hud::ADV * CARD_PX + 16.0;
            l.sort = [l.rows[0] + l.rows[2] - w, l.rows[1] - HEAD, w, 20.0];
            if screen == Screen::Inventory {
                let w = STASH.len() as f32 * hud::ADV * CARD_PX + 16.0;
                l.stash = [l.sort[0] - 8.0 - w, l.sort[1], w, 20.0];
            }
        }
    }
    // the item list (JEI's ingredient list): the title with the pages' arrows at its right, the items, the search
    // at the foot; the recipes are the window's (`win_layout`)
    l.dock = [lw - dw, 0.0, dw, lh];
    let (vx, vw) = (lw - dw + VPAD, dw - 2.0 * VPAD);
    l.search = [vx, lh - VPAD - 30.0, vw, 30.0];
    // as many rows of items as the screen's height holds, VROWS at the least (a long list, as JEI's,
    // bugs/2026-11-25_20-03-16)
    l.vrows = ((l.search[1] - 8.0 - TITLE_H + VGAP) / vstep).floor().max(VROWS as f32) as usize;
    l.view = [vx, TITLE_H, vw, l.vrows as f32 * vstep - VGAP];
    // a scroll from a narrower viewer kept inside the list (the review)
    let dock_scroll = dock_scroll.min(dock.len().div_ceil(cols).saturating_sub(l.vrows));
    for (k, &id) in dock.iter().skip(dock_scroll * cols).take(l.vrows * cols).enumerate() {
        l.list.push((id, [vx + (k % cols) as f32 * vstep, l.view[1] + (k / cols) as f32 * vstep, VSIZE, VSIZE]));
    }
    l.cols = cols;
    l.grip = [lw - dw - 5.0, 0.0, 10.0, lh];
    l.list_pages = [[vx + vw - 18.0 - 64.0 - 18.0, 14.0, 18.0, 20.0], [vx + vw - 18.0, 14.0, 18.0, 20.0]];
    let title_w = 14.0 + 7.0 * hud::ADV * hud::PX;
    // (no room for the word: a picture, `viewer_draw`)
    let title_w = if vx + title_w + 8.0 <= l.list_pages[0][0] { title_w } else { TITLE_PIC };
    if vx + title_w + 4.0 <= l.list_pages[0][0] {
        l.list_title = [vx, 13.0, title_w, 24.0];
    }
    // the favourites (JEI's bookmarks), the list's mirror at the left edge: as many as fit
    // shortcut: no scroll of the favourites; more than fit are kept but not shown, when players keep so many
    l.fav_dock = [0.0, 0.0, fw, lh];
    l.fcols = fcols;
    let fx = (fw - (fcols as f32 * vstep - VGAP)) / 2.0;
    let frows = ((lh - TITLE_H - 8.0 + VGAP) / vstep).floor().max(0.0) as usize;
    for (k, &id) in favs.iter().take(frows * fcols).enumerate() {
        l.favs.push((id, [fx + (k % fcols) as f32 * vstep, TITLE_H + (k / fcols) as f32 * vstep, VSIZE, VSIZE]));
    }
    l.hot = [hx, hot_y, wide, SIZE];
    for k in 0..items::HOTBAR {
        l.spots.push((Holder::Ape, k as u16, [hx + k as f32 * step, hot_y, SIZE, SIZE]));
    }
    let hints = hint_lines(hint_of(screen), iw);
    let hw = hints.iter().map(|h| h.chars().count()).max().unwrap_or(0) as f32 * hud::ADV * HINT_PX;
    // (the mouse's outline's row: the width is its hints', shown over it on hover)
    l.hint = [x0, ct + ih + 18.0, hw, 20.0];
    l
}

/// `l` for the slots `inv` of a player drone: it wears no clothes or armour (what was put on it before can still be taken off).
fn drones(l: &mut Layout, inv: &[Slot]) {
    let worn = items::worn_slots();
    l.spots.retain(|s| s.0 != Holder::Ape || !worn.contains(&(s.1 as usize)) || inv.get(s.1 as usize).copied().flatten().is_some());
}

/// The recipe window (JEI's recipe screen) laid by a `layout`'s `l`, centred between the two docks: header (icon, name,
/// Recipes and Uses tabs, Back, close), `cats` category tabs along the top, `catalysts` down the left, the name line
/// with page arrows, and `fit` rows of category `cat`'s height.
pub(crate) fn win_layout(l: &mut Layout, cats: usize, catalysts: usize, cat: Option<Cat>) {
    let sh = l.dock[3];
    let (a, b) = (l.fav_dock[0] + l.fav_dock[2], l.dock[0]);
    let (w, h) = ((b - a - 24.0).min(WIN_W).floor(), (sh - 32.0).min(WIN_H).floor());
    let (x, y) = ((a + (b - a - w) / 2.0).floor(), ((sh - h) / 2.0).floor());
    l.win = [x, y, w, h];
    let tw = |s: &str| s.len() as f32 * hud::ADV * CARD_PX + 12.0;
    l.win_icon = [x + 16.0, y + 8.0, 32.0, 32.0];
    l.win_close = [x + w - 16.0 - 24.0, y + 12.0, 24.0, 24.0];
    l.win_back = [l.win_close[0] - 8.0 - tw("< Back"), y + 14.0, tw("< Back"), 20.0];
    let plan = [l.win_back[0] - 12.0 - tw("Plan"), y + 14.0, tw("Plan"), 20.0];
    let uses = [plan[0] - 4.0 - tw("Uses"), y + 14.0, tw("Uses"), 20.0];
    l.win_tabs = [[uses[0] - 4.0 - tw("Recipes"), y + 14.0, tw("Recipes"), 20.0], uses, plan];
    let n = tw("1200 a minute");
    l.plan_by = [[x + 16.0, y + 62.0, 28.0, 24.0], [x + 16.0 + 28.0 + n, y + 62.0, 28.0, 24.0], [x + 16.0 + 28.0, y + 62.0, n, 24.0]];
    // (narrower where a category a machine has outgrown the window)
    let step = ((w - 28.0) / cats.max(1) as f32).min(46.0).floor();
    l.cat_tabs = (0..cats).map(|k| [x + 16.0 + k as f32 * step, y + 56.0, step - 4.0, 38.0]).collect();
    // the catalysts' column at the left under the tabs, the name line and the rows right of it
    let top = y + 132.0;
    let cx = x + 16.0 + VSIZE + 16.0;
    let fitc = ((y + h - 12.0 - top + VGAP) / (VSIZE + VGAP)).floor().max(0.0) as usize;
    l.catalysts = (0..catalysts.min(fitc)).map(|k| [x + 16.0, top + k as f32 * (VSIZE + VGAP), VSIZE, VSIZE]).collect();
    let right = x + w - 16.0;
    l.win_pages = [[right - 18.0 - 64.0 - 18.0, y + 100.0, 18.0, 20.0], [right - 18.0, y + 100.0, 18.0, 20.0]];
    l.win_name = [cx, y + 100.0, l.win_pages[0][0] - 8.0 - cx, 20.0];
    l.body = [cx, top, right - cx, y + h - 12.0 - top];
    l.bar = [right - 3.0, top, 3.0, l.body[3]];
    l.row_h = row_h(cat);
    l.fit = ((l.body[3] / l.row_h).floor() as usize).max(1);
}

/// The two squares of the Plan's `k`th row in view: its item's and its machine's.
fn plan_row(l: &Layout, k: usize) -> [[f32; 4]; 2] {
    let (x, y) = (l.win[0] + 16.0, l.body[1] + k as f32 * l.row_h + 8.0);
    let half = ((l.bar[0] - x) / 2.0).floor();
    [[x, y, PSIZE, PSIZE], [x + half, y, PSIZE, PSIZE]]
}

/// A row's height in the window: its grid's (a work's one line, the hand's 2 x 2, the bench's 3 x 3) and a margin.
fn row_h(cat: Option<Cat>) -> f32 {
    let rows = match cat {
        Some(Cat::Bench) => 3.0,
        Some(Cat::Hand) => 2.0,
        _ => 1.0,
    };
    rows * (PSIZE + VGAP) - VGAP + 16.0
}

/// The boxes of the window's `k`th visible row for a card of `cat`: its 3 x 3 squares (a work's in the first row), its
/// output, the station it needs, its text, and Fill ("+") at its lower right.
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct RowBoxes {
    pub cells: [[f32; 4]; 9],
    pub out: [f32; 4],
    /// A work's second and third outputs, right of its first ([draft]).
    pub more: [[f32; 4]; 2],
    pub station: [f32; 4],
    pub text: [f32; 4],
    pub fill: [f32; 4],
    /// Its pin: over Fill, or in its place on a work's row, which has none.
    pub pin: [f32; 4],
}

pub(crate) fn row_boxes(l: &Layout, k: usize, cat: Cat, outs: usize) -> RowBoxes {
    let s = PSIZE + VGAP;
    let (g, rows) = match cat {
        Cat::Hand => (2.0, 2.0),
        Cat::Bench => (3.0, 3.0),
        Cat::Fire(_) | Cat::Crucible | Cat::Machine(_) => (3.0, 1.0),
    };
    let (x, y) = (l.body[0] + 8.0, l.body[1] + k as f32 * l.row_h + 8.0);
    let mut r = RowBoxes::default();
    for (j, c) in r.cells.iter_mut().enumerate() {
        *c = [x + (j % 3) as f32 * s, y + (j / 3) as f32 * s, PSIZE, PSIZE];
    }
    let gh = rows * s - VGAP;
    r.out = [x + g * s - VGAP + 40.0, y + (gh - PSIZE) / 2.0, PSIZE, PSIZE];
    for (k, m) in r.more.iter_mut().enumerate() {
        *m = [r.out[0] + (k + 1) as f32 * s, r.out[1], PSIZE, PSIZE];
    }
    // (a work's row with more outputs makes room for them: its text, narrower, wraps)
    let last = [r.out, r.more[0], r.more[1]][outs.clamp(1, 3) - 1];
    r.station = [last[0] + PSIZE + 16.0, r.out[1], PSIZE, PSIZE];
    let right = l.body[0] + l.body[2] - l.bar[2] - 2.0;
    r.fill = [right - 8.0 - 20.0, y + gh - 20.0, 20.0, 20.0];
    r.pin = if rows > 1.0 { [r.fill[0], y, 20.0, 20.0] } else { r.fill };
    let tx = r.station[0] + PSIZE + 12.0;
    r.text = [tx, y, r.fill[0] - 8.0 - tx, PSIZE];
    r
}

/// How many outputs a card's row shows: a work's, three at most.
fn outs_of(card: Card) -> usize {
    match card {
        Card::Work(i) => RECIPES.works[i].outputs().count().min(3),
        Card::Craft(_) => 1,
    }
}

/// The cells a row of `cat` draws: the hand's 2 x 2, the bench's 3 x 3, a work's line of three.
fn used_cells(cat: Cat) -> &'static [usize] {
    match cat {
        Cat::Hand => &[0, 1, 3, 4],
        Cat::Bench => &[0, 1, 2, 3, 4, 5, 6, 7, 8],
        Cat::Fire(_) | Cat::Crucible | Cat::Machine(_) => &[0, 1, 2],
    }
}

#[test]
fn the_recipe_window_fits_between_the_docks_its_parts_apart() {
    let grid: Vec<u16> = ITEMS.tabs[0].clone();
    let pile = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let within = |o: [f32; 4], b: [f32; 4]| inside(o, (b[0], b[1])) && inside(o, (b[0] + b[2] - 1.0, b[1] + b[3] - 1.0));
    let over = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    let n_fires = fires().len();
    let n_machines = machines().len();
    for (lw, lh) in [(640.0 / 3.0, 120.0), (1280.0 / 1.5, 480.0), (1280.0, 720.0), (1600.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        for screen in [Screen::Creative, Screen::Inventory, Screen::Bench, Screen::Furnace(pile, Pot::Full, (2, 1)), Screen::Chest(pile)] {
            for cat in [Cat::Hand, Cat::Bench, Cat::Fire(0), Cat::Fire(n_fires)].into_iter().chain(machines().into_iter().map(Cat::Machine)) {
                let mut l = layout(lw, lh, screen, (&grid, 0), (&grid, 0, 8), &grid[..3], items::APE_SLOTS, Some(pile));
                win_layout(&mut l, 2 + n_fires + 1 + n_machines, 3, Some(cat));
                let at = format!("{lw}x{lh} {screen:?} {cat:?}");
                let (sw, sh) = (lw / l.k, lh / l.k);
                // on the screen, between the docks, over neither
                assert!(within([0.0, 0.0, sw, sh], l.win), "{at}: the window {:?} off the screen", l.win);
                assert!(!over(l.win, l.dock) && !over(l.win, l.fav_dock), "{at}: the window over a dock");
                let mid = l.win[0] + l.win[2] / 2.0;
                assert!((mid - (l.fav_dock[2] + l.dock[0]) / 2.0).abs() <= 2.0, "{at}: not in the middle between the docks");
                // its parts inside it and apart
                let mut parts: Vec<[f32; 4]> = vec![l.win_icon, l.win_tabs[0], l.win_tabs[1], l.win_tabs[2], l.win_back, l.win_close, l.win_name, l.win_pages[0], l.win_pages[1], l.body];
                parts.extend(l.cat_tabs.iter().copied());
                parts.extend(l.catalysts.iter().copied());
                assert_eq!(l.cat_tabs.len(), 2 + n_fires + 1 + n_machines, "{at}: a tab a category");
                assert!(!l.catalysts.is_empty(), "{at}: no catalyst shown");
                for (k, b) in parts.iter().enumerate() {
                    assert!(b[2] > 0.0 && within(l.win, *b), "{at}: part {k} {b:?} out of the window {:?}", l.win);
                    assert!(parts[..k].iter().all(|o| !over(*o, *b)), "{at}: part {k} {b:?} over another");
                }
                assert!(within(l.body, l.bar), "{at}: the scrollbar out of the rows' room");
                // the rows' room clear of the category's name line and the tabs, with a gap (bugs: a row's icons sat
                // under the name)
                assert!(l.body[1] >= l.win_name[1] + l.win_name[3] + 10.0, "{at}: the rows {:?} against the name line {:?}", l.body, l.win_name);
                // the rows fit the rows' room, one at the least; each row's boxes inside its row and apart
                assert!(l.fit >= 1 && l.fit as f32 * l.row_h <= l.body[3], "{at}: {} rows of {} in {}", l.fit, l.row_h, l.body[3]);
                for k in 0..l.fit {
                    let row = [l.body[0], l.body[1] + k as f32 * l.row_h, l.body[2] - l.bar[2] - 2.0, l.row_h];
                    let r = row_boxes(&l, k, cat, 1);
                    let fills = !matches!(cat, Cat::Fire(_) | Cat::Machine(_));
                    let mut boxes: Vec<[f32; 4]> = used_cells(cat).iter().map(|&j| r.cells[j]).chain([r.out, r.station, r.text]).collect();
                    // (a work of three outputs: them too, apart, its text room for "800 °C," a line)
                    if !matches!(cat, Cat::Hand | Cat::Bench) {
                        let r3 = row_boxes(&l, k, cat, 3);
                        let more: Vec<[f32; 4]> = used_cells(cat).iter().map(|&j| r3.cells[j]).chain([r3.out, r3.more[0], r3.more[1], r3.station, r3.text]).collect();
                        for (j, b) in more.iter().enumerate() {
                            assert!(b[2] > 0.0 && within(row, *b) && more[..j].iter().all(|o| !over(*o, *b)), "{at}: a row of three outputs, box {j} {b:?}");
                        }
                        assert!(r3.text[2] >= 7.0 * hud::ADV * hud::SMALL, "{at}: three outputs' text {:?}", r3.text);
                    }
                    boxes.push(r.pin);
                    if fills {
                        boxes.push(r.fill);
                    }
                    for (j, b) in boxes.iter().enumerate() {
                        assert!(b[2] > 0.0 && within(row, *b), "{at}: row {k} box {j} {b:?} out of its row {row:?}");
                        assert!(boxes[..j].iter().all(|o| !over(*o, *b)), "{at}: row {k} box {j} over another");
                    }
                    // the text has room for "1085 °C, 20 s"
                    assert!(r.text[2] >= 13.0 * hud::ADV * hud::SMALL, "{at}: the row's text {:?}", r.text);
                }
            }
        }
    }
}

#[test]
fn a_drone_wears_a_pack_and_no_clothes() {
    let whole = || layout(1280.0, 720.0, Screen::Inventory, (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
    let wears = |l: &Layout| l.spots.iter().filter(|s| s.0 == Holder::Ape && items::worn_slots().contains(&(s.1 as usize))).map(|s| s.1 as usize).collect::<Vec<_>>();
    let (mut l, mut inv) = (whole(), vec![None; items::SLOTS]);
    assert_eq!(wears(&l).len(), items::WEAR.len());
    let all = l.spots.len();
    drones(&mut l, &inv);
    assert!(wears(&l).is_empty() && l.spots.len() == all - items::WEAR.len());
    assert!([items::WORN, items::OFFHAND, 0].iter().all(|k| l.spots.iter().any(|s| (s.0, s.1 as usize) == (Holder::Ape, *k))), "its pack, its other hand and its hotbar stay");
    // what it wore before can be taken off
    let cap = items::wear_slot(0);
    inv[cap] = Some(Stack::new(ITEMS.named("flint").unwrap(), 1));
    let mut l = whole();
    drones(&mut l, &inv);
    assert_eq!(wears(&l), [cap]);
}

#[test]
fn the_viewers_width_follows_its_grip_and_fits_the_usual_screen() {
    use crate::settings::{Kind, DEFS, S};
    let Kind::Steps { lo, hi, .. } = DEFS[S::ViewerCols as usize].kind else { panic!("a steps row") };
    // bigger than the old 5 by default (bugs/2026-11-26_15-02-59)
    assert!(DEFS[S::ViewerCols as usize].default > 5.0);
    for cols in [lo as usize, 8, hi as usize] {
        let l = layout(1920.0, 1080.0, Screen::Inventory, (&[], 0), (&[], 0, cols), &[], items::APE_SLOTS, None);
        assert_eq!(l.k, 1.0, "{cols} columns drawn smaller");
        assert_eq!(l.cols, cols);
        // the grip dragged to the viewer's edge keeps its width; a column's width further left adds one
        assert_eq!(viewer_cols(1920.0, l.dock[0]), cols as f64);
        assert_eq!(viewer_cols(1920.0, l.dock[0] - VSIZE - VGAP), cols as f64 + 1.0);
    }
}

/// The inventory's opening, `t` seconds after it opened: its opacity and how many pixels under its place it
/// stands; an ease out over `OPEN_S`, whole from then on.
fn open_ease(t: f32) -> (f32, f32) {
    let e = 1.0 - (1.0 - (t / OPEN_S).clamp(0.0, 1.0)).powi(3);
    (e, 14.0 * (1.0 - e))
}
const OPEN_S: f32 = 0.16;

#[test]
fn the_inventory_fades_in_rising_and_then_stands_whole() {
    assert_eq!(open_ease(0.0), (0.0, 14.0));
    assert_eq!(open_ease(OPEN_S), (1.0, 0.0));
    assert_eq!(open_ease(5.0), (1.0, 0.0));
    let (a, rise) = open_ease(OPEN_S / 2.0);
    assert!(a > 0.5 && a < 1.0 && rise > 0.0 && rise < 7.0, "eased out: more than half there halfway ({a}, {rise})");
}


/// A section's heading as an outline (`glyph` k) and a count or nothing after it, the accent's hairline on to `right`.
fn rule_icon(p: &mut hud::Paint, x: f32, y: f32, k: usize, n: &str, right: f32) {
    head_icon(p, x, y, k);
    let px = hud::SMALL;
    p.text_px(x + 32.0, y - 18.0, n, [CYAN[0], CYAN[1], CYAN[2], 0.85], px);
    line_from(p, x + 32.0 + n.chars().count() as f32 * hud::ADV * px + 10.0, y, right);
}

/// A heading's outline over the slots at (x, y), where a written heading's words were.
fn head_icon(p: &mut hud::Paint, x: f32, y: f32, k: usize) {
    glyph(p, x, y - 23.5, k, [CYAN[0], CYAN[1], CYAN[2], 0.85], 2.4);
}

fn line_from(p: &mut hud::Paint, from: f32, y: f32, right: f32) {
    if right > from {
        p.rect(from, y - 13.0, right - from, 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.18], 0);
    }
}

/// The hint's lines for a window `w` UI pixels wide: its parts (split at a double space) as many to a line as fit.
fn hint_lines(hint: &str, w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in hint.split("  ").map(str::trim).filter(|s| !s.is_empty()) {
        match lines.last_mut() {
            Some(l) if (l.chars().count() + 3 + part.chars().count()) as f32 * hud::ADV * HINT_PX <= w => {
                l.push_str("   ");
                l.push_str(part);
            }
            _ => lines.push(part.to_string()),
        }
    }
    lines
}

/// The lines behind the window's mouse and their box: over the outline, or with the recipe window `open` under its own, the item keys alone.
fn mouse_box(l: &Layout, screen: Screen, keys: &str, open: bool) -> (Vec<String>, [f32; 4]) {
    let w = if open { l.win[2] - 44.0 } else { l.hint[2] + 0.5 };
    let mut lines = if open { Vec::new() } else { hint_lines(hint_of(screen), w) };
    lines.extend(hint_lines(keys, w));
    let h = lines.len() as f32 * 10.0 * HINT_PX + 12.0;
    let b = if open { [l.win[0] + 10.0, l.win[1] + 126.0, l.win[2] - 32.0, h] } else { [l.hint[0] - 6.0, l.hint[1] - h - 6.0, l.hint[2] + 12.0, h] };
    (lines, b)
}

/// At every screen and the sizes a player has, the keys' box stays in its window, and no line runs out of it.
#[test]
fn the_keys_behind_the_mouse_fit_their_window() {
    let pile = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let k = |s: &str| Some(s.to_string());
    let keys = item_keys([(k("R"), "recipe"), (k("U"), "uses"), (k("A"), "favourite or not"), (k("P"), "pin or unpin recipe"), (k("F"), "find in chests"), (k("L"), "lock or free pack place")]);
    for (w, h) in [(640.0, 360.0), (853.0, 480.0), (1280.0, 720.0), (1920.0, 1080.0)] {
        for screen in [Screen::Inventory, Screen::Creative, Screen::Chest(pile)] {
            let mut l = layout(w, h, screen, (&[], 0), (&[], 0, 8), &[], items::SLOTS, None);
            win_layout(&mut l, 3, 2, None);
            for (open, panel) in [(false, l.panel), (true, l.win)] {
                let (lines, b) = mouse_box(&l, screen, &keys, open);
                assert!(b[0] >= panel[0] && b[1] >= panel[1] && b[0] + b[2] <= panel[0] + panel[2] && b[1] + b[3] <= panel[1] + panel[3], "{w} x {h}, {open}: {b:?} in {panel:?}");
                assert!(lines.iter().all(|t| hud::text_width(t) <= b[2]) && lines.join(" ").contains("L: lock or free pack place"), "{w} x {h}, {open}: {lines:?}");
            }
        }
    }
}

fn hint_of(screen: Screen) -> &'static str {
    match screen {
        Screen::Creative => HINT_CREATIVE,
        Screen::Inventory => HINT_SURVIVAL,
        _ => HINT_BLOCK,
    }
}

#[test]
fn the_screens_put_every_slot_apart_and_inside_the_panel() {
    let grid: Vec<u16> = ITEMS.tabs[0].clone();
    let pile = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let within = |o: [f32; 4], b: [f32; 4]| inside(o, (b[0], b[1])) && inside(o, (b[0] + b[2] - 1.0, b[1] + b[3] - 1.0));
    let over = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    // the settings' smallest window (640 x 360) at their largest interface scale (3), a 1280 x 720 window at 1.5,
    // and the usual sizes; and every window size at every interface scale (ADR 0279: small, 4K, ultrawide, tall)
    let sizes = crate::ui_fit::ui_sizes().into_iter().map(|s| (s.3, s.4));
    for (lw, lh) in [(640.0 / 3.0, 120.0), (1280.0 / 1.5, 480.0), (1280.0, 720.0), (1920.0, 1080.0)].into_iter().chain(sizes) {
        // creative, the inventory bare and with a pack and a pile, a workbench's window and a crucible's (ADR 0141):
        // its five slots and the heat's bar
        for (screen, open, pile) in [(Screen::Creative, items::ROWS_AT, None), (Screen::Creative, items::APE_SLOTS, None), (Screen::Inventory, items::ROWS_AT, None), (Screen::Inventory, items::APE_SLOTS, Some(pile)), (Screen::Bench, items::APE_SLOTS, Some(pile)), (Screen::Furnace(pile, Pot::Full, (2, 1)), items::APE_SLOTS, Some(pile)), (Screen::Chest(pile), items::APE_SLOTS, Some(pile)), (Screen::Cutter(pile), items::APE_SLOTS, Some(pile))] {
            let favs = &grid[..grid.len().min(30)];
            let l = layout(lw, lh, screen, (&grid, 0), (&grid, 0, 8), favs, open, pile);
            let at = format!("{lw}x{lh} {screen:?}");
            let creative = screen == Screen::Creative;
            let furnace = matches!(screen, Screen::Furnace(..));
            let block = matches!(screen, Screen::Bench | Screen::Furnace(..) | Screen::Chest(_) | Screen::Cutter(_));
            let (sw, sh) = (lw / l.k, lh / l.k);
            // the usual sizes need no shrinking (creative or a block's window with the ape's two rows and a frame
            // pack's three, ADR 0288: 1080 lines and up)
            let tall = creative || !matches!(screen, Screen::Inventory);
            if lw >= 1280.0 && (!tall || open == items::ROWS_AT || lh >= 1080.0) {
                assert_eq!(l.k, 1.0, "{at}: drawn smaller");
            }
            assert!(l.cols >= 4 && l.cols <= 8, "{at}: {} columns", l.cols);
            assert_eq!(l.list.len(), grid.len().min(l.cols * l.vrows), "{at}");
            // the viewer's list fills the screen's height: more rows on a tall screen
            assert!(l.vrows >= VROWS && (lh < 1080.0 || l.vrows > VROWS + 4), "{at}: {} rows", l.vrows);
            // the window's own boxes: the crafting output or the heat's bar; in the panel, apart, over no slot
            // (a chest's part is its slots alone)
            let chest = matches!(screen, Screen::Chest(_));
            // (a cutter's: its rows, view, name field and buttons, ADR 0420)
            let cutter = matches!(screen, Screen::Cutter(_));
            assert_eq!((l.cut_rows.len(), l.cut_btns.len()), if cutter { (CUT_ROWS, crate::cutter::BUTTONS.len()) } else { (0, 0) }, "{at}: the cutter's parts");
            let mut own: Vec<[f32; 4]> = if creative || chest { vec![] } else if cutter { [l.cut_view, l.cut_name].into_iter().chain(l.cut_rows.iter().copied()).chain(l.cut_btns.iter().copied()).collect() } else { vec![if furnace { l.heat } else { l.out }] };
            // the Sort button on the pack's heading, a chest's Stack on its own (2026-11-30)
            assert_eq!((l.sort[2] > 0.0, l.stack[2] > 0.0), (!creative && open > items::ROWS_AT, chest), "{at}: Sort and Stack");
            assert_eq!(l.stash[2] > 0.0, matches!(screen, Screen::Inventory) && open > items::ROWS_AT, "{at}: Stack nearby");
            own.extend([l.sort, l.stack, l.stash, l.makes, l.name].into_iter().filter(|b| b[2] > 0.0));
            for (k, b) in own.iter().enumerate() {
                assert!(within(l.panel, *b), "{at}: box {k} {b:?} out of the panel");
                assert!(own[..k].iter().all(|o| !over(*o, *b)) && l.spots.iter().all(|s| !over(s.2, *b)), "{at}: box {k} over another");
            }
            // The item list docked at the right edge, full height, beside the window and never over it; its page arrows
            // right of its title; items and search inside it; creative has it too (bugs/2026-11-25_20-03-16).
            assert_eq!((l.dock[0] + l.dock[2], l.dock[1], l.dock[3]), (sw, 0.0, sh), "{at}: the viewer is not docked right");
            assert!(!over(l.dock, l.panel) && l.panel[0] + l.panel[2] <= l.dock[0], "{at}: the window under the viewer");
            assert!(!over(l.list_title, l.list_pages[0]) && (l.list_title[2] == 0.0 || within(l.dock, l.list_title)), "{at}: the pages' arrows over the title");
            assert_eq!((l.list_title[2] > 0.0, l.list_title[2] > TITLE_PIC), (l.cols > 2, l.cols > 4), "{at}: the list's title");
            assert!(l.search[1] + l.search[3] > sh - 2.0 * VPAD - 30.0, "{at}: the search not at the foot");
            let boxes: Vec<[f32; 4]> = [l.search, l.list_pages[0], l.list_pages[1]].into_iter().chain(l.list.iter().map(|v| v.1)).collect();
            for (k, b) in boxes.iter().enumerate() {
                assert!(within(l.dock, *b), "{at}: viewer box {k} {b:?} out of the viewer");
                assert!(boxes[..k].iter().all(|o| !over(*o, *b)), "{at}: viewer box {k} over another");
            }
            // the favourites: docked at the left edge, all the height, never over the window; each in it and apart
            assert_eq!((l.fav_dock[0], l.fav_dock[1], l.fav_dock[3]), (0.0, 0.0, sh), "{at}: the favourites are not docked left");
            assert!(l.fav_dock[2] > 0.0 && l.fav_dock[2] <= l.panel[0], "{at}: the window under the favourites");
            assert!(l.fcols >= 1 && l.fcols <= l.cols && !l.favs.is_empty(), "{at}: {} favourites a row", l.fcols);
            for (k, (_, b)) in l.favs.iter().enumerate() {
                assert!(within(l.fav_dock, *b), "{at}: favourite {k} {b:?} out of its dock");
                assert!(l.favs[..k].iter().all(|o| !over(o.1, *b)), "{at}: favourite {k} over another");
            }
            // on a wide screen the favourites as wide as the list
            if lw >= 1920.0 && !creative {
                assert_eq!(l.fcols, l.cols, "{at}");
            }
            // the window in the middle of the room between the docks
            assert!((l.panel[0] - l.fav_dock[2] - (l.dock[0] - l.panel[0] - l.panel[2])).abs() <= 2.0, "{at}: the window not centred between the docks");
            // which slots each window has: the inventory's own, a block window's top part over the pack and hotbar
            let has = |f: &dyn Fn(&(Holder, u16, [f32; 4])) -> bool| l.spots.iter().any(f);
            assert_eq!(has(&|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)), matches!(screen, Screen::Inventory | Screen::Creative), "{at}: the worn slot");
            assert_eq!(has(&|s| matches!(s.0, Holder::Pile(_))), screen == Screen::Inventory && pile.is_some(), "{at}: the pile");
            assert_eq!(has(&|s| matches!(s.0, Holder::Furnace(_))), furnace, "{at}: a furnace's slots");
            assert_eq!(l.ape[2] > 0.0, matches!(screen, Screen::Inventory | Screen::Creative), "{at}: the ape");
            let clothes: Vec<[f32; 4]> = l.spots.iter().filter(|s| s.0 == Holder::Ape && items::worn_slots().contains(&(s.1 as usize))).map(|s| s.2).collect();
            assert_eq!(has(&|s| (s.0, s.1 as usize) == (Holder::Ape, items::OFFHAND)), matches!(screen, Screen::Inventory | Screen::Creative), "{at}: the offhand (ADR 0321)");
            assert_eq!(has(&|s| s.0 == Holder::Bin), screen == Screen::Inventory, "{at}: the bin");
            assert_eq!(clothes.len(), if matches!(screen, Screen::Inventory | Screen::Creative) { items::WEAR.len() } else { 0 }, "{at}: the clothes slots");
            if let Some(&(_, _, wb)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)) {
                // round the ape (ADR 0479, 0481): every worn slot inside its box, in a column at either side, the figure's middle clear; the
                // pack's under it
                let mid = l.ape[0] + l.ape[2] / 2.0;
                assert!(clothes.iter().all(|c| within(l.ape, *c) && (c[0] + c[2] < mid - 40.0 || c[0] > mid + 40.0)), "{at}: {clothes:?}");
                assert!(wb[1] >= l.ape[1] + l.ape[3] + 18.0, "{at}: the pack {wb:?} under the ape");
            }
            if block {
                assert!(l.craft[1] + l.craft[3] <= l.rows[1] - HEAD, "{at}: the block's part over the pack's rows");
            }
            let cells = match screen {
                // (a crucible's fire: all but the third to sixth input and the second and third out, which no work of it needs)
                Screen::Furnace(..) => engine::furnace::SLOTS - 6,
                Screen::Chest(_) => items::CHEST_SLOTS,
                Screen::Cutter(_) => 1,
                Screen::Bench => 9,
                Screen::Inventory => 4,
                Screen::Creative => 0,
            };
            let want = match screen {
                Screen::Creative => grid.len().min(GRID_ROWS * COLS) + 9 + 2 + items::WEAR.len() + (open - items::ROWS_AT),
                Screen::Inventory => 9 + 1 + (open - items::ROWS_AT) + pile.map_or(0, |_| 4) + cells + items::WEAR.len() + 1 + 1,
                _ => 9 + (open - items::ROWS_AT) + cells,
            };
            assert_eq!(l.spots.len(), want, "{at}");
            // everything that takes a click on the screen, in UI pixels
            let shown = |b: [f32; 4]| b.map(|v| v * l.k);
            assert!(l.k > 0.0 && l.k <= 1.0, "{at}: scale {}", l.k);
            for b in [l.panel, l.dock, l.fav_dock].into_iter().filter(|b| b[2] > 0.0).chain(l.spots.iter().map(|s| s.2)).chain(l.tabs.iter().copied()) {
                assert!(within([0.0, 0.0, lw, lh], shown(b)), "{at}: {b:?} off the screen at scale {}", l.k);
            }
            for (k, a) in l.spots.iter().enumerate() {
                let b = a.2;
                assert!(within(l.panel, b), "{at}: slot {k} out of the panel");
                assert!(l.spots[..k].iter().all(|o| !over(o.2, b)), "{at}: slot {k} over another");
                // (but what is worn, round it: ADR 0479)
                let worn = a.0 == Holder::Ape && (items::worn_slots().contains(&(a.1 as usize)) || a.1 as usize == items::WORN);
                assert!(worn || !over(l.ape, b), "{at}: slot {k} over the ape");
                // a click on its middle finds this slot
                let p = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
                assert_eq!(l.spots.iter().find(|s| inside(s.2, p)).map(|s| (s.0, s.1)), Some((a.0, a.1)), "{at}: slot {k} misses its click");
            }
            // creative's tabs side by side in the panel, over no slot (its search is the viewer's)
            assert_eq!(l.tabs.len(), if creative { TABS.len() } else { 0 });
            for (k, t) in l.tabs.iter().enumerate() {
                assert!(within(l.panel, *t), "{at}: tab {k} out of the panel");
                assert!(l.tabs[..k].iter().all(|o| !over(*o, *t)), "{at}: tab {k} over another");
                assert!(l.spots.iter().all(|s| !over(s.2, *t)), "{at}: tab {k} over a slot");
                // a category's row holds its icon and its name
                assert!(t[3] >= SIDE_ICON + 4.0 && 8.0 + SIDE_ICON + 8.0 + hud::text_width(TABS[k]) + 8.0 <= t[2], "{at}: category {k}'s name is cut");
                assert!(!over(*t, l.ape), "{at}: tab {k} over the ape");
            }
            assert!(within(l.panel, l.hint), "{at}: the hint leaves the panel");
            // the viewer's grip: on its left edge, over no slot of the window
            assert!(inside(l.grip, (l.dock[0], sh / 2.0)) && !over(l.grip, l.panel), "{at}: the grip {:?}", l.grip);
            assert!(l.spots.iter().all(|s| !over(s.2, l.hint)), "{at}: the hint over a slot");
            if l.ape[2] > 0.0 {
                assert!(l.ape[2] >= 150.0 && within(l.panel, l.ape), "{at}: the ape's picture");
            }
        }
    }
}

/// What one machine of speed `speed` makes of `w` in a minute, and of what: how many of them a line needs is then a sum, no trial.
fn each_minute(w: &engine::recipes::Work, speed: f32) -> String {
    let n = w.a_minute(speed);
    let list = |v: &mut dyn Iterator<Item = (u16, u16)>| v.map(|(i, k)| format!("{} {}", crate::factory::count(n * k as f32), ITEMS.name(i))).collect::<Vec<_>>().join(", ");
    format!("One machine makes, each minute: {}\nfrom {}", list(&mut w.outputs()), list(&mut w.inputs()))
}

/// `s` in lines of at most `cols` characters, broken between words (a word longer than a line cut).
fn wrap(s: &str, cols: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for w in s.split_whitespace() {
        let w: String = w.chars().take(cols).collect();
        match lines.last_mut() {
            Some(l) if l.chars().count() + 1 + w.chars().count() <= cols => {
                l.push(' ');
                l.push_str(&w);
            }
            _ => lines.push(w),
        }
    }
    lines
}

#[test]
fn the_viewers_text_wraps_between_words() {
    assert_eq!(wrap("no recipe: knapped from flint on rock", 16), ["no recipe:", "knapped from", "flint on rock"]);
    assert_eq!(wrap("makes 1", 24), ["makes 1"]);
    assert_eq!(wrap("abcdefgh", 4), ["abcd"]);
}

/// A card of the viewer (JEI's, the developer 2026-11-26): a grid recipe or a furnace's work, by its index in
/// `RECIPES.rows` or `RECIPES.works`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Card {
    Craft(usize),
    Work(usize),
}

/// A recipe category (JEI's), a tab of the recipe window: the hand's 2 x 2, the workbench's 3 x 3, or a fire's
/// works by the coolest furnace hot enough for them (its rank in `fires`; `fires().len()`: none is yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cat {
    Hand,
    Bench,
    Fire(usize),
    /// The works of a crucible in a fire (ADR 0324): the metals' melts and the casts.
    Crucible,
    /// The works of a machine alone (crusher, electrolyser; `RECIPES::machine`), its place in `RECIPES.furnaces`: not
    /// the coolest fire's (bugs/2026-12-06_15-09-02: a crusher's work read "Campfire, to 600 °C").
    Machine(usize),
}

/// The furnaces (indexes of `RECIPES.furnaces`) from the coolest to the hottest.
pub(crate) fn fires() -> Vec<usize> {
    // (a machine is no fire: it runs only its own works, which have a category of their own: `machines`; nor is the steel boiler, which
    // runs none, ADR 0430)
    let mut f: Vec<usize> = (0..RECIPES.furnaces.len()).filter(|&i| !RECIPES.machine(RECIPES.furnaces[i].block) && !engine::boiler::formed(RECIPES.furnaces[i].block)).collect();
    f.sort_by(|a, b| RECIPES.furnaces[*a].top.total_cmp(&RECIPES.furnaces[*b].top));
    f
}

/// The machines (indexes of `RECIPES.furnaces`): a furnace that runs its own works only, and no other fire's
/// (the crusher, the electrolyser).
pub(crate) fn machines() -> Vec<usize> {
    (0..RECIPES.furnaces.len()).filter(|&i| RECIPES.machine(RECIPES.furnaces[i].block)).collect()
}

/// The category a card is in.
pub(crate) fn cat_of(c: Card) -> Cat {
    match c {
        Card::Craft(k) if RECIPES.rows[k].bench() => Cat::Bench,
        Card::Craft(_) => Cat::Hand,
        Card::Work(k) if RECIPES.works[k].crucible => Cat::Crucible,
        Card::Work(k) => match RECIPES.works[k].machine.and_then(|b| RECIPES.furnaces.iter().position(|f| f.block == b)) {
            Some(m) => Cat::Machine(m),
            None => {
                let f = fires();
                Cat::Fire(f.iter().position(|&i| RECIPES.furnaces[i].top >= RECIPES.works[k].heat).unwrap_or(f.len()))
            }
        },
    }
}

/// A category's catalysts (JEI's): the stations that do its recipes, the coolest first.
pub(crate) fn catalysts(cat: Cat) -> Vec<u16> {
    match cat {
        // the hand's 2 x 2 recipes are laid at a workbench too, and an assembler makes either
        Cat::Hand | Cat::Bench => ITEMS.named("workbench").into_iter().chain(RECIPES.furnaces.iter().filter(|f| f.assembles).map(|f| f.block)).collect(),
        // a fire's by it and every hotter one
        Cat::Fire(k) => fires().into_iter().skip(k).map(|i| RECIPES.furnaces[i].block).collect(),
        // the crucible, then the fires that take it
        Cat::Crucible => {
            let pots = RECIPES.furnaces.iter().filter_map(|f| Some((f.crucible?.0, f.block)));
            pots.clone().map(|p| p.0).take(1).chain(pots.map(|p| p.1)).collect()
        }
        // a machine alone: its works are no fire's (the shaft that turns it is no station of its own)
        Cat::Machine(m) => RECIPES.furnaces.get(m).map(|f| vec![f.block]).unwrap_or_default(),
    }
}

/// A category's name over its rows.
pub(crate) fn cat_name(cat: Cat) -> String {
    match cat {
        Cat::Hand => "Crafting by hand, 2 x 2".into(),
        Cat::Bench => "Workbench, 3 x 3".into(),
        Cat::Fire(k) => fires().get(k).map_or("Too hot for any furnace yet".into(), |&f| format!("{}, to {:.0} °C", cap(ITEMS.name(RECIPES.furnaces[f].block)), RECIPES.furnaces[f].top)),
        Cat::Crucible => RECIPES.furnaces.iter().find_map(|f| Some(format!("Crucible in a {}, to {:.0} °C", ITEMS.name(f.block), f.crucible?.1))).unwrap_or_default(),
        // (a machine's works are its own: no fire's heat, and the shaft that turns it is not a temperature)
        Cat::Machine(m) => RECIPES.furnaces.get(m).map_or(String::new(), |f| {
            let name = cap(ITEMS.name(f.block));
            // (the crusher and its like by either since the Electric age's `use` rows)
            let shaft = engine::shaft::SHAFTS.of(f.block).is_some();
            if by_wire(f) && shaft { format!("{name}, by shaft or wire") } else if by_wire(f) { format!("{name}, by wire") } else if f.driven { format!("{name}, by shaft") } else { name }
        }),
    }
}

pub(crate) fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The crusher's name ran under the arrows of its pages.
#[test]
fn a_categorys_name_ends_before_its_pages() {
    let mut l = layout(1280.0, 720.0, Screen::Inventory, (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
    win_layout(&mut l, 1, 1, None);
    for c in [Cat::Hand, Cat::Bench, Cat::Crucible].into_iter().chain((0..fires().len()).map(Cat::Fire)).chain(machines().into_iter().map(Cat::Machine)) {
        assert!(hud::text_width(&cat_name(c)) <= l.win_name[2], "{}", cat_name(c));
    }
}

/// Every card there is, in order.
fn all_cards() -> impl Iterator<Item = Card> {
    (0..RECIPES.rows.len()).map(Card::Craft).chain((0..RECIPES.works.len()).map(Card::Work))
}

/// The favourites (JEI's bookmarks): `item` added at the end, or taken out when it is one.
pub(crate) fn fav_toggle(favs: &mut Vec<u16>, item: u16) {
    match favs.iter().position(|&f| f == item) {
        Some(k) => _ = favs.remove(k),
        None => favs.push(item),
    }
}

/// The favourites' file: an item's name a line.
pub(crate) fn favs_text(favs: &[u16], unknown: &[String]) -> String {
    favs.iter().map(|&i| ITEMS.name(i)).chain(unknown.iter().map(String::as_str)).map(|n| format!("{n}\n")).collect()
}

/// A list written to its file through one beside it renamed over it: a crash mid-write leaves the old list whole.
pub(crate) fn save_list(f: &str, text: &str) -> std::io::Result<()> {
    let tmp = format!("{f}.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, f))
}

/// The favourites from their file, names no item has (an item renamed or gone) skipped.
pub(crate) fn favs_parse(s: &str) -> (Vec<u16>, Vec<String>) {
    let (mut v, mut unknown) = (Vec::new(), Vec::new());
    for n in s.lines().map(str::trim).filter(|n| !n.is_empty()) {
        match ITEMS.named(n) {
            Some(i) if !v.contains(&i) => v.push(i),
            Some(_) => {}
            None => unknown.push(n.to_string()),
        }
    }
    (v, unknown)
}

#[test]
fn a_favourite_toggles_and_keeps_through_its_file() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (a, b) = (id("copper ingot"), id("flint"));
    let mut f = Vec::new();
    fav_toggle(&mut f, a);
    fav_toggle(&mut f, b);
    assert_eq!(f, [a, b], "added at the end");
    fav_toggle(&mut f, a);
    assert_eq!(f, [b], "again: taken out");
    fav_toggle(&mut f, a);
    let text = favs_text(&f, &[]);
    assert_eq!(text, "flint\ncopper ingot\n");
    // a name no item has (renamed, or a newer game's) is kept and written back through a toggle (the review)
    let (mut f, unknown) = favs_parse(&format!("{text}no such thing\n\n  copper ingot  \n"));
    assert_eq!((f.clone(), unknown.clone()), (vec![b, a], vec!["no such thing".to_string()]), "unknown names kept apart, each item once");
    fav_toggle(&mut f, b);
    assert_eq!(favs_text(&f, &unknown), "copper ingot\nno such thing\n");
}

/// Esc forgets what the window showed: the next item opened has no Back to it (the review).
#[test]
fn a_closed_window_leaves_no_way_back() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s = Shown::default();
    s.show(id("copper ingot"), false);
    s.close();
    s.show(id("tin ingot"), false);
    assert!(!s.can_go_back(), "Back went to the closed copper ingot");
    // nor to the journal's book that opened it (the review of the quest book: Fill and a click beside the window
    // close it too)
    s.lent = true;
    s.close();
    assert!(!s.lent, "a window closed keeps no way back to the book");
}

#[test]
fn the_windows_tabs_are_the_categories_of_the_items_cards_in_a_stable_order() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let fire = |block: &str| Cat::Fire(fires().iter().position(|&f| RECIPES.furnaces[f].block == id(block)).unwrap());
    let fs = fires();
    // every furnace but a machine (the electrolyser, the crusher, the sawmill, the trip hammer, the wire drawer, the vacuum pump, the two
    // boilers, and the Electric age's ore washer, centrifuge, arc furnace, crystal puller, chip fab, chemical reactor, arc welder, lathe, milling
    // machine, assembler, aluminium smelter and refinery column, and the rocket parts' hydraulic press, extruder, machining centre, autoclave,
    // industrial assembler, cryocooler, ball mill, flotation cell, induction furnace and rocket works, the machine works, Mars's Sabatier reactor, and the methane pump and plume catcher of Saturn's moons, the fuel works and plastic works of Titan, and the isotope column of Jupiter's, which run only their own works,
    // and the three generators, which run none)
    let machines = RECIPES.furnaces.iter().filter(|f| RECIPES.machine(f.block) || engine::boiler::formed(f.block)).count();
    assert!(machines == 43 && fs.len() == RECIPES.furnaces.len() - machines && fs.windows(2).all(|w| RECIPES.furnaces[w[0]].top <= RECIPES.furnaces[w[1]].top), "the fires coolest first");
    // (and in batches in the induction furnace, a machine)
    let induction = Cat::Machine(RECIPES.furnaces.iter().position(|f| f.block == id("induction furnace")).unwrap());
    // (and beside europium from Europa's vent sulfide, ADR 0648)
    let reactor = Cat::Machine(RECIPES.furnaces.iter().position(|f| f.block == id("chemical reactor")).unwrap());
    let mut s = Shown::default();
    // the metals melt in a crucible in a fire (ADR 0324): copper at 1085, tin at 232 alike; copper's nine nuggets
    // also make an ingot at the bench (ADR 0326)
    s.show(id("copper ingot"), false);
    assert_eq!(s.cats(), [Cat::Bench, Cat::Crucible, reactor, induction]);
    s.show(id("tin ingot"), false);
    assert_eq!(s.cats(), [Cat::Crucible, induction]);
    // iron at 1400: the bloomery's, and from taenite at 1460 the first fire past it, the electric furnace; charcoal at 400: a campfire's
    s.show(id("iron ingot"), false);
    // (and beside titanium in the electrolyser, ADR 0561, and beside iridium from Callisto's ore, ADR 0648)
    let electrolyser = Cat::Machine(RECIPES.furnaces.iter().position(|f| f.block == id("electrolyser")).unwrap());
    // (and nine nuggets at the bench, as copper's)
    assert_eq!(s.cats(), [Cat::Bench, fire("bloomery"), fire("electric furnace"), electrolyser, reactor, induction]);
    s.show(id("charcoal"), false);
    assert_eq!(s.cats(), [fire("campfire")]);
    // a copper ingot's uses: at the bench (the bucket) and in the crucible (bronze, the casts), each tab once in order
    s.show(id("copper ingot"), true);
    let c = s.cats();
    assert!(c.windows(2).all(|w| w[0] < w[1]), "sorted, each once: {c:?}");
    assert!(c.contains(&Cat::Bench) && c.contains(&Cat::Crucible), "{c:?}");
    // every card under one tab; a tab's rows are its own cards
    let mut n = 0;
    for (k, cat) in c.iter().enumerate() {
        s.choose(k);
        let rows = s.rows();
        assert!(!rows.is_empty() && rows.iter().all(|r| cat_of(*r) == *cat), "{cat:?}: {rows:?}");
        n += rows.len();
    }
    assert_eq!(n, s.cards().len());
    // the copper pick by hand (two tall), the bucket at the bench (three wide)
    assert_eq!(recipes_of(id("copper pick")).iter().map(|c| cat_of(*c)).collect::<Vec<_>>(), [Cat::Hand]);
    // (and one boiled empty in the portable boiler: the steel boiler drinks by pipe, ADR 0430)
    assert!(matches!(recipes_of(id("bucket")).iter().map(|c| cat_of(*c)).collect::<Vec<_>>()[..], [Cat::Bench, Cat::Machine(_)]));
    assert!(recipes_of(id("flint knife")).iter().any(|c| cat_of(*c) == Cat::Hand));
}

/// A machine's works are the machine's alone (bugs/2026-12-06_15-09-02, "it doesnt say u can use rubble in the
/// crusher"): on the rubble's uses the crushing read "Campfire, to 600 °C", so nothing said a crusher crushed it.
#[test]
fn a_machines_works_are_named_for_the_machine_and_no_fire() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let machine = |name: &str| Cat::Machine(RECIPES.furnaces.iter().position(|f| f.block == id(name)).unwrap_or_else(|| panic!("no furnace named {name}")));
    let rubble = id("chalcopyrite rubble");
    let crush = uses_of(rubble).into_iter().find(|c| matches!(c, Card::Work(k) if RECIPES.works[*k].machine == Some(id("crusher")))).expect("rubble is crushed in a crusher");
    assert_eq!(cat_of(crush), machine("crusher"));
    assert_eq!(cat_name(cat_of(crush)), "Crusher, by shaft or wire");
    assert_eq!(catalysts(cat_of(crush)), [id("crusher")]);
    // the crusher is a tab of the rubble's uses, and its crushing a row of it
    let mut s = Shown::default();
    s.show(rubble, true);
    assert!(s.cats().contains(&machine("crusher")), "{:?}", s.cats());
    s.choose(s.cats().iter().position(|c| *c == machine("crusher")).unwrap());
    assert!(s.rows().contains(&crush) && s.rows().iter().all(|r| cat_of(*r) == machine("crusher")));
    // a fire's works are still its own: charcoal is burnt in a campfire
    s.show(id("charcoal"), false);
    assert_eq!(s.cats(), [Cat::Fire(fires().iter().position(|&f| RECIPES.furnaces[f].block == id("campfire")).unwrap())]);
    // every machine is a category named for it, with the machine as its one catalyst
    // (the assembler's are the grid's own recipes, under the grid's tabs)
    for m in machines().into_iter().filter(|&m| !RECIPES.furnaces[m].assembles) {
        let (cat, block) = (Cat::Machine(m), RECIPES.furnaces[m].block);
        assert!(cat_name(cat).starts_with(&cap(ITEMS.name(block))), "{cat:?}: {}", cat_name(cat));
        assert_eq!(catalysts(cat), [block]);
    }
}

/// Glass takes sand and limestone: a fire with a work of two inputs shows both its slots, empty too.
#[test]
fn a_fire_that_mixes_two_shows_both_inputs() {
    use engine::furnace::{Furnace, CRUCIBLE, FUEL, IN, IN2};
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    for (name, two) in [("bloomery", true), ("blast furnace", true), ("portable boiler", false), ("campfire", false), ("crusher", false), ("electric furnace", true), ("arc furnace", true)] {
        let d = RECIPES.furnace(ITEMS.named(name).unwrap()).unwrap();
        let l = layout(1280.0, 720.0, Screen::Furnace(b, pot(d, &Furnace::default()), more(d, &Furnace::default())), (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
        let has = |k: usize| l.spots.iter().any(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k);
        assert!(has(IN) && has(IN2) == two && has(FUEL) != (d.driven || d.powered) && has(CRUCIBLE) == d.crucible.is_some(), "{name}");
    }
}

/// How many of `n` things moved to a slot go: a fire holds one crucible, so one of a stack (the server refuses more: the click did nothing).
fn goes(to: (Holder, u16), n: u16) -> u16 {
    if matches!(to.0, Holder::Furnace(_)) && to.1 as usize == engine::furnace::CRUCIBLE { n.min(1) } else { n }
}

#[test]
fn one_crucible_of_a_stack_goes_in_a_fire() {
    let at = Holder::Furnace(Block { body: 0, face: 0, pos: glam::IVec3::ZERO });
    assert_eq!(goes((at, engine::furnace::CRUCIBLE as u16), 3), 1);
    assert_eq!(goes((at, engine::furnace::FUEL as u16), 3), 3);
    assert_eq!(goes((Holder::Ape, engine::furnace::CRUCIBLE as u16), 3), 3);
}

/// The words for a fuel too cold for a work of `heat` C in `def`: the coolest hot enough by name (a blast's share counted), if there is one.
fn hotter_fuel(def: &engine::recipes::FurnaceDef, heat: f32) -> String {
    let by = def.blast.map_or(0.0, |b| b.1);
    let hot = RECIPES.fuels.iter().filter(|x| def.fuel(&RECIPES, x.item).is_some() && x.heat + by >= heat);
    hot.min_by(|a, b| a.heat.total_cmp(&b.heat)).map_or("Needs hotter fuel".into(), |x| format!("Needs hotter fuel: {}", ITEMS.name(x.item)))
}

#[test]
fn a_fuel_too_cold_names_one_that_does() {
    let bloomery = RECIPES.furnace(BLOCKS.id("bloomery")).unwrap();
    assert_eq!(hotter_fuel(bloomery, 1400.0), "Needs hotter fuel: charcoal");
    assert_eq!(hotter_fuel(bloomery, 5000.0), "Needs hotter fuel");
}

/// A cold fire's words for how it is lit, by what the player `has`: a bow drill needs tinder too, which the window alone would not say.
fn light_with(has: &dyn Fn(&str) -> bool) -> &'static str {
    match (has("flint and steel"), has("bow drill"), has(items::TINDER)) {
        (true, ..) => "Light it with flint and steel",
        (_, true, true) => "Light it with the bow drill",
        (_, true, false) => "Needs tinder: 2 plant fibre",
        (_, false, true) => "Needs a bow drill to light it",
        _ => "Needs a bow drill and tinder",
    }
}

#[test]
fn a_cold_fire_says_what_lighting_it_still_takes() {
    let with = |h: &[&str]| light_with(&|n| h.contains(&n));
    assert!(with(&["bow drill"]).contains("tinder") && !with(&["bow drill", "tinder"]).contains("tinder"));
    assert!(with(&[]).contains("bow drill") && with(&[]).contains("tinder") && with(&["flint and steel"]).contains("flint and steel"));
    assert!([&[][..], &["bow drill"], &["tinder"], &["bow drill", "tinder"], &["flint and steel"]].iter().all(|h| with(h).len() <= 32));
}

/// How long a machine's window says why it took nothing, s.
const REFUSED_S: f32 = 4.0;

/// The words for a thing `st` that `f`, a `def`, lets not in slot `k`; None where it does. With no `k`, for a shift-click that found it
/// no slot (`Game::across`). As short as `stuck_text`'s.
fn refused_text(f: &engine::furnace::Furnace, def: &engine::recipes::FurnaceDef, st: Stack, k: Option<usize>) -> Option<String> {
    use engine::furnace::{Stuck, CRUCIBLE, FUEL, IN, INS, MOULD};
    let name = ITEMS.name(st.item);
    let pot = def.crucible.is_some();
    if k.is_none() {
        let holds = |k: usize| f.slots[k].map(|s| format!("Slot is taken: {}", ITEMS.name(s.item)));
        if RECIPES.crucible(st.item) && pot {
            return holds(CRUCIBLE);
        }
        if RECIPES.mould(st.item) && pot {
            return if f.crucible(def) { holds(MOULD) } else { Some("Put in a crucible first".into()) };
        }
        if def.fuel(&RECIPES, st.item).is_some() && f.slots[FUEL].is_some() {
            return holds(FUEL);
        }
        if f.takes(def, &RECIPES, st) {
            return holds(IN);
        }
    }
    let k = k.unwrap_or(IN);
    if k == FUEL {
        return def.fuel(&RECIPES, st.item).is_none().then(|| format!("No fuel: {name}"));
    }
    if !INS.contains(&k) {
        return None;
    }
    Some(match f.refuses(def, &RECIPES, st)? {
        // (meat over a fire with a crucible in it)
        Stuck::Alien(_) if f.crucible(def) && takes_bare(f, def, st) => "Take the crucible out first".into(),
        Stuck::Crucible if pot => "Put in a crucible first".into(),
        s @ (Stuck::Crucible | Stuck::Hotter(_) | Stuck::Fuel(_) | Stuck::Part(_)) => stuck_text(&s)?,
        _ => format!("No use here: {name}"),
    })
}

/// Whether `f` would take `st` with no crucible in it.
fn takes_bare(f: &engine::furnace::Furnace, def: &engine::recipes::FurnaceDef, st: Stack) -> bool {
    let mut g = f.clone();
    g.slots[engine::furnace::CRUCIBLE] = None;
    g.takes(def, &RECIPES, st)
}

#[test]
fn a_refused_click_says_why() {
    use engine::furnace::{Furnace, CRUCIBLE, FUEL, IN, MOULD, OUT};
    let one = |i: &str| Stack::new(ITEMS.named(i).unwrap(), 1);
    let with = |v: &[(usize, &str)], i: &str, k: Option<usize>| {
        let mut f = Furnace::default();
        v.iter().for_each(|&(k, n)| f.slots[k] = Some(one(n)));
        refused_text(&f, RECIPES.furnace(BLOCKS.id("campfire")).unwrap(), one(i), k)
    };
    // a shift-click: the slot it would go in is what counts, not the input
    assert_eq!(with(&[(FUEL, "twig")], "coal lump", None).as_deref(), Some("Slot is taken: twig"));
    assert_eq!(with(&[(CRUCIBLE, "crucible")], "crucible", None).as_deref(), Some("Slot is taken: crucible"));
    assert_eq!(with(&[(CRUCIBLE, "crucible"), (MOULD, "pick head mould")], "axe head mould", None).as_deref(), Some("Slot is taken: pick head mould"));
    assert_eq!(with(&[], "axe head mould", None).as_deref(), Some("Put in a crucible first"));
    assert_eq!(with(&[(CRUCIBLE, "crucible")], "raw meat", None).as_deref(), Some("Take the crucible out first"));
    assert_eq!(with(&[], "malachite rubble", None).as_deref(), Some("Put in a crucible first"));
    let says = |d: &str, i: &str, k: usize| refused_text(&Furnace::default(), RECIPES.furnace(BLOCKS.id(d)).unwrap(), one(i), Some(k));
    assert_eq!(says("campfire", "malachite rubble", IN).as_deref(), Some("Put in a crucible first"));
    assert_eq!(says("campfire", "bog iron", IN).as_deref(), Some("Needs a bloomery"));
    assert_eq!(says("blast furnace", "coke", IN).as_deref(), Some("Fuel slot: coke"));
    assert_eq!(says("trip hammer", "stick", IN).as_deref(), Some("No use here: stick"));
    assert_eq!(says("bloomery", "iron ingot", FUEL).as_deref(), Some("No fuel: iron ingot"));
    assert_eq!((says("campfire", "raw meat", IN), says("campfire", "twig", FUEL), says("campfire", "twig", OUT)), (None, None, None));
}

/// What the server last told of the machine at `b`, the one looked at when its window was opened.
fn told_why(w: &World, b: Block) -> Option<engine::factory::Why> {
    w.told_needs.filter(|n| n.0 == b).map(|n| n.1)
}

/// A machine window's words for what keeps it from working (`Furnace::stuck`); none when nothing is in it. Short: a line is some 32
/// letters.
fn stuck_text(s: &engine::furnace::Stuck) -> Option<String> {
    use engine::furnace::Stuck;
    Some(match s {
        Stuck::Empty => return None,
        Stuck::Twice => "Put it all in one slot".into(),
        Stuck::Apart => "These do not go together".into(),
        Stuck::Fuel(i) => format!("Fuel slot: {}", ITEMS.name(*i)),
        Stuck::Crucible => "Use a crucible in a campfire".into(),
        Stuck::Hotter(i) => format!("Needs a {}", ITEMS.name(*i)),
        Stuck::Alien(i) => format!("Take out the {}", ITEMS.name(*i)),
        Stuck::Part(i) => format!("The {} is not full", ITEMS.name(*i)),
        Stuck::Mould => "Put in a mould".into(),
        Stuck::Short(v) => v.first().map_or(String::new(), |&(i, n)| format!("Add {n} {}", ITEMS.name(i))),
        Stuck::Full => "Out is full: empty it".into(),
    })
}

/// The items whose name holds `query`, those with a recipe first when `made` (`find`), kept until the query or the item rows change:
/// the layout asks for it several times a frame while the inventory is open.
fn found(query: &str, made: bool) -> Vec<u16> {
    type Kept = Option<(usize, String, Vec<u16>)>;
    thread_local!(static KEPT: std::cell::RefCell<[Kept; 2]> = const { std::cell::RefCell::new([None, None]) });
    let rows = std::ptr::from_ref(ITEMS.now()) as usize;
    KEPT.with_borrow_mut(|kept| {
        let kept = &mut kept[made as usize];
        if kept.as_ref().is_none_or(|k| k.0 != rows || k.1 != query) {
            *kept = Some((rows, query.to_string(), find(query, made)));
        }
        kept.as_ref().unwrap().2.clone()
    })
}

/// Whether the item's name holds `q`, which is in small letters.
fn named(item: u16, q: &str) -> bool {
    ITEMS.name(item).to_lowercase().contains(q)
}

/// `found` worked out.
fn find(query: &str, made: bool) -> Vec<u16> {
    let q = query.to_lowercase();
    let mut v: Vec<u16> = ITEMS.shown.iter().copied().filter(|&i| named(i, &q)).collect();
    if made {
        v.sort_by_cached_key(|&i| RECIPES.making(i).is_none() && RECIPES.work_making(i).is_none());
    }
    v
}

/// What the crafting grid makes at once from the slots, 3 x 3 or 2 x 2, as Fill would lay it; kept until a slot or the recipes change (asked for
/// several times a frame).
fn makes(slots: &[Slot], three: bool) -> std::rc::Rc<std::collections::HashSet<u16>> {
    type Kept = Option<(usize, bool, Vec<Slot>, std::rc::Rc<std::collections::HashSet<u16>>)>;
    thread_local!(static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(None) });
    let rows = RECIPES.rows.as_ptr() as usize;
    KEPT.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|k| (k.0, k.1) != (rows, three) || k.2 != slots) {
            *kept = Some((rows, three, slots.to_vec(), std::rc::Rc::new(made_now(slots, three))));
        }
        kept.as_ref().unwrap().3.clone()
    })
}

/// `makes` worked out.
fn made_now(slots: &[Slot], three: bool) -> std::collections::HashSet<u16> {
    let held: std::collections::HashSet<u16> = slots.iter().flatten().map(|s| s.item).collect();
    // (most recipes want a thing not held at all: told without laying them out)
    let has = |r: &Recipe| r.cells.iter().flatten().filter(|c| !c.is_empty()).all(|c| c.iter().any(|i| held.contains(i)));
    // (laid out on a copy and made there: a drawn-from tank, or a thing left in the grid of a full pack, makes nothing)
    let can = |r: &&Recipe| {
        !r.assembler && has(r) && fill_plan(slots, r, three).is_some_and(|(moves, lack)| {
            let mut s = slots.to_vec();
            lack.is_empty() && moves.iter().all(|m| items::shift(&mut s, m.0, None, m.1, m.2)) && RECIPES.matched(&s, three).is_some_and(|x| x.out.0 == r.out.0 && engine::recipes::make(&mut s, x, 1).0 == 1)
        })
    };
    RECIPES.rows.iter().filter(can).map(|r| r.out.0).collect()
}

#[test]
fn what_can_be_made_now_is_told_and_comes_first() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s = items::ape();
    assert!(makes(&s, true).is_empty(), "bare hands make nothing");
    items::give(&mut s, Stack::new(id("flint"), 2));
    items::give(&mut s, Stack::new(id("oak log"), 1));
    assert!(!makes(&s, false).contains(&id("workbench")), "one log of two");
    items::give(&mut s, Stack::new(id("oak log"), 1));
    assert!(makes(&s, false).contains(&id("workbench")));
    items::give(&mut s, Stack::new(id("twig"), 2));
    items::give(&mut s, Stack::new(id("plant fibre"), 2));
    items::give(&mut s, Stack::new(id("flint"), 1));
    assert!(!makes(&s, false).contains(&id("flint pick")) && makes(&s, true).contains(&id("flint pick")), "at the workbench only");
    let v = first(vec![id("glass"), id("flint pick"), id("chest"), id("workbench")], &makes(&s, true));
    assert_eq!(v, [id("flint pick"), id("workbench"), id("glass"), id("chest")], "the rest in its order");
    // a drawn-from stack makes nothing, and one that is whole in a later slot is taken instead
    let pump = RECIPES.rows.iter().find(|r| !r.assembler && r.cells.iter().flatten().any(|c| c.contains(&id("bucket")))).unwrap();
    let mut s = items::ape();
    for c in pump.cells.iter().flatten().filter(|c| !c.is_empty()) {
        items::give(&mut s, Stack::new(c[0], 1));
    }
    assert!(makes(&s, true).contains(&pump.out.0));
    let at = s.iter().position(|t| t.is_some_and(|t| t.item == id("bucket"))).unwrap();
    s[at].as_mut().unwrap().payload = 5;
    assert!(!makes(&s, true).contains(&pump.out.0), "a bucket with something in it");
    let free = items::usable(&s).filter(|&k| s[k].is_none()).last().unwrap();
    s[free] = Some(Stack::new(id("bucket"), 1));
    assert!(makes(&s, true).contains(&pump.out.0), "the empty one is laid");
}

/// The list with what can be made `now` in front, each part in the order it had.
fn first(mut v: Vec<u16>, now: &std::collections::HashSet<u16>) -> Vec<u16> {
    v.sort_by_key(|i| !now.contains(i));
    v
}

/// The kept lists are the ones worked out, whatever was asked before; and asking again costs less.
#[test]
fn the_item_list_is_kept_and_right() {
    for q in ["", "iron", "", "IRON", "no such thing", "iron"] {
        for made in [true, false] {
            assert_eq!(found(q, made), find(q, made), "{q:?} {made}");
        }
    }
    let time = |f: &dyn Fn() -> Vec<u16>| {
        let t = std::time::Instant::now();
        for _ in 0..20 {
            assert!(!std::hint::black_box(f()).is_empty());
        }
        t.elapsed().as_secs_f64() * 50.0
    };
    let (kept, whole) = (time(&|| found("", true)), time(&|| find("", true)));
    println!("the item list: kept {kept:.4} ms, worked out {whole:.4} ms");
    assert!(kept < whole, "kept {kept} ms, worked out {whole} ms");
}

/// The heading over a furnace's inputs: how many go in together.
fn in_head(two: bool, three: bool, mould: bool) -> &'static str {
    // ("In (three to mix)" would run into Out's heading)
    match (two, three, mould) {
        (_, true, _) => "In (three)",
        (true, _, true) => "In (two)",
        (true, _, false) => "In (two)",
        _ => "In",
    }
}

/// Every machine's window, empty and with a crucible in it: its headings ("CRUCIBLE" was hidden under the Out slot) and the
/// line that says what it does lie over no slot and over no other heading.
#[test]
fn a_machine_windows_words_are_clear_of_its_slots() {
    use engine::furnace::{Furnace, CRUCIBLE, FUEL, IN, IN2, IN3, MOULD, OUT};
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let over = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    for d in &RECIPES.furnaces {
        let mut full = Furnace::default();
        full.slots[CRUCIBLE] = d.crucible.map(|c| Stack::new(c.0, 1));
        for f in [Furnace::default(), full] {
            let l = layout(1280.0, 720.0, Screen::Furnace(b, pot(d, &f), more(d, &f)), (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
            let spot = |k: usize| l.spots.iter().find(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k).map(|s| s.2);
            let name = engine::blocks::BLOCKS.get(d.block).map_or("?", |x| x.name.as_str());
            let ins = in_head(spot(IN2).is_some(), spot(IN3).is_some(), spot(MOULD).is_some());
            let heads = [(IN, if d.assembles { "In" } else { ins }), (OUT, "Out"), (FUEL, "Fuel"), (CRUCIBLE, "Crucible"), (MOULD, "Mould")];
            let mut words: Vec<[f32; 4]> = heads.iter().filter_map(|(k, h)| spot(*k).map(|s| [s[0], s[1] - 18.0, hud::text_width(h), 14.0])).collect();
            // (an assembler's line is under its second row of inputs)
            if let Some(i) = spot(IN).filter(|_| !d.assembles) {
                words.push([i[0], i[1] + SIZE + 8.0, hud::text_width("Needs a shaft or wired power"), 16.0]);
            }
            // its name and the Recipes button beside it
            assert!(l.makes[0] > l.panel[0] + PAD + 14.0 + name.len() as f32 * hud::ADV * hud::PX * 1.5 + 8.0, "{name}: Recipes over its name");
            for (k, w) in words.iter().enumerate() {
                assert!(l.spots.iter().all(|s| !over(s.2, *w)), "{name}: words {k} over a slot");
                assert!(words[..k].iter().all(|o| !over(*o, *w)), "{name}: words {k} over others");
                assert!(w[0] + w[2] <= l.panel[0] + l.panel[2], "{name}: words {k} off the window");
            }
        }
    }
}

/// [draft] A machine window of three inputs says three over them, its heading clear of the outputs' (the shot of the
/// chemical reactor with three in and three out read "In (two to mix)").
#[test]
fn three_inputs_are_headed_three_and_clear_of_the_outputs() {
    use engine::furnace::{Furnace, IN, IN2, IN3, MOULD};
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let d = RECIPES.furnace(ITEMS.named("chemical reactor").unwrap()).unwrap();
    let mut f = Furnace::default();
    f.slots[IN3] = Some(Stack::new(ITEMS.named("stick").unwrap(), 1));
    let l = layout(1280.0, 720.0, Screen::Furnace(b, pot(d, &f), more(d, &f)), (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
    let spot = |k: usize| l.spots.iter().find(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k).map(|s| s.2);
    let s = in_head(spot(IN2).is_some(), spot(IN3).is_some(), spot(MOULD).is_some());
    assert!(s.contains("three"), "{s}");
    let i = spot(IN).unwrap();
    assert!(i[0] + s.len() as f32 * hud::ADV * hud::SMALL + 8.0 <= l.out[0], "{s} runs into Out: {i:?} {:?}", l.out);
}

/// [draft] Several outputs: a machine whose works give two shows a second out slot (the chemical reactor's acid and lead,
/// the crusher's gold and quartz), one with no such work none; a slot holding something always shows.
#[test]
fn a_machine_whose_works_give_two_shows_a_second_out_slot() {
    use engine::furnace::{Furnace, IN3, OUT2, OUT3};
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let shows = |name: &str, f: &Furnace| {
        let d = RECIPES.furnace(ITEMS.named(name).unwrap()).unwrap();
        let l = layout(1280.0, 720.0, Screen::Furnace(b, pot(d, f), more(d, f)), (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
        [IN3, OUT2, OUT3].map(|k| l.spots.iter().any(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k))
    };
    let empty = Furnace::default();
    // (cryolite takes three inputs in the reactor and in the aluminium smelter: their third slot shows empty too)
    assert_eq!(shows("chemical reactor", &empty), [true, true, false]);
    assert_eq!(shows("aluminium smelter", &empty), [true, false, false]);
    assert_eq!(shows("crusher", &empty), [false, true, false]);
    // the bloomery, not the electric furnace: its 1500 C reaches taenite's two-output melt at 1460 (the meteorites)
    assert_eq!(shows("bloomery", &empty), [false, false, false]);
    let mut held = Furnace::default();
    held.slots[OUT3] = Some(Stack::new(ITEMS.named("quartz").unwrap(), 1));
    assert_eq!(shows("bloomery", &held), [false, true, true]);
}

#[test]
fn a_categorys_catalysts_are_its_stations_and_a_stations_uses_are_all_of_it() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let fire = |block: &str| Cat::Fire(fires().iter().position(|&f| RECIPES.furnaces[f].block == id(block)).unwrap());
    let (bench, campfire, crucible) = (id("workbench"), id("campfire"), id("crucible"));
    let (bloomery, blast, electric) = (id("bloomery"), id("blast furnace"), id("electric furnace"));
    // the hand's recipes are made at a workbench too; a fire's by every furnace hot enough
    assert_eq!(catalysts(Cat::Hand), [bench, id("assembler"), id("industrial assembler")]);
    assert_eq!(catalysts(Cat::Bench), [bench, id("assembler"), id("industrial assembler")]);
    assert_eq!(catalysts(fire("campfire")), [campfire, bloomery, electric, blast, id("solar furnace")]);
    assert_eq!(catalysts(Cat::Crucible), [crucible, campfire], "the crucible in a campfire (ADR 0324)");
    assert_eq!(catalysts(fire("bloomery")), [bloomery, electric, blast, id("solar furnace")]);
    assert_eq!(catalysts(fire("electric furnace")), [electric, blast, id("solar furnace")]);
    assert_eq!(catalysts(fire("blast furnace")), [blast, id("solar furnace")]);
    assert!(catalysts(Cat::Fire(fires().len())).is_empty(), "none gets hot enough");
    // a station's uses: every card of the categories it does (JEI's catalyst), as well as its own uses
    for (station, cats) in [(bench, vec![Cat::Hand, Cat::Bench]), (crucible, vec![Cat::Crucible]), (campfire, vec![fire("campfire"), Cat::Crucible])] {
        let uses = uses_of(station);
        let want: Vec<Card> = all_cards().filter(|c| cats.contains(&cat_of(*c))).collect();
        assert!(!want.is_empty() && want.iter().all(|c| uses.contains(c)), "{}: {uses:?}", ITEMS.name(station));
    }
    // (its window's button shows them; none where nothing is made)
    assert!(["crusher", "fuel works", "bloomery", "assembler"].iter().all(|n| makes_any(id(n)) && !uses_of(id(n)).is_empty()));
    assert!(!makes_any(id("generator")) && !makes_any(id("planks")));
    // (and first what it makes itself, not what is built with it)
    for n in ["crusher", "fuel works", "bloomery", "electric furnace", "assembler"] {
        let mut s = Shown::default();
        s.show_station(id(n), own_cat(id(n)));
        assert_eq!(s.cat(), Some(own_cat(id(n))), "{n}");
        assert!(catalysts(own_cat(id(n))).contains(&id(n)), "{n}");
    }
    assert_eq!(own_cat(id("assembler")), Cat::Hand);
    // and a station shown takes the category asked for
    let mut s = Shown::default();
    s.show_station(crucible, Cat::Crucible);
    assert_eq!((s.item, s.uses, s.cat()), (Some(crucible), true, Some(Cat::Crucible)));
}

#[test]
fn the_windows_rows_scroll_and_turn_pages_within_the_cards() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s = Shown::default();
    // copper's uses in a crucible: the casts and bronze (its bench and hand rows are tabs of their own)
    s.show(id("copper ingot"), true);
    s.cat = s.cats().iter().position(|c| *c == Cat::Crucible).unwrap();
    let rows = s.rows();
    let n = rows.len();
    assert!(n >= 4, "copper's crucible uses: {n}");
    s.scroll(-1, 2);
    assert_eq!(s.row, 0, "not above the first");
    s.scroll(100, 2);
    assert_eq!(s.row, n - 2, "the last two in view, no further");
    assert_eq!((s.in_view(0, 2), s.in_view(1, 2), s.in_view(2, 2)), (Some(rows[n - 2]), Some(rows[n - 1]), None));
    assert_eq!(s.page(2).1, n.div_ceil(2));
    assert_eq!(s.page(2).0, n.div_ceil(2) - 1, "at the end: the last page");
    // the pages turn round
    s.scroll(-100, 2);
    s.turn(1, 2);
    assert_eq!((s.row, s.page(2).0), (2, 1));
    s.scroll(-100, 2);
    s.turn(-1, 2);
    assert_eq!(s.page(2).0, n.div_ceil(2) - 1, "back from the first page is the last");
    // all fit: nothing scrolls
    s.scroll(5, n + 3);
    assert_eq!(s.row, 0);
    // a tab chosen starts at its first row; Back returns to the tab and row it was on
    s.scroll(1, 2);
    s.show(id("bronze ingot"), false);
    assert!(s.back() && (s.item, s.row) == (Some(id("copper ingot")), 1));
}

/// JEI's "+" on a row: the recipe of the row it is on, scrolled anywhere, is the one laid in the grid.
#[test]
fn a_rows_fill_fills_that_rows_recipe() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s = Shown::default();
    s.show(id("stick"), true);
    let k = s.cats().iter().position(|c| *c == Cat::Hand).unwrap();
    s.choose(k);
    let at = s.rows().iter().position(|c| matches!(c, Card::Craft(r) if RECIPES.rows[*r].name == "copper pick")).unwrap();
    s.scroll(at as isize, 1);
    let Some(Card::Craft(r)) = s.in_view(0, 1) else { panic!("no craft in view") };
    let pick = &RECIPES.rows[r];
    assert_eq!(pick.name, "copper pick");
    let mut slots = items::ape();
    items::give(&mut slots, Stack::new(id("copper pick head"), 1));
    items::give(&mut slots, Stack::new(id("stick"), 1));
    for (a, b, n) in fill_plan(&slots, pick, true).unwrap().0 {
        assert!(items::shift(&mut slots, a, None, b, n));
    }
    assert_eq!(RECIPES.matched(&slots, true).map(|r| r.name.as_str()), Some("copper pick"));
}

/// Shift's Fill: every cell gets as many as the slots make, whole makes only, and a tool that stays is laid once.
#[test]
fn shift_fills_for_as_many_as_the_slots_make() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let laid = |s: &mut Vec<Slot>, r: &Recipe| {
        for (a, b, n) in fill_most(s, r, true).unwrap() {
            assert!(items::shift(s, a, None, b, n) && items::ape_fits(s), "{a} to {b}, {n}");
        }
        (0..r.cells.len()).filter(|c| r.cells[*c].is_some()).map(|c| s[items::CRAFT_AT + c / r.w * 3 + c % r.w].map_or(0, |t| t.n)).collect::<Vec<_>>()
    };
    let bench = RECIPES.named("workbench").unwrap();
    // seven flint and nine logs: three benches, one flint and three logs left
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("flint"), 7));
    items::give(&mut s, Stack::new(id("log"), 9));
    assert_eq!(laid(&mut s, bench), [3, 3, 3, 3]);
    assert_eq!((items::count(&s, id("flint")), items::count(&s, id("log"))), (1, 3));
    assert_eq!(laid(&mut s, bench), [3, 3, 3, 3], "pressed again: the same");
    // kinds that do as well: one log and ten birch logs, or three of each, make three benches
    for (log, birch) in [(1, 10), (3, 3)] {
        let mut s = items::ape();
        items::give(&mut s, Stack::new(id("flint"), 6));
        items::give(&mut s, Stack::new(id("log"), log));
        items::give(&mut s, Stack::new(id("birch log"), birch));
        assert_eq!(laid(&mut s, bench), [3, 3, 3, 3], "{log} and {birch}");
    }
    // all of it lying in one cell of the grid each, and a stick in the way
    let mut s = items::ape();
    s[CRAFT_AT] = Some(Stack::new(id("flint"), 16));
    s[CRAFT_AT + 3] = Some(Stack::new(id("log"), 20));
    s[CRAFT_AT + 2] = Some(Stack::new(id("stick"), 3));
    assert_eq!(laid(&mut s, bench), [8, 8, 8, 8]);
    assert_eq!((items::count(&s, id("log")), items::count(&s, id("stick"))), (4, 3));
    // no cell over its stack: flint goes by sixteens
    let mut s = items::ape();
    (0..4).for_each(|_| _ = items::give(&mut s, Stack::new(id("flint"), 16)));
    items::give(&mut s, Stack::new(id("log"), 64));
    assert_eq!(laid(&mut s, bench), [16, 16, 16, 16]);
    // a flint short: nothing is laid
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("flint"), 1));
    items::give(&mut s, Stack::new(id("log"), 9));
    assert_eq!(fill_most(&s, bench, true), Some(vec![]));
    // a recipe with a tool that stays: the tool once, the rest filled up
    let r = RECIPES.rows.iter().find(|r| !r.assembler && r.kept.iter().filter(|k| **k).count() == 1 && r.cells.iter().flatten().count() == 2 && r.cells.iter().zip(&r.kept).any(|(c, k)| !k && c.as_ref().is_some_and(|c| ITEMS.stack(c[0]) > 4))).expect("a recipe with a tool");
    let mut s = items::ape();
    for (c, k) in r.cells.iter().zip(&r.kept).filter_map(|(c, k)| c.as_ref().map(|c| (c, k))) {
        items::give(&mut s, Stack::new(c[0], if *k { 1 } else { 4 }));
    }
    let mut n = laid(&mut s, r);
    n.sort();
    assert_eq!(n, [1, 4], "{}", r.name);
}

/// Every way `item` is made: its grid recipes, then the furnace works that give it.
pub(crate) fn recipes_of(item: u16) -> Vec<Card> {
    let crafts = RECIPES.rows.iter().enumerate().filter(|r| r.1.out.0 == item).map(|r| Card::Craft(r.0));
    crafts.chain(RECIPES.works.iter().enumerate().filter(|w| w.1.outputs().any(|o| o.0 == item)).map(|w| Card::Work(w.0))).collect()
}

/// Whether station `m` makes anything: a generator does not. (Asked every frame its window is open, so found once.)
fn makes_any(m: u16) -> bool {
    static MAKERS: std::sync::OnceLock<std::collections::HashSet<u16>> = std::sync::OnceLock::new();
    MAKERS.get_or_init(|| all_cards().flat_map(|c| catalysts(cat_of(c))).collect()).contains(&m)
}

/// The category machine `m` is there for: its own works, its fire's, else what is laid on a grid.
fn own_cat(m: u16) -> Cat {
    let is = |k: &usize| RECIPES.furnaces[*k].block == m;
    // (an assembler's works are the grid's)
    machines().into_iter().filter(|k| !RECIPES.furnaces[*k].assembles).find(is).map(Cat::Machine).or_else(|| fires().iter().position(is).map(Cat::Fire)).unwrap_or(Cat::Hand)
}

/// Every recipe `item` goes into: a grid recipe with it in a cell, a work taking it in, as the second metal or as
/// the mould.
pub(crate) fn uses_of(item: u16) -> Vec<Card> {
    let crafts = RECIPES.rows.iter().enumerate().filter(|r| r.1.cells.iter().flatten().any(|c| c.contains(&item))).map(|r| Card::Craft(r.0));
    let takes = |w: &engine::recipes::Work| w.input.0 == item || w.with.is_some_and(|x| x.0 == item) || w.more.iter().any(|x| x.0 == item) || w.mould == Some(item);
    let mut v: Vec<Card> = crafts.chain(RECIPES.works.iter().enumerate().filter(|w| takes(w.1)).map(|w| Card::Work(w.0))).collect();
    // a station's uses are all its categories make (JEI's catalyst)
    let cats: Vec<Cat> = [Cat::Hand, Cat::Bench].into_iter().chain((0..fires().len()).map(Cat::Fire)).chain([Cat::Crucible]).chain(machines().into_iter().map(Cat::Machine)).filter(|c| catalysts(*c).contains(&item)).collect();
    if !cats.is_empty() {
        v.extend(all_cards().filter(|c| cats.contains(&cat_of(*c))));
        v.sort();
        v.dedup();
    }
    v
}

/// Where the recipe window is (JEI's): open or not, the item shown, its recipes or its uses, the category tab
/// chosen, its first row in view, and the way back.
#[derive(Default, Debug, Clone)]
pub(crate) struct Shown {
    pub item: Option<u16>,
    pub uses: bool,
    pub cat: usize,
    pub row: usize,
    pub open: bool,
    /// Opened from a page of the journal's book: Esc closes it back to the book (ADR 0403); closed
    /// any other way, forgotten.
    pub lent: bool,
    /// The item's Plan shown in place of its recipes (`planner`).
    pub plan: Option<crate::planner::Plan>,
    back: Vec<(u16, bool, usize, usize, Option<crate::planner::Plan>)>,
}

/// How far back the viewer remembers.
const BACK_MAX: usize = 32;

impl Shown {
    /// The window opened on `item`'s recipes (`uses`: its uses) from their first tab and row; what was shown kept
    /// for Back. The same view again keeps its tab and row.
    pub(crate) fn show(&mut self, item: u16, uses: bool) {
        self.open = true;
        if let Some(i) = self.item {
            if (i, self.uses, self.plan.is_some()) == (item, uses, false) {
                return;
            }
            if self.back.len() == BACK_MAX {
                self.back.remove(0);
            }
            self.back.push((i, self.uses, self.cat, self.row, self.plan.take()));
        }
        (self.item, self.uses, self.cat, self.row) = (Some(item), uses, 0, 0);
    }

    /// The Plan of the item in view, in place of its recipes; what was shown kept for Back.
    pub(crate) fn show_plan(&mut self) {
        let (Some(i), None) = (self.item, &self.plan) else { return };
        self.show(i, !self.uses);
        (self.uses, self.plan) = (false, Some(crate::planner::Plan::of(i, None)));
    }

    /// The Plan's amount a minute stepped up (`d` 1) or down (-1).
    pub(crate) fn plan_by(&mut self, d: isize) {
        if let (Some(i), Some(p)) = (self.item, &mut self.plan) {
            *p = crate::planner::Plan::of(i, Some(p.next(d)));
        }
    }

    /// How many rows there are to scroll: the chosen tab's cards, or the Plan's steps.
    fn len(&self) -> usize {
        self.plan.as_ref().map_or_else(|| self.rows().len(), |p| p.steps.len())
    }

    /// A station's uses on the tab of category `cat` (JEI's catalyst clicked: everything it makes).
    pub(crate) fn show_station(&mut self, item: u16, cat: Cat) {
        self.show(item, true);
        if let Some(k) = self.cats().iter().position(|c| *c == cat) {
            self.choose(k);
        }
    }

    /// The window closed (Esc), its way back forgotten.
    pub(crate) fn close(&mut self) {
        (self.open, self.item, self.lent, self.plan) = (false, None, false, None);
        self.back.clear();
    }

    /// The view before this one, on the tab and row it was left on; false when there is none.
    pub(crate) fn back(&mut self) -> bool {
        let Some((i, u, c, r, plan)) = self.back.pop() else { return false };
        (self.item, self.uses, self.cat, self.row, self.plan) = (Some(i), u, c, r, plan);
        true
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Every card of the view, all its tabs'.
    pub(crate) fn cards(&self) -> Vec<Card> {
        self.item.filter(|_| self.plan.is_none()).map_or_else(Vec::new, |i| if self.uses { uses_of(i) } else { recipes_of(i) })
    }

    /// The categories its cards fall in, in order: the window's tabs.
    pub(crate) fn cats(&self) -> Vec<Cat> {
        let mut c: Vec<Cat> = self.cards().into_iter().map(cat_of).collect();
        c.sort();
        c.dedup();
        c
    }

    /// The tab chosen (kept inside the tabs there are).
    pub(crate) fn cat(&self) -> Option<Cat> {
        let c = self.cats();
        c.get(self.cat.min(c.len().saturating_sub(1))).copied()
    }

    /// The chosen tab's cards: the window's rows.
    pub(crate) fn rows(&self) -> Vec<Card> {
        let cat = self.cat();
        self.cards().into_iter().filter(|c| Some(cat_of(*c)) == cat).collect()
    }

    /// Tab `k` chosen, from its first row.
    pub(crate) fn choose(&mut self, k: usize) {
        (self.cat, self.row) = (k, 0);
    }

    /// The rows moved by `d` (the wheel), `fit` in view: never above the first nor past where the last is in view.
    pub(crate) fn scroll(&mut self, d: isize, fit: usize) {
        let most = self.len().saturating_sub(fit);
        self.row = (self.row as isize + d).clamp(0, most as isize) as usize;
    }

    /// The page in view and how many there are, `fit` rows a page (at the end: the last).
    pub(crate) fn page(&self, fit: usize) -> (usize, usize) {
        let n = self.len();
        let pages = n.div_ceil(fit.max(1)).max(1);
        (if self.row >= n.saturating_sub(fit) && self.row > 0 { pages - 1 } else { self.row / fit.max(1) }, pages)
    }

    /// The next page (`d` 1) or the one before (-1), round.
    pub(crate) fn turn(&mut self, d: isize, fit: usize) {
        let (k, n) = self.page(fit);
        let most = self.len().saturating_sub(fit);
        self.row = ((k as isize + d).rem_euclid(n as isize) as usize * fit).min(most);
    }

    /// The card in the `k`th row in view.
    pub(crate) fn in_view(&self, k: usize, fit: usize) -> Option<Card> {
        (k < fit).then(|| self.rows().get(self.row + k).copied()).flatten()
    }
}

/// The viewer's cells for a furnace's work, left to right: its input, an alloy's second input beside it, a third
/// input, the mould last (an empty cell where it has none); three at most.
fn work_cells(w: &engine::recipes::Work) -> Vec<Option<(u16, u16)>> {
    std::iter::once(Some(w.input)).chain(w.with.map(Some)).chain(w.more.iter().copied().map(Some)).chain([w.mould.map(|m| (m, 1))]).take(3).collect()
}

#[test]
fn the_viewer_shows_both_of_an_alloys_inputs() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let bronze = RECIPES.works.iter().find(|w| w.out.0 == id("bronze ingot") && w.mould.is_none()).unwrap();
    assert_eq!(work_cells(bronze), [Some((id("copper ingot"), 3)), Some((id("tin ingot"), 1)), None]);
    let cast = RECIPES.work_making(id("bronze pick head")).unwrap();
    assert_eq!(work_cells(cast), [Some((id("bronze ingot"), 2)), Some((id("pick head mould"), 1))]);
}

/// [draft] A work of several inputs and outputs shows them all in the viewer, three each at most: it is found by any of
/// its outputs, and its row's cells hold a third input too.
#[test]
fn the_viewer_shows_every_output_and_input_of_a_work() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let acid = RECIPES.works.iter().position(|w| w.name == "sulfuric acid").unwrap();
    assert!(recipes_of(id("lead ingot")).contains(&Card::Work(acid)), "found by its second output");
    let mut three = RECIPES.works[acid].clone();
    three.more = vec![(id("stick"), 3)];
    assert_eq!(work_cells(&three), [Some(three.input), three.with, Some(three.more[0])]);
}

/// Whether the place button with Shift held puts `held` against a block that opens (a chest, a workbench, a door) instead of
/// opening it, as Minecraft's (bugs/2026-12-23_14-40-02): a block or a bucket that
/// holds something; anything else, or nothing, still opens it.
fn places(held: Slot) -> bool {
    held.is_some_and(|s| BLOCKS.get(s.item).is_some() || ITEMS.held_fluid(s).is_some())
}

#[test]
fn shift_places_blocks_and_buckets_against_what_opens() {
    let st = |n: &str| Some(Stack::new(ITEMS.named(n).unwrap(), 1));
    assert!(places(st("chest")) && places(st("water bucket")));
    assert!(!places(None) && !places(st("bucket")) && !places(st("stick")) && !places(st("copper pick")));
}

/// Whether a shift-click sends the fuel `st` to the input slot `input` of the fire `f`, not to its fuel: one the fire makes something
/// of (a log chars, a coal lump cokes) once it has fuel or burns, while there is room (the developer, 2026-12-25).
fn chars(d: &engine::recipes::FurnaceDef, f: &engine::furnace::Furnace, st: Stack, input: Option<usize>) -> bool {
    let room = input.is_some_and(|k| f.slots[k].is_none_or(|t| t.item == st.item && t.n < ITEMS.stack(t.item)));
    room && (f.burning() || f.slots[engine::furnace::FUEL].is_some()) && f.works_alone(d, &RECIPES, st)
}

#[test]
fn a_shift_click_sends_logs_to_char_once_the_fire_has_fuel() {
    use engine::furnace::{Furnace, FUEL, IN};
    let st = |n: &str, k: u16| Stack::new(ITEMS.named(n).unwrap(), k);
    let def = |n: &str| RECIPES.furnace(BLOCKS.id(n)).unwrap();
    let (camp, bloom) = (def("campfire"), def("bloomery"));
    let mut f = Furnace::default().whole();
    assert!(!chars(camp, &f, st("oak log", 8), Some(IN)), "an empty fire is fuelled first");
    f.slots[FUEL] = Some(st("twig", 2));
    assert!(chars(camp, &f, st("oak log", 8), Some(IN)));
    assert!(!chars(camp, &f, st("coal lump", 8), Some(IN)), "a campfire is too cool to coke coal");
    assert!(chars(bloom, &f, st("coal lump", 8), Some(IN)));
    assert!(!chars(bloom, &f, st("charcoal", 8), Some(IN)), "charcoal is a fuel, and works only beside another thing");
    f.slots[IN] = Some(st("oak log", ITEMS.stack(st("oak log", 1).item)));
    assert!(!chars(camp, &f, st("oak log", 8), Some(IN)), "a full input leaves the fuel");
    assert!(!chars(camp, &f, st("pine log", 8), None), "no input takes it");
}

/// The ape's slot a stack lifted out of slot `i` of `h` goes to at once (bugs/2026-12-23_13-55-08: a furnace smelted on with
/// what the pointer held): from a furnace, a chest or a crafting cell, its last open empty slot. None: it stays
/// where it lies until it is put down (the ape's own slots, a pile, no room).
fn rests(h: Holder, i: u16, inv: &[Slot]) -> Option<usize> {
    let station = match h {
        Holder::Furnace(_) | Holder::Chest(_) | Holder::Bin => true,
        Holder::Ape => (items::CRAFT_AT..items::CRAFT_AT + items::CRAFT).contains(&(i as usize)),
        _ => false,
    };
    items::usable(inv).filter(|&k| station && inv[k].is_none()).last()
}

#[test]
fn a_stack_lifted_from_a_station_leaves_it_at_once() {
    let at = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let mut inv = items::ape();
    let last = items::open(&inv) - 1;
    assert_eq!(rests(Holder::Furnace(at), 0, &inv), Some(last));
    assert_eq!(rests(Holder::Ape, items::CRAFT_AT as u16, &inv), Some(last));
    assert_eq!((rests(Holder::Ape, 3, &inv), rests(Holder::Pile(at), 0, &inv)), (None, None));
    items::usable(&inv.clone()).for_each(|k| inv[k] = Some(Stack::new(ITEMS.named("flint").unwrap(), 1)));
    assert_eq!(rests(Holder::Chest(at), 0, &inv), None, "no room: as before");
}

/// Whether a player whose feet are at `me` is out of reach of the block at `p` that opened a yard's store, as the server has it.
pub(crate) fn store_left(p: glam::DVec3, me: glam::DVec3) -> bool {
    p.distance(me) > items::BENCH_REACH
}

impl App {
    /// The items creative's grid shows on the open tab: a tab's own, or every one whose name holds the search. On
    /// the crafting screen the recipe viewer's: every one whose name holds the search, what can be made now first, then those with a recipe.
    pub(crate) fn grid_items(&self) -> Vec<u16> {
        if !self.crafting() && self.inv_tab < TABS.len() {
            return ITEMS.tabs[self.inv_tab].clone();
        }
        if self.stores_on() {
            return self.stores.list(&self.inv_query);
        }
        let all = found(&self.inv_query, self.crafting());
        if self.crafting() { first(all, &self.makes_now()) } else { all }
    }

    /// What the open window's grid makes at once from what is held: in the inventory or at a workbench; elsewhere there is no grid.
    fn makes_now(&self) -> std::rc::Rc<std::collections::HashSet<u16>> {
        match self.screen() {
            Screen::Inventory => makes(&self.inv, false),
            Screen::Bench => makes(&self.inv, true),
            _ => Default::default(),
        }
    }

    /// The recipe viewer's items: the crafting screen's are the grid's (`grid_items`); creative's grid keeps its
    /// tabs while its viewer lists every item whose name holds the search (bugs/2026-11-25_20-03-16).
    pub(crate) fn dock_items(&self) -> Vec<u16> {
        if self.crafting() {
            return self.grid_items();
        }
        found(&self.inv_query, false)
    }

    /// The viewer's first row in view: the grid's scroll on the crafting screen, its own in creative.
    fn dock_from(&self) -> usize {
        if self.crafting() { self.inv_scroll } else { self.dock_scroll }
    }

    /// The pointer is over the open recipe window: the rows it fits (the wheel scrolls them).
    pub(crate) fn pointer_on_win(&self) -> Option<usize> {
        let l = self.inv_layout();
        (self.recipe_view.open && inside(l.win, self.inv_pointer(&l))).then_some(l.fit)
    }

    /// The pointer is over the docked viewer.
    pub(crate) fn pointer_on_dock(&self) -> bool {
        let l = self.inv_layout();
        inside(l.dock, self.inv_pointer(&l))
    }

    /// Whether the screen is survival's, with the crafting grid and the viewer: in survival, or at a workbench.
    pub(crate) fn crafting(&self) -> bool {
        !self.creative || self.open_block().is_some()
    }

    /// The open furnace's row (`recipes::FurnaceDef`).
    fn furnace_def(&self) -> Option<&'static engine::recipes::FurnaceDef> {
        RECIPES.furnace(self.store_block(self.furnace.as_ref()?.0))
    }

    /// The open machine, where it makes anything: its Recipes button shows that (`uses_of` a station).
    fn makes(&self) -> Option<u16> {
        self.furnace_def().map(|d| d.block).filter(|m| makes_any(*m))
    }

    /// The rows the grid or the viewer scrolls by at most.
    pub(crate) fn inv_scroll_most(&self) -> usize {
        let l = self.inv_layout();
        let (cols, rows) = if self.crafting() { (l.cols, l.vrows) } else { (COLS, GRID_ROWS) };
        self.grid_items().len().div_ceil(cols).saturating_sub(rows)
    }

    /// The block aimed at whose place button opens a window (ADR 0140): a use, which comes before
    /// a strike or a place against it, alive and within `items::BENCH_REACH` of the feet, as the server's rule.
    pub(crate) fn use_target(&self) -> Option<Block> {
        if self.shift && !self.hammer && places(self.inv.get(self.slot).copied().flatten()) {
            return None;
        }
        let (hit, before) = self.aim.filter(|_| self.dead.is_none())?;
        // any cell of a formed machine is the machine, but with a block or the build hammer in hand only its interface: the block (a pipe, a shaft, a cable)
        // goes against the part aimed at (ADR 0455)
        let block_in_hand = !self.hammer && self.inv.get(self.slot).copied().flatten().is_some_and(|s| BLOCKS.get(s.item).is_some());
        let held = self.hammer || block_in_hand;
        // (a formed piece with a window of its own is itself: the space elevator's desk and cabin door, [draft])
        let own = BLOCKS.get(self.world.block(hit)).is_some_and(|d| d.window.is_some());
        let hit = engine::multiblocks::of(&self.world, hit).filter(|b| *b == hit || !held && !own).unwrap_or(hit);
        // (an interface whose machine is still to build: how it is built, its guide)
        let plan = |m: u16| !held && engine::multiblocks::heart(m).is_some_and(|h| !h.2);
        let near = self.world.block_centre(hit).distance(self.me.pos) <= items::BENCH_REACH;
        // a door aimed at by its top with a block in hand takes the place: a door goes over a door (ADR 0213)
        let on_top = before.pos == hit.pos + glam::IVec3::Z && (before.face, before.body) == (hit.face, hit.body);
        // (a clutch with a block in hand takes the place on any side: the line runs on from it, ADR 0402)
        let clutch = |d: &engine::blocks::Def| [Some(d.id), d.opens].into_iter().flatten().any(|m| engine::shaft::SHAFTS.of(m).is_some());
        // (and a funnel: with a belt or a chest in hand that goes against it)
        let door = |d: &engine::blocks::Def| d.opens.is_some() && !(block_in_hand && (on_top || clutch(d) || engine::belt::funnel(d.id).is_some()));
        // (a lift's shaft aimed into, its car elsewhere: the place button calls the car, [draft])
        let shaft = (!held && self.world.block_centre(before).distance(self.me.pos) <= items::BENCH_REACH && engine::phys::lift_car(&self.world, before).is_some_and(|c| c != before)).then_some(before);
        // (a power pole with the line coil or a pick in hand: strung or taken down, [draft])
        let held = self.inv.get(self.slot).copied().flatten();
        let stringing = held.is_some_and(|s| engine::items::ITEMS.named(engine::power::COIL) == Some(s.item) || engine::items::tool(Some(s)).is_some_and(|t| t.kind.as_deref() == Some("pick")));
        (near && BLOCKS.get(self.world.block(hit)).is_some_and(|d| stringing && engine::power::is_pole(d.id) || d.window.is_some() || d.sign.is_some() && !self.spectator && !self.hammer || plan(d.id) || door(d) || !d.shows.is_empty() || engine::phys::is_lift(d.id) || engine::phys::used_bare(d.id) && !block_in_hand || d.seat && !(on_top && block_in_hand) || d.dial.is_some_and(|k| !engine::dials::rules(k).is_empty()) && !block_in_hand)).then_some(hit).or(shaft)
    }

    /// The bed aimed at that the place button would claim with the hand empty (draft death's cost; the server
    /// judges it again, `play::claims` orders it last).
    pub(crate) fn bed_target(&self) -> Option<Block> {
        let (hit, _) = self.aim.filter(|_| self.dead.is_none() && self.hand_empty())?;
        let near = self.world.block_centre(hit).distance(self.me.pos) <= items::BENCH_REACH;
        (near && engine::vitals::sleeping_place(&self.world, hit)).then_some(hit)
    }

    /// The place button on a block with a window: the server opens it, and its window opens (not the inventory).
    pub(crate) fn use_block(&mut self) {
        let Some(b) = self.use_target() else { return };
        if let Some((p, _, false)) = engine::multiblocks::heart(self.world.block(b)) {
            return self.guide_open(&p.name.replace(' ', "-"));
        }
        if crate::signs::is_sign(self.world.block(b)) {
            return self.sign_open(b);
        }
        // a star telescope ([draft]): the view through it, the client's alone
        if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("telescope")) {
            return self.mount_use(b);
        }
        // (a nav table, ADR 0614)
        if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("map")) {
            return self.act("map");
        }
        self.link.send(ToServer::Use(b));
        // a door swings (ADR 0213): the server's edit shows it, no window opens; a chair is sat on, the server's
        // `Seat` says so (ADR 0216; on a bed it opens the sleep panel too); a drill's page opens on its answer (ADR 0475)
        if self.world.block(b) == engine::blocks::AIR || BLOCKS.get(self.world.block(b)).is_some_and(|d| engine::power::is_pole(d.id) || d.opens.is_some() || d.seat || engine::phys::is_lift(d.id) || engine::phys::used_bare(d.id) || !d.shows.is_empty() || d.dial.is_some() || matches!(d.window.as_deref(), Some("drill" | "screen" | "drone"))) {
            return;
        }
        if RECIPES.furnace(self.world.block(b)).is_some() {
            self.furnace = Some((b, Default::default()));
        } else if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("chest")) {
            self.doing = None;
            self.chest = Some((b, vec![None; items::CHEST_SLOTS]));
        } else if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("cutter")) {
            self.cutter = Some(crate::cutter::Cutter::new(b));
        } else {
            self.bench = Some(b);
        }
        self.lifted = None;
        self.set_menu(Some(Menu::Inventory));
    }

    /// The workbench or furnace open is gone or out of reach: its screen closes (the server puts the cells away too).
    pub(crate) fn bench_left(&self) -> bool {
        if let Some(p) = self.store {
            // (one aboard goes with its ship, and with the ship landed it is shut)
            return match self.store_aboard {
                Some((id, _)) => self.world.rigid.get(id).is_none_or(|b| store_left(b.to_world(p), self.me.pos)),
                None => store_left(p, self.me.pos),
            };
        }
        self.open_block().is_some_and(|b| BLOCKS.get(self.world.block(b)).is_none_or(|d| d.window.is_none()) && !self.ore_cart_at(b) || self.world.block_centre(b).distance(self.me.pos) > items::BENCH_REACH)
    }

    /// Sort (button or key, the developer 2026-11-30): the pack's rows merged and laid in the item list's order
    /// by plain moves (`items::sort_moves`), the hotbar as it was.
    pub(crate) fn sort_pack(&mut self) {
        // (not with a stack lifted or a press held: the lifted slot would then hold another thing, the review)
        if self.lifted.is_some() || self.inv_drag.is_some() {
            return;
        }
        for (a, b, n) in items::sort_moves(&self.inv, self.locks.set) {
            self.send_items((Holder::Ape, a as u16), (Holder::Ape, b as u16), n);
        }
    }

    /// The sort key: the open chest's slots with the pointer over them, else the pack.
    pub(crate) fn sort_key(&mut self) {
        let l = self.inv_layout();
        if self.chest.is_some() && inside(l.craft, self.inv_pointer(&l)) {
            self.sort_chest()
        } else {
            self.sort_pack()
        }
    }

    /// The open chest sorted as the pack is (bugs/2026-11-30_20-24-43): its Sort button, or the sort key with the
    /// pointer over its slots.
    pub(crate) fn sort_chest(&mut self) {
        // (not while moves are unanswered: chest-to-chest moves are not predicted, a second sort from the stale copy
        // would scramble it; the review)
        if !self.items_pending.is_empty() {
            return;
        }
        let Some((b, held)) = self.chest.clone().filter(|_| self.lifted.is_none() && self.inv_drag.is_none()) else { return };
        for (a, k, n) in items::sort_moves_in(&held, (engine::robots::asks(self.store_block(b))..held.len()).collect()) {
            self.send_items((Holder::Chest(b), a as u16), (Holder::Chest(b), k as u16), n);
        }
    }

    /// Quick-stack (the chest's Stack button, the developer 2026-11-30): every item of the pack's rows that the
    /// open chest already holds moved into it by plain moves (`items::stack_moves`), the hotbar as it was.
    pub(crate) fn quick_stack(&mut self) {
        let Some((b, held)) = self.chest.clone().filter(|_| self.lifted.is_none() && self.inv_drag.is_none()) else { return };
        // (never into what a request chest asks for)
        let asks = engine::robots::asks(self.store_block(b));
        let moves = items::stack_moves(&self.inv, &held[asks..], self.locks.set);
        if !moves.is_empty() {
            self.audio.play("ui.put", None, 1.0, 1.0, false);
        }
        for (a, k, n) in moves {
            self.send_items((Holder::Ape, a as u16), (Holder::Chest(b), (k + asks) as u16), n);
        }
    }

    /// The pack's rows put away into the chests round about that hold the same: the server's to do, with a card of what went.
    pub(crate) fn stash(&mut self) {
        if self.lifted.is_none() && self.inv_drag.is_none() {
            self.audio.play("ui.put", None, 1.0, 1.0, false);
            self.window_moved = true;
            self.link.send(ToServer::Stash(self.locks.set));
        }
    }

    /// Delete over a slot of the inventory: its stack into the bin.
    pub(crate) fn bin_key(&mut self) {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        if self.lifted.is_some() || self.inv_drag.is_some() || self.recipe_view.open || !l.spots.iter().any(|s| s.0 == Holder::Bin) {
            return;
        }
        let Some(&(h, i, _)) = l.spots.iter().find(|s| inside(s.2, p) && s.0 != Holder::Bin) else { return };
        if let Some(st) = self.slot_at(h, i) {
            self.put_items((h, i), (Holder::Bin, 0), st.n);
        }
    }

    /// A hotbar key over a slot (the developer, 2026-11-30): the slot under the pointer and hotbar slot `k` swap
    /// (one empty: the other's stack moves over; the same item: as much as fits goes onto the hotbar's). Not
    /// with a stack lifted, nor over creative's grid or under the recipe window.
    pub(crate) fn swap_hotbar(&mut self, k: usize) {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        if self.lifted.is_some() || k >= items::HOTBAR || (self.recipe_view.open && inside(l.win, p)) {
            return;
        }
        let Some(&(h, i, _)) = l.spots.iter().find(|s| inside(s.2, p)) else { return };
        let hot = (Holder::Ape, k as u16);
        if h == Holder::Grid || (h, i) == hot {
            return;
        }
        match (self.slot_at(h, i), self.inv[k]) {
            // (nothing goes into the bin by it: it only gives back)
            (st, had) if h == Holder::Bin && (st.is_none() || had.is_some()) => {}
            (Some(st), _) => self.put_items((h, i), hot, st.n),
            (None, Some(st)) => self.put_items(hot, (h, i), st.n),
            (None, None) => {}
        }
    }

    /// The ape's slot under the pointer (the drop key's), not under the recipe window.
    pub(crate) fn hovered_ape_slot(&self) -> Option<usize> {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        let open = !(self.recipe_view.open && inside(l.win, p));
        l.spots.iter().find(|s| open && s.0 == Holder::Ape && inside(s.2, p)).map(|s| s.1 as usize)
    }

    /// Shift held with the button down (Mouse Tweaks): every slot the pointer goes over is shift-clicked, once.
    fn sweep_over(&mut self) {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        let Some(&(h, i, _)) = l.spots.iter().find(|s| inside(s.2, p)) else { return };
        // (shift let go, or a stack lifted by the other button meanwhile: no more is sent; the review)
        if h == Holder::Grid || self.inv_sweep == Some((h, i)) || !self.shift || self.lifted.is_some() {
            return;
        }
        self.inv_sweep = Some((h, i));
        if let Some((st, to)) = self.slot_at(h, i).and_then(|st| Some((st, self.across(h, i, st)?))) {
            self.put_items((h, i), to, st.n);
        }
    }

    /// The wheel over a slot (Mouse Tweaks): down (`d` > 0) sends one of its stack across, as a shift-click does a
    /// stack; up brings one of that item back into it from there (into a crafting cell: from the pack). False where
    /// the wheel is the list's: off the slots, in creative, with a stack lifted.
    pub(crate) fn inv_wheel(&mut self, d: i32) -> bool {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        if !self.crafting() || self.lifted.is_some() {
            return false;
        }
        let Some(&(h, i, _)) = l.spots.iter().find(|s| inside(s.2, p)) else { return false };
        // (a wheel turned a notch too far throws nothing away)
        let Some(st) = self.slot_at(h, i).filter(|_| h != Holder::Bin || d > 0) else { return true };
        if d > 0 {
            if let Some(to) = self.across(h, i, Stack { n: 1, ..st }) {
                self.put_items((h, i), to, 1);
            }
            return true;
        }
        let own = |fh: Holder, fi: u16| !matches!(fh, Holder::Ape | Holder::Bin) || fh == Holder::Ape && (fi as usize >= CRAFT_AT || items::usable(&self.inv).any(|k| k == fi as usize));
        let from = l.spots.iter().map(|s| (s.0, s.1)).filter(|&s| s != (h, i) && own(s.0, s.1)).find(|&(fh, fi)| {
            self.slot_at(fh, fi).is_some_and(|t| t.item == st.item && t.payload == st.payload && wheel_pulls((fh, fi), self.across(fh, fi, t), (h, i)))
        });
        if let Some(from) = from {
            self.put_items(from, (h, i), 1);
        }
        true
    }

    /// A click let go at once (acts' `lclick`, `rclick`, `sclick`): the press, then its release.
    pub(crate) fn inv_tap(&mut self, right: bool, shift: bool) {
        self.inv_click(right, shift);
        self.inv_release();
    }

    /// The pointer moved with a press held over a slot (`inv_drag`): a slot of the ape, a pile, a chest or a
    /// furnace it goes over joins the drag (not creative's grid, nor where the stack was lifted from).
    pub(crate) fn inv_drag_over(&mut self) {
        if self.inv_sweep.is_some() {
            return self.sweep_over();
        }
        let (Some((right, over)), Some((fh, fi, _))) = (&self.inv_drag, self.lifted) else { return };
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        let Some(&(h, i, _)) = l.spots.iter().find(|s| inside(s.2, p)) else { return };
        // (Mouse Tweaks' right drag: a slot gone over again gets one more)
        let new = if *right { over.last() != Some(&(h, i)) } else { !over.contains(&(h, i)) };
        // (nor into the bin: a sweep over it would throw things away)
        if !matches!(h, Holder::Grid | Holder::Bin) && (h, i) != (fh, fi) && new {
            self.inv_drag.as_mut().unwrap().1.push((h, i));
        }
    }

    /// What the slots of a drag hold, for `items::spread`: a slot gone over again (a right drag's) as the earlier passes
    /// leave it, one more of `held` each, so its room is not counted twice (the review).
    fn drag_slots(&self, over: &[(Holder, u16)], held: Stack) -> Vec<Slot> {
        (0..over.len())
            .map(|k| {
                let (at, before) = (self.slot_at(over[k].0, over[k].1), over[..k].iter().filter(|s| **s == over[k]).count() as u16);
                match at {
                    Some(t) if t.item == held.item && t.payload == held.payload => Some(Stack { n: (t.n + before).min(ITEMS.stack(t.item)), ..t }),
                    None if before > 0 => Some(Stack { n: before.min(ITEMS.stack(held.item)), ..held }),
                    at => at,
                }
            })
            .collect()
    }

    /// What the held press's drag puts where if let go now, by `items::spread` as `inv_release` does
    /// (bugs/2026-11-30_20-10-16: nothing showed until the release).
    pub(crate) fn drag_preview(&self) -> Vec<((Holder, u16), u16)> {
        let (Some((right, over)), Some((fh, fi, n))) = (&self.inv_drag, self.lifted) else { return Vec::new() };
        let Some(held) = self.slot_at(fh, fi) else { return Vec::new() };
        let into = self.drag_slots(over, held);
        over.iter().copied().zip(items::spread(held, n, &into, *right)).filter(|v| v.1 > 0).collect()
    }

    /// The press held with a stack lifted let go (2026-11-30): on the one slot pressed, it puts as a click did
    /// (all, or one with the right button); dragged over more, the left button spreads the stack evenly over them
    /// and the right gives one each (`items::spread`), what is left kept lifted.
    pub(crate) fn inv_release(&mut self) {
        self.inv_sweep = None;
        if self.cutter_release() {
            return;
        }
        let Some((right, over)) = self.inv_drag.take() else { return };
        let Some((fh, fi, n)) = self.lifted else { return };
        if let [to] = over[..] {
            let (held, other) = (self.slot_at(fh, fi), self.slot_at(to.0, to.1));
            self.put_items((fh, fi), to, if right { 1 } else { n });
            // a whole stack put on another item swapped with it: that one is now held, as Minecraft's cursor takes it
            // (where the move is predicted, the ape's own slots; elsewhere it lies where the held one lay)
            let swapped = self.slot_at(fh, fi).filter(|s| !right && held.is_some_and(|f| f.item != s.item || f.payload != s.payload) && other.is_some_and(|t| t.item == s.item && t.payload == s.payload && t.n == s.n));
            if swapped.is_some() {
                self.lift_at = None;
            }
            self.lifted = if right { (n > 1).then_some((fh, fi, n - 1)) } else { swapped.map(|s| (fh, fi, s.n)) };
            return;
        }
        let Some(held) = self.slot_at(fh, fi) else { return };
        let into = self.drag_slots(&over, held);
        let mut sent = 0;
        for (&to, k) in over.iter().zip(items::spread(held, n, &into, right)).filter(|v| v.1 > 0) {
            self.send_items((fh, fi), to, k);
            sent += k;
        }
        self.audio.play("ui.put", None, 1.0, 1.0, false);
        self.lifted = (n > sent).then_some((fh, fi, n - sent));
    }

    /// Fill by script (`acts` fill): the window's first row in view.
    pub(crate) fn fill(&mut self) {
        let l = self.inv_layout();
        if let Some(c) = self.recipe_view.in_view(0, l.fit) {
            self.fill_card(c);
        }
    }

    /// A row's Fill ("+", JEI's): its recipe laid out in the grid from what the slots hold, one make's worth (with Shift as many as they hold),
    /// through the ordinary moves (`fill_plan`); the cells it found nothing for are drawn red, and the window
    /// closes onto the grid, as JEI's does. Only where a crafting grid is open, a grid recipe that fits it.
    pub(crate) fn fill_card(&mut self, c: Card) {
        let Card::Craft(k) = c else { return };
        if let (Some((at, _)), Some(true)) = (&self.furnace, self.fills(c)) {
            self.link.send(ToServer::Choose { at: *at, cast: Some(RECIPES.rows[k].name.clone()) });
            return self.recipe_view.close();
        }
        if !matches!(self.screen(), Screen::Inventory | Screen::Bench) {
            return;
        }
        let r = &RECIPES.rows[k];
        let Some((mut moves, lack)) = fill_plan(&self.inv, r, self.bench.is_some()) else { return };
        if self.shift {
            moves = fill_most(&self.inv, r, self.bench.is_some()).unwrap_or(moves);
        }
        for (a, b, n) in moves {
            self.send_items((Holder::Ape, a as u16), (Holder::Ape, b as u16), n);
        }
        self.lack = missing(&self.inv, r, lack);
        self.recipe_view.close();
    }

    /// Whether a row's Fill is drawn for card `c` (a grid recipe on a crafting screen), and whether it can fill
    /// (not a bench recipe at the 2 x 2). At an assembler it chooses the recipe, if it is one the assembler knows.
    fn fills(&self, c: Card) -> Option<bool> {
        let Card::Craft(k) = c else { return None };
        if self.furnace_def().is_some_and(|d| d.assembles) {
            return Some(RECIPES.assembly.contains_key(&RECIPES.rows[k].name));
        }
        matches!(self.screen(), Screen::Inventory | Screen::Bench).then(|| !RECIPES.rows[k].assembler && (!RECIPES.rows[k].bench() || self.bench.is_some()))
    }

    /// Every item the window shows, with its square and count, whether the slots lack it (red on a crafting screen),
    /// and what a click does: the header item; the category's catalysts; each visible row's inputs (a cell of
    /// alternatives shows the one carried), output and station.
    pub(crate) fn win_slots(&self, l: &Layout) -> Vec<([f32; 4], u16, u16, bool, On)> {
        let v = &self.recipe_view;
        let mut out = Vec::new();
        let Some(item) = v.item.filter(|_| v.open) else { return out };
        out.push((l.win_icon, item, 1, false, On::Item));
        if let Some(plan) = &v.plan {
            use crate::planner::From;
            for (k, s) in plan.steps.iter().skip(v.row).take(l.fit).enumerate() {
                let r = plan_row(l, k);
                out.push((r[0], s.item, 1, false, On::Item));
                let by = match s.from {
                    From::Machine { by, .. } | From::Left(by) => Some(by),
                    From::Beside(i) => Some(i),
                    From::Hand | From::World => None,
                };
                out.extend(by.map(|by| (r[1], by, 1, false, On::Item)));
            }
            return out;
        }
        let Some(cat) = v.cat() else { return out };
        for (b, s) in l.catalysts.iter().zip(catalysts(cat)) {
            out.push((*b, s, 1, false, On::Station(cat)));
        }
        let t = self.start.elapsed().as_secs() as usize;
        let carried = |any: &Vec<u16>| any.iter().copied().find(|&i| items::count(&self.inv, i) > 0 || engine::recipes::grid(&self.inv).contains(&Some(i)));
        for k in 0..l.fit {
            let Some(card) = v.in_view(k, l.fit) else { break };
            let rb = row_boxes(l, k, cat, outs_of(card));
            match card {
                Card::Craft(i) => {
                    let r = &RECIPES.rows[i];
                    for (j, cell) in r.cells.iter().enumerate() {
                        if let Some(any) = cell {
                            let has = carried(any);
                            out.push((rb.cells[j / r.w * 3 + j % r.w], has.unwrap_or(any[t % any.len()]), 1, has.is_none() && self.crafting(), On::Item));
                        }
                    }
                    out.push((rb.out, r.out.0, r.out.1, false, On::Item));
                    if let Some(b) = ITEMS.named("workbench").filter(|_| r.bench()) {
                        out.push((rb.station, b, 1, false, On::Station(Cat::Bench)));
                    }
                }
                Card::Work(i) => {
                    let w = &RECIPES.works[i];
                    for (j, it) in work_cells(w).into_iter().enumerate() {
                        if let Some((i, n)) = it {
                            out.push((rb.cells[j], i, n, false, On::Item));
                        }
                    }
                    for (b, (i, n)) in [rb.out, rb.more[0], rb.more[1]].into_iter().zip(w.outputs()) {
                        out.push((b, i, n, false, On::Item));
                    }
                    if let Some(&f) = catalysts(cat).first() {
                        out.push((rb.station, f, 1, false, On::Station(cat)));
                    }
                }
            }
        }
        out
    }

    /// The part of the inventory's screen under the pointer that a click does something on: a slot, an item of
    /// a dock or of the recipe window, a tab, a page's arrow, Back, Fill, a cast, the output.
    pub(crate) fn inv_under(&self) -> Option<[f32; 4]> {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        let paged = self.dock_items().len().div_ceil(l.cols) > l.vrows;
        let docks = l.list.iter().chain(&l.favs).map(|v| v.1).chain(l.list_pages.into_iter().filter(move |_| paged)).chain(self.crafting().then_some(l.list_title));
        if self.recipe_view.open {
            let v = &self.recipe_view;
            // (a dim "+" and hidden page arrows do nothing: no tick)
            let fills = (0..l.fit).filter_map(|k| v.in_view(k, l.fit).filter(|c| self.fills(*c) == Some(true)).zip(v.cat()).map(|(_, c)| row_boxes(&l, k, c, 1).fill));
            let pins = (0..l.fit).filter(|_| !self.creative).filter_map(|k| v.in_view(k, l.fit).zip(v.cat())).enumerate().map(|(k, (_, c))| row_boxes(&l, k, c, 1).pin);
            let back = v.can_go_back().then_some(l.win_back);
            let pages = l.win_pages.into_iter().filter(|_| v.page(l.fit).1 > 1);
            let parts = self.win_slots(&l).into_iter().map(|s| s.0).chain(l.win_tabs).chain(l.plan_by.into_iter().take(2).filter(|_| v.plan.is_some())).chain(back).chain([l.win_close]).chain(l.cat_tabs.iter().copied()).chain(pages).chain(fills).chain(pins);
            return parts.chain(docks).filter(|b| b[2] > 0.0).find(|b| inside(*b, p));
        }
        let parts = l.spots.iter().map(|s| s.2).chain(docks).chain([l.out, l.sort, l.stash, l.stack, l.chest_sort]).chain(self.makes().map(|_| l.makes)).chain(self.nameable().map(|_| l.name)).chain(l.tabs.iter().copied());
        parts.filter(|b| b[2] > 0.0).find(|b| inside(*b, p))
    }

    /// The item under the pointer, for the recipe window's keys (JEI's R, U and A): on the window, in a dock, or
    /// in a slot (not while the window is over them).
    pub(crate) fn hovered_item(&self) -> Option<u16> {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        if self.recipe_view.open && inside(l.win, p) {
            return self.win_slots(&l).into_iter().find(|s| inside(s.0, p)).map(|s| s.1);
        }
        let docked = l.list.iter().chain(&l.favs).find(|v| inside(v.1, p)).map(|v| v.0);
        // (a slot under the window returned above; one beside it, the outer hotbar, still acts)
        // (a red cell of the grid: what goes there, so that a key tells how it is made)
        let missing = |h: Holder, i: u16| self.lack.iter().find(|c| (h, i as usize) == (Holder::Ape, CRAFT_AT + c.0)).and_then(|c| c.1);
        docked.or_else(|| l.spots.iter().find(|s| inside(s.2, p)).and_then(|s| self.slot_at(s.0, s.1).map(|t| t.item).or_else(|| missing(s.0, s.1))))
    }

    /// The recipe window's keys over an item: its recipes, its uses, its recipe pinned (`pins`), or a favourite made or unmade (kept in its file).
    pub(crate) fn screen_key(&mut self, a: &str) {
        let Some(i) = self.hovered_item() else { return };
        self.audio.play("ui.tick", None, 1.0, 1.0, false);
        match a {
            "recipes" | "uses" => {
                self.recipe_view.show(i, a == "uses");
                self.lack.clear();
            }
            // (creative's bare hands take nothing: no pin)
            "pin" if self.creative => {}
            "pin" => self.pin_item(i, self.shift),
            "find" => self.find_item(i),
            _ => {
                fav_toggle(&mut self.favs, i);
                if let Some(f) = &self.favs_file {
                    if let Err(e) = save_list(f, &favs_text(&self.favs, &self.favs_unknown)) {
                        let f = f.clone();
                        self.note(format!("the favourites could not be saved to {f}: {e}"));
                    }
                }
            }
        }
    }

    /// The item list's page arrows: a page on (`d` 1) or back (-1), round.
    fn list_turn(&mut self, d: isize) {
        let l = self.inv_layout();
        let most = self.dock_items().len().div_ceil(l.cols).saturating_sub(l.vrows);
        let from = self.dock_from().min(most);
        let to = match d {
            1 if from >= most => 0,
            1 => (from + l.vrows).min(most),
            _ if from == 0 => most,
            _ => from.saturating_sub(l.vrows),
        };
        if self.crafting() {
            self.inv_scroll = to;
        } else {
            self.dock_scroll = to;
        }
    }

    /// The nearest pile in reach of the feet, if any.
    pub(crate) fn pile_near(&self) -> Option<Block> {
        crate::piles::nearest(&self.world, &self.piles, self.me.pos, PILE_SHOWN)
    }

    /// The block whose window is open: a workbench, a furnace or a chest.
    pub(crate) fn open_block(&self) -> Option<Block> {
        self.bench.or(self.furnace.as_ref().map(|f| f.0)).or(self.chest.as_ref().map(|c| c.0)).or(self.cutter.as_ref().map(|c| c.at))
    }

    /// The window open: a block's (a furnace's, a workbench's, a chest's), else creative's grid or the inventory.
    pub(crate) fn screen(&self) -> Screen {
        if let Some((b, _)) = &self.chest {
            return Screen::Chest(*b);
        }
        if let Some(c) = &self.cutter {
            return Screen::Cutter(c.at);
        }
        match (&self.furnace, self.bench) {
            (Some(f), _) => {
                Screen::Furnace(f.0, self.furnace_def().map_or(Pot::None, |d| pot(d, &f.1)), self.furnace_def().map_or((1, 1), |d| more(d, &f.1)))
            }
            (None, Some(_)) => Screen::Bench,
            _ if self.creative => Screen::Creative,
            _ => Screen::Inventory,
        }
    }

    pub(crate) fn inv_layout(&self) -> Layout {
        let (lw, lh) = self.ui_size();
        let cols = self.settings.get(crate::settings::S::ViewerCols) as usize;
        let mut l = layout(lw, lh, self.screen(), (&self.grid_items(), self.inv_scroll), (&self.dock_items(), self.dock_from(), cols), &self.favs, items::open(&self.inv), self.pile_near());
        if self.avatar.is_some() {
            drones(&mut l, &self.inv);
        }
        let v = &self.recipe_view;
        if v.open {
            let cat = v.cat();
            win_layout(&mut l, v.cats().len(), cat.map_or(0, |c| catalysts(c).len()), cat);
        }
        l
    }

    /// The pointer in the layout's pixels (`Layout::k`).
    pub(crate) fn inv_pointer(&self, l: &Layout) -> (f32, f32) {
        (self.pointer.0 / l.k, self.pointer.1 / l.k)
    }

    /// What lies in a slot as this client has it; creative's grid holds a full stack of anything.
    fn slot_at(&self, h: Holder, i: u16) -> Slot {
        match h {
            Holder::Ape => self.inv.get(i as usize).copied().flatten(),
            Holder::Pile(b) => self.piles.get(&b).and_then(|p| p.get(i as usize).copied().flatten()),
            Holder::Grid => Some(Stack::new(i, ITEMS.stack(i))),
            Holder::Ground => None,
            Holder::Bin if i == 0 => self.bin,
            Holder::Bin => None,
            Holder::Furnace(b) => self.furnace.as_ref().filter(|f| f.0 == b).and_then(|f| f.1.slots.get(i as usize).copied().flatten()),
            Holder::Chest(b) => self.chest.as_ref().filter(|c| c.0 == b).and_then(|c| c.1.get(i as usize).copied().flatten()),
        }
    }

    /// The inventory key: opens the screen, or closes it.
    pub(crate) fn toggle_inventory(&mut self) {
        match self.menu {
            Some(Menu::Inventory) => self.set_menu(None),
            None if self.home() != Menu::Title && self.dead.is_none() => {
                self.lifted = None;
                self.set_menu(Some(Menu::Inventory));
            }
            _ => {}
        }
    }

    /// A click at the pointer on the screen: `right` the right button, `shift` with shift held.
    /// shortcut: the pack's rows not
    /// drawn as that pack, no container beside the slots; items.md "The screen", when players miss them.
    pub(crate) fn inv_click(&mut self, right: bool, shift: bool) {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        // a lifted stack the server took away meanwhile (a pile picked up, a refused move): let go
        if let Some((h, i, n)) = self.lifted {
            if self.slot_at(h, i).is_none_or(|s| s.n < n) {
                self.lifted = None;
            }
        }
        // the viewer's grip: a drag sets its width (`App::slide`), kept in the settings on release
        if !right && self.lifted.is_none() && inside(l.grip, p) {
            self.dock_drag = true;
            return;
        }
        // the recipe window (JEI's) takes the clicks on it; one beside it, off the docks, closes it
        if self.recipe_view.open {
            if inside(l.win, p) {
                return self.win_click(&l, p, right);
            }
            if !inside(l.dock, p) && !inside(l.fav_dock, p) {
                self.recipe_view.close();
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                return;
            }
        }
        if self.lifted.is_none() && self.cutter_click(&l, p, right) {
            return;
        }
        if let Some(k) = l.tabs.iter().position(|b| inside(*b, p)) {
            (self.inv_tab, self.inv_scroll, self.dock_scroll) = (k, 0, 0);
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return;
        }
        // the list's search field takes the keys until a click elsewhere, Enter or Esc (JEI's); creative's grid
        // shows what it finds until a tab is chosen
        // (a click anywhere ends the naming of the chest: the button's own again)
        let named = self.chest_named();
        self.search_on = false;
        if self.nameable().is_some() && self.lifted.is_none() && inside(l.name, p) {
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            if !named {
                self.name_chest();
            }
            return;
        }
        if inside(l.search, p) {
            self.search_on = true;
            // (the keys are the search's now, not a design's name's)
            if let Some(c) = self.cutter.as_mut() {
                c.naming = false;
            }
            (self.inv_tab, self.inv_scroll, self.dock_scroll) = (SEARCH, 0, 0);
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return;
        }
        if let Some(m) = self.makes().filter(|_| self.lifted.is_none() && inside(l.makes, p)) {
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            self.recipe_view.show_station(m, own_cat(m));
            self.lack.clear();
            return;
        }
        // the list's title: every recipe, or what the chests hold
        if self.crafting() && inside(l.list_title, p) {
            return self.stores_turn();
        }
        if let Some(k) = l.list_pages.iter().position(|b| inside(*b, p)).filter(|_| self.dock_items().len().div_ceil(l.cols) > l.vrows) {
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return self.list_turn(if k == 0 { -1 } else { 1 });
        }
        // an item of the list or the favourites: its recipes, a right click its uses (creative: a stack lifted)
        if let Some(&(id, _)) = l.list.iter().chain(&l.favs).find(|v| inside(v.1, p)) {
            // (a stored one: the chests it lies in)
            if self.stores_on() && !right && l.list.iter().any(|v| inside(v.1, p)) {
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                return self.find_item(id);
            }
            if self.crafting() {
                self.inv_tab = 0;
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                self.recipe_view.show(id, right);
                self.lack.clear();
                return;
            }
            // creative (bugs/2026-11-25_20-03-16): a stack of it lifted, as from the grid (a right click: one;
            // shift: into the slots); a stack held is let go there, one of the slots' gone; R and U show its recipes
            match self.lifted.take() {
                Some((fh, fi, n)) if fh != Holder::Grid => self.put_items((fh, fi), (Holder::Grid, 0), n),
                Some(_) => {}
                None if shift => {
                    let st = Stack::new(id, ITEMS.stack(id));
                    if let Some(to) = self.across(Holder::Grid, id, st) {
                        self.put_items((Holder::Grid, id), to, st.n);
                    }
                }
                None => {
                    self.lifted = Some((Holder::Grid, id, if right { 1 } else { ITEMS.stack(id) }));
                    self.audio.play("ui.pick", None, 1.0, 1.0, false);
                }
            }
            return;
        }
        if self.crafting() {
            self.inv_tab = 0;
            if inside(l.sort, p) && self.lifted.is_none() {
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                return self.sort_pack();
            }
            if inside(l.stash, p) && self.lifted.is_none() {
                return self.stash();
            }
            if inside(l.stack, p) && self.lifted.is_none() {
                return self.quick_stack();
            }
            if inside(l.chest_sort, p) && self.lifted.is_none() {
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                return self.sort_chest();
            }
            // the output: one made, with shift as many as the cells hold (the server makes them and sends the slots)
            if inside(l.out, p) && self.furnace.is_none() {
                if let Some(r) = RECIPES.matched(&self.inv, self.bench.is_some()).filter(|_| self.lifted.is_none()) {
                    self.window_moved = true;
                    self.lack.clear();
                    self.link.send(ToServer::Craft { recipe: r.name.clone(), n: if shift { u16::MAX } else { 1 } });
                    self.audio.play("ui.tick", None, 1.0, 1.0, false);
                }
                return;
            }
        }
        let spot = l.spots.iter().find(|s| inside(s.2, p)).map(|s| (s.0, s.1));
        match (self.lifted, spot) {
            (None, Some((h, i))) => {
                let Some(st) = self.slot_at(h, i) else {
                    // a red cell of the grid: its thing's recipe, or uses, as from the list
                    if let Some(item) = self.hovered_item() {
                        self.audio.play("ui.tick", None, 1.0, 1.0, false);
                        self.recipe_view.show(item, right);
                        self.lack.clear();
                    }
                    return;
                };
                if shift {
                    if let Some(to) = self.across(h, i, st) {
                        self.put_items((h, i), to, st.n);
                    } else if h == Holder::Ape {
                        self.refuses(st, None);
                    }
                    self.inv_sweep = (!right && h != Holder::Grid).then_some((h, i));
                } else {
                    let n = if h == Holder::Grid && right { 1 } else if right { st.n.div_ceil(2) } else { st.n };
                    // (what a request chest asks for is no stack of its own to take)
                    let asks = if let Holder::Chest(b) = h { engine::robots::asks(self.store_block(b)) } else { 0 };
                    let to = rests(h, i, &self.inv).filter(|_| i as usize >= asks);
                    if let Some(k) = to {
                        self.send_items((h, i), (Holder::Ape, k as u16), n);
                    }
                    self.lifted = Some(to.map_or((h, i, n), |k| (Holder::Ape, k as u16, n)));
                    self.lift_at = Some((h, i, std::time::Instant::now()));
                    self.audio.play("ui.pick", None, 1.0, 1.0, false);
                }
            }
            (Some((fh, fi, n)), Some((h, i))) => {
                if (fh, fi) == (h, i) {
                    self.lifted = None;
                    self.audio.play("ui.put", None, 1.0, 1.0, false);
                    // a double-click: every other stack of the item gathered here, up to a full one (2026-11-30)
                    let quick = self.lift_at.take().is_some_and(|(lh, li, t)| (lh, li) == (h, i) && t.elapsed().as_secs_f32() < DOUBLE_S);
                    if quick && h == Holder::Ape && !right {
                        for (a, b, n) in items::gather_moves(&self.inv, i as usize) {
                            self.send_items((Holder::Ape, a as u16), (Holder::Ape, b as u16), n);
                        }
                    }
                    return;
                }
                if h == Holder::Grid {
                    // put into creative's grid: gone (a stack lifted from the grid is only let go)
                    if fh != Holder::Grid {
                        self.put_items((fh, fi), (Holder::Grid, 0), n);
                    }
                    self.lifted = None;
                    return;
                }
                // the bin: gone there at once, a right click one
                if h == Holder::Bin {
                    let k = if right { 1 } else { n };
                    self.put_items((fh, fi), (h, i), k);
                    self.lifted = (n > k).then_some((fh, fi, n - k));
                    return;
                }
                // a double-click on a crafting cell, whose stack the first click took into the pack: put back, the others gathered
                if h == Holder::Ape && !right && self.lift_at.take().is_some_and(|(lh, li, t)| (lh, li) == (h, i) && t.elapsed().as_secs_f32() < DOUBLE_S) {
                    self.put_items((fh, fi), (h, i), n);
                    self.lifted = None;
                    for (a, b, n) in items::gather_moves(&self.inv, i as usize) {
                        self.send_items((Holder::Ape, a as u16), (Holder::Ape, b as u16), n);
                    }
                    return;
                }
                // held until let go: a release here puts as the click did, a drag over more slots spreads
                self.inv_drag = Some((right, vec![(h, i)]));
            }
            (Some((fh, fi, n)), None) if !inside(l.panel, p) && !inside(l.dock, p) && !self.doing_shown().is_some_and(|d| inside(doing_box(l.panel, d).1, p)) => {
                let k = if right { 1 } else { n };
                self.put_items((fh, fi), (Holder::Ground, 0), k);
                self.lifted = (right && n > 1).then_some((fh, fi, n - 1));
            }
            _ => {}
        }
    }

    /// A click on the recipe window at `p`: close, the Recipes and Uses tabs, Back, a category's tab (a right click:
    /// all its station makes), the pages, a row's Fill, and any item on it (its recipes, a right click its uses; a
    /// station's: all it makes).
    fn win_click(&mut self, l: &Layout, p: (f32, f32), right: bool) {
        let slots = self.win_slots(l);
        let v = &self.recipe_view;
        let (cats, cat) = (v.cats(), v.cat());
        let fill = (0..l.fit).filter_map(|k| Some((v.in_view(k, l.fit)?, row_boxes(l, k, cat?, 1).fill))).find(|(c, b)| self.fills(*c) == Some(true) && inside(*b, p)).map(|f| f.0);
        let pin = (0..l.fit).filter(|_| !self.creative).filter_map(|k| Some((v.in_view(k, l.fit)?, row_boxes(l, k, cat?, 1).pin))).find(|(_, b)| inside(*b, p)).map(|f| f.0);
        let back = v.can_go_back() && inside(l.win_back, p);
        let tab = l.win_tabs.iter().position(|b| inside(*b, p));
        let by = l.plan_by[..2].iter().position(|b| inside(*b, p)).filter(|_| v.plan.is_some());
        let cat_tab = l.cat_tabs.iter().position(|b| inside(*b, p));
        let page = l.win_pages.iter().position(|b| inside(*b, p)).filter(|_| v.page(l.fit).1 > 1);
        let slot = slots.iter().find(|s| inside(s.0, p)).copied();
        if back || tab.is_some() || by.is_some() || cat_tab.is_some() || page.is_some() || slot.is_some() || fill.is_some() || pin.is_some() || inside(l.win_close, p) {
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
        }
        let v = &mut self.recipe_view;
        if inside(l.win_close, p) {
            v.close();
        } else if let (Some(k), Some(i)) = (tab, v.item) {
            if k == 2 { v.show_plan() } else { v.show(i, k == 1) }
        } else if let Some(k) = by {
            v.plan_by(if k == 0 { -1 } else { 1 });
        } else if back {
            v.back();
        } else if let Some(k) = cat_tab {
            match (right, cats.get(k)) {
                (true, Some(&c)) => {
                    if let Some(&s) = catalysts(c).first() {
                        v.show_station(s, c);
                    }
                }
                _ => v.choose(k),
            }
        } else if let Some(k) = page {
            v.turn(if k == 0 { -1 } else { 1 }, l.fit);
        } else if let Some(c) = fill {
            return self.fill_card(c);
        } else if let Some(c) = pin {
            return self.pin_card(c, self.shift);
        } else if let Some((_, i, _, _, on)) = slot {
            match on {
                On::Item => v.show(i, right),
                On::Station(c) => v.show_station(i, c),
            }
        } else {
            return;
        }
        self.lack.clear();
    }

    /// Where shift-click sends the stack in slot `i` of `h`: from the hotbar to the pack's rows, from them to
    /// the hotbar, from a pile, a chest or the grid into the ape; the first slot of the same item with room, else the
    /// first empty one.
    fn across(&self, h: Holder, i: u16, st: Stack) -> Option<(Holder, u16)> {
        // a furnace open: from the ape's own slots into it, a fuel to its fuel, a mould to its mould, else into the
        // first input that holds it or is empty
        if let (Holder::Ape, Some((b, f))) = (h, self.furnace.as_ref()) {
            use engine::furnace::{CRUCIBLE, FUEL, IN, INS, MOULD};
            let fits = |k: usize| f.slots[k].is_none_or(|t| t.item == st.item);
            // (only the slots the window shows: ADR 0324)
            let full = matches!(self.screen(), Screen::Furnace(_, Pot::Full, _));
            let two = full || matches!(self.screen(), Screen::Furnace(_, Pot::Two | Pot::DrivenTwo, _));
            let shown = if let Screen::Furnace(_, _, (n, _)) = self.screen() { n as usize } else { 1 };
            // the input slot that holds it, else the first empty one where it goes with what the others hold ([draft]:
            // another ore beside the first would stop both)
            let ins = INS.into_iter().enumerate().filter(move |&(p, _)| p == 0 || p == 1 && two || p >= 2 && p < shown).map(|p| p.1);
            let agrees = |k: usize| {
                let mut g = f.clone();
                g.slots[k] = Some(st);
                self.furnace_def().is_some_and(|d| g.agrees(d, &RECIPES))
            };
            let input = ins.clone().find(|&k| f.slots[k].is_some_and(|t| t.item == st.item)).or_else(|| ins.clone().find(|&k| f.slots[k].is_none() && agrees(k)));
            // (a shaft's machine has no fuel slot: its fuel is only an input it may take)
            let k = if self.furnace_def().is_some_and(|d| d.fuel(&RECIPES, st.item).is_some() && !chars(d, f, st, input)) && !matches!(self.screen(), Screen::Furnace(_, Pot::Driven | Pot::DrivenTwo, _)) {
                FUEL
            } else if RECIPES.crucible(st.item) && self.furnace_def().is_some_and(|d| d.crucible.is_some()) {
                return f.slots[CRUCIBLE].is_none().then_some((Holder::Furnace(*b), CRUCIBLE as u16));
            } else if RECIPES.mould(st.item) && full {
                MOULD
            } else {
                input.unwrap_or(IN)
            };
            // only what it can work there now (ADR 0325: the server refuses the rest)
            let works = self.furnace_def().is_some_and(|d| match k {
                k if INS.contains(&k) => f.takes(d, &RECIPES, st),
                MOULD => f.casts(d, &RECIPES, st.item),
                _ => true,
            });
            return (fits(k) && works).then_some((Holder::Furnace(*b), k as u16));
        }
        // a chest open: from the ape's own slots into it, the first of the same item with room, else the first empty
        if let (Holder::Ape, Some((b, c))) = (h, self.chest.as_ref()) {
            let room = |k: &usize| c[*k].is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n < ITEMS.stack(t.item));
            let asks = engine::robots::asks(self.store_block(*b));
            return (asks..c.len()).find(room).or_else(|| (asks..c.len()).find(|k| c[*k].is_none())).map(|k| (Holder::Chest(*b), k as u16));
        }
        // clothes go onto their part, a pack or steam gear on the back, when it is bare (ADR 0298), on the screens that show it
        if let Some(k) = self.worn_in(st.item).filter(|&k| matches!(self.screen(), Screen::Inventory | Screen::Creative) && (h, i as usize) != (Holder::Ape, k) && self.inv[k].is_none()) {
            return Some((Holder::Ape, k as u16));
        }
        let hot = (h, (i as usize) < items::HOTBAR) == (Holder::Ape, true);
        let to: Vec<usize> = match h {
            Holder::Ape if i as usize >= CRAFT_AT => items::usable(&self.inv).collect(),
            Holder::Ape if hot => (items::ROWS_AT..items::open(&self.inv)).collect(),
            Holder::Ape => (0..items::HOTBAR).collect(),
            _ => items::usable(&self.inv).collect(),
        };
        let room = |k: &usize| self.inv[*k].is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n < ITEMS.stack(t.item));
        to.iter().find(|k| room(k)).or_else(|| to.iter().find(|k| self.inv[**k].is_none())).map(|&k| (Holder::Ape, k as u16))
    }

    /// Whether the open machine lets `st` not in its slot `k`, or in none for a shift-click (None); its window then says why for a while (`refused_text`).
    fn refuses(&mut self, st: Stack, k: Option<usize>) -> bool {
        let (Some((b, f)), Some(def)) = (self.furnace.as_ref(), self.furnace_def()) else { return false };
        // (an assembler takes what its recipe asks, which its own lines tell)
        let Some(t) = refused_text(f, def, st, k).filter(|_| !def.assembles) else { return false };
        self.refused = Some((*b, t, std::time::Instant::now()));
        self.audio.play("ui.tick", None, 1.0, 0.7, false);
        true
    }

    /// Sends a move and shows it at once: the ape's own slots with the server's rule; a pile's change comes
    /// with the server's answer (shortcut: piles are not predicted, they are a tick away).
    /// `send_items` from a click of the inventory's: with the set-down's sound.
    fn put_items(&mut self, from: (Holder, u16), to: (Holder, u16), n: u16) {
        // (a machine that takes it not says why; the move is sent all the same: a crucible put in a moment ago may not be told yet)
        self.refused = None;
        if let (Holder::Ape, Holder::Furnace(_), Some(st)) = (from.0, to.0, self.slot_at(from.0, from.1)) {
            if self.refuses(st, Some(to.1 as usize)) {
                return self.send_items(from, to, n);
            }
        }
        self.audio.play("ui.put", None, 1.0, 1.0, false);
        self.send_items(from, to, n);
    }

    pub(crate) fn send_items(&mut self, from: (Holder, u16), to: (Holder, u16), n: u16) {
        let n = goes(to, n);
        self.window_moved |= self.menu.is_some();
        // its own seq: one `Done` clears one move (a shared one cleared two, and the second snapped back a tick)
        let seq = self.pred.fresh();
        self.items_pending.push(seq);
        self.link.send(ToServer::Items { seq, from, to, n });
        self.audio.play(if to.0 == Holder::Ground { "drop.toss" } else { "ui.tick" }, None, 1.0, 1.0, false);
        let (mut s, mut bin) = (self.inv.clone(), self.bin);
        let (fi, ti) = (from.1 as usize, to.1 as usize);
        let ok = match (from.0, to.0) {
            (Holder::Ape, Holder::Ape) => items::shift(&mut s, fi, None, ti, n),
            // (into an empty slot alone: what the station does with a swap is the server's to say)
            (Holder::Furnace(b), Holder::Ape) if s.get(ti).is_some_and(|t| t.is_none()) => self.furnace.as_mut().filter(|f| f.0 == b).is_some_and(|f| items::shift(&mut f.1.slots, fi, Some(&mut s), ti, n)),
            (Holder::Chest(b), Holder::Ape) if s.get(ti).is_some_and(|t| t.is_none()) => self.chest.as_mut().filter(|c| c.0 == b).is_some_and(|c| items::shift(&mut c.1, fi, Some(&mut s), ti, n)),
            (Holder::Grid, Holder::Ape) if ti < s.len() => {
                if s[ti].is_some_and(|o| o.item != from.1) {
                    s[ti] = None;
                }
                items::rule(&mut Some(Stack::new(from.1, ITEMS.stack(from.1))), &mut s[ti], n)
            }
            (Holder::Bin, Holder::Ape) if s.get(ti).is_some_and(|t| t.is_none()) => {
                let mut b = [bin];
                let ok = items::shift(&mut b, fi, Some(&mut s), ti, n);
                bin = b[0];
                ok
            }
            (Holder::Ape, Holder::Grid | Holder::Ground | Holder::Bin) => match s.get_mut(fi) {
                Some(Some(st)) if n <= st.n && !items::fixed(Some(*st)) => {
                    if to.0 == Holder::Bin {
                        let had = bin.filter(|b| b.item == st.item && b.payload == st.payload).map_or(0, |b| b.n);
                        bin = Some(Stack { n: (had + n).min(ITEMS.stack(st.item)), ..*st });
                    }
                    st.n -= n;
                    if st.n == 0 {
                        s[fi] = None;
                    }
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if ok && items::ape_fits(&s) {
            (self.inv, self.bin) = (s, bin);
        }
    }

    /// Survival's pick of block `m`: what one has of it is taken in hand, off the hotbar or out of the pack. False: one has none.
    pub(crate) fn pick_own(&mut self, m: u16) -> bool {
        let Some((k, from)) = picked(&self.inv, self.slot, &had_as(m)) else { return false };
        if let Some((from, n)) = from {
            self.send_items((Holder::Ape, from as u16), (Holder::Ape, k as u16), n);
        }
        self.slot = k;
        true
    }

    /// Creative's middle click on a block in the world (ADR 0075): the hotbar slot that holds it is taken,
    /// else a stack of it goes into the slot in hand.
    pub(crate) fn pick_block(&mut self) {
        let Some((hit, _)) = self.aim.filter(|_| self.creative) else { return };
        // (an open door or a door's top half picks the door: what it drops)
        let m = self.world.block(hit);
        let m = BLOCKS.get(m).and_then(|d| d.drops).unwrap_or(m);
        if !ITEMS.known(m) {
            return;
        }
        if let Some(k) = (0..items::HOTBAR).find(|&k| self.inv[k].is_some_and(|s| s.item == m)) {
            self.slot = k;
        } else {
            self.send_items((Holder::Grid, m), (Holder::Ape, self.slot as u16), ITEMS.stack(m));
        }
    }

    /// The screen over the world (ADR 0113): the window in the Esc menu's glass, its title row, its sections
    /// under small headings, the slots and what they hold (pictures of their models where there are some),
    /// survival's ape, the lifted stack at the pointer and a tooltip on the one under it.
    pub(crate) fn inv_draw(&self, out: &mut hud::Paint, season: (f64, f64)) {
        self.guide.hovered.set(None);
        let l = self.inv_layout();
        // drawn on a canvas 1 / k as large over the same screen: all of it smaller when the UI is small
        let mut scaled = hud::Paint::new(out.w / l.k, out.h / l.k);
        self.inv_draw_in(&mut scaled, &l, season);
        // it fades in rising into place (off screen it stands still, so a scripted run's pictures repeat;
        // motion=1 shows it there, as the menu's)
        let moving = self.onscreen || self.args.get("motion", 0) == 1;
        let (a, rise) = open_ease(if moving { self.menu_since.elapsed().as_secs_f32() } else { 1.0 });
        let dy = 2.0 * rise / scaled.h;
        for r in &mut scaled.out {
            r.colour[3] *= a;
            (r.xy[1], r.xy[3]) = (r.xy[1] - dy, r.xy[3] - dy);
        }
        out.out.extend(scaled.out);
    }

    fn inv_draw_in(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64)) {
        let pointer = self.inv_pointer(l);
        let [px0, py0, pw, _] = l.panel;
        // the world darker under it than under the menu, the window lifted off it by a soft shadow (the styling
        // pass, bugs/2026-11-26_15-02-59)
        p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.03, 0.5], 0);
        for k in 1..=4 {
            let r = 6.0 * k as f32;
            hud::cut(p, l.panel[0] - r + 4.0, l.panel[1] - r + 8.0, l.panel[2] + 2.0 * r, l.panel[3] + 2.0 * r, [0.0, 0.0, 0.0, 0.09]);
        }
        // glass over an opaque underlay: no world shows through a window (the developer, 2026-11-17)
        hud::cut(p, l.panel[0], l.panel[1], l.panel[2], l.panel[3], [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0]);
        hud::glass(p, l.panel[0], l.panel[1], l.panel[2], l.panel[3]);
        // the title row's band, a shade of the accent
        p.rect(l.panel[0] + 2.0, l.panel[1] + 1.0, l.panel[2] - 4.0, TITLE_H - 7.0, [CYAN[0], CYAN[1], CYAN[2], 0.05], 0);
        hud::brackets(p, [px0 - 4.0, py0 - 4.0, pw + 8.0, l.panel[3] + 8.0], 14.0, false, CYAN);
        // the title row: the accent's bar and the name, as the menu's pages; a hairline under it
        p.rect(px0 + PAD, py0 + 13.0, 3.0, 24.0, CYAN, 0);
        // a block's window is titled by its block
        let title = match self.screen() {
            Screen::Creative => "CREATIVE".to_string(),
            Screen::Inventory => "INVENTORY".to_string(),
            _ if self.store_aboard.is_some() => self.store_aboard.and_then(|a| BLOCKS.get(a.1)).map_or("CHEST".into(), |d| d.name.to_uppercase()),
            _ if self.chest.as_ref().is_some_and(|c| engine::rover::of_rack(c.0).is_some()) => self.chest.as_ref().and_then(|c| self.rover_named(engine::rover::of_rack(c.0)?)).unwrap_or("Rover").to_uppercase(),
            _ if self.store.is_some() => "YARD STORE".to_string(),
            _ => self.open_block().and_then(|b| BLOCKS.get(self.world.block(b))).map_or("BLOCK".into(), |d| d.name.to_uppercase()),
        };
        // (a chest's own name in its place)
        let title = if self.nameable().is_some_and(|n| !n.is_empty()) { self.nameable().unwrap_or_default().to_string() } else { title };
        match self.naming.as_ref() {
            Some((t, _)) => {
                let blink = (self.start.elapsed().as_millis() / 500).is_multiple_of(2);
                search_field(p, l.name_field, t, Some(self.field.marks(t, blink && !self.texting())));
            }
            None => p.text_px(px0 + PAD + 14.0, py0 + 13.0, &title, [1.0; 4], hud::PX * 1.5),
        }
        if self.nameable().is_some() {
            button(p, l.name, if self.naming.is_some() { crate::labels::DONE } else { crate::labels::BUTTON }, false, [1.0; 4], pointer);
        }
        if self.makes().is_some() {
            button(p, l.makes, MAKES, false, [1.0; 4], pointer);
        }
        p.rect(px0 + PAD, py0 + TITLE_H - 6.0, pw - 2.0 * PAD, 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.25], 0);
        let dim = [0.55, 0.62, 0.7, 0.9];
        let small = hud::SMALL;
        // creative's categories: an icon and a name a row, the open one lit beside the accent's bar
        for (k, b) in l.tabs.iter().enumerate() {
            let (on, lit) = (k == self.inv_tab, inside(*b, pointer));
            hud::cut(p, b[0], b[1], b[2], b[3], if on { [CYAN[0], CYAN[1], CYAN[2], 0.2] } else if lit { [0.13, 0.19, 0.27, 1.0] } else { [0.06, 0.085, 0.125, 0.9] });
            if on {
                p.rect(b[0], b[1] + 5.0, 3.0, b[3] - 10.0, CYAN, 0);
            }
            self.icon(p, Stack::new(tab_icon(k), 1), b[0] + 8.0, b[1] + (b[3] - SIDE_ICON) / 2.0, SIDE_ICON, season, false);
            let name: String = TABS[k][..1].to_uppercase() + &TABS[k][1..];
            p.text_px(b[0] + 8.0 + SIDE_ICON + 8.0, b[1] + (b[3] - 8.0 * hud::PX) / 2.0, &name, if on { [1.0; 4] } else if lit { [0.95, 0.97, 1.0, 1.0] } else { [0.62, 0.7, 0.8, 1.0] }, hud::PX);
        }
        if !self.crafting() {
            // the grid's scrollbar, its count, and the divider over the hotbar
            let all = self.grid_items();
            let total = all.len().div_ceil(COLS).max(1);
            let track = [l.rows[0] + l.rows[2] - 6.0, l.rows[1], 6.0, l.rows[3]];
            p.rect(track[0], track[1], track[2], track[3], [1.0, 1.0, 1.0, 0.06], 0);
            let shown = (GRID_ROWS as f32 / total as f32).min(1.0);
            let at = (self.inv_scroll as f32 / total as f32).min(1.0 - shown);
            p.rect(track[0], track[1] + track[3] * at, track[2], (track[3] * shown).max(12.0), if total > GRID_ROWS { CYAN } else { [CYAN[0], CYAN[1], CYAN[2], 0.3] }, 0);
            // the cells no item fills, faint: the grid a board of 9 by 6 whatever the category holds
            for k in all.len().saturating_sub(self.inv_scroll * COLS).min(GRID_ROWS * COLS)..GRID_ROWS * COLS {
                let b = [l.rows[0] + (k % COLS) as f32 * (SIZE + GAP), l.rows[1] + (k / COLS) as f32 * (SIZE + GAP), SIZE, SIZE];
                p.rect(b[0], b[1], b[2], b[3], [0.035, 0.055, 0.085, 0.45], 0);
                edge(p, b, [1.0, 1.0, 1.0, 0.04]);
            }
            // how many the open category (or the search) holds, under the grid's right end
            let n = all.len();
            let count = match self.inv_tab {
                t if t >= TABS.len() => format!("{n} found"),
                t => format!("{n} {}{}", if t < items::BLOCK_TABS { "block" } else { "item" }, if n == 1 { "" } else { "s" }),
            };
            p.text_px(l.rows[0] + l.rows[2] - count.len() as f32 * hud::ADV * small, l.rows[1] + l.rows[3] + 8.0, &count, dim, small);
            if all.is_empty() {
                let s = format!("Nothing named '{}'", self.inv_query);
                p.text(l.rows[0] + (l.rows[2] - hud::text_width(&s)) / 2.0, l.rows[1] + l.rows[3] / 2.0 - 10.0, &s, dim);
            }
            rule_icon(p, l.hot[0], l.hot[1], HOTBAR, "", l.hot[0] + l.hot[2]);
            if let Some(&(_, _, wb)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)) {
                head_icon(p, wb[0], wb[1], PACK);
                // the rows carried: a pack's outline and its slots over them
                if items::open(&self.inv) > items::ROWS_AT {
                    let d = self.inv.get(items::WORN).copied().flatten().and_then(|s| ITEMS.get(s.item));
                    let n = d.filter(|d| d.pack > 0).map_or(String::new(), |d| d.pack.to_string());
                    rule_icon(p, l.rows[0], l.rows[1] + l.rows[3] + 40.0, PACK, &n, l.hot[0] + l.hot[2]);
                }
            }
            self.viewer_draw(p, l, season, pointer);
        } else {
            let worn = self.inv.get(items::WORN).copied().flatten().and_then(|s| ITEMS.get(s.item));
            match worn {
                // (a pack's slots counted; steam gear's has none)
                Some(d) => rule_icon(p, l.rows[0], l.rows[1], PACK, &if d.pack > 0 { d.pack.to_string() } else { String::new() }, l.rows[0] + l.rows[2]),
                // a block's window has no room for a pack not worn
                None if self.screen() != Screen::Inventory => {}
                None => {
                    head_icon(p, l.rows[0], l.rows[1], PACK);
                    // in the room under the ape's own rows (ADR 0288), where a pack's would be: a pack's outline, large and faint
                    let own = (items::BASE_ROWS / COLS) as f32 * (SIZE + GAP);
                    let mid = l.rows[1] + own + (l.rows[3] - own) / 2.0;
                    glyph(p, l.rows[0] + l.rows[2] / 2.0 - 30.0, mid - 24.0, PACK, [CYAN[0], CYAN[1], CYAN[2], 0.14], 6.0);
                }
            }
            rule_icon(p, l.hot[0], l.hot[1], HOTBAR, "", l.hot[0] + l.hot[2]);
            if l.sort[2] > 0.0 {
                button(p, l.sort, SORT, false, [1.0; 4], pointer);
            }
            if l.stash[2] > 0.0 {
                button(p, l.stash, STASH, false, [1.0; 4], pointer);
            }
            if l.own[2] > 0.0 {
                p.rect(l.own[0], l.own[1], l.own[2], l.own[3], INSET, 0);
                edge(p, l.own, [CYAN[0], CYAN[1], CYAN[2], 0.18]);
            }
            self.top_draw(p, l, season, pointer);
            self.viewer_draw(p, l, season, pointer);
        }
        // the offhand's heading, in the inventory and creative (ADR 0321)
        if let Some(&(_, _, ob)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::OFFHAND)) {
            head_icon(p, ob[0], ob[1], HAND);
        }
        // (over the bin too: with something in it, it looks like any slot)
        if let Some(&(_, _, bb)) = l.spots.iter().find(|s| s.0 == Holder::Bin) {
            head_icon(p, bb[0], bb[1], BIN);
        }
        // the player drone worked through: it, its name and its pack's slot, no body with clothes, warmth and hunger
        if let Some(w) = self.avatar.as_ref().filter(|_| l.ape[2] > 0.0) {
            self.drone_draw(p, l, season);
            let a = l.ape;
            p.text_px(a[0], a[1] - 18.0, &crate::book::fit(&w.name, (a[2] / (hud::ADV * small)) as usize), [0.55, 0.8, 1.0, 0.85], small);
            if let Some(&(_, _, wb)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)) {
                head_icon(p, wb[0], wb[1], PACK);
            }
        } else if l.ape[2] > 0.0 {
            // the ape and its clothes, in the inventory and creative
            self.ape_draw(p, l, season);
            // the heading over the clothes and the armour round it; under it, what they keep off (and in the inventory health and hunger),
            // right of the offhand in creative
            let a = l.ape;
            head_icon(p, a[0], a[1], SHIRT);
            // the felt temperatures the clothes keep the body comfortable in (`vitals::Core::rate`'s band), beside their heading
            let (lo, hi) = (engine::vitals::COMFORT.0 - items::warmth(&self.inv), engine::vitals::COMFORT.1);
            p.text_px(a[0] + 32.0, a[1] - 18.0, &format!("{:.0}° - {:.0}°", lo + 0.0, hi), [0.55, 0.8, 1.0, 0.85], small);
            head_icon(p, a[0] + a[2] - 20.0, a[1], PLATE);
            let arm = items::armour(&self.inv);
            let dim = [0.55, 0.62, 0.7, 0.6];
            // each an outline and its number: the body's temperature (a red thermometer, the number in the core sign's level's colour:
            // icy, cold, well, warm, hot; the clothes' warmth by their heading), armour (an iron-grey shield), health, hunger (the
            // developer, 2026-12-17)
            let core = self.core.0 as f32 / 10.0;
            let temp = [[0.45, 0.75, 1.0, 1.0], [0.62, 0.85, 1.0, 1.0], [0.88, 0.9, 0.92, 1.0], [1.0, 0.72, 0.3, 1.0], [1.0, 0.32, 0.25, 1.0]][hud::core_level(core)];
            let red = [0.95, 0.28, 0.24, 1.0];
            let mut lines = vec![
                (WARM, red, format!("{core:.1}°"), temp),
                (SHIELD, [0.62, 0.65, 0.7, 1.0], format!("{:.0}%", arm * 100.0 + 0.0), if arm > 0.0 { [0.95, 0.68, 0.42, 1.0] } else { dim }),
            ];
            if self.screen() == Screen::Inventory {
                let max = engine::vitals::MAX;
                lines.extend([(HEART, hud::HEALTH, format!("{}/{max}", self.vitals.0), hud::HEALTH), (FOOD, hud::HUNGER, format!("{}/{max}", self.vitals.1), hud::HUNGER)]);
            }
            // a column under the clothes, roomy and a size up (the developer, 2026-12-17: "less smushed together and a bit bigger")
            let (x, y) = (a[0], a[1] + a[3] + 16.0);
            let big = small * 1.1;
            for (k, (g, gc, t, c)) in lines.iter().enumerate() {
                let (gx, gy) = (x, y + k as f32 * 30.0);
                glyph(p, gx, gy - 2.0, *g, *gc, 2.4);
                p.text_px(gx + 32.0, gy + 1.0, t, *c, big);
            }
            if let Some(&(_, _, wb)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)) {
                head_icon(p, wb[0], wb[1], PACK);
            }
        }
        // the inventory's own parts: the pile, the worn slot with health and hunger
        if self.screen() == Screen::Inventory {
            head_icon(p, l.ground[0], l.ground[1], GROUND);
        }
        let mut hover = None;
        let (preview, lifted_stack) = (self.drag_preview(), self.lifted.and_then(|(fh, fi, _)| self.slot_at(fh, fi)));
        // what an assembler still needs of its recipe, faint in its empty inputs
        let mut needs = self.furnace.as_ref().zip(self.furnace_def()).filter(|(_, d)| d.assembles).map_or(Vec::new(), |((_, f), d)| f.lacks(d, &RECIPES)).into_iter().filter(|n| {
            !self.furnace.as_ref().is_some_and(|(_, f)| engine::furnace::INS.iter().any(|&k| f.slots[k].is_some_and(|s| s.item == n.0)))
        });
        // while something is typed in the search, what it doesn't name is darkened in the slots too
        let sought = Some(self.inv_query.to_lowercase()).filter(|q| self.searching() && !q.is_empty());
        for &(h, i, b) in &l.spots {
            // (not lit under the recipe window)
            let lit = inside(b, pointer) && !(self.recipe_view.open && inside(l.win, pointer));
            let on = (h, i as usize) == (Holder::Ape, self.slot);
            // a grid cell the last Fill found nothing for, while it is still empty: red
            let lacks = h == Holder::Ape && (i as usize) >= CRAFT_AT && self.lack.iter().any(|c| c.0 == i as usize - CRAFT_AT) && self.slot_at(h, i).is_none();
            // an inset well: darker than the glass, shade along its top, light along its foot; the lit one glows
            if lit && !lacks {
                edge(p, [b[0] - 2.0, b[1] - 2.0, b[2] + 4.0, b[3] + 4.0], [CYAN[0], CYAN[1], CYAN[2], 0.22]);
            }
            p.rect(b[0], b[1], b[2], b[3], if lacks { RED } else if lit { [0.15, 0.23, 0.32, 1.0] } else { [0.035, 0.055, 0.085, 0.95] }, 0);
            p.rect(b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, 2.0, [0.0, 0.0, 0.0, 0.3], 0);
            p.rect(b[0] + 1.0, b[1] + b[3] - 2.0, b[2] - 2.0, 1.0, [1.0, 1.0, 1.0, 0.06], 0);
            edge(p, b, if on { CYAN } else if lit { [CYAN[0], CYAN[1], CYAN[2], 0.8] } else { [1.0, 1.0, 1.0, 0.11] });
            if on {
                hud::brackets(p, [b[0] - 4.0, b[1] - 4.0, b[2] + 8.0, b[3] + 8.0], 10.0, false, CYAN);
            }
            if h == Holder::Ape && (i as usize) < items::HOTBAR {
                p.text_px(b[0] + 4.0, b[1] + 3.0, &(i + 1).to_string(), if on { CYAN } else { [0.62, 0.72, 0.82, 0.6] }, hud::PX * 0.5);
            }
            // an empty worn slot shows what goes in it, a small outline (ADR 0479)
            if let Some(k) = (h == Holder::Ape && self.slot_at(h, i).is_none()).then(|| worn_icon(i as usize)).flatten() {
                pictogram(p, b, k);
            }
            if h == Holder::Bin && self.slot_at(h, i).is_none() && lit && self.lifted.is_none() {
                let w = hud::text_width(BIN_SAYS) + 12.0;
                let at = [b[0] + b[2] - w, b[1] - 48.0];
                hud::cut(p, at[0], at[1], w, 20.0, [0.03, 0.05, 0.08, 0.96]);
                p.text_px(at[0] + 6.0, at[1] + 6.0, BIN_SAYS, [0.62, 0.72, 0.82, 0.95], HINT_PX);
            }
            let mut st = self.slot_at(h, i);
            if let (Some((fh, fi, n)), Some(s)) = (self.lifted, st.as_mut()) {
                if (fh, fi) == (h, i) && h != Holder::Grid {
                    s.n = s.n.saturating_sub(n);
                }
            }
            // a drag's spread shown as it goes, before the release
            if let (Some(&(_, k)), Some(held)) = (preview.iter().find(|v| v.0 == (h, i)), lifted_stack) {
                st = Some(Stack { n: st.map_or(0, |s| s.n) + k, ..held });
            }
            if let (Holder::Furnace(_), None, true) = (h, self.slot_at(h, i), engine::furnace::INS.contains(&(i as usize))) {
                if let Some((item, n)) = needs.next() {
                    let s = Stack::new(item, n);
                    self.icon(p, s, b[0] + 6.0, b[1] + 6.0, 40.0, season, true);
                    p.rect(b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [0.035, 0.055, 0.085, 0.55], 0);
                    if lit {
                        hover = Some((h, s, b));
                    }
                }
            }
            // what goes in a red cell, faint: the recipe's window is closed by now
            if let Some(item) = (lacks && st.is_none()).then(|| self.lack.iter().find(|c| c.0 == i as usize - CRAFT_AT).and_then(|c| c.1)).flatten() {
                let s = Stack::new(item, 1);
                self.icon(p, s, b[0] + 6.0, b[1] + 6.0, 40.0, season, false);
                p.rect(b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [RED[0], RED[1], RED[2], 0.4], 0);
                if lit {
                    // (Ground: no slot holds it)
                    hover = Some((Holder::Ground, s, b));
                }
            }
            if let Some(s) = st.filter(|s| s.n > 0) {
                let pop = if lit { 3.0 } else { 0.0 };
                self.icon(p, s, b[0] + 6.0 - pop, b[1] + 6.0 - pop, 40.0 + 2.0 * pop, season, h != Holder::Grid);
                if !lit && sought.as_ref().is_some_and(|q| !named(s.item, q)) {
                    p.rect(b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [0.035, 0.055, 0.085, 0.8], 0);
                }
                if lit {
                    hover = Some((h, s, b));
                }
            }
            if h == Holder::Ape && self.locks.has(i as usize) {
                crate::locks::padlock(p, b[0] + 5.0, b[1] + 5.0);
            }
        }
        // the recipe window over all of it but the lifted stack and the tooltip
        self.win_draw(p, l, season, pointer);
        self.mouse_draw(p, l, pointer);
        let on_win = self.win_slots(l).into_iter().find(|v| inside(v.0, pointer));
        if let Some((fh, fi, n)) = self.lifted {
            let n = n - preview.iter().map(|v| v.1).sum::<u16>().min(n);
            if let Some(s) = self.slot_at(fh, fi).filter(|_| n > 0) {
                self.icon(p, Stack { n, ..s }, pointer.0 - 20.0, pointer.1 - 20.0, 40.0, season, true);
            }
        } else if let Some((h, s, b, room)) = hover.map(|(h, s, b)| (h, s, b, l.panel)).or_else(|| {
            // an item of a dock (marked Ground: no slot holds it): its name and what a click does, beside it
            l.list.iter().chain(&l.favs).find(|v| inside(v.1, pointer)).map(|&(id, b)| (Holder::Ground, Stack::new(id, 1), b, [0.0, 0.0, p.w, p.h]))
        }).or_else(|| {
            // an item on the recipe window (JEI's): the same, a click its recipes
            on_win.map(|v| (Holder::Ground, Stack::new(v.1, v.2), v.0, [0.0, 0.0, p.w, p.h]))
        }) {
            let name = cap(ITEMS.name(s.item));
            let on_card = on_win.is_some();
            self.guide.hovered.set(Some(s.item));
            // one line for the guide's key and the journal's (ADR 0403)
            let guide = match (self.guide_tip(s.item), self.book_tip(s.item)) {
                (Some(g), Some(j)) => Some(format!("{g}   {j}")),
                (g, j) => g.or(j),
            };
            let more = tip(h, s);
            let binned = (h == Holder::Bin).then_some(BIN_HOLDS);
            // (beside those that dig now: a drill without steam or charge is a bare hand)
            let digs = tool_says(s, (0..self.inv.len()).filter(|k| items::tool_at(&self.inv, *k).is_some()).filter_map(|k| self.inv[k].as_ref()));
            let stored = self.stores_on() && l.list.iter().any(|v| inside(v.1, pointer));
            let kept = stored.then(|| format!("{} in chests", self.stores.n(s.item)));
            let said = self.stores.said(s.item);
            // a dock's or the window's item: what a click on it does
            let hint = (h == Holder::Ground).then(|| match (self.crafting() || on_card, RECIPES.making(s.item).is_some() || RECIPES.work_making(s.item).is_some()) {
                _ if matches!(on_win, Some((_, _, _, _, On::Station(_)))) => HintOf::Station,
                (false, _) => HintOf::Creative,
                _ if stored => HintOf::Stored,
                (true, true) => HintOf::Made,
                (true, false) => HintOf::Unmade,
            }).map(click_hint);
            // the row's own lines (its `tip`, each in its colour), then what the slot says, then the click after a gap
            let lines: Vec<([f32; 4], &str)> = ITEMS.tip(s.item).iter().map(|t| items::tip_line(t)).map(|(c, t)| ([c[0], c[1], c[2], 1.0], t)).chain(digs.iter().map(|(good, t)| (if *good { BETTER } else { dim }, t.as_str()))).chain(kept.as_deref().map(|m| (dim, m))).chain(said.map(|m| ([1.0, 0.72, 0.30, 1.0], m))).chain(more.as_deref().map(|m| (wear_colour(s).unwrap_or(dim), m))).chain(guide.as_deref().map(|g| ([1.0, 0.82, 0.35, 1.0], g))).chain(binned.map(|t| ([1.0, 0.72, 0.3, 1.0], t))).collect();
            const HINT_GAP: f32 = 6.0;
            // (a letter is 16 high: closer lines touched)
            const ROW: f32 = 20.0;
            let foot = if hint.is_some() { HINT_GAP + ROW } else { 0.0 };
            let w = lines.iter().map(|l| l.1).chain(hint).map(|l| l.chars().count() as f32 * hud::ADV * small).fold(hud::text_width(&name), f32::max) + 20.0;
            let th = hud::LINE + 8.0 + ROW * lines.len() as f32 + foot;
            let (x, y) = tip_place(b, w, th, room);
            hud::glass(p, x, y, w, th);
            // edged in its row's first coloured line's colour (the accent when it has none)
            let tint = lines.iter().map(|l| l.0).find(|c| *c != dim && c[..3] != items::TIP_COLOURS[0].1).unwrap_or(CYAN);
            edge(p, [x - 1.0, y - 1.0, w + 2.0, th + 2.0], [tint[0], tint[1], tint[2], 0.45]);
            p.rect(x, y, 2.0, th, tint, 0);
            p.text(x + 10.0, y + 5.0, &name, [0.97, 0.97, 0.97, 1.0]);
            for (k, (c, m)) in lines.iter().enumerate() {
                p.text_px(x + 10.0, y + hud::LINE + 6.0 + ROW * k as f32, m, *c, small);
            }
            // the click in a dim grey-blue, readable, apart from the item's own coloured lines
            if let Some(m) = hint {
                p.text_px(x + 10.0, y + hud::LINE + 6.0 + ROW * lines.len() as f32 + HINT_GAP, m, [0.68, 0.74, 0.82, 0.95], small);
            }
        }
    }

    /// A mouse's outline, and over it while the pointer is on it what clicks and keys do: at the window's foot; on the recipe window, which
    /// covers that, left of its name line, with the keys alone.
    fn mouse_draw(&self, p: &mut hud::Paint, l: &Layout, pointer: (f32, f32)) {
        let open = self.recipe_view.open;
        let at = if open { [l.win[0] + 16.0, l.win[1] + 100.0, 24.0, 20.0] } else { [l.hint[0], l.hint[1], 24.0, 20.0] };
        let on = inside(at, pointer);
        glyph(p, at[0], at[1], MOUSE, [CYAN[0], CYAN[1], CYAN[2], if on { 1.0 } else { 0.6 }], 2.0);
        if on {
            let (lines, b) = mouse_box(l, self.screen(), &self.keys_at_items(), open);
            hud::cut(p, b[0], b[1], b[2], b[3], [0.03, 0.05, 0.08, 0.96]);
            for (k, t) in lines.iter().enumerate() {
                p.text_px(b[0] + 6.0, b[1] + 6.0 + k as f32 * 10.0 * HINT_PX, t, [0.62, 0.72, 0.82, 0.95], HINT_PX);
            }
        }
    }

    /// Whether the item list's search has the keys, not a chest's or a design's name.
    fn searching(&self) -> bool {
        self.search_on && self.naming.is_none() && !self.cutter.as_ref().is_some_and(|c| c.naming)
    }

    /// `item_keys` by the keys they are bound to.
    fn keys_at_items(&self) -> String {
        use crate::settings::Act;
        let key = |a: Act| self.settings.binds[a as usize].iter().flatten().next().map(|b| b.label());
        let pin = key(Act::Pin).filter(|_| !self.creative);
        // (only a worn pack's places lock)
        let lock = key(Act::Lock).filter(|_| !self.recipe_view.open && items::open(&self.inv) > items::ROWS_AT);
        item_keys([(key(Act::Recipes), "recipe"), (key(Act::Uses), "uses"), (key(Act::Favourite), "favourite or not"), (pin, "pin or unpin recipe"), (key(Act::Find), "find in chests"), (lock, "lock or free pack place")])
    }

    /// The line over the open window of a holder, when there is one.
    fn doing_shown(&self) -> Option<&str> {
        let at = self.chest.as_ref()?.0;
        self.doing.as_ref().filter(|d| d.0 == at && !d.1.is_empty()).map(|d| d.1.as_str())
    }

    /// A window's crafting part: the grid's heading, its arrow and output (what the cells hold now); a furnace's
    /// window instead (`furnace_draw`). A new block window's kind draws its top part here.
    fn top_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], hud::SMALL);
        let (small, dim) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9]);
        if self.furnace.is_some() {
            return self.furnace_draw(p, l);
        }
        if self.cutter.is_some() {
            return self.cutter_draw(p, l, pointer);
        }
        if self.chest.is_some() {
            button(p, l.stack, STACK, false, [1.0; 4], pointer);
            button(p, l.chest_sort, SORT, false, [1.0; 4], pointer);
            let c = self.chest.as_ref().map(|c| c.0);
            // (a yard's store has no block of its own where it is kept; it works as a pod pad does)
            let yard = self.store_aboard.is_none() && self.store.is_some() && c.is_some_and(|c| engine::rover::of_rack(c).is_none());
            let m = if yard { BLOCKS.id("pod pad") } else { c.map_or(engine::blocks::AIR, |c| self.store_block(c)) };
            head(p, l.craft[0], l.craft[1], holds(m));
            if let Some(line) = self.doing_shown() {
                let (rows, b) = doing_box(l.panel, line);
                hud::cut(p, b[0], b[1], b[2], b[3], [0.03, 0.05, 0.08, 0.96]);
                let ink = if line.starts_with("Needs") { hud::HUNGER } else { [0.8, 0.88, 0.94, 1.0] };
                for (k, t) in rows.iter().enumerate() {
                    p.text_px(b[0] + 12.0, b[1] + 6.0 + k as f32 * DOING_ROW, t, ink, small);
                }
            }
            return;
        }
        // (the grid's own size says whether it is the bench's 3 x 3)
        let three = self.bench.is_some();
        head_icon(p, l.craft[0], l.craft[1], CRAFTING);
        // the arrow from the grid to the output
        let (ax, ay) = (l.out[0] - 30.0, l.out[1] + SIZE / 2.0);
        p.rect(ax, ay - 1.5, 18.0, 3.0, [CYAN[0], CYAN[1], CYAN[2], 0.6], 0);
        for k in 0..5 {
            let k = k as f32;
            p.rect(ax + 18.0 + k * 1.6, ay - 6.0 + k * 1.2, 1.6, 12.0 - k * 2.4, [CYAN[0], CYAN[1], CYAN[2], 0.6], 0);
        }
        let made = RECIPES.matched(&self.inv, three);
        let lit = made.is_some() && self.lifted.is_none() && inside(l.out, pointer);
        let o = l.out;
        p.rect(o[0], o[1], o[2], o[3], if lit { [0.17, 0.24, 0.33, 1.0] } else { [0.07, 0.1, 0.15, 0.9] }, 0);
        edge(p, o, if made.is_some() { [CYAN[0], CYAN[1], CYAN[2], 0.7] } else { [1.0, 1.0, 1.0, 0.14] });
        if let Some(r) = made {
            self.icon(p, Stack::new(r.out.0, r.out.1), o[0] + 6.0, o[1] + 6.0, 40.0, season, true);
            // its name under the output, kept inside the window
            let cols = ((l.panel[0] + l.panel[2] - 8.0 - o[0]) / (hud::ADV * small)) as usize;
            for (k, s) in wrap(ITEMS.name(r.out.0), cols).iter().take(2).enumerate() {
                p.text_px(o[0], o[1] + SIZE + 6.0 + k as f32 * 16.0, s, dim, small);
            }
        }
    }

    /// The item list docked at the right (ADR 0140; JEI's ingredient list): its title with the pages' arrows and
    /// k/n, the items, a thin scrollbar, the search at its foot; and the favourites docked at the left.
    fn viewer_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        let (small, dim) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9]);
        // its room, opaque, and a hairline of the accent down its left edge; the title row as the window's
        let d = l.dock;
        p.rect(d[0], d[1], d[2], d[3], [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0], 0);
        p.rect(d[0], d[1], d[2], TITLE_H - 6.0, [CYAN[0], CYAN[1], CYAN[2], 0.05], 0);
        // its grip (bugs/2026-11-26_15-02-59): the edge lit under the pointer or while dragged, a handle in its middle
        let grip = self.dock_drag || inside(l.grip, pointer);
        p.rect(d[0], d[1], if grip { 2.0 } else { 1.0 }, d[3], [CYAN[0], CYAN[1], CYAN[2], if grip { 0.9 } else { 0.4 }], 0);
        let gy = (d[3] / 2.0).floor();
        hud::cut(p, d[0] - 4.0, gy - 24.0, 8.0, 48.0, if grip { CYAN } else { [0.16, 0.22, 0.3, 1.0] });
        for k in 0..3 {
            p.rect(d[0] - 2.0, gy - 8.0 + 7.0 * k as f32, 4.0, 2.0, if grip { [0.01, 0.06, 0.12, 1.0] } else { [CYAN[0], CYAN[1], CYAN[2], 0.8] }, 0);
        }
        let vx = l.view[0];
        if l.list_title[2] > 0.0 && (self.crafting() || l.list_title[2] > TITLE_PIC) {
            let t = l.list_title;
            // (survival's is a button too: recipes, or what the chests hold)
            if self.crafting() {
                let lit = inside(t, pointer);
                p.rect(t[0], t[1], t[2], t[3], if lit { [0.15, 0.23, 0.32, 1.0] } else { [0.07, 0.1, 0.15, 0.9] }, 0);
                edge(p, t, if lit { CYAN } else { [1.0, 1.0, 1.0, 0.2] });
            }
            if t[2] <= TITLE_PIC {
                let of = ITEMS.named(if self.stores_on() { "chest" } else { "workbench" }).unwrap_or(0);
                self.icon(p, Stack::new(of, 1), t[0] + 3.0, t[1] + 3.0, TITLE_PIC - 6.0, season, false);
            } else {
                p.rect(vx, 13.0, 3.0, 24.0, CYAN, 0);
                p.text_px(vx + 10.0, 17.0, if self.stores_on() { "STORED" } else if self.crafting() { "RECIPES" } else { "ITEMS" }, [1.0; 4], hud::PX);
            }
        }
        // the pages: < k/n > at the title's right, when they do not all fit
        let all = self.dock_items().len();
        let rows = all.div_ceil(l.cols).max(1);
        if rows > l.vrows {
            let most = rows - l.vrows;
            let from = self.dock_from().min(most);
            let n = rows.div_ceil(l.vrows);
            let k = if from >= most { n } else { from / l.vrows + 1 };
            pages(p, l.list_pages, &format!("{k}/{n}"), pointer);
        }
        // the search field at the foot (lit while it takes the keys)
        let s = l.search;
        let on = self.searching();
        let q = &self.inv_query;
        let caret = (self.start.elapsed().as_millis() / 500).is_multiple_of(2);
        // (its caret and selection unless a form over it has the keys; the end of what is typed where it is too long)
        search_field(p, s, q, on.then(|| self.field.marks(q, caret && !self.texting())));
        let shown = self.recipe_view.item.filter(|_| self.recipe_view.open);
        for &(id, b) in &l.list {
            self.dock_item(p, id, b, shown == Some(id), pointer, season);
            if self.stores_on() {
                let t = crate::stores::short(self.stores.n(id));
                p.text_px(b[0] + b[2] - 2.0 - t.len() as f32 * hud::ADV * small, b[1] + b[3] - 2.0 - 8.0 * small, &t, [1.0; 4], small);
            }
        }
        if l.list.is_empty() {
            let cols = (l.view[2] / (hud::ADV * small)) as usize;
            let none = match self.stores.told.as_ref().filter(|_| self.stores_on()) {
                None if self.stores_on() => String::new(),
                Some(t) if t.1.is_empty() => "The chests on this world are empty".to_string(),
                _ => format!("Nothing named '{q}'"),
            };
            for (k, t) in wrap(&none, cols.max(3)).iter().enumerate() {
                p.text_px(l.view[0], l.view[1] + 8.0 + k as f32 * TEXT_LH, t, dim, small);
            }
        }
        // a thin scrollbar in the margin right of the items
        if rows > l.vrows {
            let v = l.view;
            let track = [v[0] + v[2] + 5.0, v[1], 3.0, v[3]];
            p.rect(track[0], track[1], track[2], track[3], [1.0, 1.0, 1.0, 0.06], 0);
            let part = l.vrows as f32 / rows as f32;
            let at = (self.dock_from() as f32 / rows as f32).min(1.0 - part);
            p.rect(track[0], track[1] + track[3] * at, track[2], (track[3] * part).max(10.0), [CYAN[0], CYAN[1], CYAN[2], 0.8], 0);
        }
        // the favourites (JEI's bookmarks), the list's mirror at the left edge
        let f = l.fav_dock;
        p.rect(f[0], f[1], f[2], f[3], [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0], 0);
        p.rect(f[0], f[1], f[2], TITLE_H - 6.0, [CYAN[0], CYAN[1], CYAN[2], 0.05], 0);
        p.rect(f[0] + f[2] - 1.0, f[1], 1.0, f[3], [CYAN[0], CYAN[1], CYAN[2], 0.4], 0);
        let x = l.favs.first().map_or(FPAD, |v| v.1[0]);
        let title = if f[2] >= 10.0 * hud::ADV * hud::PX + 30.0 { "FAVOURITES" } else { "FAV" };
        p.rect(x, 13.0, 3.0, 24.0, CYAN, 0);
        p.text_px(x + 8.0, 21.0, title, [1.0; 4], small);
        for &(id, b) in &l.favs {
            self.dock_item(p, id, b, shown == Some(id), pointer, season);
        }
        if l.favs.is_empty() {
            let cols = ((f[2] - 2.0 * FPAD) / (hud::ADV * small)) as usize;
            // (a dock one item wide has no room for a word)
            let key = self.settings.binds[crate::settings::Act::Favourite as usize].iter().flatten().next().map(|b| b.label());
            let how = if cols >= 9 { keep_hint(key) } else { String::new() };
            for (k, s) in wrap(&how, cols.max(3)).iter().enumerate() {
                p.text_px(x, TITLE_H + 4.0 + k as f32 * TEXT_LH, s, [0.55, 0.62, 0.7, 0.6], small);
            }
        }
        // what a click on the list's title shows instead
        if self.crafting() && self.lifted.is_none() && inside(l.list_title, pointer) {
            let s = if self.stores_on() { "Click: all recipes" } else { "Click: what the chests on this world hold" };
            let tw = s.chars().count() as f32 * hud::ADV * small + 20.0;
            let (x, y) = tip_place(l.list_title, tw, 26.0, [0.0, 0.0, p.w, p.h]);
            hud::glass(p, x, y, tw, 26.0);
            p.rect(x, y, 2.0, 26.0, CYAN, 0);
            p.text_px(x + 10.0, y + 5.0, s, [0.97, 0.97, 0.97, 1.0], small);
        }
    }

    /// An item's square in a dock: lit under the pointer or while the window shows it, edged brighter when it has
    /// a recipe.
    fn dock_item(&self, p: &mut hud::Paint, id: u16, b: [f32; 4], on: bool, pointer: (f32, f32), season: (f64, f64)) {
        let lit = inside(b, pointer) || on;
        p.rect(b[0], b[1], b[2], b[3], if lit { [0.15, 0.23, 0.32, 1.0] } else { [0.035, 0.055, 0.085, 1.0] }, 0);
        edge(p, b, if on { CYAN } else if self.makes_now().contains(&id) { [0.35, 0.95, 0.6, 0.75] } else { [1.0, 1.0, 1.0, if RECIPES.making(id).is_some() || RECIPES.work_making(id).is_some() { 0.2 } else { 0.07 }] });
        self.icon(p, Stack::new(id, 1), b[0] + 4.0, b[1] + 4.0, VSIZE - 8.0, season, false);
    }

    /// The recipe window (JEI's recipe screen, the developer 2026-11-28) over the dimmed inventory: the item's
    /// icon and name, the Recipes and Uses tabs, Back and close; a tab a category along its top, its catalysts
    /// down the left, its name and pages, and its cards as rows (inputs, an arrow, the output and its count, the
    /// station, the heat and time of a work, Fill's "+" at a row's lower right), with a scrollbar.
    fn win_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        let v = &self.recipe_view;
        let Some(item) = v.item.filter(|_| v.open) else { return };
        let (small, dim, faint) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9], [0.55, 0.62, 0.7, 0.6]);
        // what is under it dimmer, the docks left lit to click their items
        let (a, b) = (l.fav_dock[2], l.dock[0]);
        p.rect(a, 0.0, b - a, p.h, [0.0, 0.01, 0.03, 0.6], 0);
        let w = l.win;
        for k in 1..=4 {
            let r = 6.0 * k as f32;
            hud::cut(p, w[0] - r + 4.0, w[1] - r + 8.0, w[2] + 2.0 * r, w[3] + 2.0 * r, [0.0, 0.0, 0.0, 0.09]);
        }
        hud::cut(p, w[0], w[1], w[2], w[3], [hud::PANEL[0], hud::PANEL[1], hud::PANEL[2], 1.0]);
        hud::glass(p, w[0], w[1], w[2], w[3]);
        p.rect(w[0] + 2.0, w[1] + 1.0, w[2] - 4.0, 46.0, [CYAN[0], CYAN[1], CYAN[2], 0.05], 0);
        hud::brackets(p, [w[0] - 4.0, w[1] - 4.0, w[2] + 8.0, w[3] + 8.0], 14.0, false, CYAN);
        // the header: the item and its name (cut to the room before the tabs), the tabs, Back, close
        let ic = l.win_icon;
        self.icon(p, Stack::new(item, 1), ic[0], ic[1], ic[2], season, false);
        let cols = ((l.win_tabs[0][0] - 12.0 - (ic[0] + ic[2] + 10.0)) / (hud::ADV * hud::PX)) as usize;
        let name: String = ITEMS.name(item).to_uppercase().chars().take(cols).collect();
        p.text_px(ic[0] + ic[2] + 10.0, ic[1] + 8.0, &name, [1.0; 4], hud::PX);
        for (k, (b, s)) in l.win_tabs.iter().zip(["Recipes", "Uses", "Plan"]).enumerate() {
            let on = if v.plan.is_some() { k == 2 } else { v.uses == (k == 1) && k < 2 };
            button(p, *b, s, on, if on { [1.0; 4] } else { dim }, pointer);
        }
        if v.can_go_back() {
            button(p, l.win_back, "< Back", false, [1.0; 4], pointer);
        }
        button(p, l.win_close, "x", false, [1.0; 4], pointer);
        p.rect(w[0] + 16.0, w[1] + 47.0, w[2] - 32.0, 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.25], 0);
        if let Some(plan) = &v.plan {
            return self.plan_draw(p, l, plan, season, pointer);
        }
        let cats = v.cats();
        let cat = v.cat();
        let mut tip_of: Option<(String, [f32; 4])> = None;
        // the categories' tabs, each its station's icon (the hand's a 2 x 2 glyph), the chosen one lit
        for (b, c) in l.cat_tabs.iter().zip(&cats) {
            let on = Some(*c) == cat;
            let lit = inside(*b, pointer);
            if on {
                hud::cut(p, b[0] - 1.0, b[1] - 1.0, b[2] + 2.0, b[3] + 4.0, [CYAN[0], CYAN[1], CYAN[2], 0.25]);
            }
            hud::cut(p, b[0], b[1], b[2], b[3], if on { [0.15, 0.23, 0.32, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 0.95] });
            p.rect(b[0] + 4.0, b[1] + b[3] - 2.0, b[2] - 8.0, 2.0, if on { CYAN } else { [CYAN[0], CYAN[1], CYAN[2], if lit { 0.6 } else { 0.15 }] }, 0);
            self.cat_icon(p, *c, [b[0] + (b[2] - 32.0) / 2.0, b[1] + 2.0, 32.0, 32.0], season);
            if lit {
                tip_of = Some((cat_name(*c), *b));
            }
        }
        let Some(cat) = cat else {
            // an item with no recipe (or used in none): where it comes from
            let body = l.body;
            let s = if v.uses { "Used in no recipe yet".to_string() } else { cap(&source(item)) };
            p.text_px(body[0], body[1], &s, dim, small);
            // and what its tooltip says of it: where it lies, how to find it
            let cols = (body[2] / (hud::ADV * small)).floor().max(8.0) as usize;
            let said = ITEMS.tip(item).iter().map(|t| items::tip_line(t)).flat_map(|(c, t)| hud::wrap(t, cols).into_iter().map(move |l| (c, l)));
            for (k, (c, t)) in said.enumerate() {
                p.text_px(body[0], body[1] + 24.0 + 18.0 * k as f32, &t, [c[0], c[1], c[2], 1.0], small);
            }
            return;
        };
        // the catalysts down the left, on a faint inset
        if let (Some(f), Some(last)) = (l.catalysts.first(), l.catalysts.last()) {
            p.rect(f[0] - 4.0, f[1] - 4.0, f[2] + 8.0, last[1] + last[3] - f[1] + 8.0, INSET, 0);
        }
        // the category's name and the pages
        let rows = v.rows();
        let (k, n) = v.page(l.fit);
        p.text_px(l.win_name[0], l.win_name[1] + 2.0, &cat_name(cat).to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], small);
        if n > 1 {
            pages(p, l.win_pages, &format!("{}/{n}", k + 1), pointer);
        }
        // the rows
        let body = l.body;
        for k in 0..l.fit {
            let Some(card) = v.in_view(k, l.fit) else { break };
            let r = row_boxes(l, k, cat, outs_of(card));
            let y = body[1] + k as f32 * l.row_h;
            if k > 0 {
                p.rect(body[0], y, body[2] - 8.0, 1.0, [1.0, 1.0, 1.0, 0.07], 0);
            }
            for &j in used_cells(cat) {
                let c = r.cells[j];
                p.rect(c[0], c[1], c[2], c[3], [0.035, 0.055, 0.085, 0.95], 0);
                edge(p, c, [1.0, 1.0, 1.0, 0.11]);
            }
            let o = r.out;
            let (ax, ay) = (o[0] - 32.0, o[1] + o[3] / 2.0);
            p.rect(ax, ay - 1.0, 16.0, 2.0, CYAN, 0);
            for k in 0..4 {
                let k = k as f32;
                p.rect(ax + 16.0 + k * 1.5, ay - 5.0 + k * 1.25, 1.5, 10.0 - k * 2.5, CYAN, 0);
            }
            for o in [r.out, r.more[0], r.more[1]].into_iter().take(outs_of(card)) {
                p.rect(o[0], o[1], o[2], o[3], [0.1, 0.15, 0.21, 1.0], 0);
                edge(p, o, [CYAN[0], CYAN[1], CYAN[2], 0.6]);
            }
            let mut lines: Vec<(String, [f32; 4])> = Vec::new();
            match card {
                Card::Craft(i) if RECIPES.rows[i].assembler => lines.push(("Only in an assembler".into(), [1.0, 0.55, 0.45, 0.95])),
                Card::Craft(i) if RECIPES.rows[i].bench() && self.screen() == Screen::Inventory => lines.push(("Needs a workbench".into(), [1.0, 0.55, 0.45, 0.95])),
                Card::Craft(_) => {}
                Card::Work(i) => {
                    let w = &RECIPES.works[i];
                    let line = if w.heats() { format!("{:.0} °C, {:.0} s", w.heat, w.secs) } else { format!("{:.0} s", w.secs) };
                    lines.push((line, if w.heats() { glow_colour(w.heat) } else { faint }));
                    if w.mould.is_some() {
                        lines.push(("the mould kept".into(), faint));
                    }
                    // (last: where the lines before it take the room, the pointer over them still tells it; a boiler makes steam, not empty buckets)
                    let of = if let Cat::Machine(k) = cat { Some(&RECIPES.furnaces[k]) } else { None };
                    if !of.is_some_and(|d| engine::shaft::SHAFTS.of(d.block).is_some_and(|p| matches!(p.kind, engine::shaft::Kind::Engine { .. }))) {
                        let speed = of.map_or(1.0, |d| d.speed);
                        lines.push((format!("{} a minute", crate::factory::count(w.a_minute(speed) * w.out.1 as f32)), faint));
                        if inside(r.text, pointer) {
                            tip_of = Some((each_minute(w, speed), r.text));
                        }
                    }
                }
            }
            // (what an assembler makes, at the speed of the one that is open)
            if let Card::Craft(i) = card {
                let open = self.furnace.as_ref().and_then(|f| RECIPES.furnace(self.world.block(f.0))).filter(|d| d.assembles);
                let speed = open.map(|d| d.speed).or(RECIPES.rows[i].assembler.then_some(1.0));
                if let Some((w, speed)) = RECIPES.assembly.get(&RECIPES.rows[i].name).and_then(|w| w.first()).zip(speed) {
                    if open.is_some() {
                        lines.clear();
                    }
                    lines.push((format!("{} a minute", crate::factory::count(w.a_minute(speed) * w.out.1 as f32)), faint));
                    if inside(r.text, pointer) {
                        tip_of = Some((each_minute(w, speed), r.text));
                    }
                }
            }
            let cols = (r.text[2] / (hud::ADV * small)) as usize;
            for (j, (s, c)) in lines.iter().flat_map(|(s, c)| wrap(s, cols).into_iter().map(move |w| (w, *c))).take(2).enumerate() {
                p.text_px(r.text[0], r.text[1] + 4.0 + j as f32 * TEXT_LH, &s, c, small);
            }
            // its pin: cyan while it is pinned
            if !self.creative {
                let (b, on) = (r.pin, self.pins.has(card));
                let lit = inside(b, pointer);
                hud::cut(p, b[0], b[1], b[2], b[3], if on || lit { CYAN } else { [0.16, 0.22, 0.3, 1.0] });
                let ink = if on || lit { [0.01, 0.06, 0.12, 1.0] } else { [0.9, 0.95, 1.0, 1.0] };
                // (a pushpin: its head, its collar and its needle)
                for (x, y, w, h) in [(7.0, 4.0, 6.0, 5.0), (5.0, 9.0, 10.0, 2.0), (9.0, 11.0, 2.0, 5.0)] {
                    p.rect(b[0] + x, b[1] + y, w, h, ink, 0);
                }
                if lit {
                    tip_of = Some((if on { "Unpin it. Shift: one more" } else { "Pin what it takes to the screen" }.into(), b));
                }
            }
            // JEI's "+": lit to press, dim where it cannot fill (a bench recipe at the 2 x 2)
            if let Some(live) = self.fills(card) {
                let f = r.fill;
                let lit = live && inside(f, pointer);
                hud::cut(p, f[0], f[1], f[2], f[3], if !live { [0.09, 0.12, 0.17, 1.0] } else if lit { CYAN } else { [0.16, 0.22, 0.3, 1.0] });
                let ink = if lit { [0.01, 0.06, 0.12, 1.0] } else if live { [0.9, 0.95, 1.0, 1.0] } else { [0.5, 0.55, 0.6, 0.5] };
                p.rect(f[0] + 5.0, f[1] + f[3] / 2.0 - 1.0, f[2] - 10.0, 2.0, ink, 0);
                p.rect(f[0] + f[2] / 2.0 - 1.0, f[1] + 5.0, 2.0, f[3] - 10.0, ink, 0);
                if inside(f, pointer) {
                    let assembler = self.furnace.is_some();
                    tip_of = Some((match (assembler, live) {
                        (true, true) => "Make this in the assembler",
                        (true, false) => "It keeps a tool: only by hand",
                        (false, true) => "Fill the grid (Shift: as many as it makes)",
                        (false, false) => "Needs a workbench",
                    }.into(), f));
                }
            }
        }
        // the items on it: inputs (red where the slots lack them), outputs, stations, catalysts
        for (b, i, n, lacks, on) in self.win_slots(l) {
            if lacks {
                p.rect(b[0], b[1], b[2], b[3], RED, 0);
            }
            if matches!(on, On::Station(_)) {
                p.rect(b[0], b[1], b[2], b[3], [0.05, 0.08, 0.12, 1.0], 0);
                edge(p, b, if inside(b, pointer) { CYAN } else { [1.0, 1.0, 1.0, 0.25] });
            }
            if b != l.win_icon {
                self.icon(p, Stack::new(i, n), b[0] + 2.0, b[1] + 2.0, b[2] - 4.0, season, n > 1);
            }
        }
        // the scrollbar: where the rows in view are among them
        if rows.len() > l.fit {
            let t = l.bar;
            p.rect(t[0], t[1], t[2], t[3], [1.0, 1.0, 1.0, 0.06], 0);
            let part = l.fit as f32 / rows.len() as f32;
            let at = (v.row as f32 / rows.len() as f32).min(1.0 - part);
            p.rect(t[0], t[1] + t[3] * at, t[2], (t[3] * part).max(10.0), [CYAN[0], CYAN[1], CYAN[2], 0.8], 0);
        }
        // a tab's or the "+"'s name beside it, or what a recipe makes in a minute
        if let Some((s, b)) = tip_of {
            let lines: Vec<String> = s.split('\n').flat_map(|s| wrap(s, 60)).collect();
            let tw = lines.iter().map(|s| s.chars().count()).max().unwrap_or(0) as f32 * hud::ADV * small + 20.0;
            let th = 8.0 + TEXT_LH * lines.len() as f32;
            let (x, y) = tip_place(b, tw, th, [0.0, 0.0, p.w, p.h]);
            hud::glass(p, x, y, tw, th);
            p.rect(x, y, 2.0, th, CYAN, 0);
            for (k, s) in lines.iter().enumerate() {
                p.text_px(x + 10.0, y + 5.0 + TEXT_LH * k as f32, s, [0.97, 0.97, 0.97, 1.0], small);
            }
        }
    }

    /// The recipe window's Plan: the amount a minute and its buttons, the machines in all, and a row a step: the item and how many a minute, and
    /// the machines that make it, or that it comes out of the world.
    fn plan_draw(&self, p: &mut hud::Paint, l: &Layout, plan: &crate::planner::Plan, season: (f64, f64), pointer: (f32, f32)) {
        use crate::planner::{amount, watts, whole, From, With};
        let (small, dim, ink) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9], [0.92, 0.95, 0.98, 1.0]);
        let v = &self.recipe_view;
        let letters = |w: f32| (w / (hud::ADV * small)).max(0.0) as usize;
        let cut = |s: &str, w: f32| s.chars().take(letters(w)).collect::<String>();
        button(p, l.plan_by[0], "-", false, [1.0; 4], pointer);
        button(p, l.plan_by[1], "+", false, [1.0; 4], pointer);
        let (b, s) = (l.plan_by[2], format!("{} a minute", plan.rate));
        p.text_px((b[0] + (b[2] - s.len() as f32 * hud::ADV * small) / 2.0).floor(), b[1] + 4.0, &s, ink, small);
        // the machines in all, right of the amount
        let (n, w) = plan.sum();
        let x = l.plan_by[1][0] + l.plan_by[1][2] + 16.0;
        let s = match n {
            0 => "no machine makes it".to_string(),
            _ => format!("{n} machine{}{}", if n == 1 { "" } else { "s" }, if w > 0.0 { format!(", {}", watts(w)) } else { String::new() }),
        };
        p.text_px(x, b[1] + 4.0, &cut(&s, l.bar[0] - x), CYAN, small);
        let (k, n) = v.page(l.fit);
        if n > 1 {
            pages(p, l.win_pages, &format!("{}/{n}", k + 1), pointer);
        }
        for (k, s) in plan.steps.iter().skip(v.row).take(l.fit).enumerate() {
            let r = plan_row(l, k);
            if k > 0 {
                p.rect(l.win[0] + 16.0, r[0][1] - 8.0, l.bar[0] - l.win[0] - 24.0, 1.0, [1.0, 1.0, 1.0, 0.07], 0);
            }
            let words = |p: &mut hud::Paint, b: [f32; 4], to: f32, one: &str, two: &str| {
                let x = b[0] + b[2] + 10.0;
                p.text_px(x, b[1], &cut(one, to - x), ink, small);
                p.text_px(x, b[1] + 19.0, &cut(two, to - x), dim, small);
            };
            words(p, r[0], r[1][0] - 8.0, ITEMS.name(s.item), &format!("{} a minute", amount(s.rate)));
            let to = l.bar[0] - 6.0;
            match s.from {
                From::World => p.text_px(r[1][0], r[1][1] + 10.0, &cut("from the world", to - r[1][0]), dim, small),
                From::Hand => p.text_px(r[1][0], r[1][1] + 10.0, &cut("by hand only", to - r[1][0]), [1.0, 0.72, 0.30, 1.0], small),
                From::Left(by) => words(p, r[1], to, "left over", &format!("by the {}", ITEMS.name(by))),
                From::Beside(i) => words(p, r[1], to, "made together", &format!("with the {}", ITEMS.name(i))),
                From::Machine { by, n, with } => {
                    let more = match with {
                        None => String::new(),
                        Some(With::Crucible) => ", crucible".into(),
                        Some(With::Mould) => ", mould".into(),
                        Some(With::Pump) => ", vacuum pump".into(),
                        Some(With::CleanRoom) => ", clean room".into(),
                    };
                    words(p, r[1], to, &format!("{} x {}", whole(n), ITEMS.name(by)), &format!("busy {}{more}", crate::planner::busy(n)))
                }
            }
        }
        for (b, i, ..) in self.win_slots(l).into_iter().skip(1) {
            let lit = inside(b, pointer);
            p.rect(b[0], b[1], b[2], b[3], if lit { [0.15, 0.23, 0.32, 1.0] } else { [0.035, 0.055, 0.085, 1.0] }, 0);
            edge(p, b, if lit { CYAN } else { [1.0, 1.0, 1.0, 0.15] });
            self.icon(p, Stack::new(i, 1), b[0] + 2.0, b[1] + 2.0, b[2] - 4.0, season, false);
        }
        if plan.steps.len() > l.fit {
            let t = l.bar;
            p.rect(t[0], t[1], t[2], t[3], [1.0, 1.0, 1.0, 0.06], 0);
            let part = l.fit as f32 / plan.steps.len() as f32;
            let at = (v.row as f32 / plan.steps.len() as f32).min(1.0 - part);
            p.rect(t[0], t[1] + t[3] * at, t[2], (t[3] * part).max(10.0), [CYAN[0], CYAN[1], CYAN[2], 0.8], 0);
        }
    }

    /// A category's icon: its station's, the hand's a small 2 x 2 grid, none's a question mark.
    fn cat_icon(&self, p: &mut hud::Paint, c: Cat, b: [f32; 4], season: (f64, f64)) {
        let station = match c {
            Cat::Hand => None,
            _ => catalysts(c).first().copied(),
        };
        match (c, station) {
            (_, Some(s)) => self.icon(p, Stack::new(s, 1), b[0], b[1], b[2], season, false),
            (Cat::Hand, _) => {
                for k in 0..4 {
                    let (x, y) = (b[0] + 5.0 + (k % 2) as f32 * 12.0, b[1] + 5.0 + (k / 2) as f32 * 12.0);
                    p.rect(x, y, 10.0, 10.0, [0.035, 0.055, 0.085, 1.0], 0);
                    edge(p, [x, y, 10.0, 10.0], [CYAN[0], CYAN[1], CYAN[2], 0.8]);
                }
            }
            _ => p.text_px(b[0] + 10.0, b[1] + 8.0, "?", [1.0, 0.55, 0.45, 0.95], hud::PX),
        }
    }

    /// A furnace's window in the grid's room (ADR 0141): its slots' headings, the arrow to what comes out
    /// filling with the work done, the fire's seconds and the heat as a number and a bar marked where the work
    /// needs it, and what the mould casts from the metal in it (ADR 0323).
    /// The block in the cutter's input when it can be cut, with its painting and colour.
    fn cutter_block(&self) -> Option<(&'static engine::blocks::Def, [Option<engine::textures::Pixels>; 2], [u8; 3])> {
        let d = self.inv.get(CRAFT_AT).copied().flatten().and_then(|s| BLOCKS.get(s.item)).filter(|d| engine::cut::cuttable(d))?;
        Some((d, crate::gpu::painting(d), d.colour.map(|v| (v * 255.0) as u8)))
    }

    /// The cutter's presets then this player's designs, as the list shows them.
    pub(crate) fn cutter_rows(&self) -> Vec<(String, engine::cut::Shape)> {
        engine::cut::PRESETS.iter().filter_map(|n| Some((n.to_string(), engine::cut::Shape::preset(n)?))).chain(self.designs.iter().cloned()).collect()
    }

    /// What a click in the cutter's view would take: the cube under the pointer, with shift held its layer.
    fn cutter_hover(&self, l: &Layout) -> Option<crate::cutter::Hover> {
        let c = self.cutter.as_ref()?;
        let (x, y) = self.inv_pointer(l);
        let v = l.cut_view;
        if !inside(v, (x, y)) || c.drag.is_some_and(crate::cutter::moved) {
            return None;
        }
        crate::cutter::hit(&c.ed.shape, (c.yaw, c.pitch), (x - v[0]) / v[2] * 2.0 - 1.0, 1.0 - (y - v[1]) / v[3] * 2.0).map(|h| crate::cutter::reach(h.0, h.1, self.shift))
    }

    /// The cutter's window (ADR 0420): the block put in, the presets and designs each with its picture, the shape
    /// seen large (dragged to look round it, a cube clicked away), its buttons (the shape's turns and flips in their
    /// own colour, apart from the view's drag) and the design's name.
    fn cutter_draw(&self, p: &mut hud::Paint, l: &Layout, pointer: (f32, f32)) {
        let Some(c) = &self.cutter else { return };
        let (small, dim) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9]);
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], small);
        head(p, l.craft[0], l.craft[1], "Block");
        let block = self.cutter_block();
        let (paint, rgb) = block.map_or(([None; 2], [150, 150, 150]), |b| (b.1, b.2));
        let input = self.inv.get(CRAFT_AT).copied().flatten();
        let say = match (input, block) {
            (None, _) => "Put a block in".to_string(),
            (Some(_), None) => "Not a block to cut".to_string(),
            (Some(_), Some((d, ..))) => cap(&d.name),
        };
        for (k, s) in wrap(&say, cutter_words(l)).iter().take(3).enumerate() {
            p.text_px(l.craft[0] + SIZE + 8.0, l.craft[1] + 2.0 + k as f32 * TEXT_LH, s, dim, small);
        }
        // the presets and designs, the one shown lit
        let rows = self.cutter_rows();
        let ink = [1.0, 0.72, 0.36, 1.0];
        for (k, b) in l.cut_rows.iter().enumerate() {
            let Some((name, shape)) = rows.get(c.scroll + k) else { break };
            let on = *shape == c.ed.shape;
            let lit = inside(*b, pointer);
            p.rect(b[0], b[1], b[2], b[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] }, 0);
            edge(p, *b, if on || lit { CYAN } else { [1.0, 1.0, 1.0, 0.14] });
            let s = c.picture(shape, 32, (35.0, 30.0), paint, rgb, None);
            s.draw(&mut |x, y, w, h, col| p.rect(x, y, w, h, col, 0), b[0] + 2.0, b[1] + 2.0, b[3] - 4.0);
            let cols = ((b[2] - b[3] - 6.0) / (hud::ADV * small)) as usize;
            let mine = c.scroll + k >= engine::cut::PRESETS.len();
            p.text_px(b[0] + b[3] + 2.0, b[1] + (b[3] - 8.0 * small) / 2.0, &cap(name).chars().take(cols).collect::<String>(), if mine { [1.0; 4] } else { dim }, small);
        }
        if rows.len() > CUT_ROWS {
            let last = l.cut_rows[CUT_ROWS - 1];
            p.text_px(last[0], last[1] + last[3] + 4.0, &format!("{}-{} of {}", c.scroll + 1, (c.scroll + CUT_ROWS).min(rows.len()), rows.len()), dim, small);
        }
        // the shape, large
        let v = l.cut_view;
        p.rect(v[0], v[1], v[2], v[3], [0.02, 0.035, 0.06, 1.0], 0);
        edge(p, v, [CYAN[0], CYAN[1], CYAN[2], if inside(v, pointer) { 0.5 } else { 0.18 }]);
        let s = c.picture(&c.ed.shape, (v[2] / 2.0) as u16, (c.yaw, c.pitch), paint, rgb, self.cutter_hover(l));
        s.draw(&mut |x, y, w, h, col| p.rect(x, y, w, h, col, 0), v[0], v[1], v[2]);
        // (over the view and its buttons: on the shape itself they could not be read)
        let right = l.cut_btns.first().map_or(v[0] + v[2], |b| b[0] + b[2]);
        p.text_px(right - CUT_HINT.len() as f32 * hud::ADV * small, v[1] - 18.0, CUT_HINT, dim, small);
        let g = crate::cutter::GRAIN.pow(3) as u32;
        let n = format!("{} / {}", c.ed.shape.count().div_ceil(g), 4096 / g);
        p.text_px(v[0] + v[2] - 6.0 - n.len() as f32 * hud::ADV * small, v[1] + v[3] - 6.0 - 8.0 * small, &n, dim, small);
        // the buttons: the history, the shape's turns and flips (in the shape's colour), Save, Craft
        for (k, (b, name)) in l.cut_btns.iter().zip(crate::cutter::BUTTONS).enumerate() {
            let able = match k {
                8 => !c.name.trim().is_empty(),
                9 => block.is_some() && c.ed.shape.count() > 0,
                _ => true,
            };
            let col = if !able { [1.0, 1.0, 1.0, 0.3] } else if (2..8).contains(&k) { ink } else { [1.0; 4] };
            button(p, *b, name, false, col, pointer);
        }
        // the name field: what is typed, a caret while it takes the keys
        let f = l.cut_name;
        let typing = self.search_on && c.naming;
        p.rect(f[0], f[1], f[2], f[3], [0.05, 0.08, 0.12, 1.0], 0);
        edge(p, f, if typing { CYAN } else { [1.0, 1.0, 1.0, 0.14] });
        let ty = f[1] + (f[3] - 8.0 * small) / 2.0;
        if c.name.is_empty() && !typing {
            p.text_px(f[0] + 6.0, ty, "Name, then Save", dim, small);
        } else {
            p.text_px(f[0] + 6.0, ty, &c.name, [1.0; 4], small);
            if typing {
                p.rect(f[0] + 6.0 + c.name.chars().count() as f32 * hud::ADV * small, ty - 2.0, 2.0, 8.0 * small + 4.0, CYAN, 0);
            }
        }
    }

    /// A click on the cutter's own parts (ADR 0420); false when it is not on them. The view begins a drag (a drag
    /// looks round, a press let go where it was cuts the cube there: `cutter_release`); a row loads its shape (a
    /// right click forgets a design); a button does its step; the name field takes the keys.
    fn cutter_click(&mut self, l: &Layout, p: (f32, f32), right: bool) -> bool {
        let rows = self.cutter_rows();
        let Some(c) = self.cutter.as_mut() else { return false };
        if inside(l.cut_view, p) {
            c.drag = Some((p, p));
            return true;
        }
        if inside(l.cut_name, p) {
            c.naming = true;
            self.search_on = true;
            return true;
        }
        if let Some(k) = l.cut_rows.iter().position(|b| inside(*b, p)) {
            let Some((name, shape)) = rows.get(c.scroll + k).cloned() else { return true };
            let mine = c.scroll + k >= engine::cut::PRESETS.len();
            if right && mine {
                self.link.send(ToServer::Design { name, shape: None });
            } else if !right {
                c.ed.load(shape);
                if mine {
                    c.name = name;
                }
            }
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return true;
        }
        let Some(k) = l.cut_btns.iter().position(|b| inside(*b, p)) else { return false };
        match k {
            0 => drop(c.ed.undo()),
            1 => drop(c.ed.redo()),
            2..=4 => c.ed.rotate(k - 2),
            5..=7 => c.ed.flip(k - 5),
            8 if !c.name.trim().is_empty() => {
                let name = c.name.trim().to_string();
                self.link.send(ToServer::Design { name, shape: Some(c.ed.shape) });
            }
            9 if c.ed.shape.count() > 0 => {
                let shape = c.ed.shape;
                self.window_moved = true;
                self.link.send(ToServer::Cut { shape });
            }
            _ => return true,
        }
        self.audio.play("ui.tick", None, 1.0, 1.0, false);
        true
    }

    /// The press in the cutter's view let go: a drag is over; a press that did not move cuts the cube under it.
    pub(crate) fn cutter_release(&mut self) -> bool {
        let Some(d) = self.cutter.as_mut().and_then(|c| c.drag.take()) else { return false };
        if !crate::cutter::moved(d) {
            let l = self.inv_layout();
            if let Some((lo, hi)) = self.cutter_hover(&l) {
                self.cutter.as_mut().unwrap().ed.delete(lo, hi);
                self.audio.play("ui.tick", None, 1.0, 1.1, false);
            }
        }
        true
    }

    fn furnace_draw(&self, p: &mut hud::Paint, l: &Layout) {
        use engine::furnace::{CRUCIBLE, FUEL, IN, IN2, MOULD};
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], hud::SMALL);
        let (small, dim, faint) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9], [0.55, 0.62, 0.7, 0.6]);
        let (Some((_, f)), Some(def)) = (self.furnace.as_ref(), self.furnace_def()) else { return };
        let spot = |k: usize| l.spots.iter().find(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k).map(|s| s.2);
        // (a steel boiler shows no input: its lines start at the window's top)
        let (i, u) = (spot(IN).unwrap_or([l.craft[0], l.craft[1] - SIZE - 8.0, SIZE, SIZE]), spot(FUEL).unwrap_or_default());
        // the slots a crucible opens (ADR 0324): the arrow starts after the second input when it shows
        let j = spot(engine::furnace::IN3).or(spot(IN2)).unwrap_or(i);
        if spot(IN).is_some() {
            head(p, i[0], i[1], if def.assembles { "In" } else { in_head(spot(IN2).is_some(), spot(engine::furnace::IN3).is_some(), spot(MOULD).is_some()) });
        }
        if let Some(m) = spot(MOULD) {
            head(p, m[0], m[1], "Mould");
        }
        if let Some(c) = spot(CRUCIBLE) {
            head(p, c[0], c[1], "Crucible");
        }
        if spot(engine::furnace::OUT).is_some() {
            head(p, l.out[0], l.out[1], "Out");
        }
        let want = f.wants(def, &RECIPES);
        let at = self.furnace.as_ref().map(|f| f.0);
        let refused = self.refused.as_ref().filter(|r| Some(r.0) == at && r.2.elapsed().as_secs_f32() < REFUSED_S).map(|r| (r.1.clone(), [1.0, 0.55, 0.45, 1.0]));
        // a shaft's machine (the crusher, the sawmill) or one heated by wire: no fuel, its shaft turning or its power on or not
        if def.driven || def.powered {
            // (a solar furnace works while it is hot enough for what is in it)
            let sun = def.suns > 0.0;
            let place = def.stands.zip(self.furnace.as_ref()).map(|(p, (b, _))| (p, p.drive(&self.world, *b)));
            let turns = if sun { want.map_or(f.heat > 100.0, |w| f.heat >= w.heat) } else if let Some((engine::recipes::Stands::Geyser, d)) = place { d.is_some_and(|d| d > 0.0) } else { self.furnace.as_ref().is_some_and(|(b, _)| self.world.turning.contains_key(b)) };
            let (ax, ay, aw) = (j[0] + SIZE + 12.0, i[1] + SIZE / 2.0, l.out[0] - 22.0 - (j[0] + SIZE + 12.0));
            p.rect(ax, ay - 2.0, aw, 4.0, [1.0, 1.0, 1.0, 0.1], 0);
            let done = want.map_or(0.0, |w| (f.work / w.secs).clamp(0.0, 1.0));
            p.rect(ax, ay - 2.0, aw * done, 4.0, [0.85, 0.75, 0.5, 0.95], 0);
            let (doing, c) = match (want, turns) {
                (Some(_), _) if matches!(place, Some((_, None))) => (match def.stands {
                    Some(engine::recipes::Stands::Methane) => "Needs a methane lake beside it",
                    _ => "Must stand on a geyser's mouth",
                }.to_string(), [1.0, 0.55, 0.45, 1.0]),
                (Some(_), false) if matches!(place, Some((engine::recipes::Stands::Geyser, _))) => ("Waits for the next jet".to_string(), [1.0, 0.7, 0.35, 1.0]),
                (Some(w), false) if sun => (format!("{:.0} °C, needs {:.0} °C", f.heat, w.heat), [1.0, 0.7, 0.35, 1.0]),
                // (heated by wire: its heat first)
                (Some(w), true) if def.powered && f.heat < w.heat => (format!("Heating to {:.0} °C", w.heat), [1.0, 0.7, 0.35, 1.0]),
                // (at its full power: how much of it a machine gets is not told to a window; one that waits on a geyser or a vent says no number)
                (Some(_), true) if place.is_some() => ("Working".to_string(), [0.55, 0.9, 0.5, 1.0]),
                (Some(w), true) => (format!("Up to {} a minute", crate::factory::count(w.a_minute(def.speed) * w.out.1 as f32)), [0.55, 0.9, 0.5, 1.0]),
                (Some(_), false) => (match (by_wire(def), engine::shaft::SHAFTS.of(def.block).is_some()) {
                    // (as its panel has it: a shaft is there, and this is what keeps it still)
                    (_, true) if told_why(&self.world, self.furnace.as_ref().unwrap().0) == Some(engine::factory::Why::NoSteam) => "Its boiler has no steam",
                    (_, true) if told_why(&self.world, self.furnace.as_ref().unwrap().0) == Some(engine::factory::Why::Heavy) => "Too much on its shaft",
                    (true, true) => "Needs a shaft or wired power",
                    (true, false) => "Needs power by wire",
                    _ => "Needs a turning shaft",
                }.to_string(), [1.0, 0.55, 0.45, 1.0]),
                (None, _) if def.assembles && f.choice.is_none() => ("No recipe chosen".to_string(), [1.0, 0.7, 0.35, 1.0]),
                (None, _) if def.assembles && !f.lacks(def, &RECIPES).is_empty() => ("Waits for its parts".to_string(), [1.0, 0.7, 0.35, 1.0]),
                (None, _) => match stuck_text(&f.stuck(def, &RECIPES)) {
                    Some(t) => (t, [1.0, 0.55, 0.45, 1.0]),
                    None => ("Nothing to work on".to_string(), dim),
                },
            };
            if def.assembles {
                // (under the second row of inputs; how its recipe is chosen, or which it makes)
                let y = i[1] + 2.0 * SIZE + GAP + 8.0;
                p.text_px(i[0], y, &doing, c, small);
                let cols = (l.craft[2] / (hud::ADV * small)) as usize;
                let line = f.choice.as_ref().map_or("Click an item in the list, then + on its recipe".to_string(), |n| format!("Makes {n}"));
                for (k, t) in wrap(&line, cols).iter().take(3).enumerate() {
                    p.text_px(i[0], y + 22.0 + k as f32 * TEXT_LH, t, dim, small);
                }
                return;
            }
            let (doing, c) = refused.unwrap_or((doing, c));
            p.text_px(i[0], i[1] + SIZE + 8.0, &doing, c, small);
            // (what it runs on, before anything is in it and while it stands: with work in it the line above asks for it)
            if want.is_none() && !turns && stuck_text(&f.stuck(def, &RECIPES)).is_none() {
                p.text_px(i[0], i[1] + SIZE + 30.0, runs_on(def), faint, small);
            }
            return;
        }
        head(p, u[0], u[1], "Fuel");
        // the arrow from the second input to what comes out, filling with the work's seconds
        let (ax, ay, aw) = (j[0] + SIZE + 12.0, i[1] + SIZE / 2.0, (l.out[0] - 22.0 - (j[0] + SIZE + 12.0)) * spot(IN).is_some() as u8 as f32);
        p.rect(ax, ay - 2.0, aw, 4.0, [1.0, 1.0, 1.0, 0.1], 0);
        // a boiler's work is its water, the share of a full bucket left
        let boiler = engine::shaft::SHAFTS.of(def.block).is_some_and(|p| matches!(p.kind, engine::shaft::Kind::Engine { .. }));
        // (a steel boiler's is what its inlets hold, ADR 0430: none with no intake)
        let at = self.furnace.as_ref().unwrap().0;
        let steel = engine::boiler::formed(def.block).then(|| crate::play::boiler_water(&self.world, at));
        // (a bucket `/give` made holds no units: its work's time)
        let water = match steel {
            Some(w) => w.map_or(0.0, |n| n as f32 / 100.0),
            None => f.slots[IN].or(f.slots[IN2]).map_or(0.0, |s| if s.payload > 0 { s.payload as f32 / engine::liquid::U as f32 } else { want.map_or(0.0, |w| 1.0 - f.work / w.secs) }),
        };
        let done = if steel.is_some() { 1.0 - water } else { want.map_or(0.0, |w| if boiler { 1.0 - water } else { f.work / w.secs }.clamp(0.0, 1.0)) };
        p.rect(ax, ay - 2.0, aw * done, 4.0, [1.0, 0.6, 0.25, 0.95], 0);
        for k in 0..5 * spot(IN).is_some() as u8 {
            let k = k as f32;
            p.rect(ax + aw + k * 1.6, ay - 6.0 + k * 1.2, 1.6, 12.0 - k * 2.4, if done >= 1.0 { [1.0, 0.6, 0.25, 0.95] } else { [CYAN[0], CYAN[1], CYAN[2], 0.6] }, 0);
        }
        let blown = def.blast.is_none_or(|(by, _)| {
            let at = self.furnace.as_ref().unwrap().0;
            [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y].into_iter().map(|d| Block { pos: at.pos + d, ..at }).any(|n| self.world.block(n) == by && self.world.turning.contains_key(&n))
        });
        // what its fire burns at by itself, the next fuel's when it is out
        let flame = if f.burning() { Some(f.flame) } else { f.slots[FUEL].and_then(|s| RECIPES.fuel(s.item)).map(|x| x.heat) };
        let stuck = stuck_text(&f.stuck(def, &RECIPES)).filter(|_| want.is_none() && !def.generates && !boiler);
        // cold and out, with something to burn for: an open fire's warmth, or a work (`Furnace::kindle`)
        let burns = !def.generates && (want.is_some() || def.open && stuck.is_none());
        let unlit = burns && !f.lit();
        let doing = match want {
            _ if steel == Some(None) => "No intake: no water".into(),
            _ if steel.is_some() => format!("Water {} %", steel.flatten().unwrap_or(0)),
            Some(w) if boiler && f.heat >= w.heat => format!("Steam up, water for {:.0} s", water * w.secs),
            None if boiler && f.slots[engine::furnace::OUT].is_some() => "Take the empty bucket out".into(),
            None if boiler => "Put in a water bucket".into(),
            Some(w) if f.heat >= w.heat => format!("{} a minute", crate::factory::count(w.a_minute(def.speed) * w.out.1 as f32)),
            Some(w) if flame.is_some_and(|h| w.heat > h + def.blast.map_or(0.0, |b| b.1)) => hotter_fuel(def, w.heat),
            // hotter than its fuel burns by itself: a blast furnace with no bellows turning beside it (ADR 0399)
            Some(w) if flame.is_some_and(|h| w.heat > h) && !blown => "Needs turning bellows".into(),
            _ if burns && !f.burning() && f.slots[FUEL].is_none() => "Put in fuel".into(),
            _ if unlit => light_with(&|n| ITEMS.named(n).is_some_and(|i| self.held_count(i) > 0) || f.slots[FUEL].is_some_and(|s| ITEMS.name(s.item) == n)).into(),
            Some(w) => format!("Heating to {:.0} °C", w.heat),
            // a metal with no crucible in a fire that takes one (ADR 0324)
            None if def.crucible.is_some() && f.stuck(def, &RECIPES) == engine::furnace::Stuck::Crucible => "Put in a crucible".into(),
            None if def.generates && !f.burning() && f.slots[engine::furnace::OUT].is_some_and(|s| s.n >= ITEMS.stack(s.item)) => "Out is full: empty it".into(),
            None if def.generates && f.burning() => format!("Hot enough for {:.0} % of its power", f.gives(def) * 100.0),
            None if def.generates && f.slots[FUEL].is_some() => "Starts when power is needed".into(),
            None if def.generates => "Put in fuel".into(),
            None => stuck.clone().unwrap_or("Nothing to work on".into()),
        };
        // under the in and mould slots: beside the arrow it ran over the out slot and the window's edge
        // working: green; too cold for the work: red
        let doing_c = match want {
            _ if steel.is_some() => if water > 0.0 { [0.55, 0.9, 0.5, 1.0] } else { [1.0, 0.55, 0.45, 1.0] },
            Some(w) if f.heat >= w.heat => [0.55, 0.9, 0.5, 1.0],
            Some(w) if f.burning() && flame.is_some_and(|h| w.heat <= h + def.blast.map_or(0.0, |b| b.1)) && (blown || flame.is_some_and(|h| w.heat <= h)) => [1.0, 0.7, 0.35, 1.0],
            Some(_) => [1.0, 0.55, 0.45, 1.0],
            None if stuck.is_some() => [1.0, 0.55, 0.45, 1.0],
            None => dim,
        };
        let (doing, doing_c) = refused.unwrap_or((doing, doing_c));
        p.text_px(i[0], i[1] + SIZE + 8.0, &doing, doing_c, small);
        // the fire beside the fuel: its seconds left, or out
        // (short: the mould slot stands at the row's end)
        let fire = if f.burning() { format!("Fire {:.0} s", f.burn.ceil()) } else { "Fire out".into() };
        // the fire's seconds orange, the last five red; out red when there is work waiting, else faint
        let fire_c = match (f.burning(), f.burn < 5.0, want.is_some()) {
            (true, false, _) => [1.0, 0.7, 0.35, 1.0],
            (true, true, _) | (false, _, true) => [1.0, 0.45, 0.38, 1.0],
            (false, _, false) => faint,
        };
        // (cold, with nothing to do: its empty slots say so)
        if f.burning() || f.lit() || want.is_some() {
            p.text_px(u[0] + SIZE + 14.0, u[1] + 6.0, &fire, fire_c, small);
            p.text_px(u[0] + SIZE + 14.0, u[1] + 26.0, &format!("{:.0} °C", f.heat), if f.lit() { glow_colour(f.heat) } else { faint }, small);
        }
        // the heat's bar, marked at what the work needs
        let h = l.heat;
        // a steel boiler: which of its fire, its water and its demand holds it back, under its heat (ADR 0430)
        if steel.is_some() {
            let holds = crate::play::boiler_holds(&self.world, at, false);
            // (steam that turbines take is no fault)
            let c = if holds == "At full power" { [0.55, 0.9, 0.5, 1.0] } else if holds.starts_with("Shaft gets") { faint } else { [1.0, 0.7, 0.35, 1.0] };
            p.text_px(h[0], h[1] + h[3] + 6.0, &holds, c, small);
        }
        p.rect(h[0], h[1], h[2], h[3], [1.0, 1.0, 1.0, 0.08], 0);
        let share = |c: f32| ((c - engine::furnace::AIR_C) / (f.top(def) - engine::furnace::AIR_C)).clamp(0.0, 1.0);
        p.rect(h[0], h[1], h[2] * share(f.heat), h[3], [1.0, 0.45 + 0.25 * share(f.heat), 0.2, 0.95], 0);
        if let Some(w) = want {
            let x = h[0] + h[2] * share(w.heat);
            p.rect(x - 1.0, h[1] - 4.0, 2.0, h[3] + 8.0, [1.0; 4], 0);
            p.text_px((x - 50.0).max(h[0]), h[1] - 16.0, &format!("{:.0} °C", w.heat), glow_colour(w.heat), small);
        }
        // what the mould casts (ADR 0323): the row of the metal in an input slot, else the mould's first
        if let Some(m) = f.slots[MOULD] {
            let rows = || RECIPES.casts(f.top(def)).filter(|w| w.mould == Some(m.item));
            let metal = rows().find(|w| [IN, IN2].iter().any(|&k| f.slots[k].is_some_and(|s| s.item == w.input.0)));
            if let Some(c) = metal.or_else(|| rows().next()) {
                let line = format!("Casts {}: {} {}", ITEMS.name(c.out.0), c.input.1, ITEMS.name(c.input.0));
                p.text_px(h[0], h[1] + h[3] + 12.0, &line, if metal.is_some() { dim } else { faint }, small);
            }
        }
    }

    /// The player drone on the ape's inset.
    fn drone_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64)) {
        let a = l.ape;
        p.rect(a[0], a[1], a[2], a[3], [0.0, 0.01, 0.03, 0.55], 0);
        edge(p, a, [1.0, 1.0, 1.0, 0.1]);
        let size = a[2] - 24.0;
        let (x, y) = (a[0] + 12.0, a[1] + (a[3] - size) / 2.0);
        match (self.models.picture(engine::avatar::MODEL, 1), ITEMS.named(engine::avatar::PAD)) {
            (Some(fig), _) => fig.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x, y, size),
            (None, Some(i)) => self.look_of(p, Stack::new(i, 1), x, y, size, season),
            _ => {}
        }
    }

    /// Survival's ape on its dark inset (ADR 0113): its picture standing and facing out, a worn pack's colour
    /// standing out behind its shoulders, the item in hand at its right hand.
    fn ape_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64)) {
        let a = l.ape;
        p.rect(a[0], a[1], a[2], a[3], [0.0, 0.01, 0.03, 0.55], 0);
        edge(p, a, [1.0, 1.0, 1.0, 0.1]);
        // a floor under the feet: a soft shadow
        let (cx, floor) = (a[0] + a[2] / 2.0, a[1] + a[3] - 14.0);
        for (w, al) in [(110.0, 0.18), (80.0, 0.22), (52.0, 0.28)] {
            p.rect(cx - w / 2.0, floor - 3.0, w, 6.0, [0.0, 0.0, 0.0, al], 0);
        }
        let Some(fig) = self.models.picture(&self.models.look, 1).or_else(|| self.models.picture(crate::models::FIGURE, 1)) else { return };
        let size = crate::models::FIGURE_PX as f32;
        let (x, y) = (cx - size / 2.0, floor - size + 4.0);
        // the pack is a block of its look's colour behind the shoulders, placed by the ape's proportions; its straps are the look's own
        let pack = self.inv.get(items::WORN).copied().flatten().and_then(|s| Some((BLOCKS.get(ITEMS.look(s.item))?, ITEMS.get(s.item)?.pack))).filter(|p| p.1 > 0);
        let pack = pack.map(|(d, n)| (crate::gpu::shown(d, season).0, n as f32 / COLS as f32));
        if let Some((c, rows)) = pack {
            // the pack behind it, larger the more rows it opens, standing out over and beside the shoulders
            // wider than the shoulders (the body is half the picture wide) and over them, so it shows from the front
            let (pw, top) = (size * (0.6 + 0.04 * rows), y + size * (0.25 - 0.02 * rows));
            p.rect(cx - pw / 2.0, top, pw, size * 0.34, [c[0] * 0.75, c[1] * 0.75, c[2] * 0.75, 1.0], 0);
            p.rect(cx - pw / 2.0, top, pw, 4.0, [c[0], c[1], c[2], 1.0], 0);
        }
        fig.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x, y, size);
        if let Some(s) = self.inv.get(self.slot).copied().flatten() {
            self.icon(p, Stack { n: 1, ..s }, x + size * 0.12, y + size * 0.55, 34.0, season, false);
        }
    }

    /// A stack's look in a square of `size` at (x, y): its model's picture when it has one by its name (ADR
    /// 0113), else the cube of its block (an item: of the block it looks like, with a mark of the accent in its
    /// corner); its count over one when `count`, or a tool's wear.
    fn icon(&self, p: &mut hud::Paint, s: Stack, x: f32, y: f32, size: f32, season: (f64, f64), count: bool) {
        self.look_of(p, s, x, y, size, season);
        if let Some(left) = crate::play::wear(s).or_else(|| crate::play::charge(s)).filter(|_| count) {
            hud::wear_bar(p, x + 2.0, y + size, size - 4.0, left);
        } else if count && s.n > 1 {
            let t = s.n.to_string();
            let px = hud::SMALL;
            p.text_px(x + size + 2.0 - t.len() as f32 * hud::ADV * px, y + size + 4.0 - 8.0 * px, &t, [1.0; 4], px);
        }
    }

    /// Stack `s`'s look in a square of `size` at (x, y), for the inventory and the hotbar alike (`look`). Its rects are
    /// kept (`hud::Looks`) by all they are made from: the item, a bucket's fill, its block's colours this season, the
    /// textures and models, the sizes. A seasonal colour is made again only when it moves by 1/4096 (a sixteenth of a
    /// step of the screen's 8 bits).
    pub(crate) fn look_of(&self, p: &mut hud::Paint, s: Stack, x: f32, y: f32, size: f32, season: (f64, f64)) {
        let item = s.item;
        let (colour, side, pattern) = BLOCKS.get(ITEMS.look(item)).map_or(([0.0; 3], [0.0; 3], 0), |d| crate::gpu::shown(d, season));
        let two = |a: f32, b: f32| a.to_bits() as u64 | (b.to_bits() as u64) << 32;
        let step = |a: f32, b: f32| two((a * 4096.0).round(), (b * 4096.0).round());
        let key = [
            // (a piece's picture comes when its model is built: drawn again then)
            item as u64 | (pattern as u64) << 16 | crate::models::fill_band(s) << 24 | ITEMS.held_fluid(s).map_or(0, |h| h.0 as u64 + 1) << 32 | ((engine::cut::is(item) && self.models.picture(&crate::models::stack_name(s), 0).is_some()) as u64) << 63,
            step(colour[0], colour[1]),
            step(colour[2], side[0]),
            step(side[1], side[2]),
            crate::gpu::PAINT_GEN.load(Ordering::Relaxed),
            self.models.gen,
            two(size, p.w),
            p.h.to_bits() as u64,
        ];
        self.looks.borrow_mut().draw(key, p, x, y, |q| self.look_at(q, s, 0.0, 0.0, size, season));
        // a torch in a slot still burns (2026-12-01): a flickering flame over its head
        if BLOCKS.get(ITEMS.look(item)).is_some_and(flame_in_slot) {
            let t = self.start.elapsed().as_secs_f32() + item as f32;
            let f = |k: f32| 0.75 + 0.25 * (t * (9.0 + k) + k * 2.1).sin() * (t * (5.3 + k)).cos();
            // (rising from the head's tip, about a fifth down the picture)
            let (cx, base, u) = (x + size * 0.5, y + size * 0.2, size / 16.0);
            p.rect(cx - 1.5 * u, base - f(0.0) * 3.0 * u, 3.0 * u, f(0.0) * 3.0 * u, [1.0, 0.45, 0.08, 0.9], 0);
            p.rect(cx - 0.5 * u - (f(1.0) - 0.75) * u, base - f(1.0) * 2.0 * u, u, f(1.0) * 2.0 * u, [1.0, 0.85, 0.35, 0.95], 0);
        }
    }

    /// `look_of`, drawn: the reference its kept rects are made from.
    fn look_at(&self, p: &mut hud::Paint, s: Stack, x: f32, y: f32, size: f32, season: (f64, f64)) {
        let item = s.item;
        let block = (item < items::ITEM_BASE).then(|| BLOCKS.get(item)).flatten();
        match look(item, block, &|n| self.models.picture(n, 0).is_some()) {
            Look::Model(name) => {
                // 1 px in from the square's edge: a picture is fitted to its own edges (flint fills it); a bucket's at
                // its fill; its water tinted by the fluid it holds (`data/fluids.toml`).
                let tint = ITEMS.held_fluid(s).map(|(k, ..)| {
                    let f = engine::fluids::FLUIDS.now();
                    let (c, w) = (f.get(k).colour, f.get(0).colour);
                    [0, 1, 2].map(|i| c[i] / w[i].max(0.01))
                });
                if let Some(pic) = self.models.picture(&crate::models::stack_name(s), 0).or_else(|| self.models.picture(name, 0)) {
                    pic.draw_tinted(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x + 1.0, y + 1.0, size - 2.0, tint);
                }
            }
            Look::Cube => {
                let Some(d) = BLOCKS.get(ITEMS.look(item)) else { return };
                let (colour, side, pattern) = crate::gpu::shown(d, season);
                let pt = crate::gpu::painting(d);
                // the whole square: the cube's texels are whole pixels, so at 0.8 of a 32 px slot it fell to 16 px
                let k = size;
                hud::cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), x + (size - k) / 2.0, y + (size - k) / 2.0, k, colour, side, pattern, 1.0, [pt[0].as_ref(), pt[1].as_ref()]);
                if item >= items::ITEM_BASE {
                    p.rect(x - 2.0, y - 2.0, 7.0, 7.0, CYAN, 0);
                }
            }
        }
    }
}

/// How a slot shows a block or item (ADR 0113): as it looks in the world.
#[derive(Debug, PartialEq)]
enum Look {
    /// The picture of the model of this name: an item's own (by its name), a block's `model`.
    Model(&'static str),
    /// The cube of its block, or of the block an item looks like; a cutout's (leaves) with its painting's holes.
    Cube,
}

/// The look of `item` (`block` its def when it is a block, `has` whether a model of a name has a picture).
fn look(item: u16, block: Option<&'static engine::blocks::Def>, has: &dyn Fn(&str) -> bool) -> Look {
    let name: &'static str = ITEMS.name(item);
    if has(name) {
        return Look::Model(name);
    }
    let Some(d) = block else { return Look::Cube };
    match d.model.as_deref().filter(|m| has(m)) {
        Some(m) => Look::Model(m),
        None => Look::Cube,
    }
}

#[test]
fn a_slot_shows_a_block_as_the_world_does() {
    let leaves = BLOCKS.get(ITEMS.named("broadleaf leaves").unwrap()).unwrap();
    let granite = BLOCKS.get(ITEMS.named("granite").unwrap()).unwrap();
    let none = |_: &str| false;
    // ADR 0114 second round: a cutout block is a cube in the world, so its cube (hud::cube leaves its holes open)
    assert_eq!(look(leaves.id, Some(leaves), &none), Look::Cube, "a cutout block: its cube, holes and all");
    assert_eq!(look(granite.id, Some(granite), &none), Look::Cube, "a solid block keeps its cube");
    let axe = ITEMS.named("flint axe").unwrap();
    assert_eq!(look(axe, None, &|n| n == "flint axe"), Look::Model("flint axe"));
    assert_eq!(look(axe, None, &none), Look::Cube, "no picture yet: the cube of its look");
}

/// A one pixel edge round a box. A key pressed on the inventory (ADR 0075), as the acts it plays: `text` what it types,
/// `focused` whether the item list's search takes keys (JEI's: only by a click on it; a click elsewhere, Enter or Esc
/// release it), `window` the recipe window open, `acts` the bound actions. Its own key or Esc closes the screen;
/// focused, keys type; else R, U and A act over the hovered item.
pub(crate) fn inv_key_acts(code: winit::keyboard::KeyCode, text: Option<&str>, focused: bool, window: bool, repeat: bool, acts: &[crate::settings::Act]) -> Vec<String> {
    use crate::settings::Act;
    use winit::keyboard::KeyCode as K;
    let typed = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control));
    let act = |s: &str| vec![s.to_string()];
    match code {
        K::Escape | K::Enter | K::NumpadEnter if focused => act("unfocus"),
        K::Escape => act("esc"),
        K::Backspace if focused => act("back"),
        K::Backspace if window => act("viewback"),
        K::Delete if !focused && !window && !repeat => act("bin"),
        // (held, a key only types on: its own key would shut the screen it just opened)
        _ if repeat && !(focused && typed.is_some()) => Vec::new(),
        // its key closes it, unless it types a letter into the focused search
        _ if acts.contains(&Act::Inventory) && !(focused && typed.is_some()) => act("inventory"),
        // the numbers and a report by the player's own keys, over the typed letters of a search
        _ if acts.contains(&Act::Overlay) && !(focused && typed.is_some()) => act("f3"),
        _ if acts.contains(&Act::Bug) && !(focused && typed.is_some()) => act("f9"),
        _ if focused => typed.map(|t| format!("type:{t}")).into_iter().collect(),
        _ => acts.iter().filter_map(|a| match a {
            Act::Recipes => Some("recipes".to_string()),
            Act::Uses => Some("uses".to_string()),
            Act::Favourite => Some("favourite".to_string()),
            Act::Pin => Some("pin".to_string()),
            Act::Find => Some("find".to_string()),
            Act::Sort => Some("sort".to_string()),
            Act::Lock => Some("lock".to_string()),
            Act::Drop => Some("drop".to_string()),
            // over an item: the journal's entry about it (ADR 0403)
            Act::Journal => Some("journal".to_string()),
            _ => HOTBAR_KEYS.iter().position(|k| k == a).map(|k| format!("swap:{k}")),
        }).collect(),
    }
}

#[test]
fn the_search_takes_the_keys_only_while_focused_and_r_u_a_act_otherwise() {
    use crate::settings::Act;
    use winit::keyboard::KeyCode as K;
    // creative's search tab or survival's list alike: unfocused, R, U and A act over the hovered item
    assert_eq!(inv_key_acts(K::KeyR, Some("r"), false, false, false, &[Act::Recipes]), ["recipes"]);
    assert_eq!(inv_key_acts(K::Delete, None, false, false, false, &[]), ["bin"]);
    assert!(inv_key_acts(K::Delete, None, true, false, false, &[]).is_empty() && inv_key_acts(K::Delete, None, false, false, true, &[]).is_empty(), "not while one types, nor held");
    assert_eq!(inv_key_acts(K::KeyU, Some("u"), false, true, false, &[Act::Uses]), ["uses"]);
    assert_eq!(inv_key_acts(K::KeyA, Some("a"), false, false, false, &[Act::Left, Act::Favourite]), ["favourite"]);
    assert_eq!(inv_key_acts(K::KeyS, Some("s"), false, false, false, &[Act::Back, Act::Sort]), ["sort"]);
    // a hotbar key over a slot swaps it with that hotbar slot (2026-11-30)
    assert_eq!(inv_key_acts(K::Digit3, Some("3"), false, false, false, &[Act::Slot3]), ["swap:2"]);
    assert_eq!(inv_key_acts(K::Digit3, Some("3"), true, false, false, &[Act::Slot3]), ["type:3"], "the search types it");
    assert!(inv_key_acts(K::KeyR, Some("r"), false, false, true, &[Act::Recipes]).is_empty(), "held: no repeat");
    // focused: they type
    // the numbers and a report by the keys they are bound to
    assert_eq!(inv_key_acts(K::F6, None, false, false, false, &[Act::Overlay]), ["f3"]);
    assert_eq!(inv_key_acts(K::KeyB, Some("b"), false, false, false, &[Act::Bug]), ["f9"]);
    assert_eq!(inv_key_acts(K::KeyB, Some("b"), true, false, false, &[Act::Bug]), ["type:b"], "the search types it");
    assert_eq!(inv_key_acts(K::F3, None, false, false, false, &[Act::Inventory]), ["inventory"], "F3 given to the inventory closes it");
    // its own key held closes nothing: the screen it just opened would flicker shut and open
    assert!(inv_key_acts(K::Tab, None, false, false, true, &[Act::Inventory]).is_empty(), "held: the screen stays");
    assert_eq!(inv_key_acts(K::KeyX, Some("x"), true, false, true, &[]), ["type:x"], "a letter held types on");
    assert_eq!(inv_key_acts(K::KeyR, Some("r"), true, false, false, &[Act::Recipes]), ["type:r"]);
    assert_eq!(inv_key_acts(K::Backspace, None, true, true, false, &[]), ["back"]);
    // Enter and Esc let the search go; Esc then closes the window, then the screen
    assert_eq!(inv_key_acts(K::Enter, None, true, false, false, &[]), ["unfocus"]);
    assert_eq!(inv_key_acts(K::Escape, None, true, true, false, &[]), ["unfocus"]);
    assert_eq!(inv_key_acts(K::Escape, None, false, true, false, &[]), ["esc"]);
    // Backspace unfocused is the window's Back
    assert_eq!(inv_key_acts(K::Backspace, None, false, true, false, &[]), ["viewback"]);
    // the inventory's key closes it, unless it types a letter into the focused search
    assert_eq!(inv_key_acts(K::Tab, None, false, false, false, &[Act::Inventory]), ["inventory"]);
    assert_eq!(inv_key_acts(K::KeyE, Some("e"), true, false, false, &[Act::Inventory]), ["type:e"]);
}

/// What a hovered item of a dock or the recipe window is, for its tooltip's hints.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum HintOf {
    /// A station on the window (a catalyst, a row's station).
    Station,
    /// Creative's list or favourites: a click lifts a stack.
    Creative,
    /// An item of the list of what the chests hold.
    Stored,
    /// An item with a recipe, or with none.
    Made,
    Unmade,
}

/// The tooltip's one line of what a click does. The keys that do the same and more stand behind the window's mouse (`item_keys`): up to five
/// lines of them at every item pointed at were clutter (the developer, 2026-12-26; asked for on 2026-11-28, when there was one green line).
pub(crate) fn click_hint(of: HintOf) -> &'static str {
    match of {
        HintOf::Station => "Click: all it makes",
        HintOf::Creative => "Click: a stack   Right: one",
        HintOf::Stored => "Click: where it is   Right: uses",
        HintOf::Made => "Click: recipe   Right: uses",
        HintOf::Unmade => "Click: where from   Right: uses",
    }
}

/// What each key does to the item under the pointer, for the hints behind the window's mouse; one without a key is left out.
pub(crate) fn item_keys(keys: [(Option<String>, &str); 6]) -> String {
    let said: Vec<String> = keys.into_iter().filter_map(|(k, does)| Some(format!("{}: {does}", k?))).collect();
    if said.is_empty() { String::new() } else { format!("At an item  {}", said.join("  ")) }
}

#[test]
fn a_tooltip_says_its_clicks_in_one_line_and_the_mouse_names_the_keys() {
    assert!(click_hint(HintOf::Made).contains("recipe") && click_hint(HintOf::Unmade).contains("where from") && click_hint(HintOf::Creative).contains("a stack"));
    for of in [HintOf::Station, HintOf::Creative, HintOf::Stored, HintOf::Made, HintOf::Unmade] {
        assert!(click_hint(of).starts_with("Click: ") && click_hint(of).len() <= 34, "{}", click_hint(of));
    }
    // a rebound key shows its own name; an unbound one drops out
    let k = |s: &str| Some(s.to_string());
    assert_eq!(item_keys([(k("K"), "recipe"), (None, "uses"), (k("A"), "favourite"), (None, ""), (None, ""), (None, "")]), "At an item  K: recipe  A: favourite");
    assert_eq!(item_keys([(None, ""), (None, ""), (None, ""), (None, ""), (None, ""), (None, "")]), "");
}

/// The empty favourites' line, with the key the player gave it.
fn keep_hint(key: Option<String>) -> String {
    key.map_or("Give the favourite key a key in the settings".into(), |k| format!("Point at an item and press {k} to keep it here"))
}

#[test]
fn the_empty_favourites_name_the_players_own_key() {
    assert_eq!(keep_hint(Some("F".into())), "Point at an item and press F to keep it here");
    assert_eq!(keep_hint(None), "Give the favourite key a key in the settings", "unbound");
}

/// What a click on an item of the recipe window does: its recipes (a right click its uses), or a station's whole
/// category (JEI's catalyst).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum On {
    Item,
    Station(Cat),
}

/// A small button of the window or a dock: its name, lit while `on` or under the pointer.
fn button(p: &mut hud::Paint, b: [f32; 4], s: &str, on: bool, ink: [f32; 4], pointer: (f32, f32)) {
    let lit = inside(b, pointer);
    p.rect(b[0], b[1], b[2], b[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] }, 0);
    edge(p, b, if on || lit { CYAN } else { [1.0, 1.0, 1.0, 0.14] });
    p.text_px(b[0] + (b[2] - s.chars().count() as f32 * hud::ADV * CARD_PX) / 2.0, b[1] + (b[3] - 8.0 * CARD_PX) / 2.0, s, ink, CARD_PX);
}

/// The pages' arrows with "k/n" between them.
fn pages(p: &mut hud::Paint, b: [[f32; 4]; 2], n: &str, pointer: (f32, f32)) {
    button(p, b[0], "<", false, [1.0; 4], pointer);
    button(p, b[1], ">", false, [1.0; 4], pointer);
    let mid = (b[0][0] + b[0][2] + b[1][0]) / 2.0;
    p.text_px(mid - n.len() as f32 * hud::ADV * CARD_PX / 2.0, b[0][1] + (b[0][3] - 8.0 * CARD_PX) / 2.0, n, [0.55, 0.62, 0.7, 0.9], CARD_PX);
}

/// The outline an empty worn slot shows (ADR 0479), by its slot: `items::WEAR`'s parts (cap, shirt, trousers, boots, chest plate,
/// leggings, helmet, armoured boots), or the pack.
fn worn_icon(slot: usize) -> Option<usize> {
    (0..items::WEAR.len()).find(|&k| items::wear_slot(k) == slot).or((slot == items::WORN).then_some(8))
}

/// Outline `k` of `worn_icon`, ten by ten cells of the UI's cyan, faint, in the middle of slot `b`.
fn pictogram(p: &mut hud::Paint, b: [f32; 4], k: usize) {
    glyph(p, b[0] + (b[2] - 10.0 * 3.0) / 2.0, b[1] + (b[3] - 8.0 * 3.0) / 2.0, k, [CYAN[0], CYAN[1], CYAN[2], 0.32], 3.0);
}

// the outlines past the worn slots' (`worn_icon`'s 0 to 8): the inventory's headings and readings drawn, not written (the
// developer, 2026-12-17: "everything in the inventory icons instead of text")
const HAND: usize = 9;
const WARM: usize = 10;
const SHIELD: usize = 11;
const HEART: usize = 12;
const FOOD: usize = 13;
const HOTBAR: usize = 14;
const GROUND: usize = 15;
const CRAFTING: usize = 16;
const MOUSE: usize = 17;
const PACK: usize = 8;
const BIN: usize = 18;
const SHIRT: usize = 1;
const PLATE: usize = 4;

/// Outline `k`, ten by nine cells of `cell` pixels, its top left at (x, y), in `c`.
fn glyph(p: &mut hud::Paint, x: f32, y: f32, k: usize, c: [f32; 4], cell: f32) {
    const ICONS: [[&str; 9]; 19] = [
        ["..........", "...####...", "..######..", "..######..", ".########.", "##########", "..........", "..........", ".........."],
        ["...#..#...", ".###..###.", "##########", "##.####.##", "#..####..#", "...####...", "...####...", "...####...", ".........."],
        ["..######..", "..######..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", "..##..##..", ".###..###.", ".........."],
        ["..##..##..", "..##..##..", "..##..##..", "..##..##..", ".###.###..", "####.####.", "####.####.", "..........", ".........."],
        [".##....##.", ".########.", "##########", "#.##..##.#", "#.######.#", "..######..", "..#.##.#..", "...####...", ".........."],
        [".########.", ".########.", ".###..###.", ".#.#..#.#.", ".###..###.", ".#.#..#.#.", ".###..###.", ".###..###.", ".........."],
        ["...####...", "..######..", ".########.", ".##.##.##.", ".#..##..#.", ".#..##..#.", ".#......#.", "..........", ".........."],
        ["..........", ".###..###.", ".#.#..#.#.", ".###..###.", ".#.#..#.#.", "####.####.", "####.####.", "#.##.#.##.", ".........."],
        ["...####...", "..#....#..", ".########.", ".#......#.", ".#.####.#.", ".#.#..#.#.", ".#.####.#.", ".########.", ".........."],
        ["..#.#.#...", "..#.#.#.#.", "..#.#.#.#.", "..#######.", "#.#######.", "##.######.", ".#######..", "..#####...", "..#####..."],
        ["....##....", "...#..#...", "...#..#...", "...#.##...", "...#.##...", "..##.###..", "..######..", "..######..", "...####..."],
        [".########.", ".#......#.", ".#.####.#.", ".#.####.#.", ".#.####.#.", "..#.##.#..", "..#.##.#..", "...#..#...", "....##...."],
        [".##...##..", "####.####.", "#########.", "#########.", ".#######..", "..#####...", "...###....", "....#.....", ".........."],
        ["......###.", ".....#####", ".....#####", "....######", "...#####..", "..###.....", ".##.......", "##........", "#........."],
        ["..........", "..........", "##########", "#..#..#..#", "#..#..#..#", "##########", "..........", "..........", ".........."],
        ["..........", "....##....", "...####...", "..##.###..", ".########.", "##########", "..........", "##########", ".........."],
        ["####.####.", "#..#.#..#.", "#..#.#..#.", "####.####.", "..........", "####.####.", "#..#.#..#.", "#..#.#..#.", "####.####."],
        ["..######..", ".#..#...#.", ".#..#...#.", ".########.", ".#......#.", ".#......#.", ".#......#.", "..######..", ".........."],
        ["...####...", "##########", "..........", ".########.", ".#.#..#.#.", ".#.#..#.#.", ".#.#..#.#.", ".#.#..#.#.", ".########."],
    ];
    for (j, row) in ICONS[k].iter().enumerate() {
        for (i, _) in row.chars().enumerate().filter(|(_, ch)| *ch == '#') {
            p.rect(x + i as f32 * cell, y + j as f32 * cell, cell, cell, c, 0);
        }
    }
}

/// A search field in `b` holding `q`; `on`: what is marked in it while it takes the keys.
pub(crate) fn search_field(p: &mut hud::Paint, b: [f32; 4], q: &str, on: Option<hud::Marks>) {
    p.rect(b[0], b[1], b[2], b[3], [0.01, 0.03, 0.06, 1.0], 0);
    edge(p, b, if on.is_some() { CYAN } else { [1.0, 1.0, 1.0, 0.16] });
    let (x, y) = (b[0] + 8.0, b[1] + ((b[3] - 8.0 * hud::PX) / 2.0).floor());
    if q.is_empty() && on.is_none() {
        return p.text_px(x, y, "Search...", [0.58, 0.66, 0.74, 1.0], hud::PX);
    }
    // (its end, where more is typed than fits)
    let (n, room) = (q.chars().count(), ((b[2] - 16.0) / (hud::ADV * hud::PX)) as usize);
    let from = (n + 1).saturating_sub(room);
    if let Some(m) = on {
        hud::field_marks(p, x, y, hud::PX, &(from..n).collect::<Vec<_>>(), from, usize::MAX, m);
    }
    p.text_px(x, y, &q.chars().skip(from).collect::<String>(), [1.0; 4], hud::PX);
}

pub(crate) fn edge(p: &mut hud::Paint, b: [f32; 4], c: [f32; 4]) {
    p.rect(b[0], b[1], b[2], 1.0, c, 0);
    p.rect(b[0], b[1] + b[3] - 1.0, b[2], 1.0, c, 0);
    p.rect(b[0], b[1] + 1.0, 1.0, b[3] - 2.0, c, 0);
    p.rect(b[0] + b[2] - 1.0, b[1] + 1.0, 1.0, b[3] - 2.0, c, 0);
}


/// The tooltip's second line for stack `s` in a slot of `h`, when there is something to say: a tool's uses left,
/// a battery's charge, a suit's air, steam gear's steam, what a bucket holds.
fn tip(h: Holder, s: Stack) -> Option<String> {
    // the item list's and the recipe window's (JEI's): a tool's uses when new (bugs/2026-11-30_20-19-30), else nothing
    if h == Holder::Ground {
        return items::tool(Some(s)).map(|t| format!("Lasts {} uses", t.uses));
    }
    if let (Some(t), Some(left)) = (items::tool(Some(s)), items::left(Some(s))) {
        return Some(format!("Uses left: {left} / {}", t.uses));
    }
    if let (Some(full), Some(left)) = (ITEMS.get(s.item).and_then(|d| d.battery), items::charge_left(s)) {
        return Some(format!("Charge: {:.0} / {:.0} kJ", left / 1000.0, full / 1000.0));
    }
    if let Some(x) = ITEMS.get(s.item).and_then(|d| d.suit) {
        let (air, charge) = items::suit_left(&x, s.payload);
        let runs = if x.drive.is_some() { "helium-3" } else { "battery" };
        return Some(format!("Air {:.0} %, {runs} {:.0} %", air / x.air_s * 100.0, charge / x.battery_j * 100.0));
    }
    if let Some(g) = ITEMS.get(s.item).and_then(|d| d.steam) {
        return Some(format!("Steam left: {:.0} of {:.0} s", g.left(s.payload) * g.seconds, g.seconds));
    }
    // a full bucket's fluid in millibuckets, a block 1000 (bugs/2026-11-30_18-39-32)
    if let Some((kind, units, heat)) = ITEMS.held_fluid(s) {
        let mb = (units * 1000 + engine::liquid::U / 2) / engine::liquid::U;
        // (what a bucket kind holds is named, and how hot: [draft])
        return Some(match ITEMS.get(s.item).is_some_and(|d| d.melts.is_some()) {
            true => format!("Holds {mb} / 1000 mB of {} at {heat:.0} °C", engine::fluids::FLUIDS.now().get(kind).name),
            false => format!("Holds {mb} / 1000 mB"),
        });
    }
    // (how many there are stands on the slot, what a pack opens in the item's own line)
    None
}

/// The green of what a tool does better than one's own.
const BETTER: [f32; 4] = [0.55, 0.9, 0.5, 1.0];

/// How fast a digging tool digs, beside a bare hand and beside the fastest of its kind among `others`; true: better than that.
fn tool_says<'a>(s: Stack, others: impl Iterator<Item = &'a Stack>) -> Vec<(bool, String)> {
    let digs = |s: Stack| items::tool(Some(s)).filter(|t| t.kind.as_deref().is_none_or(|k| ["pick", "axe", "shovel"].contains(&k)));
    let Some(t) = digs(s) else { return Vec::new() };
    let times = |x: f32| format!("{x:.1}").trim_end_matches(".0").to_string();
    let what = match t.kind.as_deref() {
        _ if t.metal => "Cuts metal",
        Some("axe") => "Cuts wood",
        Some("shovel") => "Digs earth",
        Some(_) => "Digs rock",
        None => "Digs",
    };
    let mut out = vec![(false, format!("{what} {}x as fast as a bare hand", times(t.speed)))];
    let mine = others.filter(|o| o.item != s.item).filter_map(|o| Some((o, digs(*o)?))).filter(|o| (&o.1.kind, o.1.metal) == (&t.kind, t.metal)).max_by(|a, b| a.1.speed.total_cmp(&b.1.speed));
    if let Some((o, m)) = mine {
        let name = ITEMS.name(o.item);
        let (up, down) = (times(t.speed / m.speed), times(m.speed / t.speed));
        if up != "1" && t.speed > m.speed {
            out.push((true, format!("{up}x as fast as your {name}")));
        } else if down != "1" && t.speed < m.speed {
            out.push((false, format!("Your {name} is {down}x as fast")));
        }
        if t.kind.as_deref() == Some("pick") && t.grade > m.grade {
            out.push((true, format!("Breaks harder rock than your {name}")));
        }
    }
    out
}

#[test]
fn a_digging_tool_says_its_speed_beside_ones_own() {
    let s = |n: &str| Stack::new(ITEMS.named(n).unwrap_or_else(|| panic!("{n}")), 1);
    let (flint, copper, axe) = (s("flint pick"), s("copper pick"), s("copper axe"));
    let says = |a: Stack, others: &[Stack]| tool_says(a, others.iter()).into_iter().map(|l| (l.0, l.1)).collect::<Vec<_>>();
    assert_eq!(says(copper, &[axe]), [(false, "Digs rock 4x as fast as a bare hand".to_string())], "another kind is not beside it");
    let better = says(copper, &[flint, axe]);
    assert_eq!(better.len(), 3, "{better:?}");
    assert!(better[1..].iter().all(|l| l.0 && l.1.ends_with("your flint pick")), "{better:?}");
    // (the grinder fits metal alone: no pick's better)
    assert_eq!((says(copper, &[s("angle grinder")]).len(), says(s("angle grinder"), &[copper]).len()), (1, 1));
    let worse = says(flint, &[copper]);
    assert!(worse.len() == 2 && !worse[1].0 && worse[1].1.starts_with("Your copper pick is "), "{worse:?}");
    assert_eq!(says(copper, &[copper]).len(), 1, "one like it says nothing");
    // what digs nothing faster says nothing; every tool's lines fit the narrowest tooltip's room
    assert!(says(s("stick"), &[]).is_empty() && says(s("granite"), &[]).is_empty());
    let all: Vec<Stack> = (0..ITEMS.defs.len() as u16).map(|i| Stack::new(i, 1)).collect();
    for a in &all {
        for l in tool_says(*a, all.iter()) {
            assert!(l.1.chars().count() <= 60, "{}", l.1);
        }
    }
}

/// A tool's wear as its tooltip's line shows it: green while most is left, gold under half, red under a fifth.
fn wear_colour(s: Stack) -> Option<[f32; 4]> {
    let (t, left) = (items::tool(Some(s))?, items::left(Some(s))?);
    let f = left as f32 / t.uses.max(1) as f32;
    Some(if f < 0.2 { [1.0, 0.45, 0.38, 1.0] } else if f < 0.5 { [1.0, 0.8, 0.35, 1.0] } else { [0.55, 0.9, 0.5, 1.0] })
}

/// A furnace's heat (degrees C) as a glow: dull red at 500 and under, orange at 900, yellow at 1200, white-hot from
/// 1500 (the colour hot metal shows).
pub(crate) fn glow_colour(c: f32) -> [f32; 4] {
    const STOPS: [(f32, [f32; 3]); 4] = [(500.0, [0.85, 0.32, 0.22]), (900.0, [1.0, 0.55, 0.22]), (1200.0, [1.0, 0.82, 0.35]), (1500.0, [1.0, 0.97, 0.88])];
    let k = STOPS.iter().position(|s| c < s.0).unwrap_or(STOPS.len());
    let rgb = if k == 0 || k == STOPS.len() {
        STOPS[k.min(STOPS.len() - 1)].1
    } else {
        let ((a, ca), (b, cb)) = (STOPS[k - 1], STOPS[k]);
        [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * (c - a) / (b - a))
    };
    [rgb[0], rgb[1], rgb[2], 1.0]
}

/// What a machine makes in a minute, from what, at its speed; the longest of them fits a small screen.
#[test]
fn a_recipe_says_what_a_minute_makes() {
    let w = &RECIPES.assembly["conveyor"][0];
    let n = |k: u16, speed: f32| crate::factory::count(k as f32 * 60.0 * speed / w.secs);
    let said = each_minute(w, 4.0);
    assert!(said.starts_with(&format!("One machine makes, each minute: {} conveyor\nfrom {} ", n(w.out.1, 4.0), n(w.input.1, 4.0))), "{said}");
    assert_ne!(said, each_minute(w, 1.0));
    for w in RECIPES.works.iter().chain(RECIPES.assembly.values().flatten()) {
        let lines: Vec<String> = each_minute(w, 1.0).split('\n').flat_map(|s| wrap(s, 60)).collect();
        assert!(lines.len() <= 7, "{lines:?}");
    }
}

/// ADR 0114 second round: a tooltip of `w` x `h` beside slot `b`, never over it nor over a heading (which stand
/// over a section's first row): right of the slot, its middle at the slot's, else left of it at the panel's right
/// edge; held inside `panel`.
#[test]
fn a_tooltip_stands_beside_its_slot_inside_the_panel() {
    let panel = [100.0, 50.0, 800.0, 500.0];
    let over = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    for b in [[120.0, 70.0, 52.0, 52.0], [500.0, 300.0, 52.0, 52.0], [828.0, 300.0, 52.0, 52.0], [828.0, 478.0, 52.0, 52.0], [120.0, 478.0, 52.0, 52.0]] {
        let (w, h) = (180.0, 44.0);
        let (x, y) = tip_place(b, w, h, panel);
        let t = [x, y, w, h];
        assert!(!over(t, b), "{t:?} covers its slot {b:?}");
        assert!(x >= panel[0] && x + w <= panel[0] + panel[2] && y >= panel[1] && y + h <= panel[1] + panel[3], "{t:?} outside {panel:?}");
        assert!(y >= b[1] - 4.0 && y + h <= b[1] + b[3] + 4.0, "in its slot's band, under any heading: {t:?} {b:?}");
    }
    // the review: a wide tip (a long second line) on the hotbar's middle and edge columns, at the layout test's
    // sizes, fits neither beside; it stands above (or below) its slot, inside the window, never over the slot
    for (lw, lh) in [(640.0 / 3.0, 120.0), (1280.0 / 1.5, 480.0), (1280.0, 720.0)] {
        for screen in [Screen::Creative, Screen::Inventory, Screen::Bench] {
            let l = layout(lw, lh, screen, (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
            let hot: Vec<[f32; 4]> = l.spots.iter().filter(|s| s.0 == Holder::Ape && (s.1 as usize) < items::HOTBAR).map(|s| s.2).collect();
            for b in [hot[0], hot[4], hot[8]] {
                let (w, h) = (300.0, 44.0);
                let (x, y) = tip_place(b, w, h, l.panel);
                let t = [x, y, w, h];
                let p = l.panel;
                assert!(!over(t, b), "{lw}x{lh}: {t:?} covers its slot {b:?}");
                assert!(x >= p[0] && x + w <= p[0] + p[2] && y >= p[1] && y + h <= p[1] + p[3], "{lw}x{lh}: {t:?} outside {p:?}");
            }
        }
    }
}

/// Where the tooltip of `w` x `h` for slot `b` stands (`a_tooltip_stands_beside_its_slot_inside_the_panel`): right
/// of the slot, its middle at the slot's, else left of it; too wide for either, above it (below when there is no
/// room above), its middle over the slot's; held inside `panel`.
fn tip_place(b: [f32; 4], w: f32, h: f32, panel: [f32; 4]) -> (f32, f32) {
    let (right, left) = (b[0] + b[2] + 6.0, b[0] - 6.0 - w);
    let y = (b[1] + (b[3] - h) / 2.0).clamp(panel[1] + 4.0, panel[1] + panel[3] - h - 4.0);
    if right + w <= panel[0] + panel[2] - 4.0 {
        return (right, y);
    }
    if left >= panel[0] + 4.0 {
        return (left, y);
    }
    let x = (b[0] + (b[2] - w) / 2.0).clamp(panel[0] + 4.0, (panel[0] + panel[2] - w - 4.0).max(panel[0] + 4.0));
    let above = b[1] - 6.0 - h;
    (x, if above >= panel[1] + 4.0 { above } else { b[1] + b[3] + 6.0 })
}

#[test]
fn a_tooltip_says_a_tools_uses_and_not_what_is_seen() {
    let axe = ITEMS.named("flint axe").unwrap();
    let pack = ITEMS.named("frame pack").unwrap();
    let granite = ITEMS.named("granite").unwrap();
    assert_eq!(tip(Holder::Ape, Stack { payload: 6, ..Stack::new(axe, 1) }).as_deref(), Some("Uses left: 94 / 100"));
    assert_eq!(wear_colour(Stack { payload: 6, ..Stack::new(axe, 1) }).map(|c| c[1]), Some(0.9), "most left: green");
    assert_eq!(wear_colour(Stack { payload: 96, ..Stack::new(axe, 1) }).map(|c| c[0]), Some(1.0), "4 of 100: red");
    assert!(wear_colour(Stack::new(granite, 1)).is_none());
    assert!(glow_colour(300.0)[1] < glow_colour(1000.0)[1] && glow_colour(2000.0)[2] > 0.8);
    // (its own line says it, every pack's)
    assert_eq!(tip(Holder::Ape, Stack::new(pack, 1)).as_deref(), None);
    for (i, d) in ITEMS.defs.iter().enumerate().filter(|d| d.1.pack > 0) {
        assert!(d.tip.iter().any(|t| t.contains(&d.pack.to_string())), "{}: {:?}", ITEMS.name(i as u16), d.tip);
    }
    assert_eq!(tip(Holder::Ape, Stack::new(granite, 12)), None, "its slot says how many");
    // a full bucket says how much it holds: a block is 1000 mB (bugs/2026-11-30_18-39-32)
    let water = ITEMS.named("water bucket").unwrap();
    assert_eq!(tip(Holder::Ape, Stack { payload: (engine::liquid::U / 4) as u64, ..Stack::new(water, 1) }).as_deref(), Some("Holds 250 / 1000 mB"));
    let tin = engine::fluids::FLUIDS.now().kind("molten tin").unwrap();
    let steel = Stack { payload: engine::items::bucket_payload(tin, engine::liquid::U, 300.0), ..Stack::new(ITEMS.named("steel bucket").unwrap(), 1) };
    assert_eq!(tip(Holder::Ape, steel).as_deref(), Some("Holds 1000 / 1000 mB of molten tin at 300 °C"), "[draft] any liquid, named");
    // the item list's and the recipe window's (JEI's) say a tool's uses too (bugs/2026-11-30_20-19-30), and no stack
    assert_eq!(tip(Holder::Ground, Stack::new(axe, 1)).as_deref(), Some("Lasts 100 uses"));
    assert_eq!(tip(Holder::Ground, Stack::new(granite, 1)), None);
}

/// The cells `fill_plan` found nothing for with what goes there. One that could not be cleared names nothing: its thing may well be held.
fn missing(slots: &[Slot], r: &Recipe, lack: Vec<usize>) -> Vec<(usize, Option<u16>)> {
    lack.into_iter().map(|k| (k, wanted(r, k).filter(|_| slots[CRAFT_AT + k].is_none()))).collect()
}

/// What `r` wants in cell `k` of the 3 x 3 grid it is laid in from the top left: the first thing that does, as its picture has it.
fn wanted(r: &Recipe, k: usize) -> Option<u16> {
    (k / 3 < r.h && k % 3 < r.w).then(|| r.cells[k / 3 * r.w + k % 3].as_ref()?.first().copied()).flatten()
}

#[test]
fn a_cell_fill_found_nothing_for_names_what_goes_there() {
    // (nothing in the pack: every cell of the flint axe is red, and tells its own thing)
    let r = RECIPES.named("flint axe").unwrap();
    let told = |s: &[Slot], r: &Recipe| -> Vec<(usize, Option<&str>)> {
        missing(s, r, fill_plan(s, r, true).unwrap().1).into_iter().map(|(k, i)| (k, i.map(|i| ITEMS.name(i)))).collect()
    };
    let mut s = vec![None; items::SLOTS];
    assert_eq!(told(&s, r), [(0, Some("flint")), (1, Some("flint")), (3, Some("flint")), (4, Some("plant fibre")), (7, Some("twig"))]);
    assert_eq!(told(&s, RECIPES.named("flint shovel").unwrap()), [(0, Some("flint")), (3, Some("plant fibre")), (6, Some("twig"))]);
    // a cell something else lies in with no room to put it by: red, and no word of what may be held all the same
    items::usable(&s.clone()).for_each(|k| s[k] = Some(Stack::new(ITEMS.named("flint").unwrap(), 1)));
    s[CRAFT_AT] = Some(Stack::new(ITEMS.named("iron ingot").unwrap(), 1));
    assert_eq!(told(&s, r)[0], (0, None));
    assert_eq!((wanted(r, 2), wanted(r, 8)), (None, None));
}

/// The red of a grid cell, or a pattern's cell, whose item the slots lack.
const RED: [f32; 4] = [0.5, 0.1, 0.09, 0.9];

#[test]
fn fill_lays_a_recipe_from_the_slots_and_marks_what_is_lacking() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let pick = RECIPES.named("copper pick").unwrap();
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("copper pick head"), 2));
    items::give(&mut s, Stack::new(id("stick"), 3));
    // flint in a cell the pick does not want goes back first
    s[CRAFT_AT + 4] = Some(Stack::new(id("flint"), 2));
    let (moves, lack) = fill_plan(&s, pick, false).unwrap();
    assert_eq!((moves.len(), lack), (3, vec![]));
    for (a, b, n) in moves {
        assert!(items::shift(&mut s, a, None, b, n) && items::ape_fits(&s));
    }
    assert_eq!(RECIPES.matched(&s, false), Some(pick), "the grid now holds the pick");
    assert_eq!((s[CRAFT_AT], s[CRAFT_AT + 3], s[CRAFT_AT + 4]), (Some(Stack::new(id("copper pick head"), 1)), Some(Stack::new(id("stick"), 1)), None));
    assert_eq!(items::count(&s, id("flint")), 2);
    assert_eq!(fill_plan(&s, pick, false), Some((vec![], vec![])), "filled already: nothing to move");
    // no stick: nothing is laid out (not even the head, nor the flint taken out of the grid), the stick's cell is
    // lacking (the developer, 2026-11-30)
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("copper pick head"), 1));
    s[CRAFT_AT + 4] = Some(Stack::new(id("flint"), 2));
    assert_eq!(fill_plan(&s, pick, false), Some((vec![], vec![3])));
    // two flint in one cell of the grid do for its two; a cell that can't be cleared is lacking
    let bench = RECIPES.named("workbench").unwrap();
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("log"), 2));
    s[CRAFT_AT] = Some(Stack::new(id("flint"), 2));
    let (moves, lack) = fill_plan(&s, bench, false).unwrap();
    assert!(lack.is_empty() && moves.contains(&(CRAFT_AT, CRAFT_AT + 1, 1)), "{moves:?}");
    s[CRAFT_AT] = Some(Stack::new(id("stick"), 1));
    for k in items::usable(&s.clone()) {
        s[k] = Some(Stack::new(id("log"), ITEMS.stack(id("log"))));
    }
    assert_eq!(fill_plan(&s, bench, false).unwrap(), (vec![], vec![0, 1]));
    // any log for the workbench's two log cells, from two kinds, the flint over them (ADR 0213)
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("oak log"), 1));
    items::give(&mut s, Stack::new(id("pine log"), 5));
    items::give(&mut s, Stack::new(id("flint"), 2));
    let (moves, lack) = fill_plan(&s, RECIPES.named("workbench").unwrap(), false).unwrap();
    assert_eq!((moves.iter().map(|m| m.1 - CRAFT_AT).collect::<Vec<_>>(), lack), (vec![0, 1, 3, 4], vec![]));
    // a recipe that needs the bench: nothing with the 2 x 2, laid out at a bench
    let t = engine::recipes::Recipes::parse("[[recipe]]\nname='tall'\ngrid=['S', 'S', 'S']\nkey={S='stick'}\nout=['flint knife', 1]\n", &ITEMS).unwrap();
    assert_eq!(fill_plan(&s, &t.rows[0], false), None);
    assert_eq!(fill_plan(&s, &t.rows[0], true).map(|f| f.1), Some(vec![0, 3, 6]));
}

/// Where an item with no recipe comes from, when the data knows: held in a block dug, left by digging rock; else
/// only that it has no recipe.
fn source(item: u16) -> String {
    let name = ITEMS.name(item);
    if let Some(b) = BLOCKS.placeable().find(|d| d.holds.as_ref().is_some_and(|h| h.0 == name)) {
        return format!("no recipe: found digging {}", b.name);
    }
    if let Some(rock) = BLOCKS.get(item).and_then(|d| d.rubble_of) {
        return format!("no recipe: left by digging {}", BLOCKS.get(rock).map_or("rock", |d| d.name.as_str()));
    }
    "no recipe".into()
}

#[test]
fn an_item_with_no_recipe_says_where_it_comes_from_if_the_data_knows() {
    assert_eq!(source(ITEMS.named("flint").unwrap()), "no recipe: found digging gravel");
    assert_eq!(source(ITEMS.named("granite rubble").unwrap()), "no recipe: left by digging granite");
    assert_eq!(source(ITEMS.named("twig").unwrap()), "no recipe");
}

use hud::CYAN;

/// JEI's viewer (the developer, 2026-11-26: "have it be like the JEI mod"): an item's recipes are every way it is
/// made, grid and furnace alike; its uses every recipe that takes it in, as a metal or as the mould.
#[test]
fn an_item_shows_every_recipe_and_every_use() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let ingot = recipes_of(id("copper ingot"));
    let made = |c: &&Card| matches!(c, Card::Craft(k) if RECIPES.rows[*k].name == "copper ingot from nuggets");
    assert!(ingot.iter().filter(made).count() == 1 && ingot.iter().filter(|c| matches!(c, Card::Work(_))).count() >= 3, "copper's bench and melts: {ingot:?}");
    let pick = recipes_of(id("copper pick"));
    assert!(matches!(pick[..], [Card::Craft(k)] if RECIPES.rows[k].name == "copper pick"), "{pick:?}");
    let uses = uses_of(id("copper ingot"));
    let work = |c: &Card| match c {
        Card::Work(k) => Some(RECIPES.works[*k].name.as_str()),
        Card::Craft(_) => None,
    };
    assert!(uses.iter().filter_map(work).any(|n| n == "bronze") && uses.iter().filter_map(work).any(|n| n == "cast pick head"), "{uses:?}");
    let mould = uses_of(id("pick head mould"));
    assert!(mould.iter().filter_map(work).any(|n| n == "cast pick head"), "the mould's uses: {mould:?}");
    let head = uses_of(id("copper pick head"));
    assert!(head.iter().any(|c| matches!(c, Card::Craft(k) if RECIPES.rows[*k].name == "copper pick")), "{head:?}");
}

/// Whether a slot draws a flickering flame over a block's picture: over a torch (2026-12-01), whose model has
/// none; not over a decoration's light, whose flame is painted on its model (ADR 0419's look pass), where one
/// drawn at the picture's top would float over a fireplace's logs or a chandelier's candles.
pub(crate) fn flame_in_slot(d: &engine::blocks::Def) -> bool {
    d.flame && !d.decor
}

/// [draft] An assembler's window shows a slot for each kind its recipe takes, apart from each other and from Out, and every grid
/// recipe's uses name it.
#[test]
fn an_assemblers_window_shows_a_slot_for_each_input_of_its_recipe() {
    use engine::furnace::{Furnace, INS, OUT};
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
    let block = ITEMS.named("assembler").unwrap();
    let d = RECIPES.furnace(block).unwrap();
    for (choice, n) in [(None, 1), (Some("chute"), 1), (Some("conveyor"), 4), (Some("crystal puller"), 6)] {
        let f = Furnace { choice: choice.map(str::to_string), ..Furnace::default() };
        let l = layout(1280.0, 720.0, Screen::Furnace(b, pot(d, &f), more(d, &f)), (&[], 0), (&[], 0, 8), &[], items::ROWS_AT, None);
        let mine: Vec<(u16, [f32; 4])> = l.spots.iter().filter(|s| matches!(s.0, Holder::Furnace(_))).map(|s| (s.1, s.2)).collect();
        assert_eq!(mine.iter().filter(|s| INS.contains(&(s.0 as usize))).count(), n, "{choice:?}");
        assert!(mine.iter().any(|s| s.0 as usize == OUT) && mine.len() == n + 1, "{choice:?}: {mine:?}");
        for (k, a) in mine.iter().enumerate() {
            assert!(mine[..k].iter().all(|o| (a.1[0] - o.1[0]).abs() >= SIZE || (a.1[1] - o.1[1]).abs() >= SIZE), "{choice:?}: {mine:?}");
        }
    }
    let uses = uses_of(block);
    assert!(all_cards().filter(|c| matches!(c, Card::Craft(_))).all(|c| uses.contains(&c)));
}
