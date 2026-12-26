//! The settings screen (the developer, 2026-12-18: "make the settings menu better ... use more up on the screen ...
//! its not clear enough"): one panel in the journal's and Ponder's look, the pages as tabs along its top, the open
//! page's rows on the left (a label, its value in one column), and on the right what the lit row does, its options
//! and its default. Its rows are `App::page_rows`; their boxes are `menu_boxes`, so a click, the keys and the acts
//! (`next`, `go`, `nudge+`, `scroll:n`, `bind:`) work on it as on any menu.

use crate::app::App;
use crate::hud::{self, Paint};
use crate::menu::Menu;
use crate::settings::{self, Kind, Row, Settings, ACTS, DEFS, PAGES, S};

/// A row's height, the tabs' row and the top above it, the foot, the value column and its parts.
pub const ROW_H: f32 = 34.0;
const PAD: f32 = 16.0;
const TOP_H: f32 = 100.0;
const FOOT_H: f32 = 62.0;
const VALUE_W: f32 = 300.0;
const ARROW: f32 = 26.0;
const NUMBER_W: f32 = 76.0;
const KEY_W: f32 = 140.0;
const BAR_W: f32 = 10.0;

const GOLD: [f32; 4] = [1.0, 0.82, 0.35, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.97, 1.0];
const DIM: [f32; 4] = [0.58, 0.66, 0.74, 1.0];
const RED: [f32; 4] = [1.0, 0.42, 0.38, 1.0];

/// Where everything of the screen is on a UI `lw` x `lh`.
pub struct Layout {
    pub panel: [f32; 4],
    pub tabs: Vec<[f32; 4]>,
    pub done: [f32; 4],
    /// The rows' column and the help pane.
    pub list: [f32; 4],
    pub help: [f32; 4],
    /// How many rows the list shows at once.
    pub fit: usize,
    /// The foot's two lines' tops.
    pub foot: f32,
}

pub fn layout(lw: f32, lh: f32) -> Layout {
    // 88 % by 86 % of the window, nearer its edges on a small one
    let w = (lw * 0.88).max((lw - 24.0).min(1000.0)).floor();
    let h = (lh * 0.86).max((lh - 24.0).min(560.0)).floor();
    let (x, y) = (((lw - w) / 2.0).floor(), ((lh - h) / 2.0).floor());
    let inner = w - 3.0 * PAD;
    // the rows about 60 %, never so narrow a long label and a value do not fit side by side
    let rows_w = (inner * 0.62).max(624.0).min(inner - 280.0).floor();
    let (top, bottom) = (y + TOP_H, y + h - FOOT_H);
    let mut tx = x + PAD;
    let tabs = PAGES
        .iter()
        .map(|(name, _)| {
            let b = [tx, y + 52.0, hud::text_width(name) + 28.0, 34.0];
            tx += b[2] + 6.0;
            b
        })
        .collect();
    Layout {
        panel: [x, y, w, h],
        tabs,
        done: [x + w - PAD - 96.0, y + 12.0, 96.0, 30.0],
        list: [x + PAD, top, rows_w, bottom - top],
        help: [x + 2.0 * PAD + rows_w, top, inner - rows_w, bottom - top],
        fit: (((bottom - top) / ROW_H) as usize).max(3),
        foot: bottom + 12.0,
    }
}

impl Layout {
    /// The box of the `v`th row shown.
    pub fn row(&self, v: usize) -> [f32; 4] {
        [self.list[0], self.list[1] + v as f32 * ROW_H, self.list[2] - BAR_W - 4.0, ROW_H - 2.0]
    }
    pub fn tab_at(&self, at: (f32, f32)) -> Option<usize> {
        self.tabs.iter().position(|b| inside(*b, at))
    }
    /// The help pane's text: its width in characters and its height in lines.
    pub fn help_room(&self) -> (usize, usize) {
        (((self.help[2] - 2.0 * PAD) / (hud::ADV * hud::PX)) as usize, ((self.help[3] - 2.0 * PAD) / hud::LINE) as usize)
    }
}

pub fn inside(b: [f32; 4], p: (f32, f32)) -> bool {
    p.0 >= b[0] && p.0 < b[0] + b[2] && p.1 >= b[1] && p.1 < b[1] + b[3]
}

/// A row's value column.
fn value_box(b: [f32; 4]) -> [f32; 4] {
    [b[0] + b[2] - VALUE_W - 8.0, b[1], VALUE_W, b[3]]
}

/// A slider row's track and number, from its row's box (what `hud::slider_parts` is to the other menus).
pub fn slider_parts(b: [f32; 4]) -> ([f32; 4], [f32; 4]) {
    let v = value_box(b);
    ([v[0] + 8.0, v[1], v[2] - NUMBER_W - 24.0, v[3]], [v[0] + v[2] - NUMBER_W, v[1], NUMBER_W, v[3]])
}

/// The keys' two cells of a key row, at its right end (narrower than the value column: the actions' names are long).
fn key_cells(b: [f32; 4]) -> [[f32; 4]; 2] {
    let right = b[0] + b[2] - 8.0;
    [[right - 2.0 * KEY_W - 6.0, b[1] + 3.0, KEY_W, b[3] - 6.0], [right - KEY_W, b[1] + 3.0, KEY_W, b[3] - 6.0]]
}

/// Where a row's label must end: its value's left edge.
fn value_left(row: Row, b: [f32; 4]) -> f32 {
    if let Row::Key(_) = row { key_cells(b)[0][0] } else { value_box(b)[0] }
}

/// A click at `x` on row `row` with box `b` goes the other way: a stepped row's left arrow, or a key row's second key.
pub fn backward(row: Row, b: [f32; 4], x: f32) -> bool {
    match row {
        Row::Key(_) => x >= key_cells(b)[1][0],
        Row::Set(_) | Row::Resolution | Row::Preset => {
            let v = value_box(b);
            stepper(row) && x >= v[0] && x < v[0] + ARROW
        }
        _ => false,
    }
}

/// An on/off setting: drawn as a switch.
fn switch(s: S) -> bool {
    matches!(DEFS[s as usize].kind, Kind::Choice(c) if c == ["off", "on"])
}

/// A row drawn as `<  value  >`.
fn stepper(row: Row) -> bool {
    match row {
        Row::Set(s) => !switch(s) && !matches!(DEFS[s as usize].kind, Kind::Slider { .. }),
        Row::Resolution | Row::Preset => true,
        _ => false,
    }
}

/// A row's name on the screen.
pub fn row_label(row: Row) -> &'static str {
    match row {
        Row::Set(s) => DEFS[s as usize].label,
        Row::Resolution => "Resolution",
        Row::Preset => "Quality preset",
        Row::AutoPreset => "Best for this PC",
        Row::Key(a) => ACTS[a as usize].label,
        Row::KeyDefaults => "Default keys",
        Row::Search => "Search",
        Row::Group(g) => g,
    }
}

/// `s` cut to `cols` characters, ".." at its end where it was longer.
fn clip(s: &str, cols: usize) -> String {
    if s.chars().count() <= cols { s.to_string() } else { s.chars().take(cols.saturating_sub(2)).collect::<String>() + ".." }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The help pane's lines for `row`, wrapped to `cols`: its name, what it does, what it costs, its options (the
/// current one marked) and its default; each with its colour: 0 the name, 1 text, 2 dim, 3 the current option.
/// `now` is the row's value as the screen shows it (the PC's own words for the monitor, the sound device, the preset).
pub fn help_lines(row: Row, s: &Settings, now: &str, cols: usize) -> Vec<(String, u8)> {
    let mut out = vec![(row_label(row).to_string(), 0), (String::new(), 1)];
    let wrapped = |out: &mut Vec<(String, u8)>, text: &str, tone: u8| out.extend(hud::wrap(text, cols).into_iter().map(|l| (l, tone)));
    let text = match row {
        Row::Key(a) if s.clashes(a) => {
            let other = s.binds[a as usize].iter().flatten().find_map(|b| s.acts_of(*b).find(|o| *o != a)).map_or("", |o| ACTS[o as usize].label);
            format!("{} This key is also {other}'s: change one of them.", settings::help(row))
        }
        _ => settings::help(row).to_string(),
    };
    wrapped(&mut out, &text, 1);
    let gap = |out: &mut Vec<(String, u8)>| out.push((String::new(), 1));
    match row {
        Row::Set(x) => {
            if let Some(c) = settings::cost(x) {
                gap(&mut out);
                wrapped(&mut out, &format!("Cost: {c}"), 2);
            }
            gap(&mut out);
            let opts = settings::options(x);
            if let Kind::Slider { lo, hi, .. } = DEFS[x as usize].kind {
                out.push((format!("From {} to {}", settings::shown(x, lo), settings::shown(x, hi)), 2));
                out.push((format!("Now: {}", cap(now)), 3));
            } else if opts.is_empty() {
                out.push((clip(&format!("Now: {}", cap(now)), cols), 3));
            } else {
                for o in &opts {
                    out.push(if *o == now { (clip(&format!("> {}", cap(o)), cols), 3) } else { (clip(&format!("  {}", cap(o)), cols), 1) });
                }
            }
            out.push((String::new(), 1));
            out.push((clip(&format!("Default: {}", cap(&settings::shown(x, DEFS[x as usize].default))), cols), 2));
        }
        Row::Preset => {
            gap(&mut out);
            for o in settings::PRESETS.iter().chain(&["Custom"]) {
                out.push(if *o == now { (format!("> {o}"), 3) } else { (format!("  {o}"), 1) });
            }
            out.push(("Default: High".into(), 2));
        }
        Row::Key(a) => {
            gap(&mut out);
            let b = s.binds[a as usize];
            let name = |x: Option<settings::Bind>| x.map_or("none".to_string(), |x| x.label());
            out.push((format!("First key: {}", name(b[0])), 3));
            out.push((format!("Second key: {}", name(b[1])), 3));
            let d = ACTS[a as usize].binds;
            out.push((clip(&format!("Default: {}", d.iter().flatten().map(|x| x.label()).collect::<Vec<_>>().join(", ")), cols), 2));
        }
        Row::Resolution | Row::AutoPreset => {
            gap(&mut out);
            wrapped(&mut out, &format!("Now: {}", cap(now)), 3);
        }
        _ => {}
    }
    out
}

impl App {
    /// A row's value in the value column: words or a number, the PC's own for the monitor and the sound device.
    pub(crate) fn row_value(&self, row: Row) -> String {
        let s = &self.settings;
        match row {
            Row::Resolution if s.name(S::Display) == "windowed fullscreen" => format!("{}x{} (native)", crate::gpu::w(), crate::gpu::h()),
            Row::Resolution => format!("{}x{}", s.get(S::Width), s.get(S::Height)),
            Row::Set(S::SoundDevice) => {
                let names = self.audio.stats.devices.lock().unwrap();
                s.at(S::SoundDevice).checked_sub(1).and_then(|k| names.get(k)).cloned().unwrap_or_else(|| s.value_text(S::SoundDevice))
            }
            Row::Set(S::Monitor) => match s.at(S::Monitor).min(self.monitors().len()) {
                0 => s.value_text(S::Monitor),
                k => format!("{k} of {}", self.monitors().len()),
            },
            Row::Set(x) => s.value_text(x),
            Row::Preset => s.preset().map_or("Custom", |i| settings::PRESETS[i]).into(),
            Row::AutoPreset => format!("Use {}", settings::PRESETS[self.pc_preset().0]),
            Row::Key(a) => s.key_text(a),
            Row::Search => self.edit.as_ref().filter(|e| e.0 == 0).map_or(self.key_query.clone(), |e| e.1.clone()),
            Row::KeyDefaults => "Reset".into(),
            Row::Group(_) => String::new(),
        }
    }

    /// The preset this PC calls for, and the words for why.
    pub(crate) fn pc_preset(&self) -> (usize, String) {
        let (vram, threads) = crate::sys::pc_specs();
        let p = settings::preset_for(vram, threads);
        (p, format!("{} ({:.0} GB graphics memory, {threads} threads)", settings::PRESETS[p], vram / 1024.0))
    }

    /// The settings screen on page `page`, a frame (`scroll` already held to the rows); returns the shown rows' boxes
    /// (`menu_boxes`) and the lit one.
    pub(crate) fn settings_draw(&self, p: &mut Paint, page: usize, lw: f32, lh: f32, marks: Option<hud::Marks>) -> (Vec<[f32; 4]>, Option<usize>) {
        let l = layout(lw, lh);
        let rows = self.page_rows(page);
        let shown = rows.len().min(self.scroll + l.fit) - self.scroll;
        let boxes: Vec<[f32; 4]> = (0..shown).map(|v| l.row(v)).collect();
        let under = boxes.iter().position(|b| inside(*b, self.pointer));
        // the keyboard's row is the lit one until the pointer moves (the row typed into stays lit)
        let hover = match self.edit.as_ref().map(|e| e.0).or(self.sel) {
            Some(k) => k.checked_sub(self.scroll).filter(|v| *v < boxes.len()),
            None => under,
        };
        let solid = self.settings.on(S::Contrast);
        let [x, y, w, h] = l.panel;
        p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.02, 0.45], 0);
        hud::glass(p, x, y, w, h);
        hud::cut(p, x, y, w, h, [0.03, 0.05, 0.08, if solid { 0.97 } else { 0.75 }]);
        // the head: the title, Done, the tabs
        p.text_px(x + PAD, y + 14.0, "SETTINGS", hud::CYAN, hud::PX * 1.5);
        button(p, l.done, "Done", inside(l.done, self.pointer), false);
        for (k, b) in l.tabs.iter().enumerate() {
            button(p, *b, PAGES[k].0, inside(*b, self.pointer), k == page);
        }
        p.rect(x + PAD, l.list[1] - 8.0, w - 2.0 * PAD, 1.0, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.3], 0);
        // the rows
        let cols = |wide: f32| (wide / (hud::ADV * hud::PX)) as usize;
        for (v, b) in boxes.iter().enumerate() {
            let (k, row) = (self.scroll + v, rows[self.scroll + v]);
            let ty = b[1] + (b[3] - 8.0 * hud::PX) / 2.0 + 1.0;
            if let Row::Group(name) = row {
                hud::cut(p, b[0], b[1] + 4.0, b[2], b[3] - 4.0, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.12]);
                p.text(b[0] + 10.0, ty + 2.0, &name.to_uppercase(), hud::CYAN);
                continue;
            }
            let lit = hover == Some(v);
            if lit {
                hud::cut(p, b[0], b[1], b[2], b[3], [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.14]);
                p.rect(b[0], b[1] + 2.0, 3.0, b[3] - 4.0, GOLD, 0);
            } else if v % 2 == 1 {
                p.rect(b[0], b[1], b[2], b[3], [1.0, 1.0, 1.0, 0.025], 0);
            }
            let vb = value_box(*b);
            let label_cols = cols(value_left(row, *b) - b[0] - 24.0);
            let clash = matches!(row, Row::Key(a) if self.settings.clashes(a));
            let waiting = matches!(row, Row::Key(a) if self.rebind.map(|r| r.0) == Some(a));
            let label = if matches!(row, Row::Search | Row::KeyDefaults) { "" } else { row_label(row) };
            p.text(b[0] + 14.0, ty, &clip(label, label_cols), if clash { RED } else if lit { GOLD } else { WHITE });
            let value = self.row_value(row);
            match row {
                Row::Set(s) if switch(s) => {
                    let on = self.settings.on(s);
                    let sw = [vb[0] + vb[2] - 56.0, b[1] + 7.0, 48.0, b[3] - 14.0];
                    hud::cut(p, sw[0], sw[1], sw[2], sw[3], if on { [0.42, 0.86, 0.45, 0.9] } else { [0.3, 0.34, 0.4, 0.9] });
                    let knob = if on { sw[0] + sw[2] - sw[3] - 2.0 } else { sw[0] + 2.0 };
                    hud::cut(p, knob, sw[1] + 2.0, sw[3] - 4.0 + 2.0, sw[3] - 4.0, WHITE);
                    let word = if on { "On" } else { "Off" };
                    p.text(sw[0] - 12.0 - hud::text_width(word), ty, word, if on { WHITE } else { DIM });
                }
                Row::Set(s) if matches!(DEFS[s as usize].kind, Kind::Slider { .. }) => {
                    let (t, n) = slider_parts(*b);
                    let at = self.settings.slider(s).map_or(0.0, |v| v.0.clamp(0.0, 1.0));
                    let cy = t[1] + t[3] / 2.0;
                    p.rect(t[0], cy - 2.0, t[2], 4.0, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.25], 0);
                    p.rect(t[0], cy - 2.0, t[2] * at, 4.0, hud::CYAN, 0);
                    p.rect(t[0] + t[2] * at - 4.0, cy - 9.0, 8.0, 18.0, if lit { GOLD } else { WHITE }, 0);
                    let typing = self.edit.as_ref().filter(|e| e.0 == k);
                    let shown = typing.map_or(value.clone(), |e| e.1.clone());
                    hud::cut(p, n[0], n[1] + 4.0, n[2], n[3] - 8.0, [0.02, 0.04, 0.07, 0.9]);
                    if typing.is_some() {
                        hud::brackets(p, [n[0], n[1] + 4.0, n[2], n[3] - 8.0], 8.0, true, GOLD);
                        if let Some(m) = marks {
                            hud::field_marks(p, n[0] + 8.0, ty, hud::PX, &(0..shown.chars().count()).collect::<Vec<_>>(), 0, usize::MAX, m);
                        }
                    }
                    p.text(n[0] + 8.0, ty, &clip(&shown, 5), WHITE);
                }
                Row::Key(_) => {
                    let b2 = self.settings.binds[match row { Row::Key(a) => a as usize, _ => 0 }];
                    for (slot, (c, key)) in key_cells(*b).iter().zip(b2).enumerate() {
                        let waiting = waiting && self.rebind.map(|r| r.1) == Some(slot);
                        hud::cut(p, c[0], c[1], c[2], c[3], [0.02, 0.04, 0.07, 0.9]);
                        // (the middle button's name a letter shorter, so it fits its cell)
                        let word = if waiting { "press a key".to_string() } else { key.map_or("-".into(), |x| x.label().replace("Middle", "Wheel")) };
                        let word = clip(&word, cols(c[2]));
                        p.text(c[0] + (c[2] - hud::text_width(&word)) / 2.0, ty, &word, if waiting { GOLD } else if clash { RED } else { WHITE });
                    }
                }
                Row::Search => {
                    let f = [b[0] + 8.0, b[1] + 3.0, b[2] - 16.0, b[3] - 6.0];
                    hud::cut(p, f[0], f[1], f[2], f[3], [0.02, 0.04, 0.07, 0.9]);
                    let typing = self.edit.as_ref().is_some_and(|e| e.0 == k);
                    if typing {
                        hud::brackets(p, f, 8.0, true, GOLD);
                        if let Some(m) = marks {
                            hud::field_marks(p, f[0] + 10.0, ty, hud::PX, &(0..value.chars().count()).collect::<Vec<_>>(), 0, usize::MAX, m);
                        }
                    }
                    let (words, c) = if value.is_empty() && !typing { ("Search all settings and keys".to_string(), DIM) } else { (value.clone(), WHITE) };
                    p.text(f[0] + 10.0, ty, &clip(&words, cols(f[2] - 20.0)), c);
                }
                Row::KeyDefaults | Row::AutoPreset => {
                    let words = if row == Row::KeyDefaults { "Back to the default keys" } else { "" };
                    if !words.is_empty() {
                        p.text(b[0] + 14.0, ty, words, if lit { GOLD } else { WHITE });
                    }
                    let bw = hud::text_width(&value) + 28.0;
                    button(p, [vb[0] + vb[2] - bw, b[1] + 3.0, bw, b[3] - 6.0], &value, lit, false);
                }
                _ => {
                    // a choice: < value >, the arrows faint where it cannot change
                    let fixed = row == Row::Resolution && self.settings.name(S::Display) == "windowed fullscreen";
                    let arrow = if fixed { [0.4, 0.45, 0.5, 1.0] } else if lit { GOLD } else { hud::CYAN };
                    p.text(vb[0] + 6.0, ty, "<", arrow);
                    p.text(vb[0] + vb[2] - ARROW + 8.0, ty, ">", arrow);
                    let word = clip(&cap(&value), cols(vb[2] - 2.0 * ARROW - 4.0));
                    p.text(vb[0] + (vb[2] - hud::text_width(&word)) / 2.0, ty, &word, WHITE);
                }
            }
        }
        // a scroll bar where the rows do not all fit
        if rows.len() > l.fit {
            let [bx, by, bw, bh] = l.list;
            let (th, f) = (bh * l.fit as f32 / rows.len() as f32, self.scroll as f32 / (rows.len() - l.fit) as f32);
            p.rect(bx + bw - 6.0, by, 4.0, bh, [1.0, 1.0, 1.0, 0.06], 0);
            p.rect(bx + bw - 6.0, by + (bh - th) * f, 4.0, th, [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.6], 0);
        }
        // the help pane: the lit row's, or the page's own words
        let [hx, hy, hw, hh] = l.help;
        hud::cut(p, hx, hy, hw, hh, [0.0, 0.0, 0.0, 0.28]);
        let (hc, hl) = l.help_room();
        let lines = match hover.map(|v| rows[self.scroll + v]) {
            Some(Row::Group(_)) | None => {
                let mut out = vec![(PAGES[page].0.to_string(), 0), (String::new(), 1)];
                out.extend(hud::wrap(PAGES[page].1, hc).into_iter().map(|l| (l, 1)));
                out.push((String::new(), 1));
                out.extend(hud::wrap("Point at a row, or move to it with the arrow keys, to see what it does.", hc).into_iter().map(|l| (l, 2)));
                out
            }
            Some(row) => {
                let now = if row == Row::AutoPreset { self.pc_preset().1 } else { self.row_value(row) };
                help_lines(row, &self.settings, &now, hc)
            }
        };
        for (k, (line, tone)) in lines.iter().take(hl).enumerate() {
            let ly = hy + PAD + k as f32 * hud::LINE;
            match tone {
                0 => p.text_px(hx + PAD, ly - 2.0, line, hud::CYAN, hud::PX),
                3 => p.text(hx + PAD, ly, line, GOLD),
                2 => p.text(hx + PAD, ly, line, DIM),
                _ => p.text(hx + PAD, ly, line, WHITE),
            }
        }
        // the foot: how to change a value (what the page is for stands beside the rows)
        let fx = x + PAD;
        let key = hover.map_or(page == 3, |v| matches!(rows[self.scroll + v], Row::Key(_)));
        let how = if key { "Left click: first key  Right click: second  Wheel: scroll  Q/E: page  Esc: back" } else { "Click: next  Right click: previous  Wheel: scroll  Q/E: page  Esc: back" };
        let fc = cols(w - 2.0 * PAD);
        p.text(fx, l.foot + hud::LINE / 2.0, &clip(how, fc), [hud::CYAN[0], hud::CYAN[1], hud::CYAN[2], 0.85]);
        (boxes, hover)
    }

    /// A press on the settings screen's head: a tab opens its page, Done goes back. Whether it was one.
    pub(crate) fn settings_head_click(&mut self) -> bool {
        let (lw, lh) = self.ui_size();
        let l = layout(lw, lh);
        // a tab or Done clicked while typing keeps what was typed, as a click elsewhere does
        if self.edit.is_some() && (l.tab_at(self.pointer).is_some() || inside(l.done, self.pointer)) {
            self.submit();
        }
        if let Some(t) = l.tab_at(self.pointer) {
            self.set_menu(Some(Menu::Page(t)));
            // (the open page's own tab ends a search)
            self.key_query.clear();
            self.scroll = 0;
            return true;
        }
        if inside(l.done, self.pointer) {
            self.set_menu(Some(self.home()));
            return true;
        }
        false
    }

    /// The `tab:` act: `tab:<k>` opens page k, `tab:next` and `tab:prev` the one beside the open one (Q and E).
    pub(crate) fn settings_tab(&mut self, to: &str) {
        let Some(Menu::Page(p)) = self.menu else { return };
        if let Some(k) = tab_to(p, to) {
            self.set_menu(Some(Menu::Page(k)));
        }
    }
}

/// The page `tab:<to>` goes to from page `p`: a number, or next and prev round the ends.
pub fn tab_to(p: usize, to: &str) -> Option<usize> {
    let n = PAGES.len();
    match to {
        "next" => Some((p + 1) % n),
        "prev" => Some((p + n - 1) % n),
        k => k.parse().ok().filter(|k| *k < n),
    }
}

/// A button of the head: its words in a box, brighter under the pointer, gold when it is the open page.
fn button(p: &mut Paint, b: [f32; 4], words: &str, lit: bool, on: bool) {
    let edge = if on { GOLD } else { hud::CYAN };
    hud::cut(p, b[0], b[1], b[2], b[3], [edge[0], edge[1], edge[2], if on || lit { 0.95 } else { 0.4 }]);
    hud::cut(p, b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [0.05, 0.08, 0.12, 1.0]);
    if on || lit {
        hud::cut(p, b[0] + 1.0, b[1] + 1.0, b[2] - 2.0, b[3] - 2.0, [edge[0], edge[1], edge[2], if on { 0.22 } else { 0.14 }]);
    }
    p.text(b[0] + (b[2] - hud::text_width(words)) / 2.0 + 1.0, b[1] + (b[3] - 8.0 * hud::PX) / 2.0, words, if on { GOLD } else { WHITE });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ALL_S;

    /// Every setting's help, with its options and default, fits the help pane of a 1280 x 720 window, and the
    /// screen's boxes are inside the window at every size.
    #[test]
    fn every_settings_help_fits_the_pane_at_720p() {
        let l = layout(1280.0, 720.0);
        let (cols, lines) = l.help_room();
        let s = Settings::default();
        let rows = ALL_S.iter().map(|x| Row::Set(*x)).chain([Row::Resolution, Row::Preset, Row::AutoPreset, Row::Search, Row::KeyDefaults]).chain(settings::ALL_ACTS.iter().map(|a| Row::Key(*a)));
        for r in rows {
            let now = match r {
                Row::Set(x) => s.value_text(x),
                Row::AutoPreset => "Medium (16 GB graphics memory, 32 threads)".into(),
                _ => "1920x1080 (native)".into(),
            };
            let h = help_lines(r, &s, &now, cols);
            // (DLSS is one more line where it runs)
            assert!(h.len() + (r == Row::Set(S::Upscaling)) as usize <= lines, "{r:?}: {} lines, {lines} fit", h.len());
            assert!(h.iter().all(|(l, _)| l.chars().count() <= cols), "{r:?}: a line wider than {cols}");
            assert!(h.iter().any(|x| x.1 == 1 && !x.0.is_empty()), "{r:?}: no words on what it does");
            if let Row::Set(x) = r {
                if !settings::options(x).is_empty() {
                    assert_eq!(h.iter().filter(|x| x.1 == 3).count(), 1, "{r:?}: the current option marked once");
                }
            }
        }
        for (w, h, c, lw, lh) in crate::ui_fit::ui_sizes() {
            let l = layout(lw, lh);
            let on = |b: [f32; 4]| b[0] >= 0.0 && b[1] >= 0.0 && b[0] + b[2] <= lw && b[1] + b[3] <= lh;
            assert!(on(l.panel) && on(l.done) && on(l.help) && on(l.list), "{w}x{h} at {c}");
            let last = l.tabs[l.tabs.len() - 1];
            assert!(last[0] + last[2] < l.done[0] - 8.0, "{w}x{h} at {c}: the tabs run under Done");
            assert!(l.foot + 2.0 * hud::LINE <= l.panel[1] + l.panel[3], "{w}x{h} at {c}: the foot");
            assert!(l.help[2] >= 280.0 && l.list[2] >= 600.0 && l.fit >= 8, "{w}x{h} at {c}: {:?} {:?} {}", l.list, l.help, l.fit);
        }
    }

    /// The pages are tabs: Q and E (tab:next, tab:prev) go round them, tab:k opens one, a click on a tab is it.
    #[test]
    fn the_pages_are_tabs() {
        assert_eq!((tab_to(0, "next"), tab_to(0, "prev"), tab_to(5, "next"), tab_to(2, "4"), tab_to(2, "9")), (Some(1), Some(5), Some(0), Some(4), None));
        let l = layout(1280.0, 720.0);
        assert_eq!(l.tabs.len(), PAGES.len());
        for (k, b) in l.tabs.iter().enumerate() {
            assert_eq!(l.tab_at((b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)), Some(k));
        }
        assert_eq!(l.tab_at((l.list[0] + 5.0, l.list[1] + 5.0)), None);
    }

    /// A choice's left arrow steps it back; a key row's second cell is its second key; elsewhere forward.
    #[test]
    fn a_rows_left_arrow_and_second_key_go_the_other_way() {
        let b = layout(1280.0, 720.0).row(2);
        let v = value_box(b);
        assert!(backward(Row::Set(S::Display), b, v[0] + 4.0) && !backward(Row::Set(S::Display), b, v[0] + v[2] - 4.0));
        assert!(!backward(Row::Set(S::ShowFps), b, v[0] + 4.0), "a switch flips either way");
        assert!(backward(Row::Key(settings::Act::Jump), b, v[0] + v[2] - 4.0) && !backward(Row::Key(settings::Act::Jump), b, v[0] + 4.0));
        // every page's rows have a name, and the longest labels fit beside the value column at 720p
        for p in 0..PAGES.len() {
            for r in Settings::default().rows(p, "") {
                assert!(!row_label(r).is_empty(), "{r:?}");
                if !matches!(r, Row::Group(_) | Row::Search) {
                    assert!(hud::text_width(row_label(r)) + 24.0 <= value_left(r, b) - b[0], "{r:?}: its label runs into its value");
                }
            }
        }
    }
}
