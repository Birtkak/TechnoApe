//! The inventory screens (ADR 0075), Minecraft's: the inventory key (E) opens the ape's slots. Survival shows
//! the hotbar, the worn pack's slot and the rows it opens, and the pile at the feet; creative shows every block
//! and item in a grid with tabs and a search over the hotbar. A click lifts a stack (a right click half of it)
//! and the next puts it down (a right click one of it); shift-click sends it across; a click outside the
//! panel throws it. Every move is one `ToServer::Items`, predicted here with the server's rule (ADR 0074).
use super::*;
use engine::items::{self, Holder, Slot, Stack, CRAFT, CRAFT_AT, ITEMS, TABS};
use engine::recipes::{Recipe, RECIPES};

const SIZE: f32 = 52.0;
const GAP: f32 = 6.0;
const COLS: usize = 9;
/// Rows of creative's grid in view; the wheel scrolls it.
pub(crate) const GRID_ROWS: usize = 6;
/// The search tab, after `items::TABS`: its field on the title row.
pub(crate) const SEARCH: usize = TABS.len();
/// A pile within this of the feet is shown beside the slots (the server's reach for one).
const PILE_SHOWN: f64 = 4.0;
/// The window's margin, its title row, a section's heading over its slots (ADR 0113).
const PAD: f32 = 22.0;
const TITLE_H: f32 = 50.0;
const HEAD: f32 = 24.0;
/// Room between the inventory's columns.
const SEP: f32 = 20.0;
/// Survival's column of the ape: its picture's inset.
const APE_W: f32 = 196.0;
const APE_H: f32 = 196.0;
/// The hints' text size, and each screen's (short enough to fit its window).
const HINT_PX: f32 = hud::SMALL;
const HINT_SURVIVAL: &str = "Click: lift, put   Right: half, one   Shift: across, take all   Outside: throw";
const HINT_BLOCK: &str = "Click: lift  Right: half  Shift: across";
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
const TEXT_LINES: usize = 5;
/// The card's small text: its tabs, pages and Back.
const CARD_PX: f32 = hud::SMALL;
const TEXT_LH: f32 = 18.0;
/// A block window: the room between its own part's inset and the player's slots under it.
const OWN_GAP: f32 = 12.0;
/// The dark inset behind a block window's own part, and how far it reaches round it.
const INSET: [f32; 4] = [0.0, 0.01, 0.03, 0.45];
const INSET_PAD: f32 = 4.0;
const HINT_CREATIVE: &str = "Click: stack  Right: one  Shift: hotbar  Wheel: more";

/// Which window is open: creative's grid, survival's own inventory, or a block's window (the developer,
/// 2026-11-17: a block's window apart from the inventory). A block's window is its own top part over the pack's
/// rows and the hotbar; a new kind adds a variant, its arm in `top`, and its drawing in `App::top_draw`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Screen {
    Creative,
    Inventory,
    Bench,
    /// A furnace (ADR 0141): its block and how many casts it offers.
    Furnace(Block, usize),
    /// A chest (lane C): its `items::CHEST_SLOTS` slots in rows of nine.
    Chest(Block),
}

/// Where the screen's parts lie, in UI pixels: each slot with its holder and index (creative's grid: the
/// item's id), the tabs (creative; the last the search field), and the panel; a click outside the panel and the
/// viewer throws.
#[derive(Default, Clone)]
pub(crate) struct Layout {
    pub spots: Vec<(Holder, u16, [f32; 4])>,
    pub tabs: Vec<[f32; 4]>,
    pub panel: [f32; 4],
    /// The line of hints under the slots, as wide as its text.
    pub hint: [f32; 4],
    /// The inventory: the ape's picture.
    pub ape: [f32; 4],
    /// Survival: the pack's rows (three rows' room); creative: the grid and its scrollbar.
    pub rows: [f32; 4],
    /// The inventory: the pile's room. All: the hotbar's row.
    pub ground: [f32; 4],
    pub hot: [f32; 4],
    /// The crafting grid's room (its cells are spots of the ape's `items::CRAFT_AT` on) and the output's square;
    /// a furnace's top part.
    pub craft: [f32; 4],
    pub out: [f32; 4],
    /// A block window: the inset behind its own part.
    pub own: [f32; 4],
    /// The recipe viewer, docked right (none in creative): its room, its search field, each item in view with its
    /// square, the room they fill, the recipe's pattern (3 x 3 squares), the Fill button (none at a furnace, which
    /// has no grid) and the lines of text under them.
    pub dock: [f32; 4],
    pub search: [f32; 4],
    pub list: Vec<(u16, [f32; 4])>,
    pub view: [f32; 4],
    pub pattern: [f32; 4],
    /// The card's parts (JEI's, 2026-11-26): its Recipes and Uses tabs, the pages' arrows (before, next), Back,
    /// the 3 x 3 squares of its inputs (a work's in the first row), its output, and the station it needs.
    pub card_tabs: [[f32; 4]; 2],
    pub pages: [[f32; 4]; 2],
    pub back: [f32; 4],
    pub cells: [[f32; 4]; 9],
    pub out_card: [f32; 4],
    pub station: [f32; 4],
    pub fill: [f32; 4],
    pub text: [f32; 4],
    /// The viewer's rows of items in view, its items a row, and the grip on its left edge that drags its width.
    pub vrows: usize,
    pub cols: usize,
    pub grip: [f32; 4],
    /// A furnace's window (ADR 0141), in its top part: its heat bar and the casts to choose from (its four slots
    /// are spots of `Holder::Furnace`, the output's at `out`).
    pub heat: [f32; 4],
    pub casts: Vec<[f32; 4]>,
    /// UI pixels a pixel of this layout: below 1 where the window would not fit the UI, so the whole screen is
    /// drawn smaller (every part above is in the layout's pixels; the pointer is divided by it).
    pub k: f32,
}

fn inside(b: [f32; 4], (x, y): (f32, f32)) -> bool {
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
        Screen::Furnace(b, casts) => {
            use engine::furnace::{FUEL, IN, IN2, MOULD, OUT};
            l.craft = [x, y0, CRAFT_W, 3.0 * step - GAP];
            l.out = [x + CRAFT_W - SIZE, y0, SIZE, SIZE];
            // the two inputs side by side, the arrow to the out slot; the fuel under them, the mould under the out
            for (k, at) in [(IN, [x, y0]), (IN2, [x + step, y0]), (MOULD, [l.out[0], y0 + 2.0 * step]), (FUEL, [x, y0 + 2.0 * step]), (OUT, [l.out[0], l.out[1]])] {
                l.spots.push((Holder::Furnace(b), k as u16, [at[0], at[1], SIZE, SIZE]));
            }
            l.heat = [x, y0 + 3.0 * step - GAP + 14.0, CRAFT_W, 10.0];
            l.casts = (0..casts).map(|k| [x + k as f32 * (VSIZE + VGAP), l.heat[1] + 30.0, VSIZE, VSIZE]).collect();
            // and the chosen cast's line under them
            (CRAFT_W, l.heat[1] + 30.0 + VSIZE + 20.0 - y)
        }
        Screen::Chest(b) => {
            l.craft = [x, y0, COLS as f32 * step - GAP, (items::CHEST_SLOTS / COLS) as f32 * step - GAP];
            for k in 0..items::CHEST_SLOTS {
                l.spots.push((Holder::Chest(b), k as u16, [x + (k % COLS) as f32 * step, y0 + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            (l.craft[2], HEAD + l.craft[3])
        }
        Screen::Creative | Screen::Inventory => (0.0, 0.0),
    }
}

/// The screen on a `lw` x `lh` UI: the recipe viewer docked at the right edge (its search over `dock`'s items
/// from its row on, the recipe shown under them) and the window in the room left of it. Creative: the title, the
/// tabs, `grid`'s items from its row on with a scrollbar, the hotbar under a divider. Otherwise the inventory, the ape over the worn slot | the rows the worn
/// pack opens (`open`, `items::open`) over the hotbar | a pile's 4 slots over the 2 x 2 and its output; a block's
/// window, its own part (`top`) over the pack's rows and the hotbar.
pub(crate) fn layout(lw: f32, lh: f32, screen: Screen, (grid, scroll): (&[u16], usize), (dock, dock_scroll, cols): (&[u16], usize, usize), open: usize, pile: Option<Block>) -> Layout {
    let step = SIZE + GAP;
    let wide = COLS as f32 * step - GAP;
    let vstep = VSIZE + VGAP;
    let mut l = Layout::default();
    // the pack's rows (three rows' room) over the hotbar
    let pack_h = HEAD + 3.0 * step - GAP + 20.0 + HEAD + SIZE;
    let (tw, th) = top(screen, 0.0, 0.0, &mut Layout::default());
    // a block's window shows only the rows the worn pack opens (none: the hotbar alone under the block's part)
    let n_rows = open.saturating_sub(items::ROWS_AT).div_ceil(COLS) as f32;
    let rows_h = if n_rows == 0.0 { 0.0 } else { HEAD + n_rows * step - GAP + 20.0 };
    // the content's width and height under the title row (the hint's line under that)
    let (iw, ih) = match screen {
        Screen::Creative => (wide + SEP + SIZE, 30.0 + 12.0 + GRID_ROWS as f32 * step - GAP + 40.0 + rows_h + SIZE),
        Screen::Inventory => (APE_W + SEP + wide + SEP + CRAFT2_W, pack_h),
        _ => (wide, INSET_PAD + th + INSET_PAD + OWN_GAP + rows_h + HEAD + SIZE),
    };
    let hints = hint_lines(screen, iw).len() as f32;
    let (pw, ph) = (iw + 2.0 * PAD, TITLE_H + ih + 18.0 + hints * 10.0 * HINT_PX - 2.0 * HINT_PX + 14.0);
    // the viewer's width and the height its parts need
    let pw3 = 3.0 * (PSIZE + VGAP) - VGAP;
    // as many items a row as asked, as many as fit beside the window at the least 5 (the window is never drawn
    // smaller for the viewer's width)
    let cols = cols.min(((lw - pw - 16.0 - 2.0 * VPAD + VGAP) / vstep).floor().max(5.0) as usize);
    let (dw, dh) = (dock_w(cols), TITLE_H + 38.0 + VROWS as f32 * vstep - VGAP + 20.0 + HEAD + pw3 + 10.0 + TEXT_LINES as f32 * TEXT_LH + 16.0);
    // a UI too small for the window (a small window at a large interface scale) draws all of it smaller, so every
    // slot stays on the screen and takes its click
    l.k = (lw / (pw + 16.0 + dw)).min(lh / (ph.max(dh) + 16.0)).min(1.0);
    let (lw, lh) = (lw / l.k, lh / l.k);
    // the window in the middle of the room left of the viewer
    let (left, top_y) = (((lw - dw - pw) / 2.0).floor(), ((lh - ph) / 2.0).max(8.0).floor());
    l.panel = [left, top_y, pw, ph];
    let (x0, ct) = (left + PAD, top_y + TITLE_H);
    let (hx, hot_y);
    match screen {
        Screen::Creative => {
            let tw = ((iw + GAP) / TABS.len() as f32 - GAP).floor();
            l.tabs = (0..TABS.len()).map(|k| [x0 + k as f32 * (tw + GAP), ct, tw, 30.0]).collect();
            let gy = ct + 42.0;
            // (the grid and its scrollbar: the Pack slot's column right of it is not the grid's)
            l.rows = [x0, gy, wide + 14.0, GRID_ROWS as f32 * step - GAP];
            for (k, id) in grid.iter().skip(scroll * COLS).take(GRID_ROWS * COLS).enumerate() {
                l.spots.push((Holder::Grid, *id, [x0 + (k % COLS) as f32 * step, gy + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            // the worn pack's rows under it and the hotbar under those, the Pack slot right of the hotbar
            // (bugs/2026-11-26_14-45-38: creative showed no pack)
            let pack_y = gy + l.rows[3] + 40.0;
            for k in 0..open.saturating_sub(items::ROWS_AT) {
                l.spots.push((Holder::Ape, (items::ROWS_AT + k) as u16, [x0 + (k % COLS) as f32 * step, pack_y + (k / COLS) as f32 * step, SIZE, SIZE]));
            }
            (hx, hot_y) = (x0, pack_y + rows_h);
            l.spots.push((Holder::Ape, items::WORN as u16, [x0 + wide + SEP, hot_y, SIZE, SIZE]));
        }
        Screen::Inventory => {
            l.ape = [x0, ct, APE_W, APE_H];
            let mx = x0 + APE_W + SEP;
            l.rows = [mx, ct + HEAD, wide, 3.0 * step - GAP];
            (hx, hot_y) = (mx, l.rows[1] + l.rows[3] + 20.0 + HEAD);
            l.spots.push((Holder::Ape, items::WORN as u16, [x0, hot_y, SIZE, SIZE]));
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
        }
        _ => {
            top(screen, x0 + ((wide - tw) / 2.0).floor(), ct + INSET_PAD, &mut l);
            l.own = [x0, ct, wide, INSET_PAD + th + INSET_PAD];
            let under = ct + l.own[3] + OWN_GAP;
            l.rows = [x0, under + HEAD, wide, (n_rows * step - GAP).max(0.0)];
            (hx, hot_y) = (x0, under + rows_h + HEAD);
        }
    }
    if screen != Screen::Creative {
        for k in 0..open.saturating_sub(items::ROWS_AT) {
            l.spots.push((Holder::Ape, (items::ROWS_AT + k) as u16, [l.rows[0] + (k % COLS) as f32 * step, l.rows[1] + (k / COLS) as f32 * step, SIZE, SIZE]));
        }
    }
    // the viewer: the title, the search, the items in view, the recipe's pattern with Fill beside it (only where a
    // crafting grid is open), its lines
    l.dock = [lw - dw, 0.0, dw, lh];
    let (vx, vw) = (lw - dw + VPAD, dw - 2.0 * VPAD);
    l.search = [vx, TITLE_H, vw, 30.0];
    // as many rows of items as the screen's height leaves over the recipe, VROWS at the least (a long list, as
    // JEI's, bugs/2026-11-25_20-03-16)
    l.vrows = (((lh - (dh - (VROWS as f32 * vstep - VGAP))) + VGAP) / vstep).floor().max(VROWS as f32) as usize;
    l.view = [vx, TITLE_H + 38.0, vw, l.vrows as f32 * vstep - VGAP];
    // a scroll from a narrower viewer kept inside the list (the review)
    let dock_scroll = dock_scroll.min(dock.len().div_ceil(cols).saturating_sub(l.vrows));
    for (k, &id) in dock.iter().skip(dock_scroll * cols).take(l.vrows * cols).enumerate() {
        l.list.push((id, [vx + (k % cols) as f32 * vstep, l.view[1] + (k / cols) as f32 * vstep, VSIZE, VSIZE]));
    }
    l.cols = cols;
    l.grip = [lw - dw - 5.0, 0.0, 10.0, lh];
    l.pattern = [vx, l.view[1] + l.view[3] + 20.0 + HEAD, pw3, pw3];
    if matches!(screen, Screen::Inventory | Screen::Bench) {
        l.fill = [vx + pw3 + 12.0, l.pattern[1] + pw3 - 30.0, vw - pw3 - 12.0, 30.0];
    }
    l.text = [vx, l.pattern[1] + pw3 + 10.0, vw, TEXT_LINES as f32 * TEXT_LH];
    // the card: its tabs and pages in the heading's row, its squares, the arrow's room, the output in the middle
    // row with the station over it, Back at the right of the name's line
    let pt = l.pattern;
    let (ty, tw) = (pt[1] - HEAD - 2.0, |s: &str| s.len() as f32 * hud::ADV * CARD_PX + 12.0);
    l.card_tabs = [[vx, ty, tw("Recipes"), 20.0], [vx + tw("Recipes") + 4.0, ty, tw("Uses"), 20.0]];
    l.pages = [[vx + vw - 18.0 - 56.0 - 18.0, ty, 18.0, 20.0], [vx + vw - 18.0, ty, 18.0, 20.0]];
    for (k, c) in l.cells.iter_mut().enumerate() {
        *c = [vx + (k % 3) as f32 * (PSIZE + VGAP), pt[1] + (k / 3) as f32 * (PSIZE + VGAP), PSIZE, PSIZE];
    }
    l.out_card = [vx + pw3 + 34.0, pt[1] + PSIZE + VGAP, PSIZE, PSIZE];
    l.station = [vx + pw3 + 34.0, pt[1], PSIZE, PSIZE];
    l.back = [vx + vw - tw("< Back"), l.text[1] + (TEXT_LINES - 1) as f32 * TEXT_LH - 3.0, tw("< Back"), 18.0];
    l.hot = [hx, hot_y, wide, SIZE];
    for k in 0..items::HOTBAR {
        l.spots.push((Holder::Ape, k as u16, [hx + k as f32 * step, hot_y, SIZE, SIZE]));
    }
    let hints = hint_lines(screen, iw);
    let hw = hints.iter().map(|h| h.chars().count()).max().unwrap_or(0) as f32 * hud::ADV * HINT_PX;
    l.hint = [x0, ct + ih + 18.0, hw, hints.len() as f32 * 10.0 * HINT_PX - 2.0 * HINT_PX];
    l
}

#[test]
fn the_viewers_width_follows_its_grip_and_fits_the_usual_screen() {
    use crate::settings::{Kind, DEFS, S};
    let Kind::Steps { lo, hi, .. } = DEFS[S::ViewerCols as usize].kind else { panic!("a steps row") };
    // bigger than the old 5 by default (bugs/2026-11-26_15-02-59)
    assert!(DEFS[S::ViewerCols as usize].default > 5.0);
    for cols in [lo as usize, 8, hi as usize] {
        let l = layout(1920.0, 1080.0, Screen::Inventory, (&[], 0), (&[], 0, cols), items::APE_SLOTS, None);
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

/// A section's heading at (x, y) (over the slots at y) with a hairline of the accent on from it to `right`.
fn rule(p: &mut hud::Paint, x: f32, y: f32, s: &str, right: f32) {
    let px = hud::SMALL;
    p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], px);
    let from = x + s.chars().count() as f32 * hud::ADV * px + 10.0;
    if right > from {
        p.rect(from, y - 13.0, right - from, 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.18], 0);
    }
}

/// The hint's lines for a window `w` UI pixels wide: its parts (split at a double space) as many to a line as fit.
fn hint_lines(screen: Screen, w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in hint_of(screen).split("  ").map(str::trim).filter(|s| !s.is_empty()) {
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
    // and the usual sizes; and every window size at every interface scale (ADR 0276: small, 4K, ultrawide, tall)
    let sizes = crate::ui_fit::ui_sizes().into_iter().map(|s| (s.3, s.4));
    for (lw, lh) in [(640.0 / 3.0, 120.0), (1280.0 / 1.5, 480.0), (1280.0, 720.0), (1920.0, 1080.0)].into_iter().chain(sizes) {
        // creative, the inventory bare and with a pack and a pile, a workbench's window and a crucible's (ADR 0141):
        // its five slots, the heat's bar and five casts
        for (screen, open, pile) in [(Screen::Creative, items::ROWS_AT, None), (Screen::Creative, items::APE_SLOTS, None), (Screen::Inventory, items::ROWS_AT, None), (Screen::Inventory, items::APE_SLOTS, Some(pile)), (Screen::Bench, items::APE_SLOTS, Some(pile)), (Screen::Furnace(pile, 5), items::APE_SLOTS, Some(pile)), (Screen::Chest(pile), items::APE_SLOTS, Some(pile))] {
            let l = layout(lw, lh, screen, (&grid, 0), (&grid, 0, 8), open, pile);
            let at = format!("{lw}x{lh} {screen:?}");
            let creative = screen == Screen::Creative;
            let furnace = matches!(screen, Screen::Furnace(..));
            let block = matches!(screen, Screen::Bench | Screen::Furnace(..) | Screen::Chest(_));
            let (sw, sh) = (lw / l.k, lh / l.k);
            // the usual sizes need no shrinking (creative with a frame pack's three rows: 1080 lines and up)
            if lw >= 1280.0 && (!creative || open == items::ROWS_AT || lh >= 1080.0) {
                assert_eq!(l.k, 1.0, "{at}: drawn smaller");
            }
            assert!(l.cols >= 5 && l.cols <= 8, "{at}: {} columns", l.cols);
            assert_eq!(l.list.len(), grid.len().min(l.cols * l.vrows), "{at}");
            // the viewer's list fills the screen's height: more rows on a tall screen
            assert!(l.vrows >= VROWS && (lh < 1080.0 || l.vrows > VROWS + 4), "{at}: {} rows", l.vrows);
            assert_eq!(l.casts.len(), if furnace { 5 } else { 0 });
            // the window's own boxes: the crafting output or the heat's bar, the casts; in the panel, apart, over no slot
            // (a chest's part is its slots alone)
            let chest = matches!(screen, Screen::Chest(_));
            let own: Vec<[f32; 4]> = if creative || chest { vec![] } else { std::iter::once(if furnace { l.heat } else { l.out }).chain(l.casts.iter().copied()).collect() };
            for (k, b) in own.iter().enumerate() {
                assert!(within(l.panel, *b), "{at}: box {k} {b:?} out of the panel");
                assert!(own[..k].iter().all(|o| !over(*o, *b)) && l.spots.iter().all(|s| !over(s.2, *b)), "{at}: box {k} over another");
            }
            // the viewer: docked at the right edge, all the screen's height, beside the window and never over it; its
            // search, items, pattern, Fill (only with a crafting grid: none at a furnace or in creative) and text
            // inside it and apart; creative has it too (bugs/2026-11-25_20-03-16)
            assert_eq!((l.dock[0] + l.dock[2], l.dock[1], l.dock[3]), (sw, 0.0, sh), "{at}: the viewer is not docked right");
            assert!(!over(l.dock, l.panel) && l.panel[0] + l.panel[2] <= l.dock[0], "{at}: the window under the viewer");
            let fills = !furnace && !creative && !chest;
            assert_eq!(l.fill[2] > 0.0, fills, "{at}: Fill");
            let boxes: Vec<[f32; 4]> = [l.search, l.pattern, l.text].into_iter().chain(fills.then_some(l.fill)).chain(l.list.iter().map(|v| v.1)).collect();
            for (k, b) in boxes.iter().enumerate() {
                assert!(within(l.dock, *b), "{at}: viewer box {k} {b:?} out of the viewer");
                assert!(boxes[..k].iter().all(|o| !over(*o, *b)), "{at}: viewer box {k} over another");
            }
            // the window in the middle of the room left of the viewer
            assert!((l.panel[0] - (l.dock[0] - l.panel[0] - l.panel[2])).abs() <= 2.0, "{at}: the window not centred left of the viewer");
            // which slots each window has: the inventory's own, a block window's top part over the pack and hotbar
            let has = |f: &dyn Fn(&(Holder, u16, [f32; 4])) -> bool| l.spots.iter().any(f);
            assert_eq!(has(&|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)), matches!(screen, Screen::Inventory | Screen::Creative), "{at}: the worn slot");
            assert_eq!(has(&|s| matches!(s.0, Holder::Pile(_))), screen == Screen::Inventory && pile.is_some(), "{at}: the pile");
            assert_eq!(has(&|s| matches!(s.0, Holder::Furnace(_))), furnace, "{at}: a furnace's slots");
            assert_eq!(l.ape[2] > 0.0, screen == Screen::Inventory, "{at}: the ape");
            if block {
                assert!(l.craft[1] + l.craft[3] <= l.rows[1] - HEAD, "{at}: the block's part over the pack's rows");
            }
            let cells = match screen {
                Screen::Furnace(..) => engine::furnace::SLOTS,
                Screen::Chest(_) => items::CHEST_SLOTS,
                Screen::Bench => 9,
                Screen::Inventory => 4,
                Screen::Creative => 0,
            };
            let want = match screen {
                Screen::Creative => grid.len().min(GRID_ROWS * COLS) + 9 + 1 + (open - items::ROWS_AT),
                Screen::Inventory => 9 + 1 + (open - items::ROWS_AT) + pile.map_or(0, |_| 4) + cells,
                _ => 9 + (open - items::ROWS_AT) + cells,
            };
            assert_eq!(l.spots.len(), want, "{at}");
            // everything that takes a click on the screen, in UI pixels
            let shown = |b: [f32; 4]| b.map(|v| v * l.k);
            assert!(l.k > 0.0 && l.k <= 1.0, "{at}: scale {}", l.k);
            for b in [l.panel, l.dock].into_iter().filter(|b| b[2] > 0.0).chain(l.spots.iter().map(|s| s.2)).chain(l.tabs.iter().copied()) {
                assert!(within([0.0, 0.0, lw, lh], shown(b)), "{at}: {b:?} off the screen at scale {}", l.k);
            }
            for (k, a) in l.spots.iter().enumerate() {
                let b = a.2;
                assert!(within(l.panel, b), "{at}: slot {k} out of the panel");
                assert!(l.spots[..k].iter().all(|o| !over(o.2, b)), "{at}: slot {k} over another");
                assert!(!over(l.ape, b), "{at}: slot {k} over the ape");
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
                // a tab's name fits in it
                if k < TABS.len() {
                    assert!(hud::text_width(TABS[k]) + 8.0 <= t[2], "{at}: tab {k}'s name is cut");
                }
            }
            assert!(within(l.panel, l.hint), "{at}: the hint leaves the panel");
            // the viewer's grip: on its left edge, over no slot of the window
            assert!(inside(l.grip, (l.dock[0], sh / 2.0)) && !over(l.grip, l.panel), "{at}: the grip {:?}", l.grip);
            assert!(l.spots.iter().all(|s| !over(s.2, l.hint)), "{at}: the hint over a slot");
            if screen == Screen::Inventory {
                assert!(l.ape[2] >= 150.0 && within(l.panel, l.ape), "{at}: the ape's picture");
            }
        }
    }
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Card {
    Craft(usize),
    Work(usize),
}

/// Every way `item` is made: its grid recipes, then the furnace works that give it.
pub(crate) fn recipes_of(item: u16) -> Vec<Card> {
    let crafts = RECIPES.rows.iter().enumerate().filter(|r| r.1.out.0 == item).map(|r| Card::Craft(r.0));
    crafts.chain(RECIPES.works.iter().enumerate().filter(|w| w.1.out.0 == item).map(|w| Card::Work(w.0))).collect()
}

/// Every recipe `item` goes into: a grid recipe with it in a cell, a work taking it in, as the second metal or as
/// the mould.
pub(crate) fn uses_of(item: u16) -> Vec<Card> {
    let crafts = RECIPES.rows.iter().enumerate().filter(|r| r.1.cells.iter().flatten().any(|c| c.contains(&item))).map(|r| Card::Craft(r.0));
    let takes = |w: &engine::recipes::Work| w.input.0 == item || w.with.is_some_and(|x| x.0 == item) || w.mould == Some(item);
    crafts.chain(RECIPES.works.iter().enumerate().filter(|w| takes(w.1)).map(|w| Card::Work(w.0))).collect()
}

/// Where the viewer is (JEI's): the item shown, its recipes or its uses, the card in view, and the way back.
#[derive(Default, Debug, Clone)]
pub(crate) struct Shown {
    pub item: Option<u16>,
    pub uses: bool,
    pub page: usize,
    back: Vec<(u16, bool, usize)>,
}

/// How far back the viewer remembers.
const BACK_MAX: usize = 32;

impl Shown {
    /// `item`'s recipes (`uses`: its uses) from their first card; what was shown kept for Back. The same view again
    /// keeps its page.
    pub(crate) fn show(&mut self, item: u16, uses: bool) {
        if let Some(i) = self.item {
            if (i, self.uses) == (item, uses) {
                return;
            }
            if self.back.len() == BACK_MAX {
                self.back.remove(0);
            }
            self.back.push((i, self.uses, self.page));
        }
        (self.item, self.uses, self.page) = (Some(item), uses, 0);
    }

    /// The view before this one, on the page it was left on; false when there is none.
    pub(crate) fn back(&mut self) -> bool {
        let Some((i, u, k)) = self.back.pop() else { return false };
        (self.item, self.uses, self.page) = (Some(i), u, k);
        true
    }

    pub(crate) fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub(crate) fn cards(&self) -> Vec<Card> {
        self.item.map_or_else(Vec::new, |i| if self.uses { uses_of(i) } else { recipes_of(i) })
    }

    /// The card in view (the page kept inside the cards there are).
    pub(crate) fn card(&self) -> Option<Card> {
        let c = self.cards();
        c.get(self.page.min(c.len().saturating_sub(1))).copied()
    }

    /// The next page (`d` 1) or the one before (-1), round.
    pub(crate) fn turn(&mut self, d: isize) {
        let n = self.cards().len() as isize;
        if n > 0 {
            self.page = (self.page as isize + d).rem_euclid(n) as usize;
        }
    }
}

/// The viewer's cells for a furnace's work, left to right: its input, an alloy's second input beside it, the
/// mould last (an empty cell where it has none).
fn work_cells(w: &engine::recipes::Work) -> Vec<Option<(u16, u16)>> {
    std::iter::once(Some(w.input)).chain(w.with.map(Some)).chain([w.mould.map(|m| (m, 1))]).collect()
}

#[test]
fn the_viewer_shows_both_of_an_alloys_inputs() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let bronze = RECIPES.works.iter().find(|w| w.out.0 == id("bronze ingot") && w.mould.is_none()).unwrap();
    assert_eq!(work_cells(bronze), [Some((id("copper ingot"), 3)), Some((id("tin ingot"), 1)), None]);
    let cast = RECIPES.work_making(id("bronze pick head")).unwrap();
    assert_eq!(work_cells(cast), [Some((id("bronze ingot"), 2)), Some((id("clay mould"), 1))]);
}

impl App {
    /// The items creative's grid shows on the open tab: a tab's own, or every one whose name holds the search. On
    /// the crafting screen the recipe viewer's: every one whose name holds the search, those with a recipe first.
    pub(crate) fn grid_items(&self) -> Vec<u16> {
        let q = self.inv_query.to_lowercase();
        // (not a block that drops another: an open door, a door's top half)
        let named = ITEMS.all().filter(|&i| ITEMS.name(i).to_lowercase().contains(&q) && BLOCKS.get(i).is_none_or(|d| d.drops.is_none()));
        if self.crafting() {
            let mut v: Vec<u16> = named.collect();
            v.sort_by_key(|&i| RECIPES.making(i).is_none() && RECIPES.work_making(i).is_none());
            return v;
        }
        if self.inv_tab < TABS.len() {
            return ITEMS.tabs[self.inv_tab].clone();
        }
        named.collect()
    }

    /// The recipe viewer's items: the crafting screen's are the grid's (`grid_items`); creative's grid keeps its
    /// tabs while its viewer lists every item whose name holds the search (bugs/2026-11-25_20-03-16).
    pub(crate) fn dock_items(&self) -> Vec<u16> {
        if self.crafting() {
            return self.grid_items();
        }
        let q = self.inv_query.to_lowercase();
        ITEMS.all().filter(|&i| ITEMS.name(i).to_lowercase().contains(&q)).collect()
    }

    /// The viewer's first row in view: the grid's scroll on the crafting screen, its own in creative.
    fn dock_from(&self) -> usize {
        if self.crafting() { self.inv_scroll } else { self.dock_scroll }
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

    /// The open furnace's row (`recipes::FurnaceDef`) and the casts it offers, each shape once (the first row of
    /// it: the metal in the input slot picks the row that runs), in its window's order.
    fn furnace_def(&self) -> Option<(&'static engine::recipes::FurnaceDef, Vec<&'static engine::recipes::Work>)> {
        let (b, _) = self.furnace.as_ref()?;
        let d = RECIPES.furnace(self.world.block(*b))?;
        Some((d, RECIPES.shapes(d.top)))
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
        let (hit, _) = self.aim.filter(|_| self.dead.is_none())?;
        let near = self.world.block_centre(hit).distance(self.me.pos) <= items::BENCH_REACH;
        let (hit, before) = self.aim?;
        // a door aimed at by its top with a block in hand takes the place: a door goes over a door (ADR 0213)
        let on_top = before.pos == hit.pos + glam::IVec3::Z && (before.face, before.body) == (hit.face, hit.body);
        let block_in_hand = !self.hammer && !self.bucket && self.inv.get(self.slot).copied().flatten().is_some_and(|s| BLOCKS.get(s.item).is_some());
        let door = |d: &engine::blocks::Def| d.opens.is_some() && !(on_top && block_in_hand);
        (near && BLOCKS.get(self.world.block(hit)).is_some_and(|d| d.window.is_some() || door(d) || d.seat && !(on_top && block_in_hand))).then_some(hit)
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
        self.link.send(ToServer::Use(b));
        // a door swings (ADR 0213): the server's edit shows it, no window opens; a chair is sat on, the server's
        // `Seat` says so (ADR 0216)
        if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.opens.is_some() || d.seat) {
            return;
        }
        if RECIPES.furnace(self.world.block(b)).is_some() {
            self.furnace = Some((b, Default::default()));
        } else if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("chest")) {
            self.chest = Some((b, vec![None; items::CHEST_SLOTS]));
        } else {
            self.bench = Some(b);
        }
        self.lifted = None;
        self.set_menu(Some(Menu::Inventory));
    }

    /// The workbench or furnace open is gone or out of reach: its screen closes (the server puts the cells away too).
    pub(crate) fn bench_left(&self) -> bool {
        self.open_block().is_some_and(|b| BLOCKS.get(self.world.block(b)).is_none_or(|d| d.window.is_none()) || self.world.block_centre(b).distance(self.me.pos) > items::BENCH_REACH)
    }

    /// Fill (the viewer's button): the recipe shown laid out in the grid from what the slots hold, one make's worth,
    /// through the ordinary moves (`fill_plan`); the cells it found nothing for are drawn red.
    pub(crate) fn fill(&mut self) {
        // a furnace's window has no grid to fill
        let Some(Card::Craft(k)) = self.recipe_view.card().filter(|_| self.furnace.is_none()) else { return };
        let r = &RECIPES.rows[k];
        let Some((moves, lack)) = fill_plan(&self.inv, r, self.bench.is_some()) else { return };
        for (a, b, n) in moves {
            self.send_items((Holder::Ape, a as u16), (Holder::Ape, b as u16), n);
        }
        self.lack = lack;
    }

    /// The card in view laid on the viewer (JEI's): each square with the item shown there, its count, and whether
    /// the slots lack it (red, survival only): its inputs (a cell of alternatives shows the one carried, else each
    /// in turn), then its output, then the station it needs (the workbench, the furnace hot enough).
    pub(crate) fn card_slots(&self, l: &Layout) -> Vec<([f32; 4], u16, u16, bool)> {
        let t = self.start.elapsed().as_secs() as usize;
        let mut v = Vec::new();
        match self.recipe_view.card() {
            None => {}
            Some(Card::Craft(k)) => {
                let r = &RECIPES.rows[k];
                let carried = |any: &Vec<u16>| any.iter().copied().find(|&i| items::count(&self.inv, i) > 0 || engine::recipes::grid(&self.inv).contains(&Some(i)));
                for (j, cell) in r.cells.iter().enumerate() {
                    if let Some(any) = cell {
                        let has = carried(any);
                        v.push((l.cells[j / r.w * 3 + j % r.w], has.unwrap_or(any[t % any.len()]), 1, has.is_none() && self.crafting()));
                    }
                }
                v.push((l.out_card, r.out.0, r.out.1, false));
                if let Some(b) = ITEMS.named("workbench").filter(|_| r.bench()) {
                    v.push((l.station, b, 1, false));
                }
            }
            Some(Card::Work(k)) => {
                let w = &RECIPES.works[k];
                for (j, it) in work_cells(w).into_iter().enumerate() {
                    if let Some((i, n)) = it {
                        v.push((l.cells[j], i, n, false));
                    }
                }
                v.push((l.out_card, w.out.0, w.out.1, false));
                if let Some(f) = RECIPES.furnaces.iter().find(|f| f.top >= w.heat) {
                    v.push((l.station, f.block, 1, false));
                }
            }
        }
        v
    }

    /// The part of the inventory's screen under the pointer that a click does something on: a slot, an item of
    /// the viewer or on its card, a tab, a page's arrow, Back, Fill, a cast, the output.
    pub(crate) fn inv_under(&self) -> Option<[f32; 4]> {
        let l = self.inv_layout();
        let p = self.inv_pointer(&l);
        let back = self.recipe_view.can_go_back().then_some(l.back);
        let pages = (self.recipe_view.cards().len() > 1).then_some(l.pages).into_iter().flatten();
        let parts = l.spots.iter().map(|s| s.2).chain(l.list.iter().map(|v| v.1)).chain(self.card_slots(&l).into_iter().map(|v| v.0));
        let parts = parts.chain(l.card_tabs).chain(pages).chain(back).chain([l.fill, l.out]).chain(l.tabs.iter().copied()).chain(l.casts.iter().copied());
        parts.filter(|b| b[2] > 0.0).find(|b| inside(*b, p))
    }

    /// The nearest pile in reach of the feet, if any.
    pub(crate) fn pile_near(&self) -> Option<Block> {
        let me = self.me.pos;
        self.piles.keys().map(|b| (self.world.block_centre(*b).distance(me), *b)).filter(|(d, _)| *d <= PILE_SHOWN).min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1)
    }

    /// The block whose window is open: a workbench, a furnace or a chest.
    pub(crate) fn open_block(&self) -> Option<Block> {
        self.bench.or(self.furnace.as_ref().map(|f| f.0)).or(self.chest.as_ref().map(|c| c.0))
    }

    /// The window open: a block's (a furnace's, a workbench's, a chest's), else creative's grid or the inventory.
    pub(crate) fn screen(&self) -> Screen {
        if let Some((b, _)) = &self.chest {
            return Screen::Chest(*b);
        }
        match (&self.furnace, self.bench) {
            (Some(f), _) => Screen::Furnace(f.0, self.furnace_def().map_or(0, |d| d.1.len())),
            (None, Some(_)) => Screen::Bench,
            _ if self.creative => Screen::Creative,
            _ => Screen::Inventory,
        }
    }

    pub(crate) fn inv_layout(&self) -> Layout {
        let (lw, lh) = self.ui_size();
        let cols = self.settings.get(crate::settings::S::ViewerCols) as usize;
        layout(lw, lh, self.screen(), (&self.grid_items(), self.inv_scroll), (&self.dock_items(), self.dock_from(), cols), items::open(&self.inv), self.pile_near())
    }

    /// The pointer in the layout's pixels (`Layout::k`).
    fn inv_pointer(&self, l: &Layout) -> (f32, f32) {
        (self.pointer.0 / l.k, self.pointer.1 / l.k)
    }

    /// What lies in a slot as this client has it; creative's grid holds a full stack of anything.
    fn slot_at(&self, h: Holder, i: u16) -> Slot {
        match h {
            Holder::Ape => self.inv.get(i as usize).copied().flatten(),
            Holder::Pile(b) => self.piles.get(&b).and_then(|p| p.get(i as usize).copied().flatten()),
            Holder::Grid => Some(Stack::new(i, ITEMS.stack(i))),
            Holder::Ground => None,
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
    /// shortcut: no drag that spreads a stack, no number keys sending to a hotbar slot, the pack's rows not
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
        if let Some(k) = l.tabs.iter().position(|b| inside(*b, p)) {
            (self.inv_tab, self.inv_scroll, self.dock_scroll) = (k, 0, 0);
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return;
        }
        // the viewer's search field takes the keys until a click elsewhere (creative: until a tab is chosen, its
        // grid showing what is found meanwhile)
        if inside(l.search, p) {
            (self.inv_tab, self.inv_scroll, self.dock_scroll) = (SEARCH, 0, 0);
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
            return;
        }
        // the viewer's card (JEI's): its tabs, its pages, Back, and any item on it (its recipes, a right click its uses)
        let card = self.card_slots(&l);
        let pages = (self.recipe_view.cards().len() > 1).then_some(l.pages).into_iter().flatten();
        let back = self.recipe_view.can_go_back().then_some(l.back);
        // creative's list lifts a stack (its own sound) instead
        let list = l.list.iter().map(|v| v.1).filter(|_| self.screen() != Screen::Creative);
        if l.card_tabs.into_iter().chain(pages).chain(back).chain(list).chain(card.iter().map(|v| v.0)).any(|b| inside(b, p)) {
            self.audio.play("ui.tick", None, 1.0, 1.0, false);
        }
        if let Some(k) = l.card_tabs.iter().position(|b| inside(*b, p)) {
            if let Some(i) = self.recipe_view.item {
                self.recipe_view.show(i, k == 1);
                self.lack.clear();
            }
            return;
        }
        if let Some(k) = l.pages.iter().position(|b| inside(*b, p)).filter(|_| self.recipe_view.cards().len() > 1) {
            self.recipe_view.turn(if k == 0 { -1 } else { 1 });
            self.lack.clear();
            return;
        }
        if self.recipe_view.can_go_back() && inside(l.back, p) {
            self.recipe_view.back();
            self.lack.clear();
            return;
        }
        if let Some(&(_, i, _, _)) = self.card_slots(&l).iter().find(|s| inside(s.0, p)) {
            self.recipe_view.show(i, right);
            self.lack.clear();
            return;
        }
        if let Some(&(id, _)) = l.list.iter().find(|v| inside(v.1, p)) {
            if self.crafting() {
                self.inv_tab = 0;
                self.recipe_view.show(id, right);
                self.lack.clear();
                return;
            }
            // creative (bugs/2026-11-25_20-03-16): its recipe shown and a stack of it lifted, as from the grid (a
            // right click: one; shift: into the slots); a stack held is let go there, one of the slots' gone
            self.recipe_view.show(id, false);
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
            if inside(l.fill, p) {
                return self.fill();
            }
            // a furnace's cast: chosen, or (clicked again) none
            if let (Some(k), Some((b, f)), Some((_, casts))) = (l.casts.iter().position(|c| inside(*c, p)), self.furnace.as_ref(), self.furnace_def()) {
                let name = casts[k].name.clone();
                let on = f.choice.as_deref().and_then(|c| RECIPES.shape(c)) == casts[k].shape.as_deref();
                let cast = (!on).then_some(name);
                self.link.send(ToServer::Choose { at: *b, cast });
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
                return;
            }
            // the output: one made, with shift as many as the cells hold (the server makes them and sends the slots)
            if inside(l.out, p) && self.furnace.is_none() {
                if let Some(r) = RECIPES.matched(&self.inv, self.bench.is_some()).filter(|_| self.lifted.is_none()) {
                    self.link.send(ToServer::Craft { recipe: r.name.clone(), n: if shift { u16::MAX } else { 1 } });
                    self.audio.play("ui.tick", None, 1.0, 1.0, false);
                }
                return;
            }
        }
        let spot = l.spots.iter().find(|s| inside(s.2, p)).map(|s| (s.0, s.1));
        match (self.lifted, spot) {
            (None, Some((h, i))) => {
                let Some(st) = self.slot_at(h, i) else { return };
                if shift {
                    if let Some(to) = self.across(h, i, st) {
                        self.put_items((h, i), to, st.n);
                    }
                } else {
                    let n = if h == Holder::Grid && right { 1 } else if right { st.n.div_ceil(2) } else { st.n };
                    self.lifted = Some((h, i, n));
                    self.audio.play("ui.pick", None, 1.0, 1.0, false);
                }
            }
            (Some((fh, fi, n)), Some((h, i))) => {
                let k = if right { 1 } else { n };
                if (fh, fi) == (h, i) {
                    self.lifted = None;
                    self.audio.play("ui.put", None, 1.0, 1.0, false);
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
                self.put_items((fh, fi), (h, i), k);
                self.lifted = (right && n > 1).then_some((fh, fi, n - 1));
            }
            (Some((fh, fi, n)), None) if !inside(l.panel, p) && !inside(l.dock, p) => {
                let k = if right { 1 } else { n };
                self.put_items((fh, fi), (Holder::Ground, 0), k);
                self.lifted = (right && n > 1).then_some((fh, fi, n - 1));
            }
            _ => {}
        }
    }

    /// Where shift-click sends the stack in slot `i` of `h`: from the hotbar to the pack's rows, from them to
    /// the hotbar, from a pile, a chest or the grid into the ape; the first slot of the same item with room, else the
    /// first empty one.
    fn across(&self, h: Holder, i: u16, st: Stack) -> Option<(Holder, u16)> {
        // a furnace open: from the ape's own slots into it, a fuel to its fuel, a mould to its mould, else into the
        // first input that holds it or is empty
        if let (Holder::Ape, Some((b, f))) = (h, self.furnace.as_ref()) {
            use engine::furnace::{FUEL, IN, IN2, MOULD};
            let fits = |k: usize| f.slots[k].is_none_or(|t| t.item == st.item);
            let k = if RECIPES.fuel(st.item).is_some() { FUEL } else if RECIPES.mould(st.item) { MOULD } else if !fits(IN) || f.slots[IN2].is_some_and(|t| t.item == st.item) { IN2 } else { IN };
            return fits(k).then_some((Holder::Furnace(*b), k as u16));
        }
        // a chest open: from the ape's own slots into it, the first of the same item with room, else the first empty
        if let (Holder::Ape, Some((b, c))) = (h, self.chest.as_ref()) {
            let room = |k: &usize| c[*k].is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n < ITEMS.stack(t.item));
            return (0..c.len()).find(room).or_else(|| (0..c.len()).find(|k| c[*k].is_none())).map(|k| (Holder::Chest(*b), k as u16));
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

    /// Sends a move and shows it at once: the ape's own slots with the server's rule; a pile's change comes
    /// with the server's answer (shortcut: piles are not predicted, they are a tick away).
    /// `send_items` from a click of the inventory's: with the set-down's sound.
    fn put_items(&mut self, from: (Holder, u16), to: (Holder, u16), n: u16) {
        self.audio.play("ui.put", None, 1.0, 1.0, false);
        self.send_items(from, to, n);
    }

    pub(crate) fn send_items(&mut self, from: (Holder, u16), to: (Holder, u16), n: u16) {
        // its own seq: one `Done` clears one move (a shared one cleared two, and the second snapped back a tick)
        let seq = self.pred.fresh();
        self.items_pending.push(seq);
        self.link.send(ToServer::Items { seq, from, to, n });
        self.audio.play("ui.tick", None, 1.0, 1.0, false);
        let mut s = self.inv.clone();
        let (fi, ti) = (from.1 as usize, to.1 as usize);
        let ok = match (from.0, to.0) {
            (Holder::Ape, Holder::Ape) => items::shift(&mut s, fi, None, ti, n),
            (Holder::Grid, Holder::Ape) if ti < s.len() => {
                if s[ti].is_some_and(|o| o.item != from.1) {
                    s[ti] = None;
                }
                items::rule(&mut Some(Stack::new(from.1, ITEMS.stack(from.1))), &mut s[ti], n)
            }
            (Holder::Ape, Holder::Grid | Holder::Ground) => match s.get_mut(fi) {
                Some(Some(st)) if n <= st.n => {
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
            self.inv = s;
        }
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
            _ => self.open_block().and_then(|b| BLOCKS.get(self.world.block(b))).map_or("BLOCK".into(), |d| d.name.to_uppercase()),
        };
        p.text_px(px0 + PAD + 14.0, py0 + 13.0, &title, [1.0; 4], hud::PX * 1.5);
        p.rect(px0 + PAD, py0 + TITLE_H - 6.0, pw - 2.0 * PAD, 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.25], 0);
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], hud::SMALL);
        let dim = [0.55, 0.62, 0.7, 0.9];
        let small = hud::SMALL;
        for (k, b) in l.tabs.iter().enumerate() {
            let on = k == self.inv_tab;
            let name = TABS[k];
            let tx = b[0] + (b[2] - hud::text_width(name)) / 2.0;
            if on {
                hud::cut(p, b[0] - 1.0, b[1] - 1.0, b[2] + 2.0, b[3] + 4.0, [CYAN[0], CYAN[1], CYAN[2], 0.25]);
                hud::cut(p, b[0], b[1], b[2], b[3], CYAN);
                p.text_flat(tx, b[1] + 8.0, name, [0.01, 0.06, 0.12, 1.0], hud::PX);
            } else {
                let lit = inside(*b, pointer);
                hud::cut(p, b[0], b[1], b[2], b[3], if lit { [0.13, 0.19, 0.27, 1.0] } else { [0.06, 0.085, 0.125, 0.9] });
                if lit {
                    p.rect(b[0] + 6.0, b[1] + b[3] - 2.0, b[2] - 12.0, 2.0, CYAN, 0);
                }
                p.text_px(tx, b[1] + 8.0, name, if lit { [0.95, 0.97, 1.0, 1.0] } else { [0.62, 0.7, 0.8, 1.0] }, hud::PX);
            }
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
            let n = all.len();
            let below = l.rows[1] + l.rows[3] + 8.0;
            let count = format!("{n} {}", if n == 1 { "item" } else { "items" });
            p.text_px(l.rows[0] + l.rows[2] - count.len() as f32 * hud::ADV * small, below, &count, dim, small);
            if all.is_empty() {
                let s = format!("Nothing named '{}'", self.inv_query);
                p.text(l.rows[0] + (l.rows[2] - hud::text_width(&s)) / 2.0, l.rows[1] + l.rows[3] / 2.0 - 10.0, &s, dim);
            }
            rule(p, l.hot[0], l.hot[1], "Hotbar", l.hot[0] + l.hot[2]);
            if let Some(&(_, _, wb)) = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)) {
                head(p, wb[0], wb[1], "Pack");
                if let Some(d) = self.inv.get(items::WORN).copied().flatten().and_then(|s| ITEMS.get(s.item)) {
                    rule(p, l.rows[0], l.rows[1] + l.rows[3] + 40.0, &format!("{} - {} slots", d.name, d.pack), l.hot[0] + l.hot[2]);
                }
            }
            self.viewer_draw(p, l, season, pointer);
        } else {
            let worn = self.inv.get(items::WORN).copied().flatten().and_then(|s| ITEMS.get(s.item));
            match worn {
                Some(d) => rule(p, l.rows[0], l.rows[1], &format!("{} - {} slots", d.name, d.pack), l.rows[0] + l.rows[2]),
                // a block's window has no room for a pack not worn
                None if self.screen() != Screen::Inventory => {}
                None => {
                    head(p, l.rows[0], l.rows[1], "Pack");
                    let s = "No pack worn";
                    p.text(l.rows[0] + (l.rows[2] - hud::text_width(s)) / 2.0, l.rows[1] + l.rows[3] / 2.0 - 10.0, s, dim);
                    p.text_px(l.rows[0] + (l.rows[2] - 41.0 * hud::ADV * small) / 2.0, l.rows[1] + l.rows[3] / 2.0 + 18.0, "a basket or a pack in the Pack slot opens rows", [0.55, 0.62, 0.7, 0.6], small);
                }
            }
            rule(p, l.hot[0], l.hot[1], "Hotbar", l.hot[0] + l.hot[2]);
            if l.own[2] > 0.0 {
                p.rect(l.own[0], l.own[1], l.own[2], l.own[3], INSET, 0);
                edge(p, l.own, [CYAN[0], CYAN[1], CYAN[2], 0.18]);
            }
            self.top_draw(p, l, season, pointer);
            self.viewer_draw(p, l, season, pointer);
        }
        // the inventory's own parts: the ape, the pile, the worn slot with health and hunger
        if self.screen() == Screen::Inventory {
            self.ape_draw(p, l, season);
            head(p, l.ground[0], l.ground[1], "On the ground");
            if self.pile_near().is_none() {
                p.text_px(l.ground[0], l.ground[1] + 4.0, "Nothing near", [0.55, 0.62, 0.7, 0.6], small);
            }
            // the worn slot's heading, and health and hunger beside it
            let wb = l.spots.iter().find(|s| (s.0, s.1 as usize) == (Holder::Ape, items::WORN)).map(|s| s.2).unwrap_or_default();
            head(p, wb[0], wb[1], "Pack");
            let max = engine::vitals::MAX;
            p.text_px(wb[0] + SIZE + 14.0, wb[1] + 8.0, &format!("Health {}/{max}", self.vitals.0), hud::HEALTH, small);
            p.text_px(wb[0] + SIZE + 14.0, wb[1] + 30.0, &format!("Hunger {}/{max}", self.vitals.1), hud::HUNGER, small);
            p.text_px(wb[0] + SIZE + 14.0, wb[1] + 52.0, &format!("Thirst {}/{max}", self.vitals.2), hud::THIRST, small);
        }
        let mut hover = None;
        for &(h, i, b) in &l.spots {
            let lit = inside(b, pointer);
            let on = (h, i as usize) == (Holder::Ape, self.slot);
            // a grid cell the last Fill found nothing for, while it is still empty: red
            let lacks = h == Holder::Ape && (i as usize) >= CRAFT_AT && self.lack.contains(&(i as usize - CRAFT_AT)) && self.slot_at(h, i).is_none();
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
            let mut st = self.slot_at(h, i);
            if let (Some((fh, fi, n)), Some(s)) = (self.lifted, st.as_mut()) {
                if (fh, fi) == (h, i) && h != Holder::Grid {
                    s.n = s.n.saturating_sub(n);
                }
            }
            if let Some(s) = st.filter(|s| s.n > 0) {
                let pop = if lit { 3.0 } else { 0.0 };
                self.icon(p, s, b[0] + 6.0 - pop, b[1] + 6.0 - pop, 40.0 + 2.0 * pop, season, h != Holder::Grid);
                if lit {
                    hover = Some((h, s, b));
                }
            }
        }
        if let Some((fh, fi, n)) = self.lifted {
            if let Some(s) = self.slot_at(fh, fi) {
                self.icon(p, Stack { n, ..s }, pointer.0 - 20.0, pointer.1 - 20.0, 40.0, season, true);
            }
        } else if let Some((h, s, b, room)) = hover.map(|(h, s, b)| (h, s, b, l.panel)).or_else(|| {
            // an item of the viewer (marked Ground: no slot holds it): its name and what a click does, beside it
            l.list.iter().find(|v| inside(v.1, pointer)).map(|&(id, b)| (Holder::Ground, Stack::new(id, 1), b, [0.0, 0.0, p.w, p.h]))
        }).or_else(|| {
            // an item on the viewer's card (JEI's): the same, a click its recipes
            self.card_slots(l).into_iter().find(|v| inside(v.0, pointer)).map(|v| (Holder::Ground, Stack::new(v.1, v.2), v.0, [0.0, 0.0, p.w, p.h]))
        }) {
            let name = ITEMS.name(s.item);
            let on_card = self.card_slots(l).iter().any(|v| inside(v.0, pointer));
            self.guide.hovered.set(Some(s.item));
            let guide = self.guide_tip(s.item);
            let more = if h == Holder::Ground {
                Some(match (self.crafting() || on_card, RECIPES.making(s.item).is_some() || RECIPES.work_making(s.item).is_some()) {
                    (false, _) => "Click: a stack  Right: one  Shift: to the slots".to_string(),
                    (true, true) => "Click: recipes  Right: uses".to_string(),
                    (true, false) => "Click: where it comes from  Right: uses".to_string(),
                })
            } else {
                tip(h, s)
            };
            // the row's own lines (its `tip`, each in its colour), then what the slot says
            let lines: Vec<([f32; 4], &str)> = ITEMS.tip(s.item).iter().map(|t| items::tip_line(t)).map(|(c, t)| ([c[0], c[1], c[2], 1.0], t)).chain(more.as_deref().map(|m| (wear_colour(s).unwrap_or(dim), m))).chain(guide.as_deref().map(|g| ([1.0, 0.82, 0.35, 1.0], g))).collect();
            let w = lines.iter().map(|l| l.1.chars().count() as f32 * hud::ADV * small).fold(hud::text_width(name), f32::max) + 20.0;
            let th = hud::LINE + 8.0 + 16.0 * lines.len() as f32;
            let (x, y) = tip_place(b, w, th, room);
            hud::glass(p, x, y, w, th);
            // edged in its row's first coloured line's colour (the accent when it has none)
            let tint = lines.iter().map(|l| l.0).find(|c| *c != dim && c[..3] != items::TIP_COLOURS[0].1).unwrap_or(CYAN);
            edge(p, [x - 1.0, y - 1.0, w + 2.0, th + 2.0], [tint[0], tint[1], tint[2], 0.45]);
            p.rect(x, y, 2.0, th, tint, 0);
            p.text(x + 10.0, y + 5.0, name, [0.97, 0.97, 0.97, 1.0]);
            for (k, (c, m)) in lines.iter().enumerate() {
                p.text_px(x + 10.0, y + hud::LINE + 4.0 + 16.0 * k as f32, m, *c, small);
            }
        }
        for (k, h) in hint_lines(self.screen(), l.hint[2] + 0.5).iter().enumerate() {
            p.text_px(l.hint[0], l.hint[1] + k as f32 * 10.0 * HINT_PX, h, [0.62, 0.72, 0.82, 0.8], HINT_PX);
        }
    }

    /// A window's crafting part: the grid's heading, its arrow and output (what the cells hold now); a furnace's
    /// window instead (`furnace_draw`). A new block window's kind draws its top part here.
    fn top_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], hud::SMALL);
        let (small, dim) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9]);
        if self.furnace.is_some() {
            return self.furnace_draw(p, l, season, pointer);
        }
        if self.chest.is_some() {
            return head(p, l.craft[0], l.craft[1], "Holds");
        }
        let three = self.bench.is_some();
        head(p, l.craft[0], l.craft[1], if three { "Craft 3 x 3" } else { "Craft 2 x 2" });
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

    /// The recipe viewer docked at the right (ADR 0140; the developer, 2026-11-17: on the right, opaque): its
    /// title, the search, the items, and the recipe of the one clicked with its Fill button (none at a furnace) and
    /// its lines under it.
    /// shortcut: a "hold to analyze" explainer for complicated items would stand in the recipe's lines.
    fn viewer_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        let (small, dim) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9]);
        let faint = [0.55, 0.62, 0.7, 0.6];
        let three = self.bench.is_some();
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
        let s = l.search;
        p.rect(s[0], 13.0, 3.0, 24.0, CYAN, 0);
        p.text_px(s[0] + 14.0, 13.0, if self.crafting() { "RECIPES" } else { "ITEMS" }, [1.0; 4], hud::PX * 1.5);
        // how many the search finds, at the title's right
        let all = self.dock_items().len();
        let count = format!("{all}");
        p.text_px(s[0] + s[2] - count.len() as f32 * hud::ADV * small, 21.0, &count, dim, small);
        // the search field (lit while it takes the keys), the items
        let on = self.inv_tab == SEARCH;
        p.rect(s[0], s[1], s[2], s[3], [0.01, 0.03, 0.06, 1.0], 0);
        edge(p, s, if on { CYAN } else { [1.0, 1.0, 1.0, 0.16] });
        let q = &self.inv_query;
        let caret = self.start.elapsed().as_millis() / 500 % 2 == 0;
        if q.is_empty() && !on {
            p.text_px(s[0] + 8.0, s[1] + 8.0, "Search...", dim, hud::PX);
        } else {
            p.text_px(s[0] + 8.0, s[1] + 8.0, &if on && caret { format!("{q}_") } else { q.clone() }, [1.0; 4], hud::PX);
        }
        for &(id, b) in &l.list {
            let lit = inside(b, pointer) || self.recipe_view.item == Some(id);
            p.rect(b[0], b[1], b[2], b[3], if lit { [0.15, 0.23, 0.32, 1.0] } else { [0.035, 0.055, 0.085, 1.0] }, 0);
            edge(p, b, if self.recipe_view.item == Some(id) { CYAN } else { [1.0, 1.0, 1.0, if RECIPES.making(id).is_some() || RECIPES.work_making(id).is_some() { 0.2 } else { 0.07 }] });
            self.icon(p, Stack::new(id, 1), b[0] + 4.0, b[1] + 4.0, VSIZE - 8.0, season, false);
        }
        if l.list.is_empty() {
            p.text_px(l.view[0], l.view[1] + 8.0, &format!("Nothing named '{q}'"), dim, small);
        }
        // a thin scrollbar in the margin right of the items, when they do not all fit
        let rows = all.div_ceil(l.cols).max(1);
        if rows > l.vrows {
            let v = l.view;
            let track = [v[0] + v[2] + 5.0, v[1], 3.0, v[3]];
            p.rect(track[0], track[1], track[2], track[3], [1.0, 1.0, 1.0, 0.06], 0);
            let shown = l.vrows as f32 / rows as f32;
            let at = (self.dock_from() as f32 / rows as f32).min(1.0 - shown);
            p.rect(track[0], track[1] + track[3] * at, track[2], (track[3] * shown).max(10.0), [CYAN[0], CYAN[1], CYAN[2], 0.8], 0);
        }
        // the card shown (JEI's, 2026-11-26): the Recipes and Uses tabs and the pages in the heading's row; the
        // inputs, the arrow, the output with the station over it; red where the slots hold none of a cell's items;
        // its lines under it, Back at the right of the first
        let pt = l.pattern;
        p.rect(pt[0], pt[1] - HEAD - 8.0, l.text[2], 1.0, [CYAN[0], CYAN[1], CYAN[2], 0.25], 0);
        let button = |p: &mut hud::Paint, b: [f32; 4], s: &str, on: bool, ink: [f32; 4]| {
            let lit = inside(b, pointer);
            p.rect(b[0], b[1], b[2], b[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.05, 0.08, 0.12, 1.0] }, 0);
            edge(p, b, if on { CYAN } else { [1.0, 1.0, 1.0, 0.14] });
            p.text_px(b[0] + 6.0, b[1] + (b[3] - 8.0 * CARD_PX) / 2.0, s, ink, CARD_PX);
        };
        let cards = self.recipe_view.cards();
        for (k, (b, s)) in l.card_tabs.iter().zip(["Recipes", "Uses"]).enumerate() {
            let on = self.recipe_view.item.is_some() && self.recipe_view.uses == (k == 1);
            button(p, *b, s, on, if on { [1.0; 4] } else { dim });
        }
        if cards.len() > 1 {
            for (b, s) in l.pages.iter().zip(["<", ">"]) {
                button(p, *b, s, false, [1.0; 4]);
            }
            let n = format!("{}/{}", self.recipe_view.page.min(cards.len() - 1) + 1, cards.len());
            let mid = (l.pages[0][0] + l.pages[0][2] + l.pages[1][0]) / 2.0;
            p.text_px(mid - n.len() as f32 * hud::ADV * CARD_PX / 2.0, l.pages[0][1] + 6.0, &n, dim, CARD_PX);
        }
        let mut lines: Vec<(String, [f32; 4])> = Vec::new();
        // Fill: none at a furnace; dim for a furnace's work, or while the recipe needs the bench and only the 2 x 2 is open
        let mut fill = Some(false);
        match (self.recipe_view.item, self.recipe_view.card()) {
            (None, _) => {
                lines.push(("Click an item for its recipes, right click for its uses".into(), faint));
                fill = None;
            }
            (Some(item), None) => {
                lines.push((ITEMS.name(item).into(), [1.0; 4]));
                lines.push((if self.recipe_view.uses { "used in no recipe yet".into() } else { source(item) }, dim));
                fill = None;
            }
            (Some(_), Some(card)) => {
                // named by what the card makes (on the Uses tab not the item shown, which is one of its inputs)
                let out = match card {
                    Card::Craft(k) => RECIPES.rows[k].out.0,
                    Card::Work(k) => RECIPES.works[k].out.0,
                };
                lines.push((ITEMS.name(out).into(), [1.0; 4]));
                // the grid's squares (a work's: its first row), the arrow, the output's square lit
                let n = if matches!(card, Card::Craft(_)) { 9 } else { 3 };
                for b in &l.cells[..n] {
                    p.rect(b[0], b[1], b[2], b[3], [0.07, 0.1, 0.15, 1.0], 0);
                    edge(p, *b, [1.0, 1.0, 1.0, 0.1]);
                }
                let o = l.out_card;
                let (ax, ay) = (pt[0] + pt[2] + 6.0, o[1] + o[3] / 2.0);
                p.rect(ax, ay - 1.0, 16.0, 2.0, CYAN, 0);
                for k in 0..4 {
                    let k = k as f32;
                    p.rect(ax + 16.0 + k * 1.5, ay - 5.0 + k * 1.25, 1.5, 10.0 - k * 2.5, CYAN, 0);
                }
                p.rect(o[0], o[1], o[2], o[3], [0.1, 0.15, 0.21, 1.0], 0);
                edge(p, o, [CYAN[0], CYAN[1], CYAN[2], 0.6]);
                for (b, i, n, lacks) in self.card_slots(l) {
                    if lacks {
                        p.rect(b[0], b[1], b[2], b[3], RED, 0);
                    }
                    if b == l.station {
                        p.rect(b[0], b[1], b[2], b[3], [0.05, 0.08, 0.12, 1.0], 0);
                        edge(p, b, [1.0, 1.0, 1.0, 0.25]);
                    }
                    // the count where more than one; no wear bar (a tool on a card is new)
                    self.icon(p, Stack::new(i, n), b[0] + 2.0, b[1] + 2.0, PSIZE - 4.0, season, n > 1);
                }
                match card {
                    Card::Craft(k) => {
                        let r = &RECIPES.rows[k];
                        let need = r.bench() && !three;
                        lines.push((if need { "Needs a workbench" } else if r.bench() { "At a workbench" } else { "By hand, 2 x 2" }.into(), if need { [1.0, 0.55, 0.45, 0.95] } else { faint }));
                        fill = Some(!need);
                    }
                    Card::Work(k) => {
                        let w = &RECIPES.works[k];
                        let at = RECIPES.furnaces.iter().filter(|f| f.top >= w.heat).map(|f| ITEMS.name(f.block)).next();
                        let line = at.map_or("No furnace gets this hot yet".into(), |at| format!("In a {at}{}", if w.mould.is_some() { ", the mould kept" } else { "" }));
                        lines.push((format!("{:.0} °C, {:.0} s", w.heat, w.secs), glow_colour(w.heat)));
                        lines.push((line, if at.is_some() { dim } else { [1.0, 0.55, 0.45, 0.95] }));
                    }
                }
            }
        }
        if self.recipe_view.can_go_back() {
            button(p, l.back, "< Back", false, [1.0; 4]);
        }
        let cols = (l.text[2] / (hud::ADV * small)) as usize;
        let shown = lines.iter().flat_map(|(s, c)| wrap(s, cols).into_iter().map(move |w| (w, *c))).take(TEXT_LINES);
        for (k, (s, c)) in shown.enumerate() {
            p.text_px(l.text[0], l.text[1] + k as f32 * TEXT_LH, &s, c, small);
        }
        let f = l.fill;
        let (Some(live), true) = (fill, f[2] > 0.0) else { return };
        let lit = live && inside(f, pointer);
        hud::cut(p, f[0], f[1], f[2], f[3], if !live { [0.09, 0.12, 0.17, 1.0] } else if lit { CYAN } else { [0.16, 0.22, 0.3, 1.0] });
        let label = "Fill";
        let lx = f[0] + (f[2] - hud::text_width(label)) / 2.0;
        if lit {
            p.text_flat(lx, f[1] + 8.0, label, [0.01, 0.06, 0.12, 1.0], hud::PX);
        } else {
            p.text_px(lx, f[1] + 8.0, label, if live { [0.9, 0.95, 1.0, 1.0] } else { [0.5, 0.55, 0.6, 0.5] }, hud::PX);
        }
    }

    /// A furnace's window in the grid's room (ADR 0141): its slots' headings, the arrow to what comes out
    /// filling with the work done, the fire's seconds and the heat as a number and a bar marked where the work
    /// needs it, and the casts to choose from (the chosen one lit, its ingots under it).
    fn furnace_draw(&self, p: &mut hud::Paint, l: &Layout, season: (f64, f64), pointer: (f32, f32)) {
        use engine::furnace::{FUEL, IN, IN2, MOULD};
        let head = |p: &mut hud::Paint, x: f32, y: f32, s: &str| p.text_px(x, y - 18.0, &s.to_uppercase(), [CYAN[0], CYAN[1], CYAN[2], 0.85], hud::SMALL);
        let (small, dim, faint) = (hud::SMALL, [0.55, 0.62, 0.7, 0.9], [0.55, 0.62, 0.7, 0.6]);
        let (Some((_, f)), Some((def, casts))) = (self.furnace.as_ref(), self.furnace_def()) else { return };
        let spot = |k: usize| l.spots.iter().find(|s| matches!(s.0, Holder::Furnace(_)) && s.1 as usize == k).map_or([0.0; 4], |s| s.2);
        let (i, j, m, u) = (spot(IN), spot(IN2), spot(MOULD), spot(FUEL));
        head(p, i[0], i[1], "In (two to alloy)");
        head(p, m[0], m[1], "Mould");
        head(p, l.out[0], l.out[1], "Out");
        head(p, u[0], u[1], "Fuel");
        let want = f.wants(def, &RECIPES);
        // the arrow from the second input to what comes out, filling with the work's seconds
        let (ax, ay, aw) = (j[0] + SIZE + 12.0, i[1] + SIZE / 2.0, l.out[0] - 22.0 - (j[0] + SIZE + 12.0));
        p.rect(ax, ay - 2.0, aw, 4.0, [1.0, 1.0, 1.0, 0.1], 0);
        let done = want.map_or(0.0, |w| (f.work / w.secs).clamp(0.0, 1.0));
        p.rect(ax, ay - 2.0, aw * done, 4.0, [1.0, 0.6, 0.25, 0.95], 0);
        for k in 0..5 {
            let k = k as f32;
            p.rect(ax + aw + k * 1.6, ay - 6.0 + k * 1.2, 1.6, 12.0 - k * 2.4, if done >= 1.0 { [1.0, 0.6, 0.25, 0.95] } else { [CYAN[0], CYAN[1], CYAN[2], 0.6] }, 0);
        }
        let doing = match want {
            Some(w) if f.heat >= w.heat => format!("Working {:.0} %", done * 100.0),
            Some(w) => format!("Needs {:.0} °C", w.heat),
            None if f.slots[IN].or(f.slots[IN2]).is_some_and(|s| RECIPES.works.iter().any(|w| w.mould.is_some() && w.input.0 == s.item)) => "Choose a cast below".into(),
            None => "Nothing to work".into(),
        };
        // under the in and mould slots: beside the arrow it ran over the out slot and the window's edge
        // working: green; too cold for the work: red
        let doing_c = match want {
            Some(w) if f.heat >= w.heat => [0.55, 0.9, 0.5, 1.0],
            Some(_) => [1.0, 0.55, 0.45, 1.0],
            None => dim,
        };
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
        p.text_px(u[0] + SIZE + 14.0, u[1] + 6.0, &fire, fire_c, small);
        p.text_px(u[0] + SIZE + 14.0, u[1] + 26.0, &format!("{:.0} °C", f.heat), glow_colour(f.heat), small);
        // the heat's bar, marked at what the work needs
        let h = l.heat;
        p.rect(h[0], h[1], h[2], h[3], [1.0, 1.0, 1.0, 0.08], 0);
        let share = |c: f32| ((c - engine::furnace::AIR_C) / (def.top - engine::furnace::AIR_C)).clamp(0.0, 1.0);
        p.rect(h[0], h[1], h[2] * share(f.heat), h[3], [1.0, 0.45 + 0.25 * share(f.heat), 0.2, 0.95], 0);
        if let Some(w) = want {
            let x = h[0] + h[2] * share(w.heat);
            p.rect(x - 1.0, h[1] - 4.0, 2.0, h[3] + 8.0, [1.0; 4], 0);
            p.text_px((x - 50.0).max(h[0]), h[1] - 16.0, &format!("{:.0} °C", w.heat), glow_colour(w.heat), small);
        }
        // the casts, each shape once, drawn as the row the metal in an input slot would run (else the first)
        let chosen = f.choice.as_deref().and_then(|c| RECIPES.shape(c));
        let metal = |c: &'static engine::recipes::Work| {
            RECIPES.casts(def.top).find(|w| w.shape == c.shape && [IN, IN2].iter().any(|&k| f.slots[k].is_some_and(|s| s.item == w.input.0))).unwrap_or(c)
        };
        for (k, (c, b)) in casts.iter().zip(&l.casts).enumerate() {
            let on = chosen.is_some() && chosen == c.shape.as_deref();
            let lit = inside(*b, pointer);
            p.rect(b[0], b[1], b[2], b[3], if on { [0.17, 0.24, 0.33, 1.0] } else if lit { [0.12, 0.17, 0.24, 1.0] } else { [0.07, 0.1, 0.15, 0.9] }, 0);
            edge(p, *b, if on { CYAN } else { [1.0, 1.0, 1.0, 0.14] });
            self.icon(p, Stack::new(metal(c).out.0, 1), b[0] + 4.0, b[1] + 4.0, VSIZE - 8.0, season, false);
            if k == 0 {
                head(p, b[0], b[1], "Cast (click to choose)");
            }
        }
        if let Some(c) = casts.iter().find(|c| chosen.is_some() && chosen == c.shape.as_deref()).map(|c| metal(c)) {
            p.text_px(l.casts[0][0], l.casts[0][1] + VSIZE + 6.0, &format!("{}: {} ingots", ITEMS.name(c.out.0), c.input.1), dim, small);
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
        // shortcut: the pack is a block of its look's colour behind the shoulders, placed by the ape's proportions;
        // a model of each pack, worn, when packs get their own
        let pack = self.inv.get(items::WORN).copied().flatten().and_then(|s| Some((BLOCKS.get(ITEMS.look(s.item))?, ITEMS.get(s.item)?.pack)));
        let pack = pack.map(|(d, n)| (crate::gpu::shown(d, season).0, n as f32 / COLS as f32));
        if let Some((c, rows)) = pack {
            // the pack behind it, larger the more rows it opens, standing out over and beside the shoulders
            // wider than the shoulders (the body is half the picture wide) and over them, so it shows from the front
            let (pw, top) = (size * (0.6 + 0.04 * rows), y + size * (0.25 - 0.02 * rows));
            p.rect(cx - pw / 2.0, top, pw, size * 0.34, [c[0] * 0.75, c[1] * 0.75, c[2] * 0.75, 1.0], 0);
            p.rect(cx - pw / 2.0, top, pw, 4.0, [c[0], c[1], c[2], 1.0], 0);
        }
        fig.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x, y, size);
        if let Some((c, _)) = pack {
            // its two straps over the chest
            for sx in [0.4, 0.57] {
                p.rect(x + size * sx, y + size * 0.31, 6.0, size * 0.22, [c[0] * 0.55, c[1] * 0.55, c[2] * 0.55, 1.0], 0);
            }
        }
        if let Some(s) = self.inv.get(self.slot).copied().flatten() {
            self.icon(p, Stack { n: 1, ..s }, x + size * 0.12, y + size * 0.55, 34.0, season, false);
        }
    }

    /// A stack's look in a square of `size` at (x, y): its model's picture when it has one by its name (ADR
    /// 0113), else the cube of its block (an item: of the block it looks like, with a mark of the accent in its
    /// corner); its count over one when `count`, or a tool's wear.
    fn icon(&self, p: &mut hud::Paint, s: Stack, x: f32, y: f32, size: f32, season: (f64, f64), count: bool) {
        self.look_of(p, s.item, x, y, size, season);
        if let Some(left) = crate::play::wear(s).filter(|_| count) {
            hud::wear_bar(p, x + 2.0, y + size, size - 4.0, left);
        } else if count && s.n > 1 {
            let t = s.n.to_string();
            let px = hud::SMALL;
            p.text_px(x + size + 2.0 - t.len() as f32 * hud::ADV * px, y + size + 4.0 - 8.0 * px, &t, [1.0; 4], px);
        }
    }

    /// `item`'s look in a square of `size` at (x, y), for the inventory and the hotbar alike (`look`).
    /// Its rects are kept (`hud::Looks`) by all they are made from: the item, its block's colours this season,
    /// the textures and models loaded, the square's and the screen's size. A seasonal block's colour drifts every
    /// frame of the year: it is made again when a colour has moved by 1/4096 (a sixteenth of a step of the
    /// screen's 8 bits), not every frame.
    pub(crate) fn look_of(&self, p: &mut hud::Paint, item: u16, x: f32, y: f32, size: f32, season: (f64, f64)) {
        let (colour, side, pattern) = BLOCKS.get(ITEMS.look(item)).map_or(([0.0; 3], [0.0; 3], 0), |d| crate::gpu::shown(d, season));
        let two = |a: f32, b: f32| a.to_bits() as u64 | (b.to_bits() as u64) << 32;
        let step = |a: f32, b: f32| two((a * 4096.0).round(), (b * 4096.0).round());
        let key = [
            item as u64 | (pattern as u64) << 16,
            step(colour[0], colour[1]),
            step(colour[2], side[0]),
            step(side[1], side[2]),
            crate::gpu::PAINT_GEN.load(Ordering::Relaxed),
            self.models.gen,
            two(size, p.w),
            p.h.to_bits() as u64,
        ];
        self.looks.borrow_mut().draw(key, p, x, y, |q| self.look_at(q, item, 0.0, 0.0, size, season));
    }

    /// `look_of`, drawn: the reference its kept rects are made from.
    fn look_at(&self, p: &mut hud::Paint, item: u16, x: f32, y: f32, size: f32, season: (f64, f64)) {
        let block = (item < items::ITEM_BASE).then(|| BLOCKS.get(item)).flatten();
        match look(item, block, &|n| self.models.picture(n, 0).is_some()) {
            Look::Model(name) => {
                // 1 px in from the square's edge: a picture is fitted to its own edges (flint fills it)
                if let Some(pic) = self.models.picture(name, 0) {
                    pic.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), x + 1.0, y + 1.0, size - 2.0);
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
    let axe = ITEMS.named("hand axe").unwrap();
    assert_eq!(look(axe, None, &|n| n == "hand axe"), Look::Model("hand axe"));
    assert_eq!(look(axe, None, &none), Look::Cube, "no picture yet: the cube of its look");
}

/// A one pixel edge round a box.
fn edge(p: &mut hud::Paint, b: [f32; 4], c: [f32; 4]) {
    p.rect(b[0], b[1], b[2], 1.0, c, 0);
    p.rect(b[0], b[1] + b[3] - 1.0, b[2], 1.0, c, 0);
    p.rect(b[0], b[1] + 1.0, 1.0, b[3] - 2.0, c, 0);
    p.rect(b[0] + b[2] - 1.0, b[1] + 1.0, 1.0, b[3] - 2.0, c, 0);
}

/// The tooltip's second line for stack `s` in a slot of `h`, when there is something to say: a tool's uses left,
/// what a pack opens worn, a stack's count against its size (creative's grid: the size).
fn tip(h: Holder, s: Stack) -> Option<String> {
    if let (Some(t), Some(left)) = (items::tool(Some(s)), items::left(Some(s))) {
        return Some(format!("Uses left: {left} / {}", t.uses));
    }
    if let Some(d) = ITEMS.get(s.item).filter(|d| d.pack > 0) {
        return Some(format!("Worn: +{} slots", d.pack));
    }
    let stack = ITEMS.stack(s.item);
    match h {
        _ if stack <= 1 => None,
        Holder::Grid => Some(format!("Stacks to {stack}")),
        _ => Some(format!("Stack: {} / {stack}", s.n)),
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
fn glow_colour(c: f32) -> [f32; 4] {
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
            let l = layout(lw, lh, screen, (&[], 0), (&[], 0, 8), items::ROWS_AT, None);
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
fn a_tooltip_says_a_tools_uses_and_what_a_pack_opens() {
    let axe = ITEMS.named("hand axe").unwrap();
    let pack = ITEMS.named("frame pack").unwrap();
    let granite = ITEMS.named("granite").unwrap();
    assert_eq!(tip(Holder::Ape, Stack { payload: 6, ..Stack::new(axe, 1) }).as_deref(), Some("Uses left: 34 / 40"));
    assert_eq!(wear_colour(Stack { payload: 6, ..Stack::new(axe, 1) }).map(|c| c[1]), Some(0.9), "most left: green");
    assert_eq!(wear_colour(Stack { payload: 36, ..Stack::new(axe, 1) }).map(|c| c[0]), Some(1.0), "4 of 40: red");
    assert!(wear_colour(Stack::new(granite, 1)).is_none());
    assert!(glow_colour(300.0)[1] < glow_colour(1000.0)[1] && glow_colour(2000.0)[2] > 0.8);
    assert_eq!(tip(Holder::Ape, Stack::new(pack, 1)).as_deref(), Some("Worn: +27 slots"));
    assert_eq!(tip(Holder::Ape, Stack::new(granite, 12)), Some(format!("Stack: 12 / {}", ITEMS.stack(granite))));
    assert_eq!(tip(Holder::Grid, Stack::new(granite, 64)), Some(format!("Stacks to {}", ITEMS.stack(granite))));
}

/// The red of a grid cell, or a pattern's cell, whose item the slots lack.
const RED: [f32; 4] = [0.5, 0.1, 0.09, 0.9];

/// Fill (ADR 0140): the moves, (from, to, n) within the ape's slots in order, that lay one make of
/// `r` in the grid from its top left: first what lies in a cell the pattern does not want there goes back into the
/// usable slots, then one of a wanted item from them into each pattern cell not holding one already. Also the cells
/// whose items the slots lack (nothing is moved for them). None when `r` needs the bench and only the 2 x 2 is open.
pub(crate) fn fill_plan(slots: &[Slot], r: &Recipe, three: bool) -> Option<(Vec<(usize, usize, u16)>, Vec<usize>)> {
    if r.bench() && !three {
        return None;
    }
    let want = |k: usize| (k / 3 < r.h && k % 3 < r.w).then(|| r.cells[k / 3 * r.w + k % 3].as_ref()).flatten();
    let (mut s, mut moves, mut lack) = (slots.to_vec(), Vec::new(), Vec::new());
    for k in 0..CRAFT {
        let at = CRAFT_AT + k;
        let Some(st) = s[at].filter(|st| !want(k).is_some_and(|any| any.contains(&st.item))) else { continue };
        let room = |t: Slot| t.is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n + st.n <= ITEMS.stack(t.item));
        let to = items::usable(&s).find(|&j| room(s[j])).or_else(|| items::usable(&s).find(|&j| s[j].is_none()));
        if let Some(j) = to.filter(|&j| items::shift(&mut s, at, None, j, st.n)) {
            moves.push((at, j, st.n));
        }
    }
    for k in 0..CRAFT {
        let Some(any) = want(k).filter(|_| s[CRAFT_AT + k].is_none()) else { continue };
        match items::usable(&s).find(|&j| s[j].is_some_and(|t| any.contains(&t.item))) {
            Some(j) if items::shift(&mut s, j, None, CRAFT_AT + k, 1) => moves.push((j, CRAFT_AT + k, 1)),
            _ => lack.push(k),
        }
    }
    Some((moves, lack))
}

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
    // no stick: the head goes in, the stick's cell is lacking
    let mut s = items::ape();
    items::give(&mut s, Stack::new(id("copper pick head"), 1));
    assert_eq!(fill_plan(&s, pick, false), Some((vec![(0, CRAFT_AT, 1)], vec![3])));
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

/// Where an item with no recipe comes from, when the data knows: knapped from a stone, held in a block dug, left
/// by digging rock; else only that it has no recipe.
fn source(item: u16) -> String {
    if let Some(from) = ITEMS.all().find(|&i| ITEMS.get(i).and_then(|d| d.knap).is_some_and(|k| k.0 == item)) {
        return format!("no recipe: knapped from {} on rock", ITEMS.name(from));
    }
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
    assert_eq!(source(ITEMS.named("hand axe").unwrap()), "no recipe: knapped from flint on rock");
    assert_eq!(source(ITEMS.named("flint").unwrap()), "no recipe: found digging gravel");
    assert_eq!(source(ITEMS.named("granite rubble").unwrap()), "no recipe: left by digging granite");
    assert_eq!(source(ITEMS.named("stick").unwrap()), "no recipe");
}

use hud::CYAN;

/// JEI's viewer (the developer, 2026-11-26: "have it be like the JEI mod"): an item's recipes are every way it is
/// made, grid and furnace alike; its uses every recipe that takes it in, as a metal or as the mould.
#[test]
fn an_item_shows_every_recipe_and_every_use() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let ingot = recipes_of(id("copper ingot"));
    assert!(ingot.len() >= 4 && ingot.iter().all(|c| matches!(c, Card::Work(_))), "copper's four melts: {ingot:?}");
    let pick = recipes_of(id("copper pick"));
    assert!(matches!(pick[..], [Card::Craft(k)] if RECIPES.rows[k].name == "copper pick"), "{pick:?}");
    let uses = uses_of(id("copper ingot"));
    let work = |c: &Card| match c {
        Card::Work(k) => Some(RECIPES.works[*k].name.as_str()),
        Card::Craft(_) => None,
    };
    assert!(uses.iter().filter_map(work).any(|n| n == "bronze") && uses.iter().filter_map(work).any(|n| n == "cast pick head"), "{uses:?}");
    let mould = uses_of(id("clay mould"));
    assert!(mould.iter().filter_map(work).any(|n| n == "cast pick head"), "the mould's uses: {mould:?}");
    let head = uses_of(id("copper pick head"));
    assert!(head.iter().any(|c| matches!(c, Card::Craft(k) if RECIPES.rows[*k].name == "copper pick")), "{head:?}");
}

/// JEI's way through the cards: an ingredient clicked shows its own recipes, Back returns to the card it came
/// from, the pages turn round, and showing what is already shown changes nothing.
#[test]
fn the_viewer_goes_back_and_turns_pages() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut s = Shown::default();
    assert_eq!(s.card(), None);
    s.show(id("copper ingot"), false);
    let n = s.cards().len();
    s.turn(-1);
    assert_eq!(s.page, n - 1, "back from the first page is the last");
    s.turn(1);
    s.turn(1);
    assert_eq!(s.page, 1);
    s.show(id("copper ingot"), false);
    assert_eq!(s.page, 1, "the same view again keeps its page");
    s.show(id("copper ingot"), true);
    assert_eq!((s.uses, s.page), (true, 0));
    s.show(id("bronze ingot"), false);
    assert!(s.back() && (s.item, s.uses, s.page) == (Some(id("copper ingot")), true, 0));
    assert!(s.back() && (s.item, s.uses, s.page) == (Some(id("copper ingot")), false, 1), "back to the page it was on");
    assert!(!s.back(), "nothing further back");
}
