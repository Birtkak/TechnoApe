//! What the overlay pipelines draw (`overlay.wgsl`, ADR 0017): the ghost of a shape as lines, and the 2D
//! layer of crosshair and hotbar as rectangles; text is a rectangle per character of the game's own 8 x 8 font (data/font.txt, ADR 0023):
//! the chat, the F3 overlay and the report's form.
use engine::edit::Shape;
use engine::world::{FxMap, World};
use glam::IVec3;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GhostVert {
    /// Relative to the body's centre.
    pub pos: [f32; 3],
    pub body: u32,
    pub colour: [u8; 4],
}

/// A vertex of nothing: three of them draw no triangle.
pub(crate) const NO_VERT: GhostVert = GhostVert { colour: [0; 4], pos: [0.0; 3], body: 0 };

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Rect {
    /// x0, y0, x1, y1 in clip space, y0 below y1.
    pub xy: [f32; 4],
    pub colour: [f32; 4],
    /// 0 solid, 1..10 the digits 0..9 of the small font, 32..126 that ASCII character of the font.
    pub glyph: u32,
}

/// The most ghost vertices: every edge of every cell of the largest shape.
pub const GHOST_MAX: usize = engine::edit::MAX_CELLS as usize * 24;
/// Enough for F3, a full chat being typed, the hotbar's and the hand's cubes (192 rectangles each) and
/// sixteen waypoints together: about 11,000 at the most, two rectangles (shadow and face) a character; the
/// inventory screens' 54 cubes take some 11,000 more (ADR 0075), the item viewer's up to 12 a row down a 1440
/// line screen some 60,000 (bugs/2026-11-26_15-02-59): 3.5 MB of vertex buffer.
pub const RECTS_MAX: usize = 4 * 98304; // 4x 2026-11-26: a slot's cube shows its painting's 16 x 16 texels from 32 px up (768 rects a cube)

/// The game's own font (data/font.txt): 8 x 8 cells from ' ' to '~', then '°' (`DEGREE`), a byte a row from the top, the
/// leftmost pixel the lowest bit. Errors name what is wrong with the file.
pub fn font_cells(text: &str) -> Result<Vec<[u8; 8]>, String> {
    let mut drawn: FxMap<char, Vec<u8>> = FxMap::default();
    let mut at: Option<char> = None;
    for line in text.lines().map(str::trim_end) {
        let mut cs = line.chars();
        if let (Some(c), None) = (cs.next(), cs.next()) {
            at = Some(c);
            drawn.insert(c, Vec::new());
        } else if !line.is_empty() && line.chars().all(|c| c == '#' || c == '.') {
            let c = at.ok_or("a row before the first character")?;
            if line.len() > 6 {
                return Err(format!("{c:?}: a row wider than 6"));
            }
            // one column in from the cell's left
            drawn.get_mut(&c).unwrap().push(line.chars().enumerate().filter(|(_, p)| *p == '#').fold(0, |b, (k, _)| b | 2 << k));
        }
    }
    (' '..='~')
        .chain(['°'])
        .map(|c| {
            let mut cell = [0u8; 8];
            let rows = match (drawn.get(&c), drawn.get(&c.to_ascii_uppercase())) {
                (Some(r), _) => r.clone(),
                // a small capital: the capital without rows 1 and 4
                (None, Some(r)) if c.is_ascii_lowercase() && r.len() == 7 => [0, 2, 3, 5, 6].map(|k| r[k]).to_vec(),
                (None, _) if c == ' ' => vec![0; 7],
                (None, _) => return Err(format!("{c:?} is not drawn")),
            };
            match rows.len() {
                7 => cell[..7].copy_from_slice(&rows),
                5 => cell[2..7].copy_from_slice(&rows),
                8 => cell.copy_from_slice(&rows),
                n => return Err(format!("{c:?} has {n} rows, not 7 (5 for a small letter, 8 for one with a tail)")),
            }
            Ok(cell)
        })
        .collect()
}

/// The degree sign's glyph: the cell after '~' (`overlay.wgsl` reads glyphs 32 and up from FONT).
pub const DEGREE: u32 = 127;

/// The glyph `overlay.wgsl` draws for `ch`: its code from ' ' to '~', `DEGREE` for '°', else '?'.
pub fn glyph(ch: char) -> u32 {
    match ch {
        ' '..='~' => ch as u32,
        '°' => DEGREE,
        _ => '?' as u32,
    }
}

/// The font for `overlay.wgsl`, as WGSL: two words a character from ' ' to '~', then '°'.
pub fn font_wgsl() -> String {
    let cells = font_cells(include_str!("../../../data/font.txt")).unwrap_or_else(|e| panic!("data/font.txt: {e}"));
    let words: Vec<String> = cells
        .iter()
        .flat_map(|g| [u32::from_le_bytes([g[0], g[1], g[2], g[3]]), u32::from_le_bytes([g[4], g[5], g[6], g[7]])])
        .map(|w| format!("{w}u"))
        .collect();
    format!("const FONT = array<u32, {}>({});\n", words.len(), words.join(", "))
}

/// Draws into clip space from pixels measured from the top-left of a `w` x `h` screen.
pub struct Paint {
    pub w: f32,
    pub h: f32,
    pub out: Vec<Rect>,
}

/// What the HUD's words and panels lie over, whenever in the frame it is drawn (the developer, 2026-12-25: a waypoint's tag
/// covered the cockpit's text), all of it over the 3D picture. From the back: what is part of the world (signs' writing, satellites,
/// the way a ship falls), the glows and the dark of sleep over the whole screen, the blocks in the hands, and the marks
/// on places (waypoints, names, leaks).
pub struct Under {
    pub world: Paint,
    pub glow: Paint,
    pub hands: Paint,
    pub marks: Paint,
}

impl Under {
    pub fn new(w: f32, h: f32) -> Under {
        let new = || Paint::new(w, h);
        Under { world: new(), glow: new(), hands: new(), marks: new() }
    }

    /// Lays it under the HUD's `rects`.
    pub fn lay(self, rects: &mut Vec<Rect>) {
        rects.splice(0..0, [self.world, self.glow, self.hands, self.marks].into_iter().flat_map(|p| p.out));
    }
}

/// The rects of the looks drawn in slots (a block's cube is 192 of them, a model's picture one a run), kept by
/// what they are made from and laid at each slot by moving them: the hotbar drew nine every frame of play and
/// creative's inventory 63 (`hud_cost`).
#[derive(Default)]
pub struct Looks(std::collections::HashMap<[u64; 8], Vec<Rect>>);

impl Looks {
    /// The look of `key` with its square's corner at (x, y) into `p`: made by `make` at (0, 0) the first time
    /// (`key` names all that `make` draws from, and `p`'s size).
    pub fn draw(&mut self, key: [u64; 8], p: &mut Paint, x: f32, y: f32, make: impl FnOnce(&mut Paint)) {
        // a look that changes all the time (a seasonal block's colour through the year) leaves its old ones behind
        if self.0.len() >= 512 && !self.0.contains_key(&key) {
            self.0.clear();
        }
        let (w, h) = (p.w, p.h);
        let rects = self.0.entry(key).or_insert_with(|| {
            let mut q = Paint::new(w, h);
            make(&mut q);
            q.out
        });
        let (dx, dy) = (x / w * 2.0, -(y / h * 2.0));
        p.out.extend(rects.iter().map(|r| Rect { xy: [r.xy[0] + dx, r.xy[1] + dy, r.xy[2] + dx, r.xy[3] + dy], ..*r }));
    }
}

/// A ring of RING_DOTS dots round (cx, cy) at radius `r`, the first `f` (0..1, clockwise from the top) lit: a hold's
/// progress round the crosshair (bugs/2026-11-29_08-20-15). Each dot on a dark edge, as the crosshair's arms.
pub fn ring(p: &mut Paint, cx: f32, cy: f32, r: f32, f: f32) {
    let lit = (f.clamp(0.0, 1.0) * RING_DOTS as f32).round() as usize;
    for k in 0..RING_DOTS {
        let a = std::f32::consts::TAU * k as f32 / RING_DOTS as f32;
        let (x, y) = (cx + r * a.sin() - 1.5, cy - r * a.cos() - 1.5);
        p.rect(x - 1.0, y - 1.0, 5.0, 5.0, [0.0, 0.0, 0.0, 0.4], 0);
        p.rect(x, y, 3.0, 3.0, if k < lit { [1.0, 1.0, 1.0, 0.95] } else { [1.0, 1.0, 1.0, 0.18] }, 0);
    }
}
pub const RING_DOTS: usize = 20;

/// A glow in from the screen's edges, `rgb` at opacity `a` at the very edge and gone a fifth of the way in (the shorter
/// side's): bands of rects, each a little fainter. Low health's red, the cold's frost, the heat's orange (2026-11-28).
pub fn edge_glow(p: &mut Paint, rgb: [f32; 3], a: f32) {
    const BANDS: usize = 32;
    if a <= 0.0 {
        return;
    }
    let (w, h) = (p.w, p.h);
    let band = 0.2 * w.min(h) / BANDS as f32;
    for k in 0..BANDS {
        let (o, f) = (k as f32 * band, 1.0 - k as f32 / BANDS as f32);
        // the bands are rings side by side: each its own opacity, fading as the square inwards
        let c = [rgb[0], rgb[1], rgb[2], a * f * f];
        p.rect(o, o, w - 2.0 * o, band, c, 0);
        p.rect(o, h - o - band, w - 2.0 * o, band, c, 0);
        p.rect(o, o + band, band, h - 2.0 * o - 2.0 * band, c, 0);
        p.rect(w - o - band, o + band, band, h - 2.0 * o - 2.0 * band, c, 0);
    }
}

/// The places and the colours their names are written in: Terra a deeper green (2026-11-28: "a bit darker"), Luna a light grey, Mars rust, Venus a sulphur yellow (the developer, 2026-12-23), greener than Sol's,
/// Mercury a warm grey, Sol yellow.
/// shortcut: a table here; a colour per row of data/bodies.toml when there are more bodies than these.
pub const PLACES: [(&str, [f32; 3]); 22] = [("Terra", [0.30, 0.68, 0.33]), ("Luna", [0.82, 0.84, 0.88]), ("Mars", [0.93, 0.48, 0.30]), ("Venus", [0.88, 0.93, 0.30]), ("Mercury", [0.74, 0.68, 0.60]), ("Sol", [1.00, 0.85, 0.25]), ("Uranus", [0.62, 0.90, 0.93]), ("Miranda", [0.58, 0.86, 0.78]), ("Ariel", [0.78, 0.94, 0.96]), ("Umbriel", [0.60, 0.60, 0.64]), ("Titania", [0.84, 0.74, 0.66]), ("Oberon", [0.82, 0.62, 0.52]), ("Neptune", [0.40, 0.58, 1.00]), ("Triton", [0.96, 0.76, 0.74]), ("Saturn", [0.94, 0.83, 0.56]), ("Mimas", [0.74, 0.76, 0.80]), ("Enceladus", [0.90, 0.88, 1.00]), ("Tethys", [0.88, 0.90, 0.78]), ("Dione", [0.70, 0.78, 0.96]), ("Rhea", [0.78, 0.86, 0.70]), ("Titan", [1.00, 0.64, 0.22]), ("Iapetus", [0.78, 0.74, 0.46])];

/// The other worlds (data/bodies.toml), in their own colour made light enough to read.
static WORLDS: std::sync::LazyLock<Vec<(&'static str, [f32; 3])>> = std::sync::LazyLock::new(|| {
    let light = |c: [f32; 3]| {
        let top = c.into_iter().fold(0.01, f32::max);
        c.map(|v| (v / top * 0.92).powf(1.35))
    };
    engine::bodies::BODIES.iter().filter(|b| PLACES.iter().all(|p| p.0 != b.name)).map(|b| (b.name.as_str(), light(b.colour))).collect()
});

/// For each character of `s`, the colour of the place whose name it is part of: whole words, any case
/// ("Terra's" and "LUNA" count, "solid" does not).
pub fn place_colours(s: &str) -> Vec<Option<[f32; 3]>> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = vec![None; chars.len()];
    let mut k = 0;
    while k < chars.len() {
        if !chars[k].is_ascii_alphabetic() {
            k += 1;
            continue;
        }
        let end = (k..chars.len()).find(|j| !chars[*j].is_ascii_alphabetic()).unwrap_or(chars.len());
        let word: String = chars[k..end].iter().collect();
        if let Some((_, c)) = PLACES.iter().chain(&*WORLDS).find(|p| p.0.eq_ignore_ascii_case(&word)) {
            out[k..end].fill(Some(*c));
        }
        k = end;
    }
    out
}

/// Font pixels from one character to the next: a glyph is 5 wide, so one pixel stands between two. (A glyph
/// is still drawn as its whole 8 x 8 cell, one column in; the cells' empty columns overlap.)
pub const ADV: f32 = 6.0;

/// Screen pixels per font pixel, and the height of a line of text.
pub const PX: f32 = 2.0;
pub const LINE: f32 = 10.0 * PX + 2.0;
/// The small text (hints, tooltips' lines, the viewer's): whole font pixels, as large as body text since 2026-11-28
/// (the developer: "text can be a small bit bigger"; at 0.75 its strokes were 1 and 2 screen pixels wide by turns).
pub const SMALL: f32 = PX;

impl Paint {
    pub fn new(w: f32, h: f32) -> Paint {
        Paint { w, h, out: Vec::new() }
    }

    pub fn rect(&mut self, x: f32, y: f32, rw: f32, rh: f32, colour: [f32; 4], glyph: u32) {
        let (x0, x1) = (x / self.w * 2.0 - 1.0, (x + rw) / self.w * 2.0 - 1.0);
        let (y0, y1) = (1.0 - (y + rh) / self.h * 2.0, 1.0 - y / self.h * 2.0);
        self.out.push(Rect { xy: [x0, y0, x1, y1], colour, glyph });
    }

    /// A line `wide` thick from `a` to `b`, its edges soft, so one that moves a little does not jump a pixel (overlay.wgsl `ui_fs`).
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), wide: f32, colour: [f32; 4]) {
        let (x0, x1, y0, y1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        let up = (b.0 - a.0) * (b.1 - a.1) <= 0.0;
        let half = ((wide / 2.0 / self.h * 1_048_576.0) as u32).min(0xff_ffff) << 8;
        self.rect(x0 - wide, y0 - wide, x1 - x0 + 2.0 * wide, y1 - y0 + 2.0 * wide, colour, half | if up { 202 } else { 203 });
    }

    /// One line of text with its top-left at (x, y) and a shadow under it; anything but printable ASCII
    /// shows as '?'.
    pub fn text(&mut self, x: f32, y: f32, s: &str, colour: [f32; 4]) {
        self.text_px(x, y, s, colour, PX);
    }

    /// Text `px` screen pixels a font pixel.
    pub fn text_px(&mut self, x: f32, y: f32, s: &str, colour: [f32; 4], px: f32) {
        let places = place_colours(s);
        self.glyphs(x, y, s, colour, px, true, &places);
    }

    /// Text with its shadow in `colour` alone, a place's name too: where the colour itself says something.
    pub fn text_plain(&mut self, x: f32, y: f32, s: &str, colour: [f32; 4]) {
        self.glyphs(x, y, s, colour, PX, true, &[]);
    }

    /// Text with no shadow: dark text on a light box.
    pub fn text_flat(&mut self, x: f32, y: f32, s: &str, colour: [f32; 4], px: f32) {
        self.glyphs(x, y, s, colour, px, false, &[]);
    }

    fn glyphs(&mut self, x: f32, y: f32, s: &str, colour: [f32; 4], px: f32, shadow: bool, places: &[Option<[f32; 3]>]) {
        let size = 8.0 * px;
        // a place's name is written in the place's own colour wherever it stands (the developer, 2026-11-11);
        // not in dark text on a lit button, where the ink is the contrast, nor in `text_plain`
        for (k, ch) in s.chars().enumerate() {
            let colour = match places.get(k) {
                Some(Some(c)) => [c[0], c[1], c[2], colour[3]],
                _ => colour,
            };
            let g = glyph(ch);
            if g == ' ' as u32 {
                continue;
            }
            let cx = x + k as f32 * ADV * px;
            if shadow {
                self.rect(cx + px, y + px, size, size, [0.0, 0.0, 0.0, colour[3] * 0.7], g);
            }
            self.rect(cx, y, size, size, colour, g);
        }
    }
}

/// A focused text field's caret (when the blink shows it) and selection, in chars of its text (`textedit::Field`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks {
    pub caret: usize,
    pub blink: bool,
    pub sel: Option<(usize, usize)>,
}

/// The marks on one drawn line of a field, its text at (x, y) `px` a font pixel: `idx` is the text's char index of
/// each drawn char; the caret goes on this line when it is at or after `from` and before `upto` (the next line's
/// first). Drawn before the text: the selection lit behind it, the caret a bar before its char.
pub fn field_marks(p: &mut Paint, x: f32, y: f32, px: f32, idx: &[usize], from: usize, upto: usize, m: Marks) {
    let w = ADV * px;
    if let Some((a, b)) = m.sel {
        let mut cols = idx.iter().enumerate().filter(|(_, i)| (a..b).contains(*i)).map(|(k, _)| k);
        if let Some(c0) = cols.next() {
            let c1 = cols.last().unwrap_or(c0);
            p.rect(x + c0 as f32 * w - px, y - px, (c1 - c0 + 1) as f32 * w + px, 10.0 * px, [0.44, 0.83, 1.0, 0.45], 0);
        }
    }
    if let Some(c) = Some(m.caret).filter(|c| m.blink && (from..upto).contains(c)) {
        let col = idx.iter().position(|i| *i >= c).unwrap_or(idx.len());
        p.rect(x + col as f32 * w - px, y - px, px.max(1.0), 10.0 * px, [1.0, 1.0, 1.0, 1.0], 0);
    }
}

pub fn text_width(s: &str) -> f32 {
    s.chars().count() as f32 * ADV * PX
}

/// Each char of `wrap`'s lines as its char index in `s` (a line break drops a space, which no line holds).
pub fn wrapped_index(s: &str, lines: &[String]) -> Vec<Vec<usize>> {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    lines
        .iter()
        .map(|l| {
            l.chars()
                .map(|c| {
                    while i < chars.len() && chars[i] != c {
                        i += 1;
                    }
                    i += 1;
                    i - 1
                })
                .collect()
        })
        .collect()
}

/// `s` broken into lines of at most `cols` characters, at spaces where it can.
pub fn wrap(s: &str, cols: usize) -> Vec<String> {
    // a line that fits keeps its spaces, so indented columns stay lined up
    if s.chars().count() <= cols {
        return vec![s.to_string()];
    }
    let mut out = Vec::new();
    let mut line = String::new();
    for word in s.split(' ') {
        let mut word: Vec<char> = word.chars().collect();
        // a word longer than a line is cut
        while word.len() > cols {
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            out.push(word.drain(..cols).collect());
        }
        let word: String = word.into_iter().collect();
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > cols {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

/// The chat's width in characters, how long a line stays unless the settings say otherwise, and the lines shown while not typing.
pub const CHAT_COLS: usize = 56;
pub const CHAT_SECS: f32 = 10.0;
pub const CHAT_LINES: usize = 10;

/// A chat line's colour: a player's words white, an echoed command grey, the game's answers and news yellow.
fn chat_colour(line: &str) -> [f32; 3] {
    if line.starts_with('<') {
        [1.0, 1.0, 1.0]
    } else if line.starts_with("> ") {
        [0.62, 0.62, 0.62]
    } else {
        // (an ore a strike found, in its own colour)
        engine::ore::line_colour(line).unwrap_or([1.0, 0.9, 0.55])
    }
}

/// How high over the foot of the view the closed chat ends, px.
pub const CHAT_FOOT: f32 = 128.0;

/// Where the widest line of the closed chat ends, px from the left.
pub fn chat_right() -> f32 {
    4.0 + 22.0 + CHAT_COLS as f32 * ADV * PX
}

/// The lift (`chat`) that lets it end `up` px over the foot of the view.
pub fn chat_over(up: f32) -> f32 {
    up - CHAT_FOOT
}

/// The chat, bottom-left: `lines` (oldest first, with age in seconds), the newest at the bottom over the hotbar. While
/// `typing` holds the line being written, the bar runs along the bottom with a caret and older lines show too;
/// otherwise a line fades after `chat_secs`. `hints`: the command line's completions from byte `at` of the typed line,
/// `pick` the one Tab takes (None: hidden). `scroll`: while typing, rows back from the newest the list ends (held to
/// what there is). `lift`: how high the cards under it stand (`notices`), closed; `top`: closed, it keeps under this, px from the top. Returns the rows drawn while typing (box and place in `lines`) and the scroll as held.
pub fn chat(p: &mut Paint, lines: &[(f32, &str)], typing: Option<&str>, marks: Option<Marks>, at: usize, hints: &[String], pick: Option<usize>, scroll: usize, (lift, top): (f32, f32)) -> (Vec<([f32; 4], usize)>, usize) {
    let mut rows: Vec<(f32, [f32; 3], String, usize)> = Vec::new();
    for (k, (age, l)) in lines.iter().enumerate() {
        let a = if typing.is_some() { 1.0 } else { ((chat_secs() - age) / 2.0).clamp(0.0, 1.0) };
        if a > 0.0 {
            let c = chat_colour(l);
            rows.extend(wrap(l, CHAT_COLS).into_iter().map(|r| (a, c, r, k)));
        }
    }
    let bottom = p.h - CHAT_FOOT - if typing.is_some() { 0.0 } else { lift };
    let keep = if typing.is_some() { CHAT_LINES * 2 } else { CHAT_LINES.min(((bottom - top) / LINE).max(0.0) as usize) };
    let scroll = if typing.is_some() { scroll.min(rows.len().saturating_sub(keep)) } else { 0 };
    let end = rows.len() - scroll;
    let rows = &rows[end.saturating_sub(keep)..end];
    let width = rows.iter().map(|r| text_width(&r.2)).fold(0.0, f32::max) + 22.0;
    let mut boxes = Vec::new();
    for (k, (a, c, r, line)) in rows.iter().rev().enumerate() {
        let y = bottom - (k + 1) as f32 * LINE;
        p.rect(4.0, y, width, LINE, [PANEL[0], PANEL[1], PANEL[2], PANEL[3] * a], 0);
        // A line with a place to go to (x,y,z), or naming a folder of ours (a save, bug report, clip), is marked while
        // the chat is open: a click goes or opens it. The place is green-marked; a folder's path is written in the same
        // green and underlined, so it reads as a link (2026-12-06: "that location is not colour coded").
        let place = typing.is_some() && engine::net::place_in(lines[*line].1).is_some();
        let folder = typing.is_some() && crate::play::opens_a_folder(lines[*line].1);
        let link = place || folder;
        p.rect(4.0, y, 3.0, LINE, if link { [0.42, 0.86, 0.45, 1.0] } else { [CYAN[0], CYAN[1], CYAN[2], 0.8 * a] }, 0);
        if let Some((at, len)) = folder.then(|| crate::play::folder_word(r)).flatten() {
            // the path in the link's green, the words round it in the line's own colour
            let (before, path, after) = (&r[..at], &r[at..at + len], &r[at + len..]);
            let mut x = 12.0;
            for (s, col) in [(before, *c), (path, [0.42, 0.86, 0.45]), (after, *c)] {
                p.text(x, y + 2.0, s, [col[0], col[1], col[2], *a]);
                x += text_width(s);
            }
        } else {
            p.text(12.0, y + 2.0, r, [c[0], c[1], c[2], *a]);
        }
        // who said it, in the accent, over the line's own white
        if let Some(end) = r.find('>').filter(|_| r.starts_with('<')) {
            p.text(12.0, y + 2.0, &r[..=end], [CYAN[0], CYAN[1], CYAN[2], *a]);
        }
        if link {
            p.rect(12.0, y + LINE - 3.0, text_width(r), 1.0, [0.42, 0.86, 0.45, 0.8], 0);
        }
        if typing.is_some() {
            boxes.push(([4.0, y, width, LINE], *line));
        }
    }
    // older lines above the shown ones: a mark over the top row says the wheel brings them
    if typing.is_some() && end > keep {
        let y = bottom - (rows.len() + 1) as f32 * LINE;
        let s = format!("{} older rows: the wheel scrolls", end - rows.len());
        p.text(12.0, y + 2.0, &s, [0.62, 0.62, 0.62, 1.0]);
    }
    if let Some(t) = typing {
        // the end of a long line shows, or from the caret when it is further back
        let cols = ((p.w - 24.0) / (ADV * PX)) as usize - 1;
        let n = t.chars().count();
        let s0 = n.saturating_sub(cols).min(marks.map_or(n, |m| m.caret));
        let shown: String = t.chars().skip(s0).take(cols).collect();
        let y = p.h - LINE - 8.0;
        p.rect(4.0, y - 2.0, p.w - 8.0, LINE + 4.0, [PANEL[0], PANEL[1], PANEL[2], 0.9], 0);
        p.rect(4.0, y - 2.0, 3.0, LINE + 4.0, CYAN, 0);
        if let Some(m) = marks {
            let idx: Vec<usize> = (s0..s0 + shown.chars().count()).collect();
            field_marks(p, 12.0, y + 2.0, PX, &idx, 0, usize::MAX, m);
        }
        p.text(12.0, y + 2.0, &shown, [1.0, 1.0, 1.0, 1.0]);
        // the completions over the bar, under the word they complete, the picked one yellow
        if let (Some(k), false) = (pick, hints.is_empty()) {
            const SHOW: usize = 10;
            let first = k.saturating_sub(SHOW - 1).min(hints.len().saturating_sub(SHOW));
            let list = &hints[first..(first + SHOW).min(hints.len())];
            let x = 12.0 + if shown.len() == t.len() { text_width(&t[..at.min(t.len())]) } else { 0.0 };
            let wide = list.iter().map(|h| text_width(h)).fold(0.0, f32::max) + 8.0;
            for (r, h) in list.iter().enumerate() {
                let hy = y - (list.len() - r) as f32 * LINE;
                p.rect(x - 4.0, hy, wide, LINE, [PANEL[0], PANEL[1], PANEL[2], 1.0], 0);
                p.text(x, hy + 2.0, h, if first + r == k { [1.0, 0.9, 0.3, 1.0] } else { [0.75, 0.75, 0.75, 1.0] });
            }
        }
    }
    (boxes, scroll)
}

/// The F3 overlay: lines down the left and, right-aligned, down the right, each on a grey band.
pub fn panels(p: &mut Paint, left: &[Section], right: &[Section]) {
    // the text as large as lets the two columns stand side by side and on the screen: 2, 1.5 or 1 pixels a dot
    let fits = |px: f32, chat: f32| {
        let (l, r) = (panels_size(left, px), panels_size(right, px));
        // side by side, the left column clear of the chat under it
        l.0 + r.0 + 24.0 <= p.w && l.1 + chat <= p.h && r.1 + 6.0 <= p.h
    };
    // a short UI (ADR 0279) gives up the chat's room before the columns run off the bottom, and where even the
    // smallest text is too tall, a column goes on in another beside it
    let steps = [PX, PX * 0.75, PX * 0.5];
    let px = steps.into_iter().find(|px| fits(*px, CHAT_LINES as f32 * LINE + 60.0)).or_else(|| steps.into_iter().find(|px| fits(*px, 6.0)));
    let px = px.unwrap_or(PX * 0.5);
    let line = 10.0 * px + 2.0;
    for (side, list) in [left, right].into_iter().enumerate() {
        let (mut y, mut over) = (6.0, 0.0);
        // every panel of a column as wide as its widest, so the column has one edge
        let w = panels_size(list, px).0;
        for s in list {
            let (_, h, label_w) = section_size(s, px);
            if y > 6.0 && y + h > p.h - 6.0 {
                (y, over) = (6.0, over + w + 8.0);
            }
            let x = if side == 0 { 6.0 + over } else { p.w - w - 6.0 - over };
            section(p, x, y, w, s, px);
            y += h + 8.0;
        }
    }
}

/// One section on a glass band `w` wide at x, y: its heading, its rows and its graph (the F3 overlay's, and a screen's).
fn section(p: &mut Paint, x: f32, y: f32, w: f32, s: &Section, px: f32) {
    let (_, h, label_w) = section_size(s, px);
    let line = 10.0 * px + 2.0;
    glass(p, x, y, w, h);
    p.rect(x, y + 2.0, 3.0, h - 4.0, CYAN, 0);
    p.text_px(x + 10.0, y + 5.0, &s.title.to_uppercase(), CYAN, px);
    for (k, (label, value, tone)) in s.rows.iter().enumerate() {
        let ry = y + 5.0 + (k + 1) as f32 * line;
        p.text_px(x + 10.0, ry, label, [0.62, 0.72, 0.82, 1.0], px);
        p.text_px(x + 10.0 + label_w, ry, value, TONES[(*tone as usize).min(3)], px);
    }
    if let Some((bars, mark)) = &s.graph {
        let top = y + 5.0 + (s.rows.len() + 1) as f32 * line + 4.0;
        let (base, graph_w) = (top + GRAPH_H, bars.len() as f32 * BAR);
        p.rect(x + 10.0, top, graph_w, GRAPH_H, [1.0, 1.0, 1.0, 0.06], 0);
        for (i, b) in bars.iter().enumerate() {
            let tone = if *b > 1.0 { 3 } else if b > mark { 2 } else { 1 };
            let bh = (b.clamp(0.0, 1.0) * GRAPH_H).max(1.0);
            p.rect(x + 10.0 + i as f32 * BAR, base - bh, BAR, bh, TONES[tone], 0);
        }
        p.rect(x + 10.0, base - mark * GRAPH_H, graph_w, 1.0, [1.0, 1.0, 1.0, 0.55], 0);
    }
}

/// The room a screen's panel keeps free under it, clear of the hotbar, with the line that says there is more.
const SCREEN_FOOT: f32 = 76.0;

/// A screen's panel (ADR 0611): its sections in one column at the right edge, from section `first` on, none left of
/// `left` (where the menu's buttons end): a row too long for that goes on in the next line, a section too tall
/// says how many of its rows are left out. Where not all of them fit it says so under them; gives the furthest `first` worth
/// scrolling to, the one that still shows the last section.
pub fn screen(p: &mut Paint, list: &[Section], left: f32, first: usize) -> usize {
    let top = (p.h * 0.1).floor();
    screen_from(p, list, left, top, first)
}

/// `screen`, its first section at `top`.
pub fn screen_from(p: &mut Paint, list: &[Section], left: f32, top: f32, first: usize) -> usize {
    let glyph = ADV * PX;
    let line = 10.0 * PX + 2.0;
    let room = p.h - SCREEN_FOOT - top;
    let list: Vec<Section> = list
        .iter()
        .map(|s| {
            let label_w = s.rows.iter().map(|r| r.0.len()).max().unwrap_or(0) + 2;
            let cols = (((p.w - 24.0 - left - 20.0) / glyph) as usize).saturating_sub(label_w).max(16);
            let mut rows: Vec<(&'static str, String, u8)> = Vec::new();
            for (label, value, tone) in &s.rows {
                if value.chars().count() <= cols {
                    rows.push((*label, value.clone(), *tone));
                    continue;
                }
                rows.extend(crate::book::wrap(value, cols).into_iter().enumerate().map(|(k, l)| if k == 0 { (*label, l, *tone) } else { ("", format!("  {l}"), *tone) }));
            }
            let graph = if s.graph.is_some() { GRAPH_H + 10.0 } else { 0.0 };
            let most = (((room - 10.0 - graph) / line) as usize).saturating_sub(1).max(1);
            if rows.len() > most {
                let over = rows.len() - most + 1;
                rows.truncate(most - 1);
                rows.push(("", format!("and {over} more"), 0));
            }
            Section { title: s.title, rows, graph: s.graph.clone() }
        })
        .collect();
    let high = |s: &Section| section_size(s, PX).1 + 8.0;
    let mut most = list.len();
    let mut sum = 0.0;
    while most > 0 && sum + high(&list[most - 1]) <= room + 8.0 {
        most -= 1;
        sum += high(&list[most]);
    }
    let first = first.min(most);
    let w = panels_size(&list, PX).0;
    let x = (p.w - w - 24.0).max(6.0);
    let (mut y, mut shown) = (top, first);
    for s in &list[first..] {
        if y + high(s) > top + room + 8.0 {
            break;
        }
        section(p, x, y, w, s, PX);
        y += high(s);
        shown += 1;
    }
    if most > 0 {
        let after = list.len() - shown;
        let t = if after > 0 { format!("The wheel shows {after} more") } else { "The wheel goes back up".into() };
        p.text_px(p.w - 24.0 - text_width(&t), y + 2.0, &t, [0.62, 0.72, 0.82, 1.0], PX);
    }
    most
}

/// W as a screen shows it: watts under 10 kW, kilowatts over, megawatts from 10 MW.
pub fn watts(w: f32) -> String {
    if w.abs() >= 1e7 { format!("{:.1} MW", w / 1e6) } else if w.abs() >= 10_000.0 { format!("{:.1} kW", w / 1000.0) } else { format!("{:.0} W", w) }
}

pub fn joules(j: f32) -> String {
    if j >= 1e9 { format!("{:.1} GJ", j / 1e9) } else if j >= 1e6 { format!("{:.1} MJ", j / 1e6) } else { format!("{:.0} kJ", j / 1e3) }
}

/// A network's reading as a screen's sections ([draft]): now, stored, the biggest users and sources, and its history of made and drawn.
pub fn screen_sections(r: &engine::power::Reading) -> Vec<Section> {
    let span = |s: f32| if s >= 3600.0 { format!("{} h {:02} min", (s / 3600.0) as u32, (s % 3600.0 / 60.0) as u32) } else { format!("{} min", (s / 60.0).ceil() as u32) };
    let balance = r.made - r.drawn;
    let till = if r.capacity <= 0.0 {
        ("", "no batteries".to_string(), 0)
    } else if r.charging < -1.0 {
        ("Empty in", span(r.stored / -r.charging), if r.stored / -r.charging < 600.0 { 3 } else { 2 })
    } else if r.charging > 1.0 {
        ("Full in", span((r.capacity - r.stored) / r.charging), 1)
    } else {
        ("", "steady".to_string(), 0)
    };
    let list = |v: &[(String, u16, f32)]| {
        let mut rows: Vec<(&'static str, String, u8)> = v.iter().map(|(n, k, w)| ("", format!("{}{}  {}", n, if *k > 1 { format!(" x{k}") } else { String::new() }, watts(*w)), 0)).collect();
        if rows.is_empty() {
            rows.push(("", "none".into(), 0));
        }
        rows
    };
    let top = r.history.iter().map(|h| h.0.max(h.1)).fold(1.0f32, f32::max);
    let bars = |f: fn(&(f32, f32)) -> f32| r.history.iter().map(|h| f(h) / top).collect::<Vec<f32>>();
    let panels = r.panels.iter().flat_map(panel_sections);
    if r.own {
        return panels.collect();
    }
    let mut v = vec![
        Section { title: "Power now", rows: vec![("Made", watts(r.made), 1), ("Drawn", watts(r.drawn), 0), ("Balance", watts(balance), if balance < 0.0 { 3 } else { 1 })], graph: None },
        // (none: only says so, not "Stored -0 kJ of -0 kJ")
        Section { title: "Batteries", rows: if r.capacity <= 0.0 { vec![(till.0, till.1, till.2)] } else { vec![("Stored", format!("{} of {}", joules(r.stored), joules(r.capacity)), 0), ("Flow", watts(r.charging), if r.charging < 0.0 { 2 } else { 1 }), (till.0, till.1, till.2)] }, graph: None },
        Section { title: "Biggest users", rows: list(&r.users), graph: None },
        Section { title: "Biggest sources", rows: list(&r.sources), graph: None },
        Section { title: "Made, last 10 min", rows: vec![("Most", watts(top), 0)], graph: Some((bars(|h| h.0), 1.0)) },
        Section { title: "Drawn, last 10 min", rows: Vec::new(), graph: Some((bars(|h| h.1), 0.0)) },
    ];
    v.extend(panels);
    v
}

/// An instrument's panel as a screen's sections: one, but mission control's, a section a sheet ([draft]).
fn panel_sections(p: &engine::instruments::Panel) -> Vec<Section> {
    let engine::instruments::Panel::Space(sheets) = p else { return vec![panel_section(p)] };
    let title = |s: &engine::instruments::Sheet| engine::instruments::SHEETS.get(s.title as usize).copied().unwrap_or("");
    sheets.iter().map(|s| Section { title: title(s), rows: s.rows.iter().map(|r| ("", r.0.clone(), r.1)).collect(), graph: None }).collect()
}

/// An instrument's panel as a screen's section ([draft]): a weather station's air, a geothermal well's rock, an air liquefier's tanks.
pub fn panel_section(p: &engine::instruments::Panel) -> Section {
    use engine::instruments::Panel;
    let mb = |u: i64| format!("{} mB", u * 1000 / engine::liquid::U);
    match p {
        Panel::Station(s) => {
            let (e, n) = (s.wind[0], s.wind[1]);
            // (the wind is named by where it comes from)
            let from = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][((((-e).atan2(-n).to_degrees() + 360.0 + 22.5) % 360.0) / 45.0) as usize % 8];
            let smog = if s.smog < 0.1 { "clear" } else if s.smog < 0.5 { "hazy" } else { "thick" };
            let trend = s.trend.map_or("reading".to_string(), |t| format!("{:+.1} hPa", t / 100.0));
            let falling = s.trend.is_some_and(|t| t <= engine::instruments::FALLING_PA);
            Section {
                title: "Weather station",
                rows: vec![
                    ("Air", format!("{:.1} C", s.temp), 0),
                    ("Pressure", format!("{:.1} hPa", s.pa / 100.0), 0),
                    ("Over 3 hours", trend, if falling { 2 } else { 0 }),
                    ("Wind", format!("{:.1} m/s from the {from}", e.hypot(n)), 0),
                    ("Rain now", format!("{:.1} mm an hour", s.rain), if s.rain > 0.5 { 2 } else { 0 }),
                    ("Rain, last hour", format!("{:.2} mm", s.rain_hour), 0),
                    ("Smog", format!("{:.2}, {smog}", s.smog), if s.smog >= 0.5 { 3 } else if s.smog >= 0.1 { 2 } else { 0 }),
                    ("Lightning, last hour", format!("{} within {} km", s.strikes, engine::instruments::STRIKES_M / 1000.0), if s.strikes > 0 { 2 } else { 0 }),
                    ("Forecast", s.forecast().to_string(), if falling { 2 } else { 1 }),
                ],
                graph: None,
            }
        }
        // (more than one section: `panel_sections`)
        Panel::Space(_) => Section { title: "Mission control", rows: Vec::new(), graph: None },
        Panel::Well(w) => Section {
            title: "Geothermal well",
            rows: vec![
                ("Bore", format!("{} m", w.depth), 0),
                ("Rock", if w.depth > 0 { format!("{:.0} C, was {:.0} C", w.rock, w.rest) } else { "not bored yet".into() }, if w.rock as f64 >= engine::instruments::BOIL_C { 1 } else { 0 }),
                ("Heat drawn", watts(w.heat), if w.heat > 0.0 { 1 } else { 0 }),
                ("Water", format!("{:.0} %", w.water * 100.0), if w.water < 0.99 { 3 } else { 0 }),
                ("Half in", match w.half_days {
                    Some(d) => format!("{d:.1} days"),
                    None if w.heat > 0.0 => "steady: the rock around keeps up".into(),
                    None => "none: it draws nothing".into(),
                }, 0),
            ],
            graph: None,
        },
        Panel::Liquefier(l) => Section {
            title: "Air liquefier",
            rows: vec![
                ("Power", format!("{:.0} % of 20 kW", l.share * 100.0), if l.share < 0.99 { 2 } else { 1 }),
                ("Liquid nitrogen", format!("{} of {}", mb(l.tanks[0]), mb(engine::instruments::TANK)), 0),
                ("Liquid oxygen", format!("{} of {}", mb(l.tanks[1]), mb(engine::instruments::TANK)), 0),
                ("Liquid argon", format!("{} of {}", mb(l.tanks[2]), mb(engine::instruments::TANK)), 0),
            ],
            graph: None,
        },
    }
}

/// A section's width and height at `px` pixels a dot, and where its values start after the labels: in one
/// column, two characters after the longest label.
fn section_size(s: &Section, px: f32) -> (f32, f32, f32) {
    let (glyph, line) = (ADV * px, 10.0 * px + 2.0);
    let chars = |t: &str| t.chars().count() as f32 * glyph;
    let label_w = (s.rows.iter().map(|r| r.0.len()).max().unwrap_or(0) + 2) as f32 * glyph;
    let rows_w = s.rows.iter().map(|r| label_w + chars(&r.1)).fold(chars(s.title), f32::max);
    let graph = s.graph.as_ref().map_or((0.0, 0.0), |g| (g.0.len() as f32 * BAR, GRAPH_H + 10.0));
    (rows_w.max(graph.0) + 20.0, (s.rows.len() + 1) as f32 * line + graph.1 + 10.0, label_w)
}

/// How many rows a section can have in a screen from `top` on in a window `h` high, with `under` below it.
pub fn rows_left(h: f32, top: f32, under: &Section) -> usize {
    let room = h - SCREEN_FOOT - top - (section_size(under, PX).1 + 8.0) - 10.0;
    ((room / (10.0 * PX + 2.0)) as usize).saturating_sub(1)
}

/// A column of sections: its width and its height with the gaps between them.
fn panels_size(list: &[Section], px: f32) -> (f32, f32) {
    list.iter().map(|s| section_size(s, px)).fold((0.0, 6.0), |a, s| (a.0.max(s.0), a.1 + s.1 + 8.0))
}

/// What the crosshair is on, top middle: a swatch of the block's colour, its name, and under it what is
/// worth knowing about it (empty for most blocks). A thing with a model of its own (`picture`) shows it in the
/// swatch instead of the block's cube (bugs/2026-12-06_15-01-30: the reeds' panel showed a grass block).
pub fn looking_at(p: &mut Paint, name: &str, colour: [f32; 3], side: [f32; 3], pattern: u8, painted: [Option<&engine::textures::Pixels>; 2], picture: Option<&crate::sprite::Sprite>, note: &str, y: f32) {
    looking_in(p, name, colour, side, pattern, painted, picture, note, y, &Default::default(), &mut |_, _, _, _, _| {});
}

/// The side of a thing's picture in a chest's panel, and the room about it.
const GOODS: f32 = 28.0;
const GOODS_GAP: f32 = 14.0;

/// Where each of the numbers `n` stands with its picture before it, in rows no wider than `most`: the pictures' corners, and the size of it all.
fn goods_at(n: &[String], most: f32) -> (Vec<(f32, f32)>, f32, f32) {
    let (mut at, mut x, mut y, mut wide) = (Vec::new(), 0.0f32, 0.0f32, 0.0f32);
    for s in n {
        let w = GOODS + 4.0 + text_width(s);
        if x > 0.0 && x + w > most {
            (x, y) = (0.0, y + GOODS + 4.0);
        }
        at.push((x, y));
        wide = wide.max(x + w);
        x += w + GOODS_GAP;
    }
    (at, wide, if n.is_empty() { 0.0 } else { y + GOODS + 6.0 })
}

/// `looking_at` a chest: between its name and its note what is `inside`, each kind its picture (`look`) and how many, no names.
pub fn looking_in(p: &mut Paint, name: &str, colour: [f32; 3], side: [f32; 3], pattern: u8, painted: [Option<&engine::textures::Pixels>; 2], picture: Option<&crate::sprite::Sprite>, note: &str, y: f32, inside: &engine::stores::Inside, look: &mut dyn FnMut(&mut Paint, u16, f32, f32, f32)) {
    // Each comma-separated reading gets a little breathing room and its own tint, so machine readings scan as
    // distinct values instead of one run-on sentence. Long readings still wrap at word boundaries.
    // (no wider than clear of the goal's card at the right of a 1280 window)
    let cols = (((p.w - 80.0) / (ADV * PX)) as usize).clamp(8, 40);
    let mut lines: Vec<Vec<(String, [f32; 4])>> = Vec::new();
    let mut used = 0usize;
    for part in note.split(", ").filter(|s| !s.is_empty()) {
        let c = note_colour(part);
        for line in wrap(part, cols) {
            let n = line.chars().count();
            if lines.last().is_some_and(|l| !l.is_empty()) && used + 3 + n > cols {
                lines.push(Vec::new());
                used = 0;
            }
            if lines.is_empty() {
                lines.push(Vec::new());
            }
            let separated = !lines.last().unwrap().is_empty();
            lines.last_mut().unwrap().push((line, c));
            used += n + if separated { 3 } else { 0 };
        }
    }
    let note_w = lines.iter().map(|line| {
        line.iter().map(|(s, _)| text_width(s)).sum::<f32>() + line.len().saturating_sub(1) as f32 * text_width(" | ")
    }).fold(0.0, f32::max);
    let mut counts: Vec<String> = inside.items.iter().map(|i| i.1.to_string()).collect();
    // (the kinds there is no room for come last, without a picture)
    counts.extend((inside.more > 0).then(|| format!("+{}", inside.more)));
    let (spots, goods_w, goods_h) = goods_at(&counts, cols as f32 * ADV * PX);
    let w = note_w.max(text_width(name)).max(goods_w) + 34.0 + 20.0;
    let h = (1 + lines.len()) as f32 * LINE + 12.0 + goods_h;
    let x = (p.w - w) / 2.0;
    glass(p, x, y, w, h);
    brackets(p, [x - 4.0, y - 4.0, w + 8.0, h + 8.0], 8.0, false, CYAN);
    let (sx, sy) = (x + 6.0, y + (h - 16.0) / 2.0);
    match picture {
        Some(s) => s.draw(&mut |x, y, w, h, c| p.rect(x, y, w, h, c, 0), sx, sy, 16.0),
        None => cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), sx, sy, 16.0, colour, side, pattern, 1.0, painted),
    }
    p.text(x + 10.0 + 34.0, y + 7.0, name, [0.95, 0.95, 0.95, 1.0]);
    for (k, (s, at)) in counts.iter().zip(&spots).enumerate() {
        let (gx, gy) = (x + 10.0 + 34.0 + at.0, y + 7.0 + LINE + at.1);
        match inside.items.get(k) {
            Some(i) => {
                look(p, i.0, gx, gy, GOODS);
                p.text(gx + GOODS + 4.0, gy + (GOODS - 14.0) / 2.0, s, [0.95, 0.95, 0.95, 1.0]);
            }
            None => p.text(gx, gy + (GOODS - 14.0) / 2.0, s, [0.62, 0.68, 0.76, 1.0]),
        }
    }
    let y = y + goods_h;
    for (k, line) in lines.iter().enumerate() {
        let mut dx = x + 10.0 + 34.0;
        for (j, (part, c)) in line.iter().enumerate() {
            if j > 0 {
                p.text(dx, y + 7.0 + (1 + k) as f32 * LINE, " | ", [0.42, 0.48, 0.56, 1.0]);
                dx += text_width(" | ");
            }
            p.text(dx, y + 7.0 + (1 + k) as f32 * LINE, part, *c);
            dx += text_width(part);
        }
    }
}

/// What a chest holds stands in its panel whole, on every screen, each number clear of the next picture.
#[test]
fn a_chests_goods_stand_in_their_panel() {
    let id = |n: &str| engine::items::ITEMS.named(n).unwrap();
    let full = engine::stores::Inside { items: vec![(id("flint"), 1728); engine::stores::KINDS], more: 17, free: 3, name: String::new() };
    let few = engine::stores::Inside { items: vec![(id("flint"), 7)], more: 0, free: 26, name: String::new() };
    for (.., w, h) in crate::ui_fit::ui_sizes() {
        for inside in [&full, &few] {
            let mut drawn = Vec::new();
            let mut p = Paint::new(w, h);
            looking_in(&mut p, &crate::labels::called(&"W".repeat(engine::stores::NAME), "request chest"), [0.5; 3], [0.4; 3], 0, [None; 2], None, &inside.room(), 100.0, inside, &mut |_, _, x, y, s| drawn.push([x, y, x + s, y + s]));
            assert_eq!(drawn.len(), inside.items.len());
            assert!(drawn.iter().all(|b| b[0] >= 0.0 && b[2] + text_width("1728") <= w), "{w} x {h}");
            for (k, a) in drawn.iter().enumerate() {
                assert!(drawn[..k].iter().all(|b| b[1] != a[1] || b[2] + 4.0 + text_width("7") <= a[0]), "{w} x {h}");
            }
            assert!(p.out.iter().filter(|r| r.glyph != 0).all(|r| r.xy.iter().all(|v| (-1.0..=1.0).contains(v))), "{w} x {h}");
        }
    }
}

/// A look-at reading's colour by its one-word label (the developer, 2026-12-18: one word a value, each kind its own colour).
fn note_colour(part: &str) -> [f32; 4] {
    match part.split(' ').next().unwrap_or("") {
        "Needs" | "Waits" | "Blocked" | "Bursts" | "Smoking" | "Jammed" | "Stopped" => [1.0, 0.62, 0.32, 1.0],
        "Shaft" => [0.95, 0.78, 0.45, 1.0],
        "Wire" | "Cable" | "Flow" | "Loss" | "Warm" => [1.0, 0.92, 0.4, 1.0],
        "Steam" | "Pressure" => [0.78, 0.64, 1.0, 1.0],
        "Grows" => [0.6, 0.85, 0.75, 1.0],
        "Water" | "Depth" => [0.42, 0.82, 1.0, 1.0],
        "Heat" => [1.0, 0.55, 0.35, 1.0],
        _ => [0.72, 0.9, 0.67, 1.0],
    }
}

/// A health bar's colour at `f` of its most: green over 60 %, amber over 30 %, red under.
pub fn health_colour(f: f32) -> [f32; 4] {
    if f > 0.6 {
        HEALTH
    } else if f > 0.3 {
        [1.0, 0.78, 0.3, 1.0]
    } else {
        [1.0, 0.4, 0.35, 1.0]
    }
}

#[test]
fn a_health_bar_goes_amber_then_red_as_it_empties() {
    assert_eq!(health_colour(1.0), HEALTH);
    assert_eq!(health_colour(0.5)[2], 0.3);
    assert_eq!(health_colour(0.1), [1.0, 0.4, 0.35, 1.0]);
}

/// What the crosshair is on when it is a creature (bugs/2026-11-26_14-58-51): its name, its health left of its
/// most as a number and a bar; one that cannot be hurt (`max` 0) its name alone.
pub fn looking_at_creature(p: &mut Paint, name: &str, health: u8, max: u8, y: f32) {
    let note = if max == 0 { String::new() } else { format!("Health {health} / {max}") };
    let w = text_width(name).max(text_width(&note)).max(180.0) + 20.0;
    let h = if max == 0 { LINE + 12.0 } else { 2.0 * LINE + 24.0 };
    let x = (p.w - w) / 2.0;
    glass(p, x, y, w, h);
    brackets(p, [x - 4.0, y - 4.0, w + 8.0, h + 8.0], 8.0, false, CYAN);
    p.text(x + 10.0, y + 7.0, name, [0.95, 0.95, 0.95, 1.0]);
    if max > 0 {
        let c = health_colour(health as f32 / max as f32);
        p.text(x + 10.0, y + 7.0 + LINE, &note, c);
        // the bar on a dark track, a notch every point up to 20 (more would be a blur)
        let (bx, by, bw) = (x + 10.0, y + 9.0 + 2.0 * LINE, w - 20.0);
        p.rect(bx - 1.0, by - 1.0, bw + 2.0, 8.0, [0.0, 0.0, 0.0, 0.5], 0);
        p.rect(bx, by, bw * health as f32 / max as f32, 6.0, c, 0);
        p.rect(bx, by, bw * health as f32 / max as f32, 2.0, [1.0, 1.0, 1.0, 0.25], 0);
        if max <= 20 {
            for k in 1..max {
                p.rect(bx + bw * k as f32 / max as f32, by, 1.0, 6.0, [0.0, 0.0, 0.0, 0.45], 0);
            }
        }
    }
}

/// A group of F3's numbers: a heading, rows of label and value, and a bar graph under them.
pub struct Section {
    pub title: &'static str,
    /// Label, value, and how the value stands: 0 plain, 1 good, 2 near its limit, 3 over it.
    pub rows: Vec<(&'static str, String, u8)>,
    /// Bars, the newest last, each a share of the graph's height (over 1 is cut off and red), and the height
    /// of the line across it (what a bar should stay under).
    pub graph: Option<(Vec<f32>, f32)>,
}

/// A value's colour by how it stands (`Section::rows`): plain, good, near its limit, over it.
const TONES: [[f32; 4]; 4] = [[0.95, 0.95, 0.95, 1.0], [0.5, 0.9, 0.55, 1.0], [1.0, 0.8, 0.35, 1.0], [1.0, 0.42, 0.38, 1.0]];
/// A graph's height and one bar's width, in pixels.
const GRAPH_H: f32 = 48.0;
const BAR: f32 = 2.0;

/// The dark glass every panel of the HUD is made of: F3's groups, the chat, the hotbar, the labels.
pub const PANEL: [f32; 4] = [0.03, 0.05, 0.08, 0.72];

/// The HUD's accent colour (the menus' look, ADR 0023: HUD brackets).
pub const CYAN: [f32; 4] = [0.44, 0.83, 1.0, 1.0];

/// L-shaped corner brackets `arm` pixels long round a box: top-left and bottom-right, or all four corners.
pub fn brackets(p: &mut Paint, b: [f32; 4], arm: f32, all: bool, colour: [f32; 4]) {
    let ([x, y, w, h], t) = (b, 2.0);
    let corners: &[(bool, bool)] = if all { &[(false, false), (true, false), (false, true), (true, true)] } else { &[(false, false), (true, true)] };
    for &(right, low) in corners {
        let (cx, cy) = (if right { x + w - arm } else { x }, if low { y + h - t } else { y });
        p.rect(cx, cy, arm, t, colour, 0);
        let (vx, vy) = (if right { x + w - t } else { x }, if low { y + h - arm } else { y });
        p.rect(vx, vy, t, arm, colour, 0);
    }
}

/// The settings' high contrast interface: the menu's shade nearly solid, its numbers full strength.
static CONTRAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The crosshair's shape and colour, a choice's index each, its size in percent and how long a chat line stays, s.
static LOOK: [std::sync::atomic::AtomicU32; 4] = [const { std::sync::atomic::AtomicU32::new(0) }; 4];

/// What the settings say of how the HUD is drawn.
pub fn set_look(s: &crate::settings::Settings) {
    use crate::settings::S;
    CONTRAST.store(s.on(S::Contrast), std::sync::atomic::Ordering::Relaxed);
    for (l, v) in LOOK.iter().zip([S::Crosshair, S::CrossColour, S::CrossSize, S::ChatStays]) {
        l.store(s.get(v) as u32, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A small picture in a menu row's label: the label's character it starts at, over `PIC` spaces left for it, the icon's
/// kind (`icon`; `SWATCH` a plain square of the colour) and its colour.
pub type Pic = Option<(usize, usize, [f32; 4])>;
pub const PIC: usize = 3;
pub const SWATCH: usize = usize::MAX;

/// A row's or a tile's picture about (cx, cy), dark round its edge so it shows on the lit row's cyan too.
fn pic(p: &mut Paint, cx: f32, cy: f32, kind: usize, c: [f32; 4]) {
    let dark = [0.0, 0.02, 0.05, 0.85 * c[3]];
    if kind == SWATCH {
        p.rect(cx - 15.0, cy - 15.0, 30.0, 30.0, dark, 0);
        p.rect(cx - 12.0, cy - 12.0, 24.0, 24.0, c, 0);
    } else {
        cut(p, cx - 17.0, cy - 17.0, 34.0, 34.0, dark);
        icon(p, cx, cy, 12.0, kind, c);
    }
}

/// A button beside a menu row's box, as high: the waypoint list's Hide and Show.
pub fn side_box(b: [f32; 4]) -> [f32; 4] {
    [b[0] + b[2] + 18.0, b[1], SIDE_W, b[3]]
}
const SIDE_W: f32 = 96.0;

/// Draws a button (`side_box`, a picker's tile): lit under the pointer, in brackets when it is `now`'s choice.
pub fn button(p: &mut Paint, b: [f32; 4], text: &str, picture: Option<(usize, [f32; 4])>, lit: bool, now: bool) {
    cut(p, b[0], b[1], b[2], b[3], if lit { CYAN } else { [PANEL[0], PANEL[1], PANEL[2], 0.8] });
    if now {
        brackets(p, [b[0] - 3.0, b[1] - 3.0, b[2] + 6.0, b[3] + 6.0], 10.0, true, [1.0, 1.0, 1.0, 1.0]);
    }
    let mut x = b[0] + 14.0;
    if let Some((kind, c)) = picture {
        pic(p, b[0] + 24.0, b[1] + b[3] / 2.0, kind, c);
        x = b[0] + 48.0;
    }
    let ty = b[1] + (b[3] - 7.0 * PX) / 2.0;
    if lit { p.text_flat(x, ty, text, [0.01, 0.06, 0.12, 1.0], PX) } else { p.text_px(x, ty, text, [0.92, 0.95, 0.98, 0.95], PX) }
}

/// How many tiles a picker has in a row.
pub const TILE_COLS: usize = 4;

/// A picker's boxes on a UI `w` x `h`: `n` choices in rows of `TILE_COLS` under the page's title, then Back under them.
pub fn tile_boxes(w: f32, h: f32, n: usize) -> Vec<[f32; 4]> {
    let (tw, th, gap, top) = (214.0, 44.0, 8.0, (h * 0.36).max(200.0));
    let x = 96f32.min(w - 16.0 - TILE_COLS as f32 * (tw + gap)).max(16.0).floor();
    let at = |c: usize, r: usize| [x + c as f32 * (tw + gap), top + r as f32 * (th + gap), tw, th];
    (0..n).map(|k| at(k % TILE_COLS, k / TILE_COLS)).chain([at(0, n.div_ceil(TILE_COLS))]).collect()
}

/// Screen pixels a font pixel of the menu's buttons.
const MENU_PX: f32 = PX * 1.5;

/// A slider row: where its value sits on the track (0..1), the value as text, and whether that text is being typed.
pub type Slider = Option<(f32, String, bool)>;

/// A slider's track, after its label, and the room its number takes after that.
const TRACK: f32 = 320.0;
const NUMBER: f32 = 7.0 * ADV * MENU_PX;
/// Slider labels take at least this many characters' room, so the tracks line up (the longest one's).
const SLIDER_LABEL: usize = 17;

/// The letters a menu row takes on a UI `w` wide.
pub fn menu_cols(w: f32) -> usize {
    ((w - 64.0) / (ADV * MENU_PX) - 4.0).max(8.0) as usize
}

/// Menu buttons on an `h` px screen: x, y, width, height in px; a column left; lit ones take clicks. Rows stand 96 px
/// in (ADR 0279).
pub fn menu_boxes(w: f32, h: f32, items: &[String], sliders: &[Slider]) -> Vec<[f32; 4]> {
    let (bh, gap, glyph) = (50.0, 10.0, ADV * MENU_PX);
    // (more rows than fit from there start a little higher: the Esc menu's nine at 1280 x 720)
    let top = (h * 0.36).min(h - 12.0 - items.len() as f32 * (bh + gap) + gap).max(176.0);
    let width = |k: usize, l: &String| {
        let slider = if sliders.get(k).is_some_and(|s| s.is_some()) { 24.0 + TRACK + 24.0 + NUMBER } else { 0.0 };
        let chars = if slider > 0.0 { l.chars().count().max(SLIDER_LABEL) } else { l.chars().count() };
        20.0 + 4.0 * glyph + chars as f32 * glyph + slider + 12.0
    };
    let widest = items.iter().enumerate().map(|(k, l)| width(k, l)).fold(0.0, f32::max);
    let x = 96f32.min(w - 16.0 - widest).max(16.0).floor();
    items.iter().enumerate().map(|(k, l)| [x, top + k as f32 * (bh + gap), width(k, l), bh]).collect()
}

/// The lines over and under a menu's rows when it holds more than fit: without them a new world's Create button was
/// below the last row on a 1280 x 720 or 2560 x 1440 window, with nothing to say so. `first` is the first row
/// shown of `all`.
pub fn more_rows(p: &mut Paint, boxes: &[[f32; 4]], first: usize, all: usize) {
    let (Some(top), Some(foot)) = (boxes.first(), boxes.last()) else { return };
    let ink = [CYAN[0], CYAN[1], CYAN[2], 0.9];
    if first > 0 {
        p.text_px(top[0] + 4.0, top[1] - 24.0, "More above", ink, SMALL);
    }
    if first + boxes.len() < all {
        p.text_px(foot[0] + 4.0, foot[1] + foot[3] + 10.0, "More below: the wheel or the arrow keys", ink, SMALL);
    }
}

/// A slider row's track and number, each x, y, width and height, from its box and label.
pub fn slider_parts(b: [f32; 4], label: &str) -> ([f32; 4], [f32; 4]) {
    let glyph = ADV * MENU_PX;
    let x = b[0] + 20.0 + 4.0 * glyph + label.chars().count().max(SLIDER_LABEL) as f32 * glyph + 24.0;
    ([x, b[1], TRACK, b[3]], [x + TRACK + 24.0, b[1], NUMBER, b[3]])
}

/// The game's name: the title page draws it as the logo instead of plain text.
pub const GAME_NAME: &str = "TechnoApe";

/// The logo (`logo` below): the font's capitals `px` pixels a dot, the O a planet with a ring.
pub fn logo(p: &mut Paint, x: f32, y: f32, px: f32) {
    let cells = font_cells(include_str!("../../../data/font.txt")).unwrap_or_else(|e| panic!("data/font.txt: {e}"));
    for (k, ch) in "TECHNOAPE".chars().enumerate() {
        let cx = x + k as f32 * 7.0 * px;
        if ch == 'O' {
            continue; // the planet, after the letters, so its orbit crosses over them
        }
        let cell = cells[ch as usize - 32];
        // a navy shadow down and right, then the dots: white above, cyan in the lower three rows
        for pass in 0..2 {
            for (row, bits) in cell.iter().enumerate() {
                for col in 0..8 {
                    if bits >> col & 1 == 0 {
                        continue;
                    }
                    let (dx, dy) = (cx + (col as f32 - 1.0) * px, y + row as f32 * px);
                    if pass == 0 {
                        p.rect(dx + px * 0.35, dy + px * 0.35, px, px, [0.0, 0.05, 0.15, 0.85], 0);
                    } else {
                        p.rect(dx, dy, px, px, if row < 4 { [0.96, 0.98, 1.0, 1.0] } else { CYAN }, 0);
                    }
                }
            }
        }
    }
    planet(p, x + 5.0 * 7.0 * px + 2.5 * px, y + 3.5 * px, 3.5 * px);
}

/// A planet of radius `r` at (x, y): a dark disc lit from the upper right, a tilted ring round it whose
/// back half it hides.
fn planet(p: &mut Paint, x: f32, y: f32, r: f32) {
    let s = (r / 8.0).max(1.0);
    let ring = |p: &mut Paint, front: bool| {
        let (a, b, tilt) = (r * 1.75, r * 0.42, -0.35f32);
        for k in 0..96 {
            let t = k as f32 / 96.0 * std::f32::consts::TAU;
            if (t.sin() > 0.0) != front {
                continue;
            }
            let (ex, ey) = (a * t.cos(), b * t.sin());
            let (rx, ry) = (ex * tilt.cos() - ey * tilt.sin(), ex * tilt.sin() + ey * tilt.cos());
            p.rect(x + rx - s * 0.6, y + ry - s * 0.6, s * 1.2, s * 1.2, [0.44, 0.83, 1.0, 0.9], 0);
        }
    };
    ring(p, false);
    let n = (2.0 * r / s).ceil() as i32;
    for j in 0..n {
        let dy = -r + (j as f32 + 0.5) * s;
        let half = (r * r - dy * dy).max(0.0).sqrt();
        p.rect(x - half, y + dy - s / 2.0, 2.0 * half, s, [0.07, 0.2, 0.36, 1.0], 0);
        // the lit side: a disc offset towards the light, cut to the planet
        let (lx, ly) = (r * 0.35, -r * 0.35);
        let ld = dy - ly;
        let lh = (r * r * 0.8 - ld * ld).max(0.0).sqrt();
        let (l0, l1) = ((x + lx - lh).max(x - half), (x + lx + lh).min(x + half));
        if l1 > l0 {
            p.rect(l0, y + dy - s / 2.0, l1 - l0, s, [0.2, 0.55, 0.78, 1.0], 0);
        }
    }
    ring(p, true);
}

/// The menu (title and Esc): a shade fading from the left, the page title large with a readout, a numbered list; the
/// pointer's button a solid cyan box in corner brackets. `first`: rows scrolled above. `ease`: 0 to 1 over about a
/// tenth of a second. `tones`: 1 warning (red), 2 heading, 3 and up a "key: value" row with `TINTS[tone - 3]`; `ACTION`
/// the page's deed button, green.
pub const TINTS: [[f32; 3]; 8] = [
    [0.96, 0.98, 1.0],  // white: a name
    [0.55, 0.62, 0.7],  // grey: nothing chosen
    [1.0, 0.85, 0.25],  // yellow: a seed
    [0.44, 0.83, 1.0],  // cyan
    [0.42, 0.86, 0.45], // green
    [0.8, 0.9, 0.3],    // lime
    [1.0, 0.62, 0.22],  // orange
    [1.0, 0.42, 0.38],  // red
];
pub const ACTION: u8 = 255;
/// `HEAD + t` marks a group's heading drawn in `TINTS[t]`.
pub const HEAD: u8 = 200;

/// Night over a planet's edge, the ground under every start-up and loading screen: stars, and the curve of a world with
/// the light of its air along it. `secs` moves the stars' twinkle.
pub fn night(p: &mut Paint, secs: f32) {
    p.rect(0.0, 0.0, p.w, p.h, [0.015, 0.02, 0.035, 1.0], 0);
    let mut seed = 0x9e37_79b9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for k in 0..140 {
        let (x, y, bright, warm) = (next() * p.w, next() * p.h * 0.9, next(), next());
        // (whole pixels: a star between two would swell and shrink as the window is dragged)
        let size = if k % 9 == 0 { 3.0 } else { 2.0 };
        let a = (0.12 + 0.6 * bright * bright) * (0.8 + 0.2 * (secs * (0.6 + bright) + k as f32).sin());
        p.rect(x.floor(), y.floor(), size, size, if warm > 0.75 { [1.0, 0.86, 0.66, a] } else { [0.78, 0.88, 1.0, a] }, 0);
    }
    // the planet, in columns of 4: its top at `EDGE` of the height, its light strongest right of the middle, where the sun comes up
    const STEP: f32 = 4.0;
    let (r, top) = (p.w * 1.5, p.h * EDGE);
    for k in 0..(p.w / STEP).ceil() as usize {
        let x = k as f32 * STEP;
        let off = x + STEP / 2.0 - p.w / 2.0;
        let y = ((top + r - (r * r - off * off).sqrt()) / STEP).round() * STEP;
        let sun = (-((x / p.w - 0.64) / 0.26).powi(2)).exp();
        for (over, tall, a) in [(44.0, 20.0, 0.05), (24.0, 12.0, 0.12), (12.0, 8.0, 0.26), (4.0, 4.0, 0.6)] {
            p.rect(x, y - over, STEP, tall, [0.3, 0.68, 1.0, a * (0.15 + 0.85 * sun)], 0);
        }
        p.rect(x, y, STEP, 4.0, [0.55 + 0.4 * sun, 0.8 + 0.15 * sun, 1.0, 0.25 + 0.75 * sun], 0);
        let mut at = y + 4.0;
        for (tall, c) in [(12.0, [0.05, 0.2, 0.34]), (24.0, [0.035, 0.13, 0.24]), (p.h, [0.02, 0.07, 0.14])] {
            let tall = f32::min(tall, p.h - at);
            if tall <= 0.0 {
                break;
            }
            let lit = 0.35 + 0.65 * sun;
            p.rect(x, at, STEP, tall, [0.012 + c[0] * lit, 0.016 + c[1] * lit, 0.03 + c[2] * lit, 1.0], 0);
            at += tall;
        }
    }
}

/// Where `night`'s planet begins, of the height.
const EDGE: f32 = 0.86;

/// Text centred on the screen.
fn centred(p: &mut Paint, y: f32, s: &str, colour: [f32; 4], px: f32) {
    p.text_px(((p.w - s.chars().count() as f32 * ADV * px) / 2.0).floor(), y, s, colour, px);
}

/// The size of the name on the loading screens, pixels a dot, and its width.
const LOGO: f32 = 12.0;
const LOGO_W: f32 = 9.0 * 7.0 * LOGO - 2.0 * LOGO;

/// A start or a world loading: the game's name, what is done (`what`), the stage and a bar with its share that the
/// logo's planet rides, a line on how the game works, and what it is built with; `quit` a button under the bar: its box
/// (the review of bugs/2026-11-25_19-56-13). Over whatever is drawn before it (`night`, or the title's world). 
pub fn loading(p: &mut Paint, what: &str, stage: &str, f: f32, quit: bool) -> [f32; 4] {
    let (bw, bh) = ((p.w * 0.5).min(720.0).floor(), 14.0);
    let (x, y) = (((p.w - bw) / 2.0).floor(), (p.h * 0.53).floor());
    logo(p, ((p.w - LOGO_W) / 2.0).floor(), y - 212.0, LOGO);
    centred(p, y - 86.0, &what.to_uppercase(), CYAN, PX * 1.5);
    let share = format!("{:.0}%", f * 100.0);
    centred(p, y - 56.0, &if stage.is_empty() { share } else { format!("{stage}  {share}") }, [0.85, 0.9, 0.95, 1.0], PX);
    cut(p, x - 3.0, y - 3.0, bw + 6.0, bh + 6.0, [0.03, 0.06, 0.1, 0.9]);
    let done = (bw * f.clamp(0.0, 1.0)).floor();
    p.rect(x, y, done, bh, [0.42, 0.86, 0.45, 0.95], 0);
    p.rect(x, y, done, 4.0, [0.72, 1.0, 0.72, 0.5], 0);
    planet(p, x + done, y + bh / 2.0, 17.0);
    let q = [((p.w - 160.0) / 2.0).floor(), y + bh + 36.0, 160.0, 40.0];
    if quit {
        cut(p, q[0], q[1], q[2], q[3], [0.05, 0.09, 0.14, 0.9]);
        centred(p, q[1] + (q[3] - LINE) / 2.0 + 4.0, "Quit", [0.85, 0.9, 0.95, 1.0], PX);
    }
    centred(p, q[1] + q[3] + 42.0, TIPS[(crate::boot::clock() / TIP_S) as usize % TIPS.len()], [0.62, 0.74, 0.86, 1.0], PX);
    built_with(p, crate::upscale::DLSS_BUILT);
    q
}

/// What the loading screens tell, one after another: true in every world and from the first day, no key named (they may
/// have been changed).
const TIPS: [&str; 8] = [
    "The journal shows what you can make next, and what it leads to.",
    "Cold? Wear clothes, get out of the wind or stand by a fire.",
    "Things left behind where you died? A waypoint shows the place.",
    "Sleep in a bed to pass the night and to make it your home.",
    "Fire needs air. In space, a rocket brings its own.",
    "A chest needs a funnel to fill a belt or to empty one.",
    "The recipe list shows how each thing is made and what it is for.",
    "The map shows the whole planet. Turn it, and look at other worlds too.",
];
/// How long each stands, s.
const TIP_S: f64 = 7.0;

#[test]
fn every_tip_fits_the_narrowest_screen() {
    for t in TIPS {
        assert!(text_width(t) < 1024.0 - 32.0, "{t}");
    }
}

/// The loading screen while the graphics card's programs are made (`boot::Making`), `done` of `parts` after `secs`; the Quit button's box. After
/// an update that takes minutes, the sea's part nearly all of them: the bar goes by the clock (`prepared`), a light runs along it, and
/// after 5 s it says why.
pub fn preparing(p: &mut Paint, done: u32, parts: u32, secs: f32) -> [f32; 4] {
    let s = secs as u32;
    let f = prepared(secs);
    // (how many there are is known a moment later)
    let count = if parts > 0 { format!("  {done} of {parts} parts") } else { String::new() };
    let q = loading(p, "Preparing the graphics", &format!("{}:{:02}{count}", s / 60, s % 60), f, true);
    // (along the done part, short of the ape)
    let bw = (p.w * 0.5).min(720.0).floor();
    let (x, y, room) = (((p.w - bw) / 2.0).floor(), (p.h * 0.53).floor(), bw * f - 24.0);
    let w = (bw * 0.08).min(room);
    if w > 0.0 {
        p.rect(x + (room - w) * (secs * 0.7).fract(), y, w, 14.0, [1.0, 1.0, 1.0, 0.28], 0);
    }
    if secs >= 5.0 {
        centred(p, q[1] + q[3] + 16.0, PREPARING, [0.95, 0.97, 1.0, 1.0], PX);
    }
    q
}

/// How far the graphics are after `secs`, by a first start on the developer's PC (37 s, 2026-12-25): the parts are made side by side, and
/// most are done in the last half of it, so counting them would stand still first. A slower PC goes on ever slower over the last tenth.
fn prepared(secs: f32) -> f32 {
    const WHOLE_S: f32 = 37.0;
    let over = (secs / WHOLE_S - 1.0).max(0.0);
    0.9 * (secs / WHOLE_S).min(1.0) + 0.09 * (1.0 - (-over * 0.5).exp())
}

/// The bar of a long first start always goes on, and never says it is done.
#[test]
fn the_bar_of_the_graphics_never_stands_still() {
    let f: Vec<f32> = (0..=40).map(|k| prepared(k as f32 * 10.0)).collect();
    assert!(f[0] == 0.0 && f.windows(2).all(|w| w[1] > w[0]) && f[40] < 1.0, "{f:?}");
}

/// Why `preparing` takes long, said once it does.
const PREPARING: &str = "The first start after an update takes a few minutes, the next ones seconds.";

/// The technology the game is built with, at the foot of the loading screens and the splash. NVIDIA's licence wants DLSS named on
/// a game's splash screen; its logo needs NVIDIA's written approval first, so words only, and only in a build with DLSS.
pub fn built_with_lines(dlss: bool) -> [&'static str; 2] {
    [if dlss { "NVIDIA DLSS     AMD FidelityFX Super Resolution 3" } else { "AMD FidelityFX Super Resolution 3" }, "Pillars of Simulation Engine"]
}

/// `built_with_lines`, and under them NVIDIA's trademark notice in a DLSS build.
fn built_with(p: &mut Paint, dlss: bool) {
    let y = p.h - if dlss { 92.0 } else { 56.0 };
    for (k, l) in built_with_lines(dlss).into_iter().enumerate() {
        centred(p, y + k as f32 * LINE, l, [0.8, 0.88, 0.96, 1.0], PX);
    }
    if dlss {
        for (k, l) in ["NVIDIA and the NVIDIA logo are trademarks and/or registered trademarks of", "NVIDIA Corporation in the U.S. and other countries."].into_iter().enumerate() {
            centred(p, y + 50.0 + k as f32 * 18.0, l, [0.6, 0.68, 0.78, 1.0], PX * 0.75);
        }
    }
}

/// How long what the game is built with stands on the screen at the least before the title, the loading screens before it
/// counted (`boot::shown`), unless a key or click ends it.
pub const SPLASH_SECONDS: f32 = 2.5;

/// What is left of `SPLASH_SECONDS` once the game is ready (a double-clicked game only, lib.rs): the loading screen, its bar gone.
pub fn splash(p: &mut Paint, dlss: bool, secs: f32) {
    night(p, secs);
    let y = (p.h * 0.53).floor();
    logo(p, ((p.w - LOGO_W) / 2.0).floor(), y - 212.0, LOGO);
    built_with(p, dlss);
}

/// The build's name in the title's lower right corner, for whoever asks a friend which one they have.
pub fn version(p: &mut Paint, build: &str) {
    let s = format!("Version {build}");
    p.text_px(p.w - text_width(&s) - 20.0, p.h - 32.0, &s, [0.7, 0.8, 0.9, 0.8], PX);
}

/// The title page's rows and the world list's: a name with a line under it (after the label's `:`), or a plain low one.
/// Their boxes on a UI `w` x `h`, all as wide as the widest needs, `high` for the rows with a line.
pub fn card_boxes(w: f32, h: f32, items: &[String]) -> Vec<[f32; 4]> {
    let mut y = (h * 0.36).max(200.0).floor();
    let wide = items.iter().map(|l| {
        let (name, line) = card(l);
        (name.chars().count() as f32 * ADV * MENU_PX).max(line.chars().count() as f32 * ADV * SMALL) + 48.0
    });
    let wide = wide.fold(440.0, f32::max).min(w - 32.0);
    let x = 96f32.min(w - 16.0 - wide).max(16.0).floor();
    items
        .iter()
        .map(|l| {
            let b = [x, y, wide, if card(l).1.is_empty() { CARD_LOW } else { CARD }];
            y += b[3] + CARD_GAP;
            b
        })
        .collect()
}

/// A card's height with and without a line under its name, and the room between two.
pub const CARD: f32 = 62.0;
pub const CARD_LOW: f32 = 42.0;
pub const CARD_GAP: f32 = 8.0;

/// A label's name and the line under it.
fn card(label: &str) -> (&str, &str) {
    label.split_once(':').map_or((label, ""), |(n, l)| (n, l.trim()))
}

/// The cards of `card_boxes`: `tones` as `menu`'s (the line in the tone's colour), `ACTION` the one to press first, filled.
fn cards(p: &mut Paint, boxes: &[[f32; 4]], items: &[String], tones: &[u8], hover: Option<usize>, slid: impl Fn(usize) -> f32) {
    for (k, (b, label)) in boxes.iter().zip(items).enumerate() {
        let (lit, tone, (name, line)) = (hover == Some(k), tones.get(k).copied().unwrap_or(0), card(label));
        let [x, y, w, h] = [b[0] + slid(k), b[1], b[2], b[3]];
        let tint = (tone as usize).checked_sub(3).and_then(|t| TINTS.get(t)).map_or([0.66, 0.75, 0.85, 1.0], |c| [c[0], c[1], c[2], 1.0]);
        let mark = if tone == ACTION { [0.42, 0.86, 0.45, 1.0] } else { CYAN };
        if lit {
            for (grow, a) in [(8.0, 0.07), (5.0, 0.12), (3.0, 0.2)] {
                cut(p, x - grow, y - grow, w + 2.0 * grow, h + 2.0 * grow, [mark[0], mark[1], mark[2], a]);
            }
            cut(p, x, y, w, h, mark);
        } else {
            cut(p, x, y, w, h, if tone == ACTION { [0.06, 0.2, 0.12, 0.8] } else { [PANEL[0], PANEL[1], PANEL[2], 0.6] });
            p.rect(x, y + 2.0, 4.0, h - 4.0, [mark[0], mark[1], mark[2], if tone == ACTION { 1.0 } else { 0.5 }], 0);
        }
        // (the capitals 7 dots high; the two lines as one block in the middle)
        let tall = 7.0 * MENU_PX + if line.is_empty() { 0.0 } else { 9.0 + 7.0 * SMALL };
        let ty = y + ((h - tall) / 2.0).floor();
        let ink = [0.01, 0.06, 0.12, 1.0];
        if lit {
            p.text_flat(x + 22.0, ty, name, ink, MENU_PX);
            p.text_flat(x + 22.0, ty + 7.0 * MENU_PX + 9.0, line, [0.02, 0.12, 0.2, 1.0], SMALL);
        } else {
            p.text_px(x + 22.0, ty, name, [0.96, 0.98, 1.0, 1.0], MENU_PX);
            p.text_px(x + 22.0, ty + 7.0 * MENU_PX + 9.0, line, tint, SMALL);
        }
    }
}

/// Whether a row of this tone is a heading: no button, and no number.
pub fn is_head(tone: u8) -> bool {
    tone == 2 || (HEAD..ACTION).contains(&tone)
}

/// The numbers of `n` rows of these tones after `first` numbered ones: none on a heading.
fn numbers(tones: &[u8], n: usize, first: usize) -> Vec<Option<usize>> {
    let mut at = first;
    (0..n).map(|k| (!is_head(tones.get(k).copied().unwrap_or(0))).then(|| { at += 1; at })).collect()
}

/// `pics` are the rows' pictures; `first`: how many numbered rows are scrolled past. `as_cards`: the rows as `cards` (the title, the world list).
pub fn menu(p: &mut Paint, title: &str, items: &[String], sliders: &[Slider], tones: &[u8], pics: &[Pic], hint: &str, hover: Option<usize>, marks: Option<Marks>, first: usize, ease: (f32, f32), as_cards: bool) {
    // the world a little darker under any menu but the title's, whose backdrop is the picture
    if title != GAME_NAME {
        p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.01, 0.03, 0.35], 0);
    }
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // the rows come in from the left one after another; the lit one stands out a little to the right
    let slid = |k: usize, lit: bool| -36.0 * (1.0 - smooth(ease.0 * (1.0 + 0.12 * items.len() as f32) - 0.12 * k as f32)) + if lit { 8.0 * smooth(ease.1) } else { 0.0 };
    let contrast = CONTRAST.load(std::sync::atomic::Ordering::Relaxed);
    let dark = if contrast { 0.94 } else { 0.45 };
    let boxes = if as_cards { card_boxes(p.w, p.h, items) } else { menu_boxes(p.w, p.h, items, sliders) };
    let (x, top) = boxes.first().map_or((96.0, p.h * 0.36), |b| (b[0], b[1]));
    // the hint in as many lines as the UI's width needs, three at the most: the elevator's desk lists what it still takes
    let hint_lines = wrap(hint, ((p.w - x - 38.0) / (ADV * PX * 1.25)).max(10.0) as usize);
    let hint_at = |p: &mut Paint, y: f32| {
        for (k, l) in hint_lines.iter().take(3).enumerate() {
            p.text_px(x + 4.0 + if title == GAME_NAME { 0.0 } else { 18.0 }, y + k as f32 * 25.0, l, [0.7, 0.8, 0.9, 1.0], PX * 1.25);
        }
    };
    // (as far as the widest row reaches, where the rows came nearer the edge on a narrow UI)
    // (the cards' is no wider than they are: the title's planet stands beside them)
    let shade = (if as_cards { x } else { x + 900.0 }).max(boxes.iter().map(|b| b[0] + b[2] + 40.0).fold(0.0, f32::max));
    p.rect(0.0, 0.0, shade, p.h, [0.0, 0.02, 0.05, dark], 0);
    for k in 0..64 {
        p.rect(shade + k as f32 * 4.0, 0.0, 4.0, p.h, [0.0, 0.02, 0.05, dark * (1.0 - (k as f32 + 1.0) / 65.0)], 0);
    }
    if title == GAME_NAME {
        logo(p, x, top - 190.0, 12.0);
        hint_at(p, top - 82.0);
    } else {
        p.rect(x, top - 150.0, 3.0, 84.0, CYAN, 0);
        p.text_px(x + 22.0, top - 150.0, &title.to_uppercase(), [1.0, 1.0, 1.0, 1.0], PX * 3.0);
        hint_at(p, top - 92.0);
    }
    if as_cards {
        return cards(p, &boxes, items, tones, hover, |k| slid(k, hover == Some(k)));
    }
    let lp = MENU_PX;
    let numbers = numbers(tones, boxes.len(), first);
    for (k, (b, label)) in boxes.iter().zip(items).enumerate() {
        let lit = hover == Some(k);
        let dx = slid(k, lit);
        let b = &[b[0] + dx, b[1], b[2], b[3]];
        let ty = b[1] + (b[3] - 7.0 * lp) / 2.0;
        let tone = tones.get(k).copied().unwrap_or(0);
        if is_head(tone) {
            // a group's heading in its colour, a line of it under the words (bugs/2026-11-29_08-09-26)
            let c = TINTS.get((tone as usize).wrapping_sub(HEAD as usize)).map_or(CYAN, |c| [c[0], c[1], c[2], 1.0]);
            p.text_px(b[0] + 4.0, ty + 6.0, &label.to_uppercase(), c, PX * 1.25);
            if tone != 2 {
                p.rect(b[0] + 4.0, b[1] + b[3] - 3.0, b[2] - 8.0, 2.0, [c[0], c[1], c[2], 0.45], 0);
            }
            continue;
        }
        let red = [1.0, 0.42, 0.38, 1.0];
        let green = [0.42, 0.86, 0.45, 1.0];
        let tint = (tone as usize).checked_sub(3).and_then(|t| TINTS.get(t)).map(|c| [c[0], c[1], c[2], 1.0]);
        if !lit {
            cut(p, b[0], b[1], b[2], b[3], [PANEL[0], PANEL[1], PANEL[2], 0.5]);
            let bar = match (tone, tint) {
                (1, _) => red,
                (ACTION, _) => green,
                (_, Some(c)) => [c[0], c[1], c[2], 0.7],
                _ => [CYAN[0], CYAN[1], CYAN[2], 0.4],
            };
            p.rect(b[0], b[1] + 2.0, 3.0, b[3] - 4.0, bar, 0);
        }
        let tw = b[2];
        if lit {
            // the lit row glows as the slot in hand does
            for (grow, a) in [(8.0, 0.07), (5.0, 0.12), (3.0, 0.2)] {
                cut(p, b[0] - grow, b[1] - grow, tw + 2.0 * grow, b[3] + 2.0 * grow, [CYAN[0], CYAN[1], CYAN[2], a]);
            }
            cut(p, b[0], b[1], tw, b[3], CYAN);
            brackets(p, [b[0] - 6.0, b[1] - 6.0, tw + 12.0, b[3] + 12.0], 12.0, false, CYAN);
        }
        let (n, lx) = (numbers[k].map_or(String::new(), |n| format!("{n:02}")), b[0] + 20.0 + 4.0 * ADV * lp);
        if lit {
            let ink = [0.01, 0.06, 0.12, 1.0];
            p.text_flat(b[0] + 20.0, ty, &n, ink, lp);
            p.text_flat(lx, ty, label, ink, lp);
        } else {
            p.text_px(b[0] + 20.0, ty, &n, [0.44, 0.83, 1.0, if contrast { 1.0 } else { 0.6 }], lp);
            match (tint, label.find(':')) {
                // the key dimmer, its value in the row's colour, where the label has it
                (Some(c), Some(i)) => {
                    p.text_px(lx, ty, &label[..=i], [0.62, 0.72, 0.82, 0.95], lp);
                    p.text_px(lx + label[..=i].chars().count() as f32 * ADV * lp, ty, &label[i + 1..], c, lp);
                }
                _ => p.text_px(lx, ty, label, if tone == 1 { red } else if tone == ACTION { green } else { [0.92, 0.95, 0.98, 0.95] }, lp),
            }
        }
        if let Some(Some((at, kind, c))) = pics.get(k) {
            pic(p, lx + (*at as f32 + PIC as f32 / 2.0) * ADV * lp - 8.0, b[1] + b[3] / 2.0, *kind, *c);
        }
        if let Some(Some((at, value, typing))) = sliders.get(k) {
            let (t, n) = slider_parts(*b, label);
            let (ink, dim) = if lit { ([0.01, 0.06, 0.12, 1.0], [0.01, 0.06, 0.12, 0.35]) } else { (CYAN, [0.44, 0.83, 1.0, 0.25]) };
            let (cy, at) = (t[1] + t[3] / 2.0, at.clamp(0.0, 1.0));
            p.rect(t[0], cy - 2.0, t[2], 4.0, dim, 0);
            p.rect(t[0], cy - 2.0, t[2] * at, 4.0, ink, 0);
            p.rect(t[0] + t[2] * at - 5.0, cy - 12.0, 10.0, 24.0, if lit { ink } else { [0.96, 0.98, 1.0, 1.0] }, 0);
            let shown = value.clone();
            if *typing {
                // the number being typed sits in its own dark field, bracketed
                p.rect(n[0] - 8.0, n[1] + 4.0, n[2], n[3] - 8.0, [0.02, 0.04, 0.07, 0.95], 0);
                brackets(p, [n[0] - 8.0, n[1] + 4.0, n[2], n[3] - 8.0], 8.0, true, CYAN);
                if let Some(m) = marks {
                    field_marks(p, n[0], ty, lp, &(0..shown.chars().count()).collect::<Vec<_>>(), 0, usize::MAX, m);
                }
                p.text_px(n[0], ty, &shown, [1.0, 1.0, 1.0, 1.0], lp);
            } else if lit {
                p.text_flat(n[0], ty, &shown, ink, lp);
            } else {
                p.text_px(n[0], ty, &shown, [0.92, 0.95, 0.98, 0.95], lp);
            }
        }
    }
}

/// Characters a line of the report's form holds.
const BUG_COLS: usize = 60;

/// The report's form on a screen `w` x `h`: x, y, width, height.
fn bug_panel(w: f32, h: f32) -> [f32; 4] {
    let (pw, ph) = (BUG_COLS as f32 * ADV * PX + 40.0, 17.0 * LINE + 50.0);
    [(w - pw) / 2.0, (h - ph) / 2.0, pw, ph]
}

/// The boxes of what a report is about, one a row of `report::ABOUT`, side by side in the form.
pub fn about_boxes(w: f32, h: f32) -> Vec<[f32; 4]> {
    let [x, y, ..] = bug_panel(w, h);
    let mut at = x + 20.0;
    crate::report::ABOUT
        .iter()
        .map(|a| {
            let b = [at, y + 14.0 + LINE * 2.0, text_width(a.name) + 20.0, LINE + 8.0];
            at += b[2] + 8.0;
            b
        })
        .collect()
}

/// The report's form (F9): a panel in the middle of the screen, what it is about (row `about` of `report::ABOUT`) and
/// the text written so far.
pub fn bug_form(p: &mut Paint, about: usize, text: &str, marks: Marks) {
    let cols = BUG_COLS;
    let [x, y, pw, ph] = bug_panel(p.w, p.h);
    p.rect(0.0, 0.0, p.w, p.h, [0.0, 0.0, 0.0, 0.35], 0);
    p.rect(x, y, pw, ph, [0.02, 0.04, 0.07, 0.9], 0);
    brackets(p, [x, y, pw, ph], 16.0, true, CYAN);
    p.text_px(x + 20.0, y + 16.0, "REPORT", [1.0, 1.0, 1.0, 1.0], PX * 1.5);
    for (k, (a, b)) in crate::report::ABOUT.iter().zip(about_boxes(p.w, p.h)).enumerate() {
        let on = k == about;
        cut(p, b[0], b[1], b[2], b[3], if on { CYAN } else { [CYAN[0], CYAN[1], CYAN[2], 0.14] });
        let ty = b[1] + (b[3] - 8.0 * PX) / 2.0;
        if on {
            p.text_flat(b[0] + 10.0, ty, a.name, [0.01, 0.06, 0.12, 1.0], PX);
        } else {
            p.text(b[0] + 10.0, ty, a.name, [0.92, 0.95, 0.98, 0.95]);
        }
    }
    let ask = crate::report::ABOUT[about.min(crate::report::ABOUT.len() - 1)].ask;
    p.text(x + 20.0, y + 20.0 + LINE * 4.0, ask, [1.0, 1.0, 1.0, 1.0]);
    p.text(x + 20.0, y + 20.0 + LINE * 5.0, "Tab or a click: what it is about. Enter saves, Esc cancels.", [0.7, 0.76, 0.82, 1.0]);
    let top = y + 20.0 + LINE * 6.6;
    p.rect(x + 14.0, top - 4.0, pw - 28.0, LINE * 10.0 + 8.0, [0.44, 0.83, 1.0, 0.06], 0);
    p.rect(x + 14.0, top - 4.0, 2.0, LINE * 10.0 + 8.0, [0.44, 0.83, 1.0, 0.5], 0);
    let lines = wrap(text, cols);
    let idx = wrapped_index(text, &lines);
    // ten lines show: the last ones, or from the caret's line when it is further up
    let caret_line = idx.iter().rposition(|l| l.first().is_none_or(|i| *i <= marks.caret)).unwrap_or(0);
    let first = lines.len().saturating_sub(10).min(caret_line);
    for k in first..lines.len().min(first + 10) {
        let (ly, from) = (top + (k - first) as f32 * LINE, if k == 0 { 0 } else { idx[k].first().copied().unwrap_or(usize::MAX) });
        let upto = idx.get(k + 1).and_then(|l| l.first().copied()).unwrap_or(usize::MAX);
        field_marks(p, x + 20.0, ly, PX, &idx[k], from, upto, marks);
        p.text(x + 20.0, ly, &lines[k], [1.0, 1.0, 1.0, 1.0]);
    }
}

/// The edges of every face of the thing `th` in air cell `b` (a plant's: its box) (ADR 0144): the outline on the thing.
pub fn thing_ghost(world: &World, still: &engine::clutter::Still, b: engine::world::Block, th: &engine::clutter::Thing, colour: [u8; 4]) -> Vec<GhostVert> {
    let c = world.bodies[b.body as usize].centre;
    let v = |p: glam::DVec3| GhostVert { pos: (p - c).as_vec3().to_array(), body: crate::gpu::gpu_body(b.body) as u32, colour };
    let mut out = Vec::new();
    for [o, u, e] in engine::clutter::thing_faces(world, still, b, th) {
        let q = [o, u, u + e - o, e];
        for k in 0..4 {
            out.push(v(q[k]));
            out.push(v(q[(k + 1) % 4]));
        }
    }
    out.truncate(GHOST_MAX);
    out
}

/// The twelve edges of cell `c` of rigid body `b` at its pose as the server last told it: the outline on a body's
/// aimed block (bugs/2026-11-26_14-51-04).
pub fn body_ghost(world: &World, b: &engine::rigid::Rigid, at: (glam::DVec3, glam::DQuat), c: IVec3, colour: [u8; 4]) -> Vec<GhostVert> {
    let bi = world.nearest(b.pos);
    let centre = world.bodies[bi].centre;
    let com = b.shape.as_ref().map_or(glam::DVec3::ZERO, |s| s.com);
    let v = |k: IVec3| GhostVert { pos: (at.0 + at.1 * ((c + k).as_dvec3() - com) - centre).as_vec3().to_array(), body: crate::gpu::gpu_body(bi as u16) as u32, colour };
    let mut out = Vec::new();
    for a in 0..3 {
        for k in 0..4 {
            let mut o = IVec3::ZERO;
            (o[(a + 1) % 3], o[(a + 2) % 3]) = (k & 1, k >> 1);
            let mut e = o;
            e[a] = 1;
            out.push(v(o));
            out.push(v(e));
        }
    }
    out
}

/// Edges of every face of the shape with no shape cell beside it: its outline on the curved grid. Grid point p of body
/// `bi`'s face sits where the mesh draws it, between the exact lattice points as shader.wgsl `place` does (was up to 2
/// mm off, bug 2026-11-11_17-38-47).
pub(crate) fn grid_point(world: &World, bi: u16, face: u8) -> impl Fn(IVec3) -> [f32; 3] + '_ {
    let body = &world.bodies[bi as usize];
    let n = body.lattice(0) as i32;
    move |p: IVec3| {
        let l0 = p.map(|c| c.div_euclid(n) * n);
        let t = (p - l0).as_dvec3() / n as f64;
        let d = |i: i32, j: i32| body.dir(face as usize, i as f64, j as f64);
        let u0 = d(l0.x, l0.y).lerp(d(l0.x + n, l0.y), t.x);
        let u1 = d(l0.x, l0.y + n).lerp(d(l0.x + n, l0.y + n), t.x);
        let r = body.layer_r(l0.z as f64) + (body.layer_r((l0.z + n) as f64) - body.layer_r(l0.z as f64)) * t.z;
        (u0.lerp(u1, t.y) * r).as_vec3().to_array()
    }
}

/// The 3D gas overlay's reach for the air at rest, m: a box of its air in each open cell within it of the player's.
pub const AIR_R: i32 = 8;
/// The most gas overlay cells drawn (ADR 0337): the server's and the air's; six faces of two triangles each.
pub const GAS_CELLS: usize = engine::gas::SENT_MAX + ((2 * AIR_R + 1) * (2 * AIR_R + 1) * (2 * AIR_R + 1)) as usize;

/// A gas's colour on the overlay (ADR 0337; the developer's: oxygen green, CO2 dark red, nitrogen light red, argon
/// purple, vacuum grey; steam pale blue, smoke dark brown).
fn gas_rgb(kind: usize) -> [u8; 3] {
    use engine::gas::{AR, CO2, H2O, N2, O2, SMOKE, VACUUM};
    match kind {
        N2 => [255, 150, 150],
        O2 => [60, 220, 80],
        AR => [160, 80, 230],
        CO2 => [140, 15, 20],
        H2O => [150, 200, 255],
        SMOKE => [75, 55, 40],
        VACUUM => [128, 128, 128],
        _ => [255, 0, 255],
    }
}

/// The colour of a cell off its rest on the overlay: its kind's, more opaque the further over its threshold (0.2 at
/// it to 0.5 at a hundred times: CO2's dark red was lost under a bright fire at less).
pub fn gas_colour(kind: usize, k: f32) -> [u8; 4] {
    let [r, g, b] = gas_rgb(kind);
    [r, g, b, ((0.2 + 0.15 * k.log10()).clamp(0.2, 0.5) * 255.0) as u8]
}

/// The gas an air box in open cell `b` shows (ADR 0337): one gas at rest by mole share (Terra: about 78 of 100 dots
/// nitrogen, 21 oxygen, one argon); vacuum without air or below the Armstrong limit (Luna, Mars, space).
pub fn air_dot(world: &World, b: engine::world::Block) -> usize {
    let air = world.gases.get(b.body as usize).copied().flatten().or_else(|| world.rows.get(b.body as usize).and_then(|r| r.gases));
    let Some(g) = air.filter(|g| g.pa >= engine::vitals::ARMSTRONG) else { return engine::gas::VACUUM };
    let h = (b.pos.x as u32).wrapping_mul(73_856_093) ^ (b.pos.y as u32).wrapping_mul(19_349_663) ^ (b.pos.z as u32).wrapping_mul(83_492_791) ^ (b.face as u32).wrapping_mul(2_654_435_761);
    let mut r = (h.wrapping_mul(2_246_822_519) >> 8) as f64 / (1u32 << 24) as f64;
    // (the mix's order is `bodies::GASES`': n2, o2, ar, co2, the near gas's first four)
    for (s, &x) in g.mix.iter().enumerate() {
        if r < x {
            return s;
        }
        r -= x;
    }
    engine::gas::N2
}

/// The open cells within `AIR_R` of the player's cell `at` (the feet's), but those beside its body, for the overlay's air dots; none on a body without blocks.
pub fn open_near(world: &World, at: engine::world::Block) -> Vec<engine::world::Block> {
    if world.bodies[at.body as usize].gas {
        return Vec::new();
    }
    let r = AIR_R;
    let mut out = Vec::new();
    for dz in -r..=r {
        for dy in -r..=r {
            for dx in -r..=r {
                // (not the cells round the player's head and feet: a dot a hand's width from the eye fills the screen)
                if dx.abs() <= 1 && dy.abs() <= 1 && (-1..=2).contains(&dz) {
                    continue;
                }
                let b = engine::world::Block { pos: at.pos + IVec3::new(dx, dy, dz), ..at };
                if Shape::one(b).fits(world) && world.block(b) == engine::blocks::AIR {
                    out.push(b);
                }
            }
        }
    }
    out
}

/// The gas overlay's legend (ADR 0337), in its order: each kind and the name it is given.
pub const GAS_LEGEND: [(usize, &str); 7] = [
    (engine::gas::N2, "Nitrogen N2"),
    (engine::gas::O2, "Oxygen O2"),
    (engine::gas::AR, "Argon Ar"),
    (engine::gas::CO2, "Carbon dioxide CO2"),
    (engine::gas::H2O, "Steam H2O"),
    (engine::gas::SMOKE, "Smoke"),
    (engine::gas::VACUUM, "Vacuum"),
];

/// The gas overlay's lines in the overlays' pane: each kind's colour, name and how much of it is in one cell (`read`, from `gas_here`), then its pressure,
/// with no colour.
pub fn gas_rows(read: &[String; 8]) -> Vec<([f32; 4], &'static str, String)> {
    let row = |(k, value): (usize, &String)| match GAS_LEGEND.get(k) {
        Some(&(kind, name)) => {
            let c = gas_rgb(kind).map(|v| v as f32 / 255.0);
            ([c[0], c[1], c[2], 1.0], name, value.clone())
        }
        None => ([0.0; 4], "Pressure", value.clone()),
    };
    read.iter().enumerate().map(row).collect()
}

/// What the gas overlay's legend reads out for cell `at`, a line for each `GAS_LEGEND` row: each gas's share by mole
/// (%, or ppm under half a percent), smoke in mg/m3, "all" on the vacuum row where there is no gas; last its pressure.
/// What the server sent for the cell, else the air at rest there, none over the air's top (`AIR_TOP_M`); under a liquid
/// no gas, and the liquid's weight over the air's: what the server has an ape breathe there (`tick.rs`).
/// shortcut: a cell off only in heat or pressure is not sent (`gas::seen`) and reads as at rest; send it when a sealed
/// room's pressure matters on the overlay.
pub fn gas_here(world: &World, cells: &[engine::gas::Sent], at: engine::world::Block) -> [String; 8] {
    use engine::gas::{NS, SMOKE, SPECIES};
    use engine::liquid::Ground;
    let mut out: [String; 8] = std::array::from_fn(|_| "-".to_string());
    let mut g = world.ground();
    g.air = Some(engine::world::Air { sky: &world.sky, t: world.time, temp: None, humid: None });
    let mid = world.block_centre(at);
    let air = g.gases(at.body).filter(|a| a.pa > 0.0 && world.over_air(mid) <= engine::world::AIR_TOP_M);
    let pa = || air.map_or(0.0, |_| g.air(engine::world::World::col(at), at.pos.z as f64 + 0.5).1);
    let kpa = |pa: f64| if pa >= 1e4 { format!("{:.0} kPa", pa / 1000.0) } else { format!("{:.2} kPa", pa / 1000.0) };
    if let Some((top, kind)) = world.fluid_surface(mid) {
        let depth = (top - (mid - world.bodies[at.body as usize].centre).length()).max(0.0);
        out[7] = kpa(pa() + engine::fluids::FLUIDS.now().get(kind).density as f64 * g.g(at.body) * depth);
        return out;
    }
    let sent = cells.iter().find(|c| c.0 == at);
    if air.is_none() && sent.is_none() {
        out[6] = "all".into();
        return out;
    }
    // the cell's kg of each gas: the air at rest's (its mole shares by molar mass, `bodies::GASES`' order is the near
    // gas's first four) and what the server sent over it
    let (over, rest) = sent.map_or(([0.0; NS], 1.0), |c| (c.1, c.2 as f64));
    let mut kg = over.map(|m| m as f64);
    if let Some(a) = air {
        for s in 0..4 {
            kg[s] += rest * a.mix[s] * SPECIES[s].molar / a.molar;
        }
    }
    let mol: [f64; NS] = std::array::from_fn(|s| if s == SMOKE { 0.0 } else { kg[s].max(0.0) / SPECIES[s].molar });
    let n = mol.iter().sum::<f64>().max(1e-12);
    for s in 0..NS {
        let x = mol[s] / n;
        out[s] = match s {
            SMOKE if kg[s] * 1e6 >= 0.5 => format!("{:.0} mg/m3", kg[s] * 1e6),
            _ if x >= 0.005 => format!("{:.1} %", x * 100.0),
            _ if x * 1e6 >= 0.5 => format!("{:.0} ppm", x * 1e6),
            _ => continue,
        };
    }
    out[7] = kpa(sent.map_or_else(pa, |c| c.3 as f64));
    out
}

/// The air's boxes' opacity on the gas overlay by default (`gas_alpha=` sets another, 0 to 1).
pub const AIR_ALPHA: f32 = 0.05;

/// The 3D gas overlay (ADR 0337): each cell the server sent that `engine::gas::seen` shows, in its kind's colour
/// (`gas_colour`), and every other open cell in `open`, in the colour of one gas of its air (`air_dot`) at
/// `air_alpha`, as a translucent box filling the cell: a cloud off its rest by its skin (faces to a cell not shown or
/// of another kind), each air box its three lower faces; triangles, seen through the ground. The air's boxes fade out
/// with their distance from the player's cell `at` (half again `air_alpha` in the nearest, `air_alpha` halfway, none
/// past `AIR_R`): 8 m of boxes at one opacity tinted the whole view. Each face is shaded by its side (the top full, the
/// bottom darkest) so a cloud reads as a shape, and the boxes are drawn far to near, as blending without depth needs.
/// shortcut: neighbours on the same face only, so a cloud over a face's edge shows a seam there; the order by the
/// grid's distance, so cells on another face of the cube sort by a wrong one (seen only at a face's edge).
pub fn gas(world: &World, cells: &[engine::gas::Sent], open: &[engine::world::Block], air_alpha: f32, at: engine::world::Block) -> Vec<GhostVert> {
    // (kind, colour, whether it is the air at rest's)
    let mut shown: FxMap<engine::world::Block, (usize, [u8; 4], bool)> =
        cells.iter().filter_map(|c| engine::gas::seen(&c.1, c.2).map(|(kind, k)| (c.0, (kind, gas_colour(kind, k), false)))).take(engine::gas::SENT_MAX).collect();
    let a = (air_alpha.clamp(0.0, 1.0) * 255.0) as u8;
    let d2 = |b: &engine::world::Block| (b.pos - at.pos).as_vec3().length_squared();
    let reach = (AIR_R + 1) as f32;
    for b in open.iter().take(GAS_CELLS - shown.len()) {
        let fade = 2.0 * (1.0 - d2(b).sqrt() / reach);
        if fade <= 0.0 || shown.contains_key(b) {
            continue;
        }
        // (a room a habitat keeps holds air to breathe, whatever its world has)
        let kind = if world.rooms.contains(b) { engine::gas::O2 } else { air_dot(world, *b) };
        let [r, g, bl] = gas_rgb(kind);
        shown.insert(*b, (kind, [r, g, bl, (a as f32 * fade).round() as u8], true));
    }
    clouds(world, &shown, at)
}

/// The boxes of the cells in `shown` (its kind, its colour, and whether it is thin air, which draws its three lower faces), far to near from the cell `at`.
pub(crate) fn clouds(world: &World, shown: &FxMap<engine::world::Block, (usize, [u8; 4], bool)>, at: engine::world::Block) -> Vec<GhostVert> {
    let d2 = |b: &engine::world::Block| (b.pos - at.pos).as_vec3().length_squared();
    let mut order: Vec<_> = shown.iter().collect();
    order.sort_by(|p, q| d2(q.0).total_cmp(&d2(p.0)));
    let mut out = Vec::new();
    // each corner worked out once: up to eight boxes share it (7 ms a rebuild without, `gas_overlay_cost`)
    let mut corners: FxMap<(u16, u8, IVec3), [f32; 3]> = FxMap::default();
    for (b, &(kind, colour, air)) in order {
        let mut corner = |p: IVec3| *corners.entry((b.body, b.face, p)).or_insert_with(|| grid_point(world, b.body, b.face)(p));
        for ax in 0..3 {
            for side in [0, 1] {
                let mut e = IVec3::ZERO;
                e[ax] = side * 2 - 1;
                // Each air box draws its three lower faces, whatever is beside them: a gas's share of faces is its
                // share of cells (by the skin; before, a minority's cells drew all six and Terra looked mostly oxygen).
                let skip = if air { side == 1 } else { shown.get(&engine::world::Block { pos: b.pos + e, ..*b }).is_some_and(|n| n.0 == kind && !n.2) };
                if skip {
                    continue;
                }
                let (mut u, mut v) = (IVec3::ZERO, IVec3::ZERO);
                u[(ax + 1) % 3] = 1;
                v[(ax + 2) % 3] = 1;
                let mut o = b.pos;
                o[ax] += side;
                // (the layers' axis is up: its outer face full, its inner darkest, the two sides between)
                let lit = [[0.85, 0.85], [0.75, 0.75], [0.6, 1.0]][ax][side as usize];
                let shade = [colour[0], colour[1], colour[2]].map(|c| (c as f32 * lit) as u8);
                let colour = [shade[0], shade[1], shade[2], colour[3]];
                let q = [o, o + u, o + u + v, o + v].map(|p| GhostVert { pos: corner(p), body: crate::gpu::gpu_body(b.body) as u32, colour });
                out.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
            }
        }
    }
    out
}

pub fn ghost(world: &World, s: &Shape, colour: [u8; 4]) -> Vec<GhostVert> {
    let cells: FxMap<IVec3, ()> = s.cells().map(|b| (b.pos, ())).collect();
    let at = grid_point(world, s.body, s.face);
    let corner = |p: IVec3| GhostVert { pos: at(p), body: crate::gpu::gpu_body(s.body) as u32, colour };
    let mut out = Vec::new();
    for p in cells.keys() {
        for a in 0..3 {
            for side in [0, 1] {
                let mut e = IVec3::ZERO;
                e[a] = side * 2 - 1;
                if cells.contains_key(&(*p + e)) {
                    continue;
                }
                let (mut u, mut v) = (IVec3::ZERO, IVec3::ZERO);
                u[(a + 1) % 3] = 1;
                v[(a + 2) % 3] = 1;
                let mut o = *p;
                o[a] += side;
                let q = [o, o + u, o + u + v, o + v];
                for k in 0..4 {
                    out.push(corner(q[k]));
                    out.push(corner(q[(k + 1) % 4]));
                }
            }
        }
        if out.len() >= GHOST_MAX {
            out.truncate(GHOST_MAX);
            break;
        }
    }
    out
}

/// The twelve edges of the box of cells from `lo` to `hi`, bent with the ground.
pub fn box_ghost(world: &World, lo: engine::world::Block, hi: engine::world::Block, colour: [u8; 4]) -> Vec<GhostVert> {
    let at = grid_point(world, lo.body, lo.face);
    let v = |p: IVec3| GhostVert { pos: at(p), body: crate::gpu::gpu_body(lo.body) as u32, colour };
    let (a, b) = (lo.pos, hi.pos + 1);
    let mut out = Vec::new();
    for k in 0..3 {
        for side in 0..4 {
            let mut p = a;
            for (j, o) in [(k + 1) % 3, (k + 2) % 3].into_iter().enumerate() {
                if side >> j & 1 == 1 {
                    p[o] = b[o];
                }
            }
            while p[k] < b[k] {
                let mut q = p;
                q[k] = (p[k] + 4).min(b[k]);
                out.extend([v(p), v(q)]);
                p = q;
            }
        }
    }
    out
}

/// The plane of a mirror (ADR 0614, `engine::mirror`): a frame and a few lines up it, 8 blocks either way of where it was set and up.
pub fn mirror_ghost(world: &World, m: &engine::mirror::Mirror) -> Vec<GhostVert> {
    const HALF: i32 = 8;
    let at = grid_point(world, m.at.body, m.at.face);
    let a = m.axis.min(1) as usize;
    let n = world.bodies[m.at.body as usize].n;
    // (through the middle of a block: halfway between its two sides)
    let point = |along: i32, up: i32| {
        let mut p = m.at.pos;
        p[1 - a] = (p[1 - a] + along).clamp(0, n);
        p.z = (p.z + up).max(0);
        let mut q = p;
        q[a] += 1;
        let [p, q] = [if m.between { q } else { p }, q].map(|p| glam::Vec3::from_array(at(p)));
        GhostVert { pos: ((p + q) / 2.0).to_array(), body: crate::gpu::gpu_body(m.at.body) as u32, colour: [80, 220, 255, 255] }
    };
    let up = (-HALF..=HALF + 1).step_by(4).chain([HALF + 1]).map(|x| [point(x, 0), point(x, 2 * HALF)]);
    let along = [0, HALF, 2 * HALF].map(|z| [point(-HALF, z), point(HALF + 1, z)]);
    up.chain(along).flatten().collect()
}

/// The outline of pole line `a`-`b` ([draft], aimed at): four lines along each of its pieces, a hand's width round it.
pub fn line_ghost(world: &World, a: engine::world::Block, b: engine::world::Block, colour: [u8; 4]) -> Vec<GhostVert> {
    let centre = world.bodies[a.body as usize].centre;
    let v = |p: glam::DVec3| GhostVert { pos: (p - centre).as_vec3().to_array(), body: crate::gpu::gpu_body(a.body) as u32, colour };
    let c = engine::lines::curve(world, a, b);
    let mut out = Vec::new();
    for s in c.windows(2) {
        let z = (s[1] - s[0]).normalize_or(glam::DVec3::Z);
        let x = z.any_orthonormal_vector();
        for o in [x, -x, z.cross(x), -z.cross(x)] {
            out.push(v(s[0] + o * 0.06));
            out.push(v(s[1] + o * 0.06));
        }
    }
    out
}

/// Outline of `block`'s model in cell `b` (bugs/2026-12-06_15-05-21): the twelve edges of its `bounds` box, leaned and
/// turned with its row (`models::lean`), on the cell's axes.
pub fn model_ghost(world: &World, b: engine::world::Block, bounds: [glam::Vec3; 2], colour: [u8; 4]) -> Vec<GhostVert> {
    let [o, sx, sy, sz] = crate::models::cell_axes(world, b);
    let body = &world.bodies[b.body as usize];
    let m = crate::models::lean(world, b);
    let corner = |k: usize| {
        let [lo, hi] = bounds;
        let at = m.transform_point3(glam::Vec3::new(if k & 1 == 1 { hi.x } else { lo.x }, if k & 2 == 2 { hi.y } else { lo.y }, if k & 4 == 4 { hi.z } else { lo.z }));
        let p = o + sx * at.x as f64 + sy * at.y as f64 + sz * at.z as f64;
        GhostVert { pos: (p - body.centre).as_vec3().to_array(), body: crate::gpu::gpu_body(b.body) as u32, colour }
    };
    let mut out = Vec::new();
    for k in 0..8 {
        for a in [1, 2, 4] {
            if k & a == 0 {
                out.push(corner(k));
                out.push(corner(k | a));
            }
        }
    }
    out
}

/// The outline of a layer in eighths (snow, ADR 0189) lying in air cell `b`: the cell's box from its floor up
/// to `top` of it (bug 2026-11-25_20-15-39: the outline was the block under the snow).
pub fn slab(world: &World, b: engine::world::Block, top: f32, colour: [u8; 4]) -> Vec<GhostVert> {
    let mut out = ghost(world, &Shape::one(b), colour);
    let v = |g: &GhostVert| glam::Vec3::from_array(g.pos);
    let corners: Vec<glam::Vec3> = out.iter().map(v).collect();
    for g in &mut out {
        let p = v(g);
        // its column's other corner: the same way from the body's middle, nearer or further
        let Some(q) = corners.iter().find(|q| q.normalize().cross(p.normalize()).length() < 1e-5 && (q.length() - p.length()).abs() > 1e-3) else { continue };
        if p.length() > q.length() {
            g.pos = q.lerp(p, top).to_array();
        }
    }
    out
}

/// One hotbar slot: the block's colour and, in survival, how many are held. Compass (docs/design/navigation.md): a
/// strip top middle, 60 degrees either side of `heading` (east of north); winds by letter, north in accent, ticks every
/// 15, fading at the ends; accent pointer ahead; `marks` are waypoints at their bearings, dim at the
/// strip's end; under it `text`, in coloured parts, if there is any. Returns where that line ends.
pub fn compass(p: &mut Paint, heading: f64, marks: &[(f64, [f32; 3], usize)], text: &[(String, [f32; 3])]) -> f32 {
    let (w, h, y) = (560.0, 40.0, 10.0);
    let (x, mid) = ((p.w - w) / 2.0, p.w / 2.0);
    glass(p, x, y, w, h);
    // a bearing's place on the strip in degrees from straight ahead, and how strongly it shows there
    let at = |b: f64| ((b - heading + 540.0).rem_euclid(360.0) - 180.0) as f32;
    let fade = |d: f32| 1.0 - (d.abs() / 60.0).powi(2) * 0.9;
    let dim = [0.62, 0.72, 0.82];
    for k in 0..24 {
        let d = at(k as f64 * 15.0);
        if d.abs() > 57.0 {
            continue;
        }
        let (tx, a) = (mid + d / 60.0 * (w / 2.0), fade(d));
        // the tick along the strip's floor, longer under a letter
        let tall = if k % 2 == 0 { 7.0 } else { 4.0 };
        p.rect(tx - 1.0, y + h - 3.0 - tall, 2.0, tall, [dim[0], dim[1], dim[2], 0.85 * a], 0);
        match k {
            0 | 6 | 12 | 18 => {
                let c = if k == 0 { CYAN } else { [0.96, 0.97, 1.0, 1.0] };
                p.text(tx - 7.0, y + 6.0, ["N", "E", "S", "W"][k / 6], [c[0], c[1], c[2], a]);
            }
            3 | 9 | 15 | 21 => {
                let px = PX * 0.75; // the winds between stay smaller than the four, so N, E, S and W stand out
                p.text_px(tx - ADV * px, y + 9.0, ["NE", "SE", "SW", "NW"][k / 6], [dim[0], dim[1], dim[2], a], px);
            }
            _ => {}
        }
    }
    for (b, c, kind) in marks {
        let d = at(*b);
        let tx = mid + d.clamp(-60.0, 60.0) / 60.0 * (w / 2.0 - 8.0);
        let a = if d.abs() > 60.0 { 0.5 } else { 1.0 };
        // a hairline up the strip and its icon on its floor
        p.rect(tx - 0.5, y + 4.0, 1.0, h - 8.0, [c[0], c[1], c[2], 0.35 * a], 0);
        // (a player's stands on the strip, its shoulders clear of the edge)
        let (up, r) = if *kind == PERSON { (9.0, 6.0) } else { (2.0, 5.0) };
        icon(p, tx, y + h - up, r, *kind, [c[0], c[1], c[2], a]);
    }
    // straight ahead: a pointer down from the top edge and a faint line under it
    for (k, hw) in [5.0, 4.0, 3.0, 2.0, 1.0].into_iter().enumerate() {
        p.rect(mid - hw, y - 3.0 + k as f32 * 2.0, 2.0 * hw, 2.0, CYAN, 0);
    }
    p.rect(mid - 0.5, y + 7.0, 1.0, h - 9.0, [CYAN[0], CYAN[1], CYAN[2], 0.35], 0);
    // under it: what is new or harms, if anything does (`nav::Told`), and who is looked at
    let (px, gap, bh) = (SMALL, 2.0 * ADV * SMALL, 10.0 * SMALL + 8.0);
    let by = y + h + 7.0;
    if !text.is_empty() {
        let chars = |t: &str| t.chars().count() as f32 * ADV * px;
        let tw = text.iter().map(|t| chars(&t.0)).sum::<f32>() + (text.len() - 1) as f32 * gap;
        let mut tx = mid - tw / 2.0;
        glass(p, tx - 10.0, by, tw + 20.0, bh);
        for (t, c) in text {
            p.text_px(tx, by + 4.0, t, [c[0], c[1], c[2], 1.0], px);
            tx += chars(t) + gap;
        }
    }
    // (the same with nothing in it, so what stands under does not jump)
    by + bh
}

/// Where the player is in space, in the compass's place (`nav::space_line`); the y it ends at.
pub fn place_tag(p: &mut Paint, line: &str) -> f32 {
    let w = text_width(line) + 28.0;
    let (x, y, h) = (((p.w - w) / 2.0).round(), 10.0, 32.0);
    glass(p, x, y, w, h);
    p.text(x + 14.0, y + (h - 8.0 * PX) / 2.0, line, [0.85, 0.9, 0.95, 1.0]);
    y + h
}

/// The ground's name (its biome, or its province or kind of ground; `nav::ground_name`) in a tag of its own right
/// of the compass's strip (`compass`: 560 px wide, 10 px down, 40 tall), `a` its opacity while it fades in or out.
pub fn ground_tag(p: &mut Paint, name: &str, a: f32) {
    let px = SMALL;
    let (x, y, h) = (p.w / 2.0 + 280.0 + 10.0, 10.0, 40.0);
    let tw = name.chars().count() as f32 * ADV * px;
    let start = p.out.len();
    glass(p, x, y, tw + 20.0, h);
    p.text_px(x + 10.0, y + (h - 8.0 * px) / 2.0, name, [0.72, 0.9, 0.7, 1.0], px);
    for r in &mut p.out[start..] {
        r.colour[3] *= a.clamp(0.0, 1.0);
    }
}

/// Where a first-hour hint stands: in the world under the compass's two rows, the largest look-at panel, a
/// ship's strips and the sleep vote, on the death
/// screen over its title, at the foot of the screen while a window is open, whose title it would cover.
#[derive(Clone, Copy, PartialEq)]
pub enum TipAt {
    World,
    Dead,
    Window,
}

/// A first-hour hint (tips.rs): one line on the HUD's glass, centred, `a` its opacity.
pub fn tip(p: &mut Paint, line: &str, a: f32, at: TipAt) {
    let low = at == TipAt::Window;
    let px = SMALL;
    // (at the foot of the screen no wider than the window over it)
    // (nor in the world so wide that it lies over the goal and the pinned recipes at the right edge)
    let most = match at {
        TipAt::Window => 600.0,
        TipAt::World => (p.w - 2.0 * (crate::book::CARD.0 + 20.0) - 28.0).max(320.0),
        TipAt::Dead => f32::MAX,
    };
    let cols = (p.w - 48.0).min(most) / (ADV * px);
    let lines = wrap(line, cols as usize);
    let tw = lines.iter().map(|l| text_width(l)).fold(0.0, f32::max);
    let h = lines.len() as f32 * 18.0 + if low { 12.0 } else { 22.0 };
    let (x, y) = (((p.w - tw) / 2.0 - 14.0).max(0.0), match at {
        TipAt::Window => p.h - h - 4.0,
        TipAt::Dead => 60.0,
        TipAt::World => (0.2 * p.h + 82.0).max(250.0),
    });
    let start = p.out.len();
    glass(p, x, y, tw + 28.0, h);
    for (k, l) in lines.iter().enumerate() {
        p.text_px(x + 14.0, y + (h - lines.len() as f32 * 18.0) / 2.0 + 1.0 + k as f32 * 18.0, l, [1.0, 0.93, 0.7, 1.0], px);
    }
    for r in &mut p.out[start..] {
        r.colour[3] *= a.clamp(0.0, 1.0);
    }
}

/// A waypoint seen in the world: a beam of its colour from where it stands (`base`, on the screen) up to
/// `top`, fading as it rises, and at the top a tag: its icon (`nav::ICONS`), its name and how far.
pub fn marker(p: &mut Paint, base: (f32, f32), top: (f32, f32), colour: [f32; 3], kind: usize, name: &str, far: &str) {
    const STEPS: usize = 14;
    for k in 0..STEPS {
        let (t0, t1) = (k as f32 / STEPS as f32, (k + 1) as f32 / STEPS as f32);
        let (x, y0, y1) = (base.0 + (top.0 - base.0) * (t0 + t1) / 2.0, base.1 + (top.1 - base.1) * t0, base.1 + (top.1 - base.1) * t1);
        // a soft wide one under a bright narrow one
        let a = 0.85 - 0.6 * t0;
        p.rect(x - 3.0, y0.min(y1), 6.0, (y1 - y0).abs().max(1.0), [colour[0], colour[1], colour[2], 0.22 * a], 0);
        p.rect(x - 1.0, y0.min(y1), 2.0, (y1 - y0).abs().max(1.0), [colour[0], colour[1], colour[2], a], 0);
    }
    // where it stands: a short bar on the ground
    p.rect(base.0 - 6.0, base.1 - 1.0, 12.0, 2.0, [colour[0], colour[1], colour[2], 0.9], 0);
    // the tag, centred over the beam's top
    let px = SMALL;
    let chars = |t: &str| t.chars().count() as f32 * ADV * px;
    let w = 26.0 + chars(name) + 12.0 + chars(far) + 10.0;
    let (h, x) = (10.0 * px + 10.0, top.0 - w / 2.0);
    let y = top.1 - h - 4.0;
    glass(p, x, y, w, h);
    p.rect(x, y + 2.0, 3.0, h - 4.0, [colour[0], colour[1], colour[2], 1.0], 0);
    icon(p, x + 15.0, y + h / 2.0, 6.0, kind, [colour[0], colour[1], colour[2], 1.0]);
    p.text_px(x + 26.0, y + 5.0, name, [0.96, 0.97, 1.0, 1.0], px);
    p.text_px(x + 26.0 + chars(name) + 12.0, y + 5.0, far, [0.62, 0.72, 0.82, 1.0], px);
}

/// The icon of another player (`friends`), a head over shoulders: no waypoint can have it.
pub const PERSON: usize = usize::MAX;

/// A waypoint's icon `r` pixels from its middle (cx, cy) to its edge: a diamond, a square, a plus or a ring
/// (`nav::ICONS`), or a player's, as bars: each its middle's offset and its half width and height, in shares of `r`.
pub fn icon(p: &mut Paint, cx: f32, cy: f32, r: f32, kind: usize, c: [f32; 4]) {
    let bars: &[(f32, f32, f32, f32)] = match kind % 4 {
        _ if kind == PERSON => &[(0.0, -0.5, 0.45, 0.45), (0.0, 0.55, 0.85, 0.4)],
        1 => &[(0.0, 0.0, 0.8, 0.8)],
        2 => &[(0.0, 0.0, 1.0, 1.0 / 3.0), (0.0, 0.0, 1.0 / 3.0, 1.0)],
        3 => &[(0.0, -2.0 / 3.0, 0.9, 0.25), (0.0, 2.0 / 3.0, 0.9, 0.25), (-2.0 / 3.0, 0.0, 0.25, 0.9), (2.0 / 3.0, 0.0, 0.25, 0.9)],
        _ => &[(0.0, 0.0, 1.0, 1.0 / 3.0), (0.0, 0.0, 2.0 / 3.0, 2.0 / 3.0), (0.0, 0.0, 1.0 / 3.0, 1.0)],
    };
    for (ox, oy, hw, hh) in bars {
        p.rect(cx + (ox - hw) * r, cy + (oy - hh) * r, 2.0 * hw * r, 2.0 * hh * r, c, 0);
    }
}

/// A little block cube seen from above a corner in the square at (x, y), texel by texel as shader.wgsl `texel` draws
/// it: 8 x 8 texels a face in three tones; grass sides use the side block; stone cracks; left half shade, right more.
/// `pattern` is `engine::blocks::Pattern as u8`. `painted`: top and side painting (`gpu::painting`) in place of the
/// tones: every texel when large, else 8 x 8 means of 2 x 2 texels.
pub fn cube(rect: &mut dyn FnMut(f32, f32, f32, f32, [f32; 4], u32), x: f32, y: f32, size: f32, top: [f32; 3], side: [f32; 3], pattern: u8, dim: f32, painted: [Option<&engine::textures::Pixels>; 2]) {
    // n texels a face edge: a texel is 2u wide and u high on the top, u wide and u high on a side; the cube is
    // 2nu across and high
    let n = if painted.iter().any(Option::is_some) && size >= 32.0 { 16u32 } else { 8 };
    let nf = n as f32;
    let u = (size / (2.0 * nf)).floor().max(1.0);
    let (x, y) = (x + (size - 2.0 * nf * u) / 2.0, y + (size - 2.0 * nf * u) / 2.0);
    // a painting's texel (column i, row k from the top), the mean of the 16 / n square it covers
    let s = 16 / n;
    // (by the pixels that are there: a cutout's empty ones count for nothing; None where all are empty)
    let pixel = |p: &engine::textures::Pixels, i: u32, k: u32, shade: f32| {
        let (mut c, mut n) = ([0.0f32; 3], 0.0f32);
        for (a, b) in (0..s * s).map(|q| (q / s, q % s)) {
            let px = p[((k * s + a) * 16 + i * s + b) as usize];
            let w = px[3] as f32 / 255.0;
            (0..3).for_each(|m| c[m] += px[m] as f32 / 255.0 * w);
            n += w;
        }
        (n > 0.0).then(|| [(c[0] / n * shade * dim).min(1.0), (c[1] / n * shade * dim).min(1.0), (c[2] / n * shade * dim).min(1.0), 1.0])
    };
    // the same noise for the same block every frame: seeded by its colours
    let seed = (top[0] * 255.0) as u32 ^ ((top[1] * 255.0) as u32) << 8 ^ ((side[2] * 255.0) as u32) << 16;
    let noise = |i: u32, j: u32, face: u32| {
        let mut h = seed ^ i.wrapping_mul(0x9E37_79B1) ^ j.wrapping_mul(0x85EB_CA77) ^ face.wrapping_mul(0xC2B2_AE3D);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        (h & 0xFFFF) as f32 / 65536.0
    };
    let paint = |c: [f32; 3], h: f32, shade: f32| {
        let mut k = (0.82 + 0.12 * (h * 3.0).floor()) * shade * dim;
        if pattern == 2 && h > 0.94 {
            k *= 0.6;
        }
        [(c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0), 1.0]
    };
    for i in 0..n {
        for j in 0..n {
            // the top: a diamond lattice, each texel a brick; the far ones first, the near ones over them
            let h = noise(i, j, 0);
            // a painting's empty texel is a hole (a cutout's: leaves), not the tone
            let c = match painted[0] {
                Some(p) => pixel(p, i, j, 1.0),
                None => Some(paint(top, h, if pattern == 1 && h > 0.9 { 1.15 } else { 1.0 })),
            };
            let Some(c) = c else { continue };
            rect(x + (nf - 1.0 + i as f32 - j as f32) * u, y + (i + j) as f32 * u / 2.0, 2.0 * u, u, c, 0);
        }
    }
    for i in 0..n {
        // the two sides, column by column down from the top's lower edges
        let fringe = 2 + (noise(i, 99, 1) * 3.0) as u32;
        for (face, cx, cy, shade) in [
            (1, x + i as f32 * u, y + nf / 2.0 * u + (i as f32 + 1.0) * u / 2.0, 0.78),
            (2, x + (nf + i as f32) * u, y + nf * u - i as f32 * u / 2.0, 0.56),
        ] {
            // a run of texels of one colour down the column is one rect (the sides' columns never overlap, so
            // the order does not matter): a painted cube's 512 side rects were most of 130k uploaded a frame
            let mut run: Option<(u32, [f32; 4])> = None;
            for k in 0..=n {
                let c = (k < n).then(|| {
                    // grass hangs two to four texels over a grass block's sides
                    let c = if pattern == 1 && k < fringe { top } else { side };
                    match painted[1] {
                        Some(p) => pixel(p, i, k, shade),
                        None => Some(paint(c, noise(i, k, face), shade)),
                    }
                }).flatten();
                if let Some((k0, c0)) = run {
                    if c == Some(c0) {
                        continue;
                    }
                    rect(cx, cy + k0 as f32 * u, u, (k - k0) as f32 * u, c0, 0);
                }
                run = c.map(|c| (k, c));
            }
        }
    }
}

/// One hotbar slot's numbers; its look is drawn by `layer`'s caller (the inventory's choice, ADR 0114).
pub struct Slot {
    pub count: Option<u32>,
    /// A tool's life left, 0..1 (ADR 0110): a bar along the slot's foot.
    pub wear: Option<f32>,
}

/// A tool's bar of life left (ADR 0110): `w` wide at (x, y), green when new through amber to red near its end.
pub fn wear_bar(p: &mut Paint, x: f32, y: f32, w: f32, left: f32) {
    let k = left.clamp(0.0, 1.0);
    p.rect(x, y, w, 4.0, [0.0, 0.0, 0.0, 0.7], 0);
    p.rect(x, y, (w * k).max(1.0), 4.0, [1.0 - k * 0.7, 0.35 + k * 0.5, 0.2, 1.0], 0);
}

/// A box with its corners cut by two pixels: full width less the corners, and the two steps in.
pub fn cut(p: &mut Paint, x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) {
    p.rect(x + 2.0, y, w - 4.0, h, c, 0);
    p.rect(x, y + 2.0, 2.0, h - 4.0, c, 0);
    p.rect(x + w - 2.0, y + 2.0, 2.0, h - 4.0, c, 0);
}

/// A HUD glass pane at (x, y): a soft shadow down and right, corners cut by two px, a lighter upper half, an accent
/// hairline round it, a light along its top.
pub fn glass(p: &mut Paint, x: f32, y: f32, w: f32, h: f32) {
    cut(p, x + 3.0, y + 4.0, w, h, [0.0, 0.0, 0.0, 0.2]);
    cut(p, x - 1.0, y - 1.0, w + 2.0, h + 2.0, [CYAN[0], CYAN[1], CYAN[2], 0.28]);
    cut(p, x, y, w, h, [PANEL[0], PANEL[1], PANEL[2], 0.86]);
    p.rect(x + 2.0, y, w - 4.0, (h / 2.0).floor(), [1.0, 1.0, 1.0, 0.035], 0);
    p.rect(x + 2.0, y, w - 4.0, 1.0, [1.0, 1.0, 1.0, 0.16], 0);
}

/// The hotbar slot under the pointer and its drawn bounds (including the selected slot's lift), in HUD pixels.
pub fn hotbar_hover(w: f32, h: f32, at: (f32, f32), selected: usize, has_offhand: bool) -> Option<(usize, [f32; 4])> {
    let (size, gap, pad, lift) = (52.0, 6.0, 10.0, 6.0);
    let wide = 9.0 * size + 8.0 * gap;
    let x0 = (w - wide) / 2.0;
    let y0 = h - size - 22.0;
    for k in 0..9 {
        let r = [x0 + k as f32 * (size + gap), y0 - if k == selected { lift } else { 0.0 }, size, size];
        if at.0 >= r[0] && at.0 < r[0] + r[2] && at.1 >= r[1] && at.1 < r[1] + r[3] {
            return Some((k, r));
        }
    }
    if has_offhand {
        let x = x0 - pad - 14.0 - pad - size;
        let r = [x, y0, size, size];
        if at.0 >= r[0] && at.0 < r[0] + r[2] && at.1 >= r[1] && at.1 < r[1] + r[3] {
            return Some((9, r));
        }
    }
    None
}

/// A compact item card placed above a HUD slot, using the same item descriptions as inventory tooltips.
pub fn item_help(p: &mut Paint, name: &str, lines: &[String], slot: [f32; 4]) {
    let px = SMALL;
    // (a letter is 16 high: closer rows touched)
    const ROW: f32 = 20.0;
    let cols = ((p.w - 24.0) / (ADV * px)).floor().max(8.0) as usize;
    let mut body = Vec::new();
    for line in lines.iter().take(2) {
        let (rgb, text) = engine::items::tip_line(line);
        body.extend(wrap(text, cols).into_iter().take(2 - body.len()).map(|s| ([rgb[0], rgb[1], rgb[2], 1.0], s)));
    }
    let width = name.chars().count().max(body.iter().map(|(_, s)| s.chars().count()).max().unwrap_or(0)) as f32 * ADV * px + 20.0;
    let height = 12.0 + ROW * (1 + body.len()) as f32;
    let x = (slot[0] + slot[2] / 2.0 - width / 2.0).clamp(8.0, (p.w - width - 8.0).max(8.0));
    let y = (slot[1] - height - 12.0).max(8.0);
    glass(p, x, y, width, height);
    p.rect(x, y, 2.0, height, CYAN, 0);
    p.text_px(x + 10.0, y + 5.0, name, [0.97, 0.97, 0.97, 1.0], px);
    for (i, (colour, line)) in body.iter().enumerate() {
        p.text_px(x + 10.0, y + 5.0 + ROW * (1 + i) as f32, line, *colour, px);
    }
}

/// The settings' crosshair (`set_look`), each part on a dark edge so it shows on snow and in caves.
pub fn crosshair(p: &mut Paint) {
    let [shape, colour, size, _] = LOOK.each_ref().map(|l| l.load(std::sync::atomic::Ordering::Relaxed));
    // (never set, as in a test: at its full size)
    crosshair_as(p, shape, CROSS_COLOURS[colour as usize % CROSS_COLOURS.len()], if size == 0 { 1.0 } else { size as f32 / 100.0 });
}

/// The crosshair's colours, in the order of `S::CrossColour`'s names.
const CROSS_COLOURS: [[f32; 3]; 6] = [[1.0, 1.0, 1.0], [0.35, 1.0, 0.4], [1.0, 0.95, 0.3], [0.35, 0.95, 1.0], [1.0, 0.45, 1.0], [1.0, 0.35, 0.3]];

/// `shape` in the order of `S::Crosshair`'s names: four short arms round a gap and a dot; the arms alone; a dot; a ring round a dot; none.
fn crosshair_as(p: &mut Paint, shape: u32, [r, g, b]: [f32; 3], k: f32) {
    let (cx, cy) = (p.w / 2.0, p.h / 2.0);
    let arms = [(-11.0, -1.0, 7.0, 2.0), (4.0, -1.0, 7.0, 2.0), (-1.0, -11.0, 2.0, 7.0), (-1.0, 4.0, 2.0, 7.0)];
    let mut parts: Vec<(f32, f32, f32, f32)> = Vec::new();
    match shape {
        0 => parts.extend(arms.into_iter().chain([(-1.0, -1.0, 2.0, 2.0)])),
        1 => parts.extend(arms),
        2 => parts.push((-2.0, -2.0, 4.0, 4.0)),
        3 => {
            parts.push((-1.0, -1.0, 2.0, 2.0));
            parts.extend((0..24).map(|i| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 24.0).sin_cos();
                (9.0 * c - 1.0, 9.0 * s - 1.0, 2.0, 2.0)
            }));
        }
        _ => {}
    }
    for (grow, colour) in [(1.0, [0.0, 0.0, 0.0, if shape == 3 { 0.25 } else { 0.45 }]), (0.0, [r, g, b, 0.92])] {
        for &(dx, dy, w, h) in &parts {
            p.rect(cx + dx * k - grow, cy + dy * k - grow, w * k + 2.0 * grow, h * k + 2.0 * grow, colour, 0);
        }
    }
}

/// How long a chat line stays (`set_look`), s.
pub fn chat_secs() -> f32 {
    match LOOK[3].load(std::sync::atomic::Ordering::Relaxed) {
        0 => CHAT_SECS,
        s => s as f32,
    }
}

/// Crosshair and hotbar for a `w` x `h` pixel screen. `tool_height` shows beside the hotbar for cylinders
/// and cones; `held` is the name of the block in hand and how strongly it shows (it fades after a change).
/// `look(p, k, x, y, size)` draws slot k's stack in that square, as the inventory draws it.
#[allow(clippy::too_many_arguments)]
pub fn layer(w: f32, h: f32, slots: &[Option<Slot>], selected: usize, creative: bool, tool_height: Option<i32>, held: Option<(&str, f32)>, look: &mut dyn FnMut(&mut Paint, usize, f32, f32, f32)) -> Vec<Rect> {
    let mut p = Paint::new(w, h);
    let cx = w / 2.0;
    crosshair(&mut p);

    // the hotbar: nine slots on one pane of glass, the one in hand lifted, lit and framed in the accent
    let (size, gap, pad, lift) = (52.0, 6.0, 10.0, 6.0);
    let n = 9.0;
    let wide = n * size + (n - 1.0) * gap;
    let x0 = cx - wide / 2.0;
    let y0 = h - size - 22.0;
    glass(&mut p, x0 - pad, y0 - pad, wide + 2.0 * pad, size + 2.0 * pad);
    brackets(&mut p, [x0 - pad - 4.0, y0 - pad - 4.0, wide + 2.0 * pad + 8.0, size + 2.0 * pad + 8.0], 10.0, false, CYAN);
    let digits = |p: &mut Paint, x_right: f32, y_bottom: f32, value: u32, px: f32, colour: [f32; 4]| {
        let s = value.to_string();
        for (k, ch) in s.chars().rev().enumerate() {
            let x = x_right - (k as f32 + 1.0) * px * 4.0;
            let g = ch.to_digit(10).unwrap() + 1;
            p.rect(x + 1.0, y_bottom - px * 5.0 + 1.0, px * 3.0, px * 5.0, [0.0, 0.0, 0.0, 0.8 * colour[3]], g);
            p.rect(x, y_bottom - px * 5.0, px * 3.0, px * 5.0, colour, g);
        }
    };
    for k in 0..9 {
        let on = k == selected;
        let (x, y) = (x0 + k as f32 * (size + gap), if on { y0 - lift } else { y0 });
        if on {
            // a glow of the accent, wider and fainter three times, then the frame
            for (grow, a) in [(9.0, 0.08), (6.0, 0.14), (4.0, 0.22)] {
                p.rect(x - grow, y - grow, size + 2.0 * grow, size + 2.0 * grow, [CYAN[0], CYAN[1], CYAN[2], a], 0);
            }
            p.rect(x - 2.0, y - 2.0, size + 4.0, size + 4.0, CYAN, 0);
        }
        p.rect(x, y, size, size, if on { [0.07, 0.11, 0.17, 1.0] } else { [0.09, 0.12, 0.17, 0.85] }, 0);
        p.rect(x, y, size, 1.0, [1.0, 1.0, 1.0, 0.1], 0);
        // the key that takes it, small in the corner
        digits(&mut p, x + 4.0 + 6.0, y + 4.0 + 7.5, k as u32 + 1, 1.5, if on { CYAN } else { [0.62, 0.72, 0.82, 0.7] });
        if let Some(Some(sl)) = slots.get(k) {
            look(&mut p, k, x + 6.0, y + 6.0, size - 12.0);
            if let Some(left) = sl.wear {
                wear_bar(&mut p, x + 6.0, y + size - 8.0, size - 12.0, left);
            } else if let Some(c) = sl.count {
                digits(&mut p, x + size - 3.0, y + size - 3.0, c, 2.0, [1.0, 1.0, 1.0, 1.0]);
            }
        }
    }
    // the offhand (ADR 0321; `slots`' tenth, `look`'s k 9): its own pane left of the bar, only while it holds something
    if let Some(Some(sl)) = slots.get(9) {
        let x = x0 - pad - 14.0 - pad - size;
        glass(&mut p, x - pad, y0 - pad, size + 2.0 * pad, size + 2.0 * pad);
        p.rect(x, y0, size, size, [0.09, 0.12, 0.17, 0.85], 0);
        look(&mut p, 9, x + 6.0, y0 + 6.0, size - 12.0);
        if let Some(left) = sl.wear {
            wear_bar(&mut p, x + 6.0, y0 + size - 8.0, size - 12.0, left);
        } else if let Some(c) = sl.count {
            digits(&mut p, x + size - 3.0, y0 + size - 3.0, c, 2.0, [1.0, 1.0, 1.0, 1.0]);
        }
    }
    // what is in hand by name, over the bar, and the mode as a small word at its left end
    // (in survival over the health and hunger rows, `vitals`)
    let ly = if creative { y0 - pad - 34.0 } else { core_y(h) - 6.0 - LINE - 6.0 };
    if let Some((name, a)) = held.filter(|h| h.1 > 0.0) {
        let tw = text_width(name);
        p.rect(cx - tw / 2.0 - 10.0, ly, tw + 20.0, LINE + 6.0, [PANEL[0], PANEL[1], PANEL[2], PANEL[3] * a], 0);
        p.text(cx - tw / 2.0, ly + 4.0, name, [0.95, 0.95, 0.95, a]);
    }
    // survival shows its health and hunger there instead (ADR 0040)
    if creative {
        p.text_px(x0 - pad, y0 - pad - 16.0, "CREATIVE", [0.98, 0.8, 0.3, 0.95], SMALL);
    }
    if let Some(hgt) = tool_height {
        let x = x0 - pad - size - 14.0;
        glass(&mut p, x, y0, size, size);
        p.rect(x, y0, 3.0, size, CYAN, 0);
        digits(&mut p, x + size - 6.0, y0 + size - 8.0, hgt.max(0) as u32, 4.0, [1.0, 1.0, 1.0, 1.0]);
    }
    p.out
}

/// The health and hunger rows' height, over the hotbar's pane.
pub const VITALS_H: f32 = 32.0;
/// A lit cell of health, of hunger, a dark one, and the warning colour.
pub const HEALTH: [f32; 4] = [0.36, 0.95, 0.62, 1.0];
pub const HUNGER: [f32; 4] = [1.0, 0.7, 0.22, 1.0];
pub const WARN: [f32; 4] = [1.0, 0.36, 0.26, 1.0];
/// How long a lost point flashes, seconds.
pub const FLASH_S: f32 = 0.6;

/// Health and hunger (ADR 0040): two HUD panes over the hotbar, health left, hunger right; each a smooth bar emptying
/// towards its sign at the outer end (cross, stomach), number at the inner end. Developer chose this over ten cells:
/// "make the hunger symbol a stomach and change the bars", look B of three. `ages`: how long ago each last fell and
/// from what; the lost stretch flashes for FLASH_S. At 4 points or less health pulses with warning corners; hunger at
/// none is outlined in it. `t`: the pulse clock.
pub fn vitals(p: &mut Paint, (health, hunger): (u8, u8), ages: [(f32, u8); 2], t: f32) {
    let contrast = CONTRAST.load(std::sync::atomic::Ordering::Relaxed);
    let (cx, low_y) = (p.w / 2.0, p.h - 52.0 - 22.0 - 10.0 - 8.0 - VITALS_H);
    let (pw, track, bar_h) = (262.0, VITALS_TRACK, 12.0);
    let dark = if contrast { [0.24, 0.28, 0.34, 1.0] } else { [0.10, 0.14, 0.19, 0.9] };
    let max = engine::vitals::MAX as f32;
    for (k, (value, lit)) in [(health, HEALTH), (hunger, HUNGER)].into_iter().enumerate() {
        let right = k >= 1;
        let y0 = low_y;
        let x = if right { cx + 6.0 } else { cx - 6.0 - pw };
        glass(p, x, y0, pw, VITALS_H);
        let low = !right && value <= 4 && value > 0;
        let pulse = if low { 0.55 + 0.45 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 1.2).sin()) } else { 1.0 };
        // the bar runs from the sign at the outer end towards the middle: `along` is a stretch of it
        let (tx, by) = (if right { x + pw - 36.0 - track } else { x + 36.0 }, y0 + (VITALS_H - bar_h) / 2.0);
        let along = |from: f32, to: f32| (if right { tx + track * (1.0 - to / max) } else { tx + track * from / max }, track * (to - from) / max);
        p.rect(tx, by, track, bar_h, dark, 0);
        if value > 0 {
            let (bx, bw) = along(0.0, value as f32);
            p.rect(bx, by, bw, bar_h, [lit[0], lit[1], lit[2], lit[3] * pulse], 0);
            // its light along the top
            p.rect(bx, by, bw, 3.0, [1.0, 1.0, 1.0, 0.28 * pulse], 0);
        }
        let (age, from) = ages[k];
        if age < FLASH_S && ((age * 10.0) as u32).is_multiple_of(2) && from > value {
            let (bx, bw) = along(value as f32, from as f32);
            p.rect(bx, by, bw, bar_h, [1.0, 1.0, 1.0, 0.95], 0);
        }
        // the sign, lit while there is any, drawn from its rows, inside its pane
        let (ix, iy) = (if right { x + pw - 3.0 - SIGN } else { x + 3.0 }, y0 + (VITALS_H - SIGN) / 2.0);
        let sign = match (value, right) {
            (0, true) => WARN,
            (0, false) => dark,
            _ => [lit[0], lit[1], lit[2], pulse],
        };
        let rows: &[&str] = [&CROSS[..], &STOMACH[..]][k];
        let px = SIGN / rows.len() as f32;
        let tone = |k: f32, white: f32| [sign[0] * k + white, sign[1] * k + white, sign[2] * k + white, sign[3]];
        for (j, row) in rows.iter().enumerate() {
            // (each run of one tone as one rectangle)
            let (row, mut i) = (row.as_bytes(), 0);
            while i < row.len() {
                let run = row[i..].iter().take_while(|c| **c == row[i]).count();
                let colour = match row[i] {
                    b'#' => Some(sign),
                    b'o' => Some(tone(0.26, 0.0)),
                    b'-' => Some(tone(0.8, 0.0)),
                    b'+' => Some(tone(0.6, 0.4)),
                    _ => None,
                };
                if let Some(c) = colour {
                    p.rect(ix + i as f32 * px, iy + j as f32 * px, run as f32 * px, px, c, 0);
                }
                i += run;
            }
        }
        // its number at the inner end
        let n = value.to_string();
        let nx = if right { x + 8.0 } else { x + pw - 8.0 - text_width(&n) };
        p.text(nx, y0 + 9.0, &n, [1.0, 1.0, 1.0, if value == 0 { 0.6 } else { 0.9 }]);
        let warn = low || (right && value == 0);
        if right && value == 0 {
            for (dx, dy, w, h) in [(0.0, 0.0, pw, 2.0), (0.0, VITALS_H - 2.0, pw, 2.0), (0.0, 0.0, 2.0, VITALS_H), (pw - 2.0, 0.0, 2.0, VITALS_H)] {
                p.rect(x + dx, y0 + dy, w, h, WARN, 0);
            }
        }
        brackets(p, [x - 3.0, y0 - 3.0, pw + 6.0, VITALS_H + 6.0], 7.0, warn, if warn { WARN } else { CYAN });
    }
}
/// The breath bar (needs step 2): only while the breath is held or coming back, a pane over health's
/// with a bar as long as what is left. Plain for now; its look is the overseer's.
pub fn breath(p: &mut Paint, value: u8) {
    let max = engine::vitals::MAX;
    if value >= max {
        return;
    }
    let (cx, low_y) = (p.w / 2.0, p.h - 52.0 - 22.0 - 10.0 - 8.0 - VITALS_H);
    let (pw, track, bar_h) = (262.0, VITALS_TRACK, 12.0);
    // its right end clear of the core sign, which is centred over the gap
    let (x, y0) = (cx - 22.0 - pw, low_y - VITALS_H - 8.0);
    glass(p, x, y0, pw, VITALS_H);
    let (tx, by) = (x + 36.0, y0 + (VITALS_H - bar_h) / 2.0);
    p.rect(tx, by, track, bar_h, [0.10, 0.14, 0.19, 0.9], 0);
    if value > 0 {
        p.rect(tx, by, track * value as f32 / max as f32, bar_h, BREATH, 0);
    }
    let n = value.to_string();
    p.text(x + pw - 8.0 - text_width(&n), y0 + 9.0, &n, [1.0, 1.0, 1.0, 0.9]);
    brackets(p, [x - 3.0, y0 - 3.0, pw + 6.0, VITALS_H + 6.0], 7.0, value <= 4, if value <= 4 { WARN } else { CYAN });
}
/// A worn suit's tank and battery (Luna's suit): a pane right of the core's sign, opposite the breath's, its air over its
/// charge (its helium-3 when it has a drive, `helium`), each a share 0 to 1; the brackets warn under a fifth of either.
pub fn suit(p: &mut Paint, air: f32, charge: f32, helium: bool) {
    let (cx, low_y) = (p.w / 2.0, p.h - 52.0 - 22.0 - 10.0 - 8.0 - VITALS_H);
    let (pw, track, bar_h) = (262.0, VITALS_TRACK, 6.0);
    let (x, y0) = (cx + 22.0, low_y - VITALS_H - 8.0);
    glass(p, x, y0, pw, VITALS_H);
    let tx = x + 36.0;
    for (k, (v, colour, name)) in [(air, BREATH, "O2"), if helium { (charge, [0.55, 0.62, 1.0, 1.0], "HE3") } else { (charge, [1.0, 0.78, 0.30, 1.0], "BAT") }].into_iter().enumerate() {
        // (a letter's height apart, or the two names run into each other)
        let by = y0 + 5.0 + k as f32 * (8.0 * PX);
        p.rect(tx, by, track, bar_h, [0.10, 0.14, 0.19, 0.9], 0);
        p.rect(tx, by, track * v.clamp(0.0, 1.0), bar_h, colour, 0);
        p.text(x + pw - 8.0 - text_width(name), by - 4.0, name, [1.0, 1.0, 1.0, 0.9]);
    }
    let low = air < 0.2 || charge < 0.2;
    brackets(p, [x - 3.0, y0 - 3.0, pw + 6.0, VITALS_H + 6.0], 7.0, low, if low { WARN } else { CYAN });
}
/// The steam worn (ADR 0402), a share 0 to 1: a pane where a suit's is, over it when one is worn too (`over`).
pub fn steam(p: &mut Paint, left: f32, over: bool) {
    let (pw, bar_h) = (262.0, 10.0);
    let row = (VITALS_H + 8.0) * if over { 2.0 } else { 1.0 };
    let (x, y0) = (p.w / 2.0 + 22.0, p.h - 52.0 - 22.0 - 10.0 - 8.0 - VITALS_H - row);
    glass(p, x, y0, pw, VITALS_H);
    let by = y0 + (VITALS_H - bar_h) / 2.0;
    let name = "STEAM";
    let track = pw - 24.0 - text_width(name);
    p.rect(x + 8.0, by, track, bar_h, [0.10, 0.14, 0.19, 0.9], 0);
    p.rect(x + 8.0, by, track * left.clamp(0.0, 1.0), bar_h, [0.86, 0.88, 0.9, 1.0], 0);
    p.text(x + pw - 8.0 - text_width(name), by - 2.0, name, [1.0, 1.0, 1.0, 0.9]);
    brackets(p, [x - 3.0, y0 - 3.0, pw + 6.0, VITALS_H + 6.0], 7.0, left < 0.2, if left < 0.2 { WARN } else { CYAN });
}
/// Core body temperature sign (ADR 0296; developer 2026-11-29, "like Tough As Nails"): 16 px picture at 2 px a pixel,
/// centred over the vitals, one of five by `core_level`: snowflake (hypothermia), pale blue orb (cold), grey (neutral: only as it turns so),
/// amber (warm), flame (heat stroke). `since`: time since the level changed; flashes white for FLASH_S. Icy or hot, it
/// shakes.
pub fn core(p: &mut Paint, tenths: i16, since: f32, t: f32) {
    let level = core_level(tenths as f32 / 10.0);
    // (well again: the grey sign flashes and is gone)
    if level == 2 && since >= FLASH_S {
        return;
    }
    let px = 2.0;
    let size = 16.0 * px;
    let shake = if level == 0 || level == 4 { (t * 40.0).sin().signum() * px * 0.5 } else { 0.0 };
    let (x, y) = (p.w / 2.0 - size / 2.0 + shake, core_y(p.h));
    let white = if since < FLASH_S && ((since * 10.0) as u32).is_multiple_of(2) { 0.6 } else { 0.0 };
    let icon = core_icon(level);
    for (j, row) in icon.iter().enumerate() {
        for (i, c) in row.iter().enumerate() {
            if let Some(c) = c {
                let c = [0, 1, 2].map(|k| c[k] + (1.0 - c[k]) * white);
                p.rect(x + i as f32 * px, y + j as f32 * px, px, px, [c[0], c[1], c[2], 1.0], 0);
            }
        }
    }
}

/// The core in a word beside its sign, for who does not know the pictures; none while it is well.
pub fn core_name(level: usize) -> &'static str {
    ["Freezing", "Cold", "", "Warm", "Overheated"][level]
}

/// Where `core_word` stands on a view `w` wide: its left edge and how far over the foot its top is. None: it is not there, one being well or the
/// breath's pane lying in its place (`breath`: that is shown).
pub fn core_word_at(w: f32, tenths: i16, breath: bool) -> Option<(f32, f32)> {
    let name = core_name(core_level(tenths as f32 / 10.0));
    (!breath && !name.is_empty()).then(|| (w / 2.0 - 16.0 - 12.0 - 12.0 - text_width(name), -core_y(0.0) - 5.0))
}

/// `core_name` left of the sign, in the sign's colour. The cards and the chat stand over it (`core_word_at`).
pub fn core_word(p: &mut Paint, tenths: i16, breath: bool) {
    let Some((x, up)) = core_word_at(p.w, tenths, breath) else { return };
    let level = core_level(tenths as f32 / 10.0);
    let c = [[0.45, 0.85, 1.0], [0.72, 0.9, 0.96], [1.0; 3], [1.0, 0.75, 0.42], [1.0, 0.5, 0.3]][level];
    let (name, y) = (core_name(level), p.h - up);
    p.rect(x, y, text_width(name) + 12.0, LINE, PANEL, 0);
    p.text((x + 6.0).round(), y + 3.0, name, [c[0], c[1], c[2], 1.0]);
}

/// What ails the ship one is aboard (ADR 0610, `dangers::Told`), top middle, under the pilot's strip when one sits there: a meteoroid on its
/// way with its side and its seconds, `ago` s since they were told; the holes, and how long the oxygen lasts; what broke. From `y` down.
pub fn danger(p: &mut Paint, d: &engine::dangers::Told, ago: f32, t: f32, y: f32) {
    let mut lines = Vec::new();
    if let Some((side, secs, _)) = d.coming {
        lines.push((format!("METEOROID: strikes the {}, {:.0} s", engine::dangers::SIDES[side as usize % 6], (secs - ago).max(0.0).ceil()), [1.0, 0.72, 0.25]));
        lines.push(("Get away from there and shut the doors".to_string(), [0.85, 0.88, 0.92]));
    }
    if !d.holes.is_empty() {
        let n = d.holes.len();
        let holes = if n == 1 { "AIR LEAK: 1 hole in the hull".to_string() } else { format!("AIR LEAK: {n} holes in the hull") };
        let left = match d.air {
            engine::dangers::Air::Lasts(s) => {
                let s = (s - ago).max(0.0) as u32;
                format!("oxygen for {}:{:02}", s / 60, s % 60)
            }
            engine::dangers::Air::Shut => "shut off from the cabin".into(),
            engine::dangers::Air::Gone => "NO OXYGEN: space suit on".into(),
            engine::dangers::Air::Waits => "waiting for who logged off".into(),
        };
        lines.push((format!("{holes}, {left}"), [1.0, 0.42, 0.32]));
        lines.push(("Use a hull patch on it, or shut a door".to_string(), [0.85, 0.88, 0.92]));
    }
    for f in &d.faults {
        use engine::dangers::{Broken, DANGERS};
        lines.push((
            match f.what {
                Broken::Coolant => "COOLANT LEAK: the ship flies slower".to_string(),
                Broken::Short => match (DANGERS.fault.air_s - f.age) as f32 - ago {
                    s if s > 0.0 => format!("SHORT CIRCUIT: the life support stops in {}:{:02}", s as u32 / 60, s as u32 % 60),
                    _ => "SHORT CIRCUIT: the life support is off".to_string(),
                },
            },
            [1.0, 0.72, 0.25],
        ));
    }
    // (what to do about them, once: the part only while it still helps)
    if let Some(f) = d.faults.iter().max_by_key(|f| f.work) {
        let part = if f.work > engine::dangers::DANGERS.fault.with_part { format!(", a {} makes it quick", f.what.part()) } else { String::new() };
        lines.push((format!("Right click where it is marked{part}"), [0.85, 0.88, 0.92]));
    }
    if lines.is_empty() {
        return;
    }
    let w = lines.iter().map(|l| text_width(&l.0)).fold(0.0, f32::max) + 24.0;
    let x = ((p.w - w) / 2.0).round();
    let h = LINE * lines.len() as f32 + 16.0;
    p.rect(x, y, w, h, [0.10, 0.03, 0.03, 0.72], 0);
    // (its edge beats once a second)
    let beat = 0.45 + 0.45 * (t * std::f32::consts::TAU).cos().max(0.0);
    p.rect(x, y, 4.0, h, [lines[0].1[0], lines[0].1[1], lines[0].1[2], beat], 0);
    for (k, (line, c)) in lines.iter().enumerate() {
        p.text(x + 12.0, y + 8.0 + LINE * k as f32, line, [c[0], c[1], c[2], 1.0]);
    }
}

/// What is marked in a ship's hull ([`hole_tag`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Hole,
    /// Where a meteoroid is on its way to.
    Coming,
    Fault(engine::dangers::Fault),
}

/// A hole in the hull `far` m off, the place a meteoroid is coming to or something broken, marked at `at` on the screen; brighter when aimed at.
pub fn hole_tag(p: &mut Paint, at: (f32, f32), far: f32, aimed: bool, mark: Mark) {
    let s = match mark {
        Mark::Coming => format!("strikes here, {far:.0} m"),
        Mark::Hole if aimed => "air leak: patch it".to_string(),
        Mark::Hole => format!("air leak {far:.0} m"),
        Mark::Fault(f) if aimed && f.work == 1 => "right click once more".to_string(),
        Mark::Fault(f) if aimed => format!("right click: {} more", f.work),
        Mark::Fault(f) => format!("{} {far:.0} m", f.what.name()),
    };
    let (x, y) = (at.0.round(), at.1.round());
    let [r, g, b] = if mark == Mark::Hole { [1.0, 0.42, 0.32] } else { [1.0, 0.72, 0.25] };
    let c = [r, g, b, if aimed { 1.0 } else { 0.8 }];
    for (dx, dy, w, h) in [(-13.0, -13.0, 26.0, 2.0), (-13.0, 11.0, 26.0, 2.0), (-13.0, -13.0, 2.0, 26.0), (11.0, -13.0, 2.0, 26.0)] {
        p.rect(x + dx, y + dy, w, h, c, 0);
    }
    let w = text_width(&s);
    p.rect(x - w / 2.0 - 5.0, y + 17.0, w + 10.0, LINE + 6.0, [0.0, 0.0, 0.0, 0.5], 0);
    p.text((x - w / 2.0).round(), y + 20.0, &s, c);
}

/// The top of the radiation readout on a view `h` high, over the held thing's name and over the panes of a suit and a steam pack: what stands in the middle
/// ends over it.
pub fn radiation_y(h: f32, storm: bool, panes: usize) -> f32 {
    let over = (core_y(h) - 12.0 - LINE).min(core_y(h) + 38.0 - panes as f32 * (VITALS_H + 8.0));
    over - 6.0 - LINE * if storm { 2.0 } else { 1.0 }
}

/// Whether the radiation readout stands there: there is a dose, a rate or a storm to tell of.
pub fn radiates(dose: f32, rate: f32, storm: Option<(bool, u32)>) -> bool {
    dose >= 0.05 || rate >= 0.05 || storm.is_some()
}

/// The radiation readout, up right of the core's sign (`ToClient::Radiation`): the dose, mSv, and the rate, mSv a game
/// hour, yellow, orange from half the sick dose, red past it; under it a solar storm coming or on, its seconds
/// counted down from `ago` s since it was told. `panes`: how many of a suit's and a steam pack's panes lie there; `left`: where it begins at the
/// earliest, past the ball of who flies by hand. Nothing while there is no dose, rate or storm to show.
#[allow(clippy::too_many_arguments)]
pub fn radiation(p: &mut Paint, dose: f32, rate: f32, storm: Option<(bool, u32)>, ago: f32, t: f32, panes: usize, left: f32) {
    if !radiates(dose, rate, storm) {
        return;
    }
    let sick = engine::radiation::RAD.sick_msv as f32;
    let colour = if dose >= sick { [1.0, 0.3, 0.25, 1.0] } else if dose >= sick / 2.0 { [1.0, 0.6, 0.2, 1.0] } else { [0.95, 0.9, 0.35, 1.0] };
    let (x, y) = (left.max(p.w / 2.0 + 16.0 + 10.0), radiation_y(p.h, storm.is_some(), panes));
    let mut row = |k: usize, s: &str, c: [f32; 4]| {
        let y = y + k as f32 * LINE;
        p.rect(x, y - 3.0, text_width(s) + 12.0, LINE, PANEL, 0);
        p.text(x + 6.0, y, s, c);
    };
    row(0, &format!("Radiation {dose:.1} mSv +{rate:.1}/h"), colour);
    if let Some((on, secs)) = storm {
        let left = (secs as f32 - ago).max(0.0) as u32;
        let line = if on { format!("Solar storm {}:{:02} left", left / 60, left % 60) } else { format!("Solar storm in {}:{:02}", left / 60, left % 60) };
        let blink = if on && (t * 2.0) as u32 % 2 == 0 { 0.55 } else { 1.0 };
        row(1, &line, [1.0, 0.35 + 0.4 * (!on) as u8 as f32, 0.2, blink]);
    }
}

/// Another player's name over its head (bugs/2026-11-30_19-46-46, as Minecraft's): centred on `at`, on a dark pane,
/// drawn on the 2D layer so walls never hide it.
pub fn nametag(p: &mut Paint, at: (f32, f32), name: &str) {
    let w = text_width(name);
    let (x, y) = ((at.0 - w / 2.0).round(), (at.1 - LINE - 4.0).round());
    p.rect(x - 5.0, y - 3.0, w + 10.0, LINE + 6.0, [0.0, 0.0, 0.0, 0.45], 0);
    p.text(x, y, name, [1.0, 1.0, 1.0, 0.95]);
}

/// A vote's buttons: Yes green, No red (bugs/2026-11-30_20-11-03).
pub const VOTE_YES: [f32; 4] = [0.16, 0.62, 0.3, 0.95];
pub const VOTE_NO: [f32; 4] = [0.72, 0.18, 0.16, 0.95];

/// The question of a server's vote line ("anna wants to sleep 8 hours: /sleep yes to agree"), none for any other.
pub fn vote_of(line: &str) -> Option<String> {
    line.strip_suffix(": /sleep yes to agree").map(str::to_string)
}

/// A vote on screen (bugs/2026-11-30_20-11-03): the question on a pane under the look-at panel, a green Yes and a red
/// No; `free` says if the pointer can click them (else a hint: T frees it). Returns both boxes: x, y, w, h.
pub fn vote(p: &mut Paint, question: &str, free: bool) -> [[f32; 4]; 2] {
    let hint = if free { "" } else { "T, then click" };
    let (bw, bh) = (64.0, LINE + 10.0);
    let w = text_width(question).max(text_width(hint)) + 2.0 * bw + 48.0;
    let (x, y) = ((p.w - w) / 2.0, (p.h * 0.2).round());
    let h = if free { bh + 16.0 } else { bh + LINE + 20.0 };
    glass(p, x, y, w, h);
    p.text(x + 12.0, y + 8.0 + 5.0, question, [0.95, 0.95, 0.95, 1.0]);
    if !free {
        p.text_px(x + 12.0, y + bh + 14.0, hint, [0.75, 0.8, 0.85, 0.9], SMALL);
    }
    let yes = [x + w - 2.0 * bw - 18.0, y + 8.0, bw, bh];
    let no = [x + w - bw - 10.0, y + 8.0, bw, bh];
    for (b, c, s) in [(yes, VOTE_YES, "Yes"), (no, VOTE_NO, "No")] {
        p.rect(b[0], b[1], b[2], b[3], c, 0);
        p.text(b[0] + (b[2] - text_width(s)) / 2.0, b[1] + 5.0, s, [1.0, 1.0, 1.0, 1.0]);
    }
    [yes, no]
}

/// The core sign's top: just over the vitals' row (2026-11-30_19-46-06), the held name over it.
fn core_y(h: f32) -> f32 {
    h - 52.0 - 22.0 - 10.0 - 8.0 - VITALS_H - 6.0 - 32.0
}

/// The core's level, 0 icy to 4 hot: under `vitals::HYPO`, under 36.5, to 37.5, to `vitals::STROKE`, over it.
pub fn core_level(c: f32) -> usize {
    [engine::vitals::HYPO as f32, 36.5, 37.5, engine::vitals::STROKE as f32].iter().filter(|&&e| c >= e).count()
}

/// Level `level`'s 16 x 16 picture (`core`), each pixel a colour or none, outlined dark: worked out from shapes.
pub fn core_icon(level: usize) -> [[Option<[f32; 3]>; 16]; 16] {
    let mut fill = [[None; 16]; 16];
    for (j, row) in fill.iter_mut().enumerate() {
        for (i, px) in row.iter_mut().enumerate() {
            let (u, v) = (i as f32 - 7.5, j as f32 - 7.5);
            let d = u.hypot(v);
            *px = match level {
                // six arms and a short branch on each, and a heart
                0 => {
                    let arm = (0..3).any(|k| {
                        let a = k as f32 * std::f32::consts::PI / 3.0;
                        (u * a.sin() - v * a.cos()).abs() < 0.75
                    });
                    let branch = (0..6).any(|k| {
                        let a = k as f32 * std::f32::consts::PI / 3.0;
                        let (along, across) = (u * a.cos() + v * a.sin(), (u * a.sin() - v * a.cos()).abs());
                        (4.0..5.8).contains(&along) && (across - (along - 3.6)).abs() < 0.7
                    });
                    ((arm && d < 7.4) || (branch && d < 7.4) || d < 2.0).then_some(if d < 2.0 { [0.85, 0.97, 1.0] } else { [0.35, 0.82, 1.0] })
                }
                // a ball lit from the top left: the body, shaded to the bottom right, a highlight
                1..=3 => (d < 7.0).then(|| {
                    let base = [[0.62, 0.86, 0.94], [0.66, 0.68, 0.7], [0.9, 0.62, 0.32]][level - 1];
                    let k = 0.82 + 0.2 * (-(u + v) / 2.0 / 7.0) - if d > 5.6 { 0.12 } else { 0.0 };
                    let hi = (u + 2.8).hypot(v + 2.8) < 1.3;
                    if hi { [0.97, 0.97, 0.97] } else { base.map(|c| (c * k).min(1.0)) }
                }),
                // a flame: a round foot narrowing to a tip, two tongues beside, yellow in its heart
                _ => {
                    let w = |top: f32, half: f32| j as f32 >= top && u.abs() < half * ((j as f32 - top) / (15.0 - top)).sqrt();
                    let body = w(0.5, 6.8) && (j < 10 || u.hypot(v - 3.0) < 5.2 || u.abs() < 4.0);
                    let tongues = (u + 4.5).hypot(j as f32 - 6.0) < 1.6 || (u - 4.8).hypot(j as f32 - 4.0) < 1.4;
                    let heart = w(6.5, 3.5);
                    (body || tongues).then_some(if heart { [1.0, 0.9, 0.35] } else if j < 6 { [0.95, 0.28, 0.08] } else { [1.0, 0.55, 0.12] })
                }
            };
        }
    }
    // the outline: every empty pixel beside a filled one, dark in the picture's own hue
    let edge = [[0.05, 0.2, 0.32], [0.12, 0.22, 0.28], [0.16, 0.17, 0.19], [0.3, 0.17, 0.06], [0.35, 0.06, 0.02]][level];
    let mut out = fill;
    for j in 0..16 {
        for i in 0..16 {
            let near = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().any(|(di, dj)| fill.get((j as i32 + dj) as usize).and_then(|r| r.get((i as i32 + di) as usize)).is_some_and(|c| c.is_some()));
            if fill[j][i].is_none() && near {
                out[j][i] = Some(edge);
            }
        }
    }
    out
}
/// The breath bar's colour.
pub const BREATH: [f32; 4] = [0.75, 0.92, 1.0, 1.0];
/// A sign's side, in pixels.
pub const SIGN: f32 = 28.0;
/// How long a full bar is, in pixels.
pub const VITALS_TRACK: f32 = 178.0;
/// The signs, 28 px square in four tones: `o` outline, `#` body, `+` light, `-` shaded side; drawn from shapes by
/// `tools/hud_icons.py`, which prints these rows (developer asked for a stomach with outline, light and shade, and
/// darker outlines).
#[rustfmt::skip]
const CROSS: [&str; 28] = [
    "............................",
    "............................",
    "...........oooooo...........",
    "..........o#####-o..........",
    "..........o#++##-o..........",
    "..........o++++#-o..........",
    "..........o++++#-o..........",
    "..........o#++##-o..........",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "...ooooooo########ooooooo...",
    "..o#####################-o..",
    "..o#++++################-o..",
    "..o#++++################-o..",
    "..o#####################-o..",
    "..o#####################-o..",
    "..o-------#######--------o..",
    "...ooooooo######--ooooooo...",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "..........o#####-o..........",
    "..........o------o..........",
    "...........oooooo...........",
    "............................",
    "............................",
];
#[rustfmt::skip]
const STOMACH: [&str; 28] = [
    "......oooo..................",
    ".....o###-o.................",
    ".....o##+-o.................",
    ".....o##+-o.................",
    "......o#+-o.................",
    "......o###-o....oooooo......",
    ".......o####oooo######oo....",
    ".......o-##########+###-o...",
    "........o-######+++++++#-o..",
    ".........o######+++++++#-o..",
    "..........o#######+++#++#-o.",
    "..........o###########++#-o.",
    "..........o############+#-o.",
    "..........o##############-o.",
    ".........o###############-o.",
    "........o###############--o.",
    "........o###############-o..",
    "........o##############--o..",
    ".....ooo##############--o...",
    "....o################--o....",
    "...o################--o.....",
    "..o####--------##----o......",
    ".o####--ooooooo---ooo.......",
    ".o###--o.......ooo..........",
    ".o###-o.....................",
    ".o-#--o.....................",
    ".oo--oo.....................",
    "...oo.......................",
];

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use engine::edit::Kind;

    /// [draft] A screen on a network with no batteries says so in place of "Stored -0 kJ of -0 kJ"; a well's half-life reads days,
    /// steady when the rock around keeps up, or none when it draws nothing.
    #[test]
    fn a_screen_without_batteries_and_a_well_s_half_life_read_plainly() {
        let rows = |v: &[Section], t: &str| v.iter().find(|s| s.title == t).map(|s| s.rows.iter().map(|r| format!("{}{}", r.0, r.1)).collect::<Vec<_>>());
        let none = screen_sections(&engine::power::Reading { made: 272.0, drawn: 85.0, stored: -0.0, capacity: -0.0, ..Default::default() });
        assert_eq!(rows(&none, "Batteries").unwrap(), ["no batteries"]);
        let some = screen_sections(&engine::power::Reading { stored: 4.5e6, capacity: 9.0e6, ..Default::default() });
        assert!(rows(&some, "Batteries").unwrap()[0].starts_with("Stored4.5 MJ of 9.0 MJ"));
        let half = |heat: f32, d: Option<f32>| {
            let w = engine::instruments::Well { depth: 40, rock: 200.0, rest: 220.0, heat, water: 1.0, half_days: d };
            panel_section(&engine::instruments::Panel::Well(w)).rows.last().unwrap().1.clone()
        };
        assert_eq!(half(240_000.0, Some(6.25)), "6.2 days");
        assert!(half(2000.0, None).starts_with("steady"));
        assert!(half(0.0, None).starts_with("none"));
    }

    /// A chat line naming one of our folders writes its path in link green, underlined, edged green, so a clickable
    /// line reads as a link; plain lines stay plain (developer, 2026-12-06: "not colour coded").
    #[test]
    fn a_chat_line_with_a_folder_is_marked_as_a_link() {
        let (w, h) = (900u32, 620u32);
        let draw = |line: &str| {
            let mut p = Paint::new(w as f32, h as f32);
            chat(&mut p, &[(0.0, line)], Some(""), None, 0, &[], None, 0, (0.0, 0.0));
            crate::boot::paint(&p, w as usize, h as usize)
        };
        // the link's green (0.42, 0.86, 0.45) as 8 bits: bright green, a little red, a middling blue (cyan, which the
        // edge of a plain line is, has twice the blue)
        let green = |px: &[u32]| {
            px.iter()
                .filter(|v| {
                    let (r, g, b) = (**v >> 16 & 0xff, **v >> 8 & 0xff, **v & 0xff);
                    g > 150 && r < 150 && (60..180).contains(&b)
                })
                .count()
        };
        let link = green(&draw("clip saved: clips/2026-12-06_14-08-00.gif"));
        let plain = green(&draw("clip saved: nowhere at all to go"));
        assert!(link > 20, "the path and the row's mark are green: {link}");
        assert_eq!(plain, 0, "a line without a folder has no link green: {plain}");
    }

    /// A look drawn through `Looks` lies where drawing it there directly puts it, to a thousandth of a pixel, the
    /// first time and from the kept rects; another key is another look; it is made once.
    #[test]
    fn a_kept_look_lies_where_it_is_drawn() {
        let px = [[120u8, 110, 90, 255]; 256];
        let direct = |x: f32, y: f32, top: [f32; 3]| {
            let mut p = Paint::new(1280.0, 720.0);
            cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), x, y, 32.0, top, [0.5, 0.4, 0.3], 1, 1.0, [Some(&px), None]);
            p.rect(x - 2.0, y - 2.0, 7.0, 7.0, CYAN, 0);
            p.out
        };
        let mut looks = Looks::default();
        let mut made = 0;
        for (x, y, top, key) in [(100.0, 50.0, [0.4, 0.6, 0.3], 1u64), (733.0, 641.0, [0.4, 0.6, 0.3], 1), (0.0, 0.0, [0.4, 0.6, 0.3], 1), (300.0, 200.0, [0.9, 0.1, 0.1], 2)] {
            let mut p = Paint::new(1280.0, 720.0);
            p.rect(1.0, 1.0, 1.0, 1.0, CYAN, 0); // what was drawn before stays
            looks.draw([key; 8], &mut p, x, y, |q| {
                made += 1;
                q.out = direct(0.0, 0.0, top);
            });
            let want = direct(x, y, top);
            assert_eq!(p.out.len(), want.len() + 1);
            for (a, b) in p.out[1..].iter().zip(&want) {
                assert!((0..4).all(|k| (a.xy[k] - b.xy[k]).abs() < 2e-6), "{:?} against {:?} at ({x}, {y})", a.xy, b.xy);
                assert_eq!((a.colour, a.glyph), (b.colour, b.glyph));
            }
        }
        assert_eq!(made, 2, "made once a key");
    }

    /// What the hotbar costs a frame of play on the frame thread (ADR 0114: nine slots' cubes, 192 rects each), and
    /// 63 cubes as creative's inventory shows (cargo test -p client --profile play --lib hud_cost -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn hud_cost() {
        let px = [[120u8, 110, 90, 255]; 256];
        let slots: Vec<Option<Slot>> = (0..9).map(|k| Some(Slot { count: Some(k + 2), wear: None })).collect();
        let mut looks = Looks::default();
        for (what, painted, kept) in [("tones", None, false), ("painted", Some(&px), false), ("painted, kept", Some(&px), true)] {
            let mut cubes = |p: &mut Paint, slot: usize, x: f32, y: f32, size: f32| {
                let k = size * 0.8;
                let draw = |p: &mut Paint, x: f32, y: f32| cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), x + (size - k) / 2.0, y + (size - k) / 2.0, k, [0.4, 0.6, 0.3], [0.5, 0.4, 0.3], 1, 1.0, [painted, painted]);
                match kept {
                    true => looks.draw([slot as u64, size.to_bits() as u64, 0, 0, 0, 0, 0, 0], p, x, y, |q| draw(q, 0.0, 0.0)),
                    false => draw(p, x, y),
                }
            };
            let (t, n) = (std::time::Instant::now(), 2000);
            let mut rects = 0;
            for _ in 0..n {
                rects = std::hint::black_box(layer(1280.0, 720.0, &slots, 3, false, None, Some(("granite", 1.0)), &mut cubes)).len();
            }
            let hotbar = t.elapsed().as_secs_f64() * 1e6 / n as f64;
            let t = std::time::Instant::now();
            let mut grid = 0;
            for _ in 0..n {
                let mut p = Paint::new(1280.0, 720.0);
                for k in 0..63 {
                    cubes(&mut p, k, 20.0 + (k % 9) as f32 * 58.0, 20.0 + (k / 9) as f32 * 58.0, 40.0);
                }
                grid = std::hint::black_box(p.out).len();
            }
            println!("{{\"hud_cost\":{{\"cubes\":\"{what}\",\"hotbar_us\":{hotbar:.1},\"hotbar_rects\":{rects},\"grid63_us\":{:.1},\"grid63_rects\":{grid}}}}}", t.elapsed().as_secs_f64() * 1e6 / n as f64);
        }
    }

    #[test]
    fn the_vitals_are_two_bars_as_long_as_what_is_left_and_warn_when_low() {
        let draw = |v: (u8, u8), ages: [(f32, u8); 2]| {
            let mut p = Paint::new(1280.0, 720.0);
            vitals(&mut p, v, ages, 0.3);
            p.out
        };
        let old = [(10.0, 0); 2];
        let n = |r: &[Rect], c: [f32; 4]| r.iter().filter(|q| q.colour == c).count();
        // the longest rectangle of a colour, in pixels: the bar (the signs' runs are 16 px at most)
        let bar = |r: &[Rect], c: [f32; 4]| r.iter().filter(|q| q.colour == c).map(|q| (q.xy[2] - q.xy[0]) * 640.0).fold(0.0f32, f32::max);
        const _: () = assert!(VITALS_TRACK > 2.0 * SIGN, "a bar is longer than any run of a sign");
        let r = draw((13, 20), old);
        assert!((bar(&r, HEALTH) - VITALS_TRACK * 13.0 / 20.0).abs() < 0.01, "13 of 20: {}", bar(&r, HEALTH));
        assert!((bar(&r, HUNGER) - VITALS_TRACK).abs() < 0.01, "full: {}", bar(&r, HUNGER));
        // health's bar starts at its left end, hunger's ends at its right: both empty towards their signs
        let ends = |c: [f32; 4]| r.iter().filter(|q| q.colour == c).max_by(|a, b| (a.xy[2] - a.xy[0]).total_cmp(&(b.xy[2] - b.xy[0]))).map(|q| q.xy).unwrap();
        assert!(ends(HEALTH)[0] < 0.0 && ends(HUNGER)[2] > 0.0);
        // each has its sign: its body is a run or more on most of its 28 rows
        assert!((1 + 14..=1 + 60).contains(&n(&r, HEALTH)) && (1 + 14..=1 + 60).contains(&n(&r, HUNGER)), "{} {}", n(&r, HEALTH), n(&r, HUNGER));
        // (each character is drawn with its shadow)
        assert_eq!(r.iter().filter(|q| q.glyph != 0).count(), 2 * (2 + 2), "13 and 20");
        assert_eq!(n(&r, WARN), 0, "nothing to warn of");
        assert!(r.iter().all(|q| q.xy.iter().all(|v| (-1.0..=1.0).contains(v))), "on screen");
        // over the hotbar: every rect above its pane (which starts 84 px from the bottom), the signs too
        assert!(r.iter().all(|q| (1.0 - q.xy[1]) / 2.0 * 720.0 <= 720.0 - 84.0 + 0.01));
        const _: () = assert!(SIGN + 4.0 <= VITALS_H, "a sign fits inside its pane");
        // a drop from 20 to 13 flashes the stretch lost, then not
        let white = [1.0, 1.0, 1.0, 0.95];
        let f = draw((13, 20), [(0.05, 20), (10.0, 0)]);
        assert!((bar(&f, white) - VITALS_TRACK * 7.0 / 20.0).abs() < 0.01, "{}", bar(&f, white));
        assert_eq!(n(&draw((13, 20), [(FLASH_S + 0.1, 20), (10.0, 0)]), white), 0);
        // health at 4 or less warns at its corners; empty hunger is outlined and its sign turns
        let r = draw((3, 0), old);
        assert!(n(&r, WARN) >= 4 + 8 + 4 + 8, "{}", n(&r, WARN));
        assert_eq!(n(&r, HUNGER), 0);
    }

    /// A vote's question (bugs/2026-11-30_20-11-03): read from the server's line, and drawn with a green Yes and a
    /// red No to click.
    #[test]
    fn a_vote_is_read_and_drawn_with_green_yes_and_red_no() {
        assert_eq!(vote_of("anna wants to sleep 8 hours: /sleep yes to agree").as_deref(), Some("anna wants to sleep 8 hours"));
        assert_eq!(vote_of("anna: who wants to sleep?"), None);
        let mut p = Paint::new(1920.0, 1080.0);
        let [yes, no] = vote(&mut p, "anna wants to sleep 8 hours", true);
        assert!(yes[0] + yes[2] <= no[0], "Yes left of No");
        let has = |b: [f32; 4], c: [f32; 4]| p.out.iter().any(|r| r.colour == c && r.glyph == 0 && (r.xy[0] - (b[0] / 960.0 - 1.0)).abs() < 1e-4);
        assert!(has(yes, VOTE_YES) && has(no, VOTE_NO));
    }

    #[test]
    fn the_core_sign_is_one_icon_over_the_vitals_by_level_and_flashes_when_the_level_changes() {
        let draw = |c: i16, since: f32| {
            let mut p = Paint::new(1920.0, 1080.0);
            core(&mut p, c, since, 0.0);
            p.out
        };
        assert_eq!([340, 355, 370, 390, 405].map(|c| core_level(c as f32 / 10.0)), [0, 1, 2, 3, 4]);
        // five different pictures, each with something drawn and an outline round it
        let icons: Vec<_> = (0..5).map(core_icon).collect();
        for (k, a) in icons.iter().enumerate() {
            assert!(a.iter().flatten().filter(|c| c.is_some()).count() > 60, "level {k} draws");
            assert!(icons[k + 1..].iter().all(|b| b != a), "level {k} is its own");
        }
        // centred, above the vitals' second row (breath's)
        // (nothing while one is well, but for the flash as one gets so)
        assert!(draw(370, 10.0).is_empty() && !draw(370, 0.1).is_empty());
        let q = draw(355, 10.0);
        let (l, r) = q.iter().fold((f32::MAX, f32::MIN), |(l, r), q| (l.min(q.xy[0]), r.max(q.xy[2])));
        assert!(((l + r) / 2.0).abs() < 0.01, "{l} {r}");
        let mut v = Paint::new(1920.0, 1080.0);
        vitals(&mut v, (20, 20), [(10.0, 0); 2], 0.3);
        let row_top = v.out.iter().map(|q| q.xy[3]).fold(f32::MIN, f32::max);
        // just over the vitals (2026-11-30_19-46-06: it floated two rows up, under the held name)
        let low = q.iter().map(|q| q.xy[1]).fold(f32::MAX, f32::min);
        assert!(low >= row_top && low - row_top < 12.0 * 2.0 / 1080.0, "just over the vitals: {low} {row_top}");
        // and the name of what is in hand over it
        let name = layer(1920.0, 1080.0, &[const { None }; 9], 0, false, None, Some(("stick", 1.0)), &mut |_, _, _, _, _| {});
        let top = q.iter().map(|q| q.xy[3]).fold(f32::MIN, f32::max);
        let name_low = name.iter().filter(|r| r.glyph != 0 && r.colour == [0.95, 0.95, 0.95, 1.0]).map(|r| r.xy[1]).fold(f32::MAX, f32::min);
        assert!(name_low > top, "the held name over the sign: {name_low} {top}");
        // and not over the breath pane
        let mut b = Paint::new(1920.0, 1080.0);
        breath(&mut b, 5);
        let breath_r = b.out.iter().map(|r| r.xy[2]).fold(f32::MIN, f32::max);
        assert!(breath_r < l, "breath's pane clear of the sign: {breath_r} {l}");
        // just changed: whiter
        let bright = |q: &[Rect]| q.iter().map(|r| r.colour[0] + r.colour[1] + r.colour[2]).sum::<f32>();
        assert!(bright(&draw(370, 0.0)) > bright(&q) + 10.0);
    }

    /// Edges on the screen, x from the left and y from the top, of what `draw` puts on it.
    fn edges(w: f32, h: f32, draw: impl Fn(&mut Paint)) -> [f32; 4] {
        let mut p = Paint::new(w, h);
        draw(&mut p);
        p.out.iter().fold([f32::MAX, f32::MAX, 0.0, 0.0], |e, r| {
            let (x, y) = ([r.xy[0], r.xy[2]].map(|x| (x + 1.0) / 2.0 * w), [r.xy[3], r.xy[1]].map(|y| (1.0 - y) / 2.0 * h));
            [e[0].min(x[0]), e[1].min(y[0]), e[2].max(x[1]), e[3].max(y[1])]
        })
    }

    /// The dose, and a storm under it, lie clear of the suit worn against it, of the steam pack over that and of the held thing's name.
    #[test]
    fn the_radiation_lies_over_the_suit_and_the_steam_worn() {
        for (w, h) in [(800.0, 600.0), (1280.0, 720.0), (1920.0, 1080.0)] {
            // (panes, the suit worn, the steam pack worn)
            for (panes, worn, steamed) in [(0, false, false), (1, true, false), (1, false, true), (2, true, true)] {
                for storm in [None, Some((true, 754)), Some((false, 754))] {
                    let dose = edges(w, h, |p| radiation(p, 1234.5, 123.4, storm, 0.0, 0.3, panes, 0.0));
                    let suit_top = edges(w, h, |p| {
                        if worn { suit(p, 0.5, 0.5, false) }
                        if steamed { steam(p, 0.5, worn) }
                    })[1];
                    let name = core_y(h) - 6.0 - LINE - 6.0;
                    assert!(dose[3] <= name.min(suit_top), "{w}x{h}, {panes} panes, {storm:?}: {dose:?} {suit_top} {name}");
                    assert!(dose[2] <= w && dose[0] > w / 2.0, "{w}x{h}: {dose:?}");
                }
            }
        }
    }

    #[test]
    fn a_suits_two_names_are_read_apart() {
        for helium in [false, true] {
            let mut p = Paint::new(1280.0, 720.0);
            suit(&mut p, 0.5, 0.5, helium);
            let mut rows: Vec<(i32, i32)> = p.out.iter().filter(|r| r.glyph != 0 && r.colour[0] > 0.5).map(|r| (((1.0 - r.xy[3]) * 360.0).round() as i32, ((1.0 - r.xy[1]) * 360.0).round() as i32)).collect();
            rows.sort();
            rows.dedup();
            assert!(rows.len() == 2 && rows[0].1 <= rows[1].0, "{rows:?}");
        }
    }

    #[test]
    fn the_core_is_named_beside_its_sign_only_when_it_is_not_well() {
        let sign = |c: i16, breath: bool| edges(1280.0, 720.0, |p| core_word(p, c, breath));
        assert_eq!([340, 355, 370, 390, 405].map(|c| core_name(core_level(c as f32 / 10.0))), ["Freezing", "Cold", "", "Warm", "Overheated"]);
        assert_eq!(sign(370, false)[2], 0.0, "well: no word");
        for c in [340, 355, 390, 405] {
            let e = sign(c, false);
            assert!(e[2] <= 640.0 - 16.0 && e[1] >= core_y(720.0) - 6.0 && e[3] <= core_y(720.0) + 38.0, "{c}: {e:?}");
            assert_eq!(sign(c, true)[2], 0.0, "the breath's pane is there");
            // where the cards and the chat are told it is
            let (left, up) = core_word_at(1280.0, c, false).unwrap();
            assert!((e[0] - left).abs() < 0.1 && (720.0 - e[1] - up).abs() < 0.1, "{e:?} {left} {up}");
        }
    }

    #[test]
    fn the_breath_bar_shows_only_while_the_breath_is_short_over_healths_pane() {
        let draw = |b: u8| {
            let mut p = Paint::new(1280.0, 720.0);
            breath(&mut p, b);
            p.out
        };
        assert!(draw(engine::vitals::MAX).is_empty(), "a full breath shows nothing");
        let r = draw(7);
        let bar = r.iter().filter(|q| q.colour == BREATH).map(|q| (q.xy[2] - q.xy[0]) * 640.0).fold(0.0f32, f32::max);
        assert!((bar - VITALS_TRACK * 7.0 / 20.0).abs() < 0.01, "7 of 20: {bar}");
        // on the left, above health's pane
        let mut v = Paint::new(1280.0, 720.0);
        vitals(&mut v, (20, 20), [(10.0, 0); 2], 0.3);
        let top = |r: &[Rect], c: [f32; 4]| r.iter().filter(|q| q.colour == c).map(|q| q.xy[1]).fold(f32::MIN, f32::max);
        // (half a pane at least: the bar sits in the middle of its pane, health's sign fills its own)
        assert!(top(&r, BREATH) > top(&v.out, HEALTH) + VITALS_H / 720.0);
        assert!(r.iter().all(|q| q.xy[0] < 0.0), "left of the middle");
        assert!(draw(0).iter().any(|q| q.colour == WARN), "out of breath warns");
    }

    #[test]
    fn survival_shows_no_mode_word_and_creative_does() {
        let word = |creative| layer(1280.0, 720.0, &[], 0, creative, None, None, &mut |_, _, _, _, _| {}).iter().filter(|r| r.glyph == 'C' as u32).count();
        assert_eq!((word(true), word(false)), (2, 0));
    }
    use engine::world::Block;
    use glam::DVec3;

    #[test]
    fn the_compass_puts_north_in_the_middle_when_facing_it_and_a_waypoint_at_its_bearing() {
        // a wind's letter: the full-size glyph (the winds between them and the numbers are smaller)
        let glyph_x = |p: &Paint, g: char| p.out.iter().filter(|r| r.glyph == g as u32 && (r.xy[2] - r.xy[0]) * 960.0 > 15.0).map(|r| (r.xy[0] + r.xy[2]) / 2.0 * 960.0).last();
        let mark_x = |p: &Paint| p.out.iter().filter(|r| r.colour[..3] == [1.0, 0.0, 1.0]).last().map(|r| ((r.xy[0] + r.xy[2]) / 2.0 * 960.0, r.colour[3])).unwrap();
        // facing north: N in the middle, E and W out of the strip's 60 degrees, a waypoint 30 degrees east
        // a quarter of the strip to the right
        let mut p = Paint::new(1920.0, 1080.0);
        compass(&mut p, 0.0, &[(30.0, [1.0, 0.0, 1.0], 0)], &[]);
        assert!(glyph_x(&p, 'N').unwrap().abs() < 2.0, "{:?}", glyph_x(&p, 'N'));
        assert!(glyph_x(&p, 'S').is_none() && glyph_x(&p, 'W').is_none());
        assert!((mark_x(&p).0 - 136.0).abs() < 2.0 && mark_x(&p).1 == 1.0, "{:?}", mark_x(&p));
        // facing east: E in the middle; a waypoint 160 degrees round to the right sits dim at the right end
        let mut p = Paint::new(1920.0, 1080.0);
        compass(&mut p, 90.0, &[(250.0, [1.0, 0.0, 1.0], 0)], &[]);
        assert!(glyph_x(&p, 'E').unwrap().abs() < 2.0);
        assert!(mark_x(&p).0 > 200.0 && mark_x(&p).1 < 1.0, "{:?}", mark_x(&p));
        // across north the strip does not jump: facing 350, north is 10 degrees to the right
        let mut p = Paint::new(1920.0, 1080.0);
        compass(&mut p, 350.0, &[], &[]);
        assert!((glyph_x(&p, 'N').unwrap() - 280.0 / 6.0).abs() < 2.0, "{:?}", glyph_x(&p, 'N'));
        // no number on it, and nothing under it with nothing to say; a waypoint's beam from the ground up to its tag
        assert!(!p.out.iter().any(|r| ('0' as u32..='9' as u32).contains(&r.glyph)));
        assert!(p.out.iter().all(|r| (1.0 - r.xy[1]) / 2.0 * 1080.0 <= 55.0), "the strip alone");
        let mut p = Paint::new(1920.0, 1080.0);
        marker(&mut p, (960.0, 800.0), (960.0, 500.0), [1.0, 0.0, 1.0], 0, "Home", "120 m");
        let beam: Vec<&Rect> = p.out.iter().filter(|r| r.colour[..3] == [1.0, 0.0, 1.0] && r.glyph == 0).collect();
        let (lo, hi) = beam.iter().fold((1f32, -1f32), |a, r| (a.0.min(r.xy[1]), a.1.max(r.xy[3])));
        let y = |v: f32| (1.0 - v) / 2.0 * 1080.0;
        assert!(y(lo) >= 799.0 && y(lo) <= 802.0 && y(hi) < 500.0, "from {} up to {}", y(lo), y(hi));
        assert_eq!(p.out.iter().filter(|r| r.glyph != 0).count(), 2 * ("Home".len() + "120m".len()));
        // each icon its own shape (bugs/2026-11-11_13-15-26): a diamond, a square, a plus, a ring
        let bars: Vec<usize> = (0..4)
            .map(|k| {
                let mut p = Paint::new(1920.0, 1080.0);
                icon(&mut p, 100.0, 100.0, 6.0, k, [1.0; 4]);
                p.out.len()
            })
            .collect();
        assert_eq!(bars, [3, 1, 2, 4]);
    }

    #[test]
    fn the_ground_s_name_stands_right_of_the_compass_and_fades_in() {
        let mut p = Paint::new(1920.0, 1080.0);
        ground_tag(&mut p, "tundra", 0.5);
        let glyphs: Vec<&Rect> = p.out.iter().filter(|r| r.glyph != 0).collect();
        // a glyph a letter (and its shadow), every one right of the strip's end (280 px right of the middle)
        assert_eq!(glyphs.len(), 2 * "tundra".len());
        assert!(glyphs.iter().all(|r| r.xy[0] * 960.0 > 280.0), "{:?}", glyphs.iter().map(|r| r.xy[0] * 960.0).collect::<Vec<_>>());
        assert!(p.out.iter().all(|r| r.colour[3] <= 0.5 + 1e-6), "half faded in");
    }

    /// The texels `rs` cover, a texel `u` px high on a screen `h` px high (a side's run of one colour is one rect).
    pub(crate) fn texels(rs: &[Rect], u: f32, h: f32) -> usize {
        rs.iter().map(|r| ((r.xy[1] - r.xy[3]).abs() * h / 2.0 / u).round() as usize).sum()
    }

    #[test]
    fn a_block_s_cube_fills_its_square_in_three_shades() {
        let mut p = Paint::new(100.0, 100.0);
        let mut rect = |x: f32, y: f32, w: f32, h: f32, c: [f32; 4], g: u32| p.rect(x, y, w, h, c, g);
        cube(&mut rect, 10.0, 10.0, 32.0, [0.2, 0.8, 0.2], [0.5, 0.3, 0.1], 1, 1.0, [None; 2]);
        // 64 texels a face on three faces (a side's runs of one colour one rect); a grass block: green on top and
        // hanging over the brown sides
        assert_eq!(texels(&p.out, 2.0, 100.0), 3 * 64);
        let green = |r: &&Rect| r.colour[1] > r.colour[0];
        assert_eq!(p.out[..64].iter().filter(green).count(), 64, "the top is grass");
        let sides = texels(&p.out[64..].iter().filter(green).copied().collect::<Vec<_>>(), 2.0, 100.0);
        assert!((2 * 8 * 2..=2 * 8 * 4).contains(&sides), "two to four rows of grass over each side: {sides}");
        let tones: std::collections::HashSet<u32> = p.out[..64].iter().map(|r| (r.colour[1] * 1000.0) as u32).collect();
        assert!(tones.len() >= 3, "the top in at least three tones");
        // inside the square, and as wide as it where the top is widest
        let px = |v: f32| (v + 1.0) / 2.0 * 100.0;
        assert!(p.out.iter().all(|r| px(r.xy[0]) >= 9.99 && px(r.xy[2]) <= 42.01));
        let (l, r) = p.out.iter().fold((f32::MAX, f32::MIN), |a, q| (a.0.min(px(q.xy[0])), a.1.max(px(q.xy[2]))));
        assert!(r - l >= 27.9, "{l} to {r}");
    }

    /// Bug 2026-11-13_14-31-01: a painted cube shows its painting as the placed block does: every texel at 16 x 16 from
    /// a 32 px slot up (2026-11-26: at 8 x 8 rock read as one grey speckle), 8 x 8 in smaller ones.
    #[test]
    fn a_painted_block_s_cube_shows_its_painting() {
        let red: engine::textures::Pixels = std::array::from_fn(|k| if k % 16 < 8 { [250, 10, 10, 255] } else { [120, 10, 10, 255] });
        let blue: engine::textures::Pixels = [[10, 10, 250, 255]; 256];
        for (size, n) in [(176.0, 16 * 16), (32.0, 16 * 16), (24.0, 64)] {
            let mut p = Paint::new(400.0, 400.0);
            let mut rect = |x: f32, y: f32, w: f32, h: f32, c: [f32; 4], g: u32| p.rect(x, y, w, h, c, g);
            cube(&mut rect, 10.0, 10.0, size, [0.5; 3], [0.5; 3], 0, 1.0, [Some(&red), Some(&blue)]);
            let u = if size > 32.0 { 5.0 } else { 1.0 };
            assert_eq!(texels(&p.out, u, 400.0), 3 * n, "size {size}");
            let tops = &p.out[..n];
            assert!(tops.iter().all(|r| r.colour[0] > 0.4 && r.colour[2] < 0.1), "size {size}: the top is the red painting");
            assert!(tops.iter().any(|r| r.colour[0] > 0.9) && tops.iter().any(|r| r.colour[0] < 0.6), "size {size}: in both its reds");
            assert!(p.out[n..].iter().all(|r| r.colour[2] > 0.4 && r.colour[0] < 0.1), "size {size}: the sides are the blue painting");
        }
        // a cutout's empty pixels count for nothing: an empty top is a hole, the unpainted sides the block's tones
        // (ADR 0114 second round; it fell back to the tones before)
        let empty: engine::textures::Pixels = [[0, 0, 0, 0]; 256];
        let mut p = Paint::new(400.0, 400.0);
        let mut rect = |x: f32, y: f32, w: f32, h: f32, c: [f32; 4], g: u32| p.rect(x, y, w, h, c, g);
        cube(&mut rect, 10.0, 10.0, 32.0, [0.2, 0.8, 0.2], [0.5; 3], 0, 1.0, [Some(&empty), None]);
        assert_eq!(texels(&p.out, 1.0, 400.0), 2 * 256, "the sides only");
    }

    #[test]
    fn a_place_s_name_is_written_in_its_colour_and_nothing_else_is() {
        let tint = place_colours("on Terra's far side, LUNA and Sol; solid terrain");
        let of = |w: &str| PLACES.iter().find(|p| p.0 == w).unwrap().1;
        let text: Vec<char> = "on Terra's far side, LUNA and Sol; solid terrain".chars().collect();
        for (k, c) in text.iter().enumerate() {
            let want = match k {
                3..=7 => Some(of("Terra")),
                21..=24 => Some(of("Luna")),
                30..=32 => Some(of("Sol")),
                _ => None,
            };
            assert_eq!(tint[k], want, "{k}: {c:?}");
        }
        // (each its own, told apart at a glance: Venus's sulphur from Sol's yellow too)
        assert!(place_colours("Venus").iter().all(|c| *c == Some(of("Venus"))));
        // (every world has one, light enough to read on the dark pages)
        for b in engine::bodies::BODIES.iter() {
            let c = place_colours(&b.name)[0].unwrap_or_else(|| panic!("{} has no colour", b.name));
            assert!(c.iter().sum::<f32>() > 1.1, "{} {c:?}", b.name);
        }
        for (i, a) in PLACES.iter().enumerate() {
            assert!(PLACES[..i].iter().all(|b| (0..3).map(|k| (a.1[k] - b.1[k]).abs()).sum::<f32>() > 0.2), "{}", a.0);
        }
        // drawn: the name's glyphs in the place's colour at the text's own strength, its shadow still dark
        let mut p = Paint::new(1920.0, 1080.0);
        p.text(0.0, 0.0, "to Luna", [1.0, 1.0, 1.0, 0.5]);
        let l = of("Luna");
        assert_eq!(p.out.iter().filter(|r| r.colour == [l[0], l[1], l[2], 0.5]).count(), 4);
        assert_eq!(p.out.iter().filter(|r| r.colour == [1.0, 1.0, 1.0, 0.5]).count(), 2);
        // dark ink on a lit button keeps its ink
        let mut p = Paint::new(1920.0, 1080.0);
        p.text_flat(0.0, 0.0, "Luna", [0.0, 0.0, 0.0, 1.0], PX);
        assert!(p.out.iter().all(|r| r.colour == [0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn the_looked_at_block_is_named_in_the_middle_with_its_colour() {
        let mut p = Paint::new(1920.0, 1080.0);
        looking_at(&mut p, "Copper", [0.8, 0.5, 0.2], [0.4, 0.2, 0.1], 0, [None; 2], None, "Ripe", 10.0);
        // its cube: texels in tones of its colour (red over green over blue, as copper is)
        let swatch = p.out.iter().find(|r| r.glyph == 0 && r.colour[0] > r.colour[1] && r.colour[1] > r.colour[2] && r.colour[0] > 0.5).expect("the block's colour");
        assert!(swatch.xy[0] < 0.0 && swatch.xy[3] > 0.9, "left of the middle, at the top");
        // the name and the note, a glyph and its shadow per letter
        let glyphs = p.out.iter().filter(|r| r.glyph != 0).count();
        assert_eq!(glyphs, 2 * ("Copper".len() + "Ripe".len()));
        let (l, r) = p.out.iter().fold((1f32, -1f32), |a, q| (a.0.min(q.xy[0]), a.1.max(q.xy[2])));
        assert!((l + r).abs() < 0.01, "centred: {l} {r}");
    }

    #[test]
    fn a_section_draws_its_rows_in_their_colours_and_a_bar_per_tick() {
        let s = Section { title: "Simulation", rows: vec![("Tick", "3.0 ms".into(), 1), ("Speed", "20.0".into(), 3)], graph: Some((vec![0.1, 0.6, 1.4], 0.5)) };
        let mut p = Paint::new(1920.0, 1080.0);
        panels(&mut p, &[s], &[]);
        let has = |c: [f32; 4], n: usize| p.out.iter().filter(|r| r.colour == c).count() >= n;
        // the heading and the bar down the side in the accent; a good and a bad value; a bar of each tone
        assert!(has(CYAN, "SIMULATION".len() + 1));
        assert!(has(TONES[1], "3.0ms".len() + 1), "a good value and the bar under the line");
        assert!(has(TONES[2], 1), "the bar over the line");
        assert!(has(TONES[3], "20.0".len() + 1), "a value over its limit and the bar off the top");
        // every bar stands on the graph's floor and none is taller than the graph
        let bars: Vec<&Rect> = p.out.iter().filter(|r| r.glyph == 0 && TONES[1..].contains(&r.colour)).collect();
        assert_eq!(bars.len(), 3);
        let px = |r: &Rect| (r.xy[3] - r.xy[1]) / 2.0 * 1080.0;
        assert!(bars.iter().all(|r| px(r) <= GRAPH_H + 0.01 && (r.xy[1] - bars[0].xy[1]).abs() < 1e-6));
        assert!((px(bars[2]) - GRAPH_H).abs() < 0.01 && (px(bars[0]) - 0.1 * GRAPH_H).abs() < 0.01);
    }

    #[test]
    fn the_columns_shrink_their_text_before_they_overlap() {
        let wide = || Section { title: "Position", rows: vec![("Looking at", "x".repeat(40), 0)], graph: None };
        let reach = |w: f32| {
            let mut p = Paint::new(w, 720.0);
            panels(&mut p, &[wide()], &[wide()]);
            // the left column's right edge and the right column's left edge, in pixels
            let mid = |r: &&Rect| r.xy[0] < 0.0;
            let l = p.out.iter().filter(mid).map(|r| r.xy[2]).fold(-1f32, f32::max);
            let r = p.out.iter().filter(|r| !mid(r)).map(|r| r.xy[0]).fold(1f32, f32::min);
            ((l + 1.0) / 2.0 * w, (r + 1.0) / 2.0 * w)
        };
        // 52 characters a column: side by side at full size on 1920, only smaller on 1280 and on 900
        for w in [1920.0, 1280.0, 900.0] {
            let (l, r) = reach(w);
            assert!(l <= r, "{w}: the left column ends at {l}, the right starts at {r}");
        }
    }

    #[test]
    fn the_font_draws_every_printable_character() {
        let cells = font_cells(include_str!("../../../data/font.txt")).unwrap();
        assert_eq!(cells.len(), 96);
        let at = |c: char| cells[c as usize - 32];
        assert_eq!(at(' '), [0; 8]);
        assert!((b'!'..=b'~').all(|c| at(c as char) != [0; 8]), "a character with no pixels");
        // the degree sign, after '~': a small ring at the top of its cell
        assert_eq!((glyph('°'), cells[(glyph('°') - 32) as usize]), (DEGREE, [4, 10, 4, 0, 0, 0, 0, 0]));
        assert_eq!(glyph('§'), '?' as u32);
        // the small letters are drawn: a low one on the baseline under two empty rows, a tall one from the
        // top, one with a tail down into the eighth row; none is its capital shrunk
        assert_eq!((at('a')[..2].to_vec(), at('a')[7]), (vec![0, 0], 0));
        assert!(at('b')[0] != 0 && at('b')[7] == 0);
        assert!(at('g')[7] != 0 && at('y')[7] != 0 && at('p')[7] != 0);
        assert!(('a'..='z').all(|c| at(c) != at(c.to_ascii_uppercase())));
        // a letter the file does not draw is still its capital without rows 1 and 4
        let small = font_cells("A\n.###.\n#...#\n#...#\n#####\n#...#\n#...#\n#...#\n");
        assert!(small.is_err(), "the other characters are missing, so the file as a whole is refused");
        assert!(font_cells("A\n#..#..#\n").is_err() && font_cells("A\n#\n").is_err());
    }

    #[test]
    fn a_ghost_outlines_only_the_outside() {
        let w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: IVec3::new(10, 10, 20) };
        let one = ghost(&w, &Shape::one(b), [255; 4]);
        assert_eq!(one.len(), 6 * 8, "a cube: six faces of four edges");
        let brush = Shape { max: b.pos + 1, ..Shape::one(b) };
        assert_eq!(ghost(&w, &brush, [255; 4]).len(), 24 * 8, "a 2 x 2 x 2 cube shows its 24 outer faces");
        let big = Shape { max: b.pos + IVec3::new(31, 31, 1), kind: Kind::Box, ..Shape::one(b) };
        assert!(ghost(&w, &big, [255; 4]).len() <= GHOST_MAX);
    }

    /// A model's outline is its own box, not its cell's (bugs/2026-12-06_15-05-21: a coal torch drew a whole cell's box
    /// round a 6 cm stick): twelve edges in the cell's axes; a model filling its cell gets the cell's box.
    #[test]
    fn a_models_outline_is_its_own_box() {
        let w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: IVec3::new(10, 10, 20) };
        let [o, sx, sy, sz] = crate::models::cell_axes(&w, b);
        let axes = [sx, sy, sz];
        // each vertex's place in its cell along the cell's three axes
        let at = |g: &GhostVert| {
            let p = w.bodies[0].centre + glam::DVec3::from(glam::Vec3::from_array(g.pos));
            axes.map(|a| (p - o).dot(a) / a.length_squared())
        };
        // a torch: a 6 cm stick 66 cm tall in the middle of its cell
        let torch = model_ghost(&w, b, [glam::Vec3::new(0.47, 0.0, 0.47), glam::Vec3::new(0.53, 0.66, 0.53)], [255; 4]);
        assert_eq!(torch.len(), 24, "the twelve edges of a box");
        for g in &torch {
            let [x, y, z] = at(g);
            // (a cell's axes are a little skewed, so a corner's place along one is off by a thousandth)
            let near = |v: f64, want: f64| (v - want).abs() < 0.01;
            assert!((near(x, 0.47) || near(x, 0.53)) && (near(y, 0.0) || near(y, 0.66)) && (near(z, 0.47) || near(z, 0.53)), "a corner at {x}, {y}, {z}: the model's box");
        }
        // a model of its whole cell is the cell's own box, at its eight corners
        for g in &model_ghost(&w, b, [glam::Vec3::ZERO, glam::Vec3::ONE], [255; 4]) {
            let [x, y, z] = at(g);
            assert!([x, y, z].iter().all(|v| *v < 0.01 || (*v - 1.0).abs() < 0.01), "the cell's corner {x}, {y}, {z}");
        }
    }

    /// ADR 0337: the gas overlay draws a cloud of one kind by its skin, a cell of another kind whole, nothing for a
    /// cell under every threshold; an open cell not off its rest a dot of its air.
    #[test]
    fn the_gas_overlay_draws_each_kinds_skin() {
        use engine::gas::{CO2, H2O, NS, O2};
        let w = World::new(256, 32, 1);
        let b = Block { body: 0, face: 4, pos: IVec3::new(10, 10, 20) };
        let with = |s: usize, kg: f32| {
            let mut m = [0.0; NS];
            m[s] = kg;
            m
        };
        let next = Block { pos: b.pos + IVec3::X, ..b };
        let two = gas(&w, &[(b, with(CO2, 0.01), 1.2, 1.5e5), (next, with(CO2, 0.01), 1.2, 1.5e5)], &[], AIR_ALPHA, b);
        assert_eq!(two.len(), 10 * 6, "two CO2 cells side by side: ten outer faces of two triangles");
        assert_eq!(gas(&w, &[(b, with(CO2, 0.01), 1.2, 1.5e5), (next, with(H2O, 0.01), 1.2, 1.5e5)], &[], AIR_ALPHA, b).len(), 12 * 6, "two kinds: each whole");
        assert!(gas(&w, &[(b, with(O2, -0.05), 1.2, 1.5e5)], &[], AIR_ALPHA, b).is_empty(), "oxygen short alone shows nothing");
        assert_eq!(gas(&w, &[(b, with(O2, 0.05), 1.2, 1.5e5)], &[], AIR_ALPHA, b)[5 * 6].colour[..3], [60, 220, 80], "oxygen green, its top unshaded");
        assert!(gas_colour(CO2, 100.0)[3] > gas_colour(CO2, 1.0)[3], "further over is more opaque");
        // an open cell is a box of its air; one the server sent off its rest is its own box instead
        assert_eq!(gas(&w, &[], &[next], AIR_ALPHA, b).len(), 18, "an air box: its three lower faces");
        assert_eq!(gas(&w, &[(next, with(CO2, 0.01), 1.2, 1.5e5)], &[next], AIR_ALPHA, b).len(), 36, "the server's box, not the air's too");
        // the legend names every kind the overlay draws, one swatch each
        assert_eq!(gas_rows(&Default::default()).iter().filter(|r| r.0[3] > 0.0).count(), GAS_LEGEND.len());
    }

    /// The gas overlay reads as boxes, not a wash: each box's top lit and its bottom shaded, the air's boxes fading
    /// out toward `AIR_R` and none past it, drawn far to near (blended without depth), and the legend reads out the
    /// gas in the player's cell.
    #[test]
    fn the_gas_overlay_shades_fades_and_reads_out() {
        use engine::gas::{CO2, NS};
        let w = World::new(256, 32, 1);
        let at = Block { body: 0, face: 4, pos: IVec3::new(10, 10, 20) };
        let mut m = [0.0; NS];
        m[CO2] = 0.002;
        let lum = |c: [u8; 4]| c[..3].iter().map(|&v| v as u32).sum::<u32>();
        let v = gas(&w, &[(at, m, 1.2, 1.5e5)], &[], AIR_ALPHA, at);
        // (faces by axis then side, six vertices each: the radial axis's outer face fifth, its inner fourth)
        assert!(lum(v[5 * 6].colour) > lum(v[4 * 6].colour), "the top lighter than the bottom");
        let near = Block { pos: at.pos + IVec3::new(2, 0, 0), ..at };
        let far = Block { pos: at.pos + IVec3::new(7, 0, 0), ..at };
        let alpha = |b: Block| gas(&w, &[], &[b], AIR_ALPHA, at)[0].colour[3];
        assert!(alpha(near) as f32 > AIR_ALPHA * 255.0 * 1.4, "the air beside the player stronger than halfway out: {}", alpha(near));
        assert!(alpha(near) > alpha(far), "near air {} over far {}", alpha(near), alpha(far));
        assert!(gas(&w, &[], &[Block { pos: at.pos + IVec3::splat(8), ..at }], AIR_ALPHA, at).is_empty(), "a corner past the reach");
        let both = gas(&w, &[], &[near, far], AIR_ALPHA, at);
        let x = |vs: &[GhostVert]| vs.iter().map(|g| glam::Vec3::from_array(g.pos)).sum::<glam::Vec3>() / vs.len() as f32;
        let (first, last) = (x(&both[..18]), x(&both[18..]));
        let eye = x(&gas(&w, &[(at, m, 1.2, 1.5e5)], &[], AIR_ALPHA, at));
        assert!(first.distance(eye) > last.distance(eye), "the far box first");
        // the readout: Terra's air at rest, then a cell with CO2 over it
        let rest = gas_here(&w, &[], at);
        assert!(rest[0].starts_with("78.") && rest[1].starts_with("2"), "N2 {} O2 {}", rest[0], rest[1]);
        let co2 = gas_here(&w, &[(at, m, 1.2, 1.5e5)], at)[3].clone();
        let ppm: f64 = co2.trim_end_matches(" ppm").parse().unwrap_or(0.0);
        assert!((1000.0..2500.0).contains(&ppm), "2 g of CO2 in 1.2 kg of air: {co2}");
        // pressure: the server's where it sent the cell, else the air at rest's there
        let kpa = |r: &[String; 8]| r[7].trim_end_matches(" kPa").parse::<f64>().unwrap_or(0.0);
        assert!((60.0..130.0).contains(&kpa(&rest)), "Terra's air at rest: {}", rest[7]);
        assert_eq!(kpa(&gas_here(&w, &[(at, m, 1.2, 1.5e5)], at)), 150.0);
        // over the air's top there is none, whatever the body under it
        let up = Block { pos: IVec3::new(10, 10, w.bodies[0].layer_of(w.bodies[0].radius + engine::world::AIR_TOP_M + 50.0) as i32), ..at };
        assert_eq!((gas_here(&w, &[], up)[0].as_str(), gas_here(&w, &[], up)[6].as_str()), ("-", "all"), "space");
        // under a liquid: no gas, and its weight over the air's (3 m of water at Terra's pull)
        let mut w = w;
        let (f, i, j) = w.bodies[0].locate(w.bodies[0].spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let bed = Block { body: 0, face: f, pos: IVec3::new(i, j, w.bodies[0].first_air(w.bodies[0].col_height(f, i, j))) };
        let dry = kpa(&gas_here(&w, &[], bed));
        {
            let World { bodies, edits, time, water, .. } = &mut w;
            assert!(water.pour(&engine::world::Solid::at(bodies, edits, *time), World::col(bed), bed.pos.z, 3 * engine::liquid::U));
        }
        let wet = gas_here(&w, &[], bed);
        let g = w.gravity(w.block_centre(bed)).length();
        assert_eq!((wet[0].as_str(), wet[6].as_str()), ("-", "-"), "no gas in water");
        assert!((kpa(&wet) - dry - 2.5 * g).abs() < 2.0, "2.5 m of water over the cell's middle: {dry} dry, {} wet, pull {g}", wet[7]);
        // gas let out on a body with no air is read, not called vacuum
        let mut airless = w;
        airless.gases = vec![Some(engine::bodies::Gases { pa: 0.0, molar: 0.044, cp: 840.0, mix: [0.0; 4] })];
        assert_eq!(gas_here(&airless, &[], at)[6].as_str(), "all");
        let let_out = gas_here(&airless, &[(at, m, 0.0, 115.0)], at);
        assert_eq!((let_out[3].as_str(), let_out[6].as_str(), let_out[7].as_str()), ("100.0 %", "-", "0.12 kPa"));
        assert_eq!(gas_rows(&rest).last().map(|r| (r.1, r.2.clone())), Some(("Pressure", rest[7].clone())));
    }

    /// What the gas overlay costs at its most (docs/perf-debt.md): the server's 4,096 cells and the air's round the
    /// player rebuilt, and the readout. `cargo test --profile play -p client --lib gas_overlay_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn gas_overlay_cost() {
        use engine::gas::{CO2, NS};
        let w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let at = Block { body: 0, face: f, pos: IVec3::new(i, j, b.first_air(b.col_height(f, i, j)) + 4) };
        let mut m = [0.0; NS];
        m[CO2] = 0.01;
        let cells: Vec<engine::gas::Sent> = (0..4096).map(|k| (Block { pos: at.pos + IVec3::new(k % 16 - 8, k / 16 % 16 - 8, 10 + k / 256), ..at }, m, 1.2, 1e5)).collect();
        let open = open_near(&w, at);
        let us = |n: usize, f: &dyn Fn() -> usize| {
            let mut t: Vec<f64> = (0..n).map(|_| { let t = std::time::Instant::now(); std::hint::black_box(f()); t.elapsed().as_secs_f64() * 1e6 }).collect();
            t.sort_by(f64::total_cmp);
            (t[n / 2], t[n * 99 / 100])
        };
        println!("rebuild, {} air cells: {:?} us (median, p99)", open.len(), us(200, &|| gas(&w, &cells, &open, AIR_ALPHA, at).len()));
        println!("open_near: {:?} us", us(200, &|| open_near(&w, at).len()));
        println!("readout, no cell found: {:?} us a frame", us(2000, &|| gas_here(&w, &cells, at)[0].len()));
    }

    /// Terra's air's dots are its mix: about 78 in 100 nitrogen, 21 oxygen, one argon; an airless body's are vacuum.
    #[test]
    fn the_air_dots_show_the_mix() {
        use engine::gas::{AR, N2, O2, VACUUM};
        let w = World::new(256, 32, 1);
        let mut n = [0usize; 8];
        for x in 0..40 {
            for y in 0..40 {
                for z in 0..10 {
                    n[air_dot(&w, Block { body: 0, face: 4, pos: IVec3::new(x, y, z) })] += 1;
                }
            }
        }
        let share = |s: usize| n[s] as f64 / 16000.0;
        eprintln!("n2 {} o2 {} ar {}", share(N2), share(O2), share(AR));
        assert!((share(N2) - 0.78).abs() < 0.02 && (share(O2) - 0.21).abs() < 0.02 && share(AR) > 0.003 && share(AR) < 0.02);
        let mut airless = w;
        airless.gases = vec![Some(engine::bodies::Gases { pa: 100.0, molar: 0.044, cp: 840.0, mix: [0.0, 0.0, 0.0, 1.0] })];
        assert_eq!(air_dot(&airless, Block { body: 0, face: 4, pos: IVec3::new(1, 2, 3) }), VACUUM, "under the Armstrong limit");
    }

    /// A body's aimed block is outlined by its twelve edges, each a metre long and turned with the body.
    #[test]
    fn a_body_block_is_outlined_by_twelve_edges() {
        let w = World::new(256, 32, 1);
        let mut rigid = engine::rigid::Bodies::default();
        let centre = w.bodies[0].centre + glam::DVec3::Y * (w.bodies[0].radius + 30.0);
        let id = rigid.spawn(IVec3::splat(2), vec![engine::blocks::BLOCKS.id("stone"); 8], centre, glam::DQuat::from_rotation_x(0.7), false);
        let b = rigid.get(id).unwrap();
        let v = body_ghost(&w, b, (b.pos, b.rot), IVec3::new(1, 0, 1), [255; 4]);
        assert_eq!(v.len(), 24);
        for e in v.chunks(2) {
            let d = glam::Vec3::from_array(e[0].pos).distance(glam::Vec3::from_array(e[1].pos));
            assert!((d - 1.0).abs() < 1e-3, "an edge {d} m long");
        }
        let mid = v.iter().map(|g| glam::Vec3::from_array(g.pos).as_dvec3()).sum::<glam::DVec3>() / 24.0 + w.bodies[0].centre;
        assert!((mid - b.to_world(glam::DVec3::new(1.5, 0.5, 1.5))).length() < 1e-3, "round the cell's middle");
    }

    /// Snow in eighths is outlined as a slab (bug 2026-11-25_20-15-39): the cell's box from its floor to `top`.
    #[test]
    fn a_slab_is_the_cell_cut_at_its_top() {
        let w = World::new(6144, 256, 1);
        let body = &w.bodies[0];
        let b = Block { body: 0, face: 2, pos: IVec3::new(3000, 3000, 1500) };
        let r = |v: &GhostVert| glam::Vec3::from_array(v.pos).length() as f64;
        let full = ghost(&w, &Shape::one(b), [255; 4]);
        let half = slab(&w, b, 0.375, [255; 4]);
        assert_eq!(half.len(), full.len());
        let (lo, hi) = (body.layer_r(1500.0), body.layer_r(1501.0));
        let top = half.iter().map(r).fold(0.0, f64::max);
        assert!((top - (lo + 0.375 * (hi - lo))).abs() < 0.01, "its top at {top}, the floor {lo}");
        assert!((half.iter().map(r).fold(f64::MAX, f64::min) - lo).abs() < 0.01, "its floor the cell's");
    }

    #[test]
    fn a_ghost_sits_where_the_mesh_draws_its_block() {
        // The shader places a vertex between the exact grid points of its lattice cell (`place`, ADR 0025 I2), so a
        // block mid-cell is drawn on the chord, up to 2 mm under the sphere (bug 2026-11-11_17-38-47).
        let w = World::new(6144, 256, 1);
        let body = &w.bodies[0];
        let n = body.lattice(0) as i32;
        let b = Block { body: 0, face: 2, pos: IVec3::new(5736 - 5736 % n + n / 2, 3464, 8 * n) };
        let lines = ghost(&w, &Shape::one(b), [255; 4]);
        let p = b.pos;
        let exact = |i: i32, j: i32, l: i32| body.dir(2, i as f64, j as f64) * body.layer_r(l as f64);
        let x0 = p.x - n / 2;
        let chord = exact(x0, p.y, p.z).lerp(exact(x0 + n, p.y, p.z), 0.5);
        let near = lines.iter().map(|v| (DVec3::from(v.pos.map(|c| c as f64)) - chord).length()).fold(f64::MAX, f64::min);
        assert!(near < 5e-4, "the corner at the lattice cell's middle is {:.2} mm off the drawn chord", near * 1e3);
        assert!((exact(p.x, p.y, p.z) - chord).length() > 1e-3, "the sphere is a millimetre off it here");
    }

    /// bugs/2026-12-11_23-16-50: the steel boiler's line ran off both sides of a 1440p screen.
    #[test]
    fn a_long_look_at_note_stays_on_the_screen() {
        let mut p = Paint::new(1280.0, 720.0);
        let note = "Shaft +3000 W, Steam 12 bar, Needs a safety valve: bursts at 20 bar, Water 60%, 20% of its power used, Heat 180 °C, Needs 26 boiler casing, Blocked 1, Flow 2100/1800 W, Loss 84 W, Smoking";
        looking_at(&mut p, "steel boiler", [0.5; 3], [0.4; 3], 0, [None; 2], None, note, 100.0);
        let (lo, hi) = p.out.iter().fold((f32::MAX, f32::MIN), |a, r| (a.0.min(r.xy[0]), a.1.max(r.xy[2])));
        assert!(lo >= -1.0 && hi <= 1.0, "the panel spans {lo} to {hi}");
    }

    /// The closed chat lifted over what stands `up` px over the foot of the view ends there, and is nowhere wider than it says.
    #[test]
    fn the_chat_ends_over_what_it_is_lifted_over() {
        let mut p = Paint::new(1280.0, 720.0);
        chat(&mut p, &[(1.0, "word ".repeat(40).as_str())], None, None, 0, &[], None, 0, (chat_over(185.0), 0.0));
        // (clip space, y up)
        let foot = p.out.iter().map(|r| (1.0 - r.xy[1]) * 360.0).fold(0.0, f32::max);
        let right = p.out.iter().map(|r| (r.xy[2] + 1.0) * 640.0).fold(0.0, f32::max);
        assert!((500.0..=535.1).contains(&foot) && right <= chat_right() + 0.1, "{foot} {right}");
    }

    /// The closed chat keeps under a list that stands over it, its newest lines shown as far as there is room; the opened one is whole.
    #[test]
    fn the_closed_chat_keeps_under_the_launch_list() {
        let lines: Vec<(f32, String)> = (0..12).map(|k| (1.0, format!("line {k}"))).collect();
        let lines: Vec<(f32, &str)> = lines.iter().map(|l| (l.0, l.1.as_str())).collect();
        let top = |typing: Option<&str>, foot: f32| {
            let mut p = Paint::new(1280.0, 720.0);
            chat(&mut p, &lines, typing, None, 0, &[], None, 0, (0.0, foot));
            p.out.iter().map(|r| (1.0 - r.xy[3]) * 360.0).fold(f32::MAX, f32::min)
        };
        assert!(top(None, 0.0) < 500.0);
        assert!((520.0..592.0).contains(&top(None, 520.0)), "{}", top(None, 520.0));
        assert_eq!(top(None, 700.0), f32::MAX, "no room: none of it");
        assert_eq!(top(Some(""), 520.0), top(Some(""), 0.0));
    }

    #[test]
    fn headings_take_no_number() {
        // no gap where a heading stands, and it goes on where the rows scrolled past left off
        assert_eq!(numbers(&[2, 0, HEAD, 3], 5, 0), [None, Some(1), None, Some(2), Some(3)], "the last row has no tone");
        assert_eq!(numbers(&[0, 2, ACTION], 3, 4), [Some(5), None, Some(6)]);
    }

    #[test]
    fn wrap_breaks_at_spaces_and_cuts_long_words() {
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
        assert_eq!(wrap("  /time    the time", 40), vec!["  /time    the time"], "a line that fits keeps its spaces");
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap("", 4), vec![""]);
        assert!(wrap(&"word ".repeat(40), 12).iter().all(|l| l.chars().count() <= 12));
    }

    #[test]
    fn text_is_a_glyph_per_character_and_the_font_covers_ascii() {
        let mut p = Paint::new(1920.0, 1080.0);
        p.text(10.0, 10.0, "Hi é!", [1.0; 4]);
        let glyphs: Vec<u32> = p.out.iter().map(|r| r.glyph).collect();
        assert_eq!(glyphs, vec![72, 72, 105, 105, 63, 63, 33, 33], "shadow then face; the space is skipped, é is '?'");
        let f = font_wgsl();
        assert_eq!(f.matches('u').count(), 2 * 96 + 1, "two words a character (ASCII and the degree sign), and the u of u32");
        let mut c = Paint::new(1920.0, 1080.0);
        chat(&mut c, &[(1.0, "hello"), (30.0, "old")], None, None, 0, &[], None, 0, (0.0, 0.0));
        assert_eq!(c.out.iter().filter(|r| r.glyph >= 32).count(), 10, "the old line has faded");
        // the completions of "/ti" stand over the bar, on screen
        let n = c.out.len();
        chat(&mut c, &[(30.0, "old")], Some("/ti"), Some(Marks { caret: 3, blink: true, sel: None }), 1, &["time".to_string(), "timewarp".to_string()], Some(1), 0, (0.0, 0.0));
        assert!(c.out.len() - n > 2 * 12, "the bar and both completions");
        assert!(c.out.iter().all(|r| r.xy.iter().all(|v| (-1.0..=1.0).contains(v))));
    }

    /// The open chat scrolls back through its older lines (bugs/2026-11-25_19-51-24): the rows drawn are the
    /// newest without a scroll, earlier ones with one, held to the oldest; closed, it does not scroll.
    #[test]
    fn the_open_chat_scrolls_back_and_says_which_line_a_row_is() {
        let text: Vec<String> = (0..50).map(|k| format!("line {k}")).collect();
        let lines: Vec<(f32, &str)> = text.iter().map(|t| (100.0, t.as_str())).collect();
        let mut p = Paint::new(1920.0, 1080.0);
        let shown = |r: &[([f32; 4], usize)]| r.iter().map(|r| r.1).collect::<Vec<_>>();
        let (rows, s) = chat(&mut p, &lines, Some(""), None, 0, &[], None, 0, (0.0, 0.0));
        assert_eq!((rows.len(), rows[0].1, s), (CHAT_LINES * 2, 49, 0), "the newest at the bottom, drawn first");
        let (rows, s) = chat(&mut p, &lines, Some(""), None, 0, &[], None, 7, (0.0, 0.0));
        assert_eq!((rows[0].1, s), (42, 7));
        let (rows, s) = chat(&mut p, &lines, Some(""), None, 0, &[], None, 999, (0.0, 0.0));
        assert_eq!((*shown(&rows).iter().min().unwrap(), s), (0, 50 - CHAT_LINES * 2), "held at the oldest");
        // each row's box is a line high, the newest lowest
        assert!(rows[0].0[1] > rows[1].0[1] && (rows[0].0[3] - LINE).abs() < 1e-6);
        let (rows, s) = chat(&mut p, &lines, None, None, 0, &[], None, 7, (0.0, 0.0));
        assert_eq!((rows.len(), s), (0, 0), "closed: no rows to click, no scroll");
    }

    /// ADR 0114 second round: a painting's empty texels are holes in the cube (leaves), not its tone.
    #[test]
    fn a_cutout_paintings_holes_stay_open_in_the_cube() {
        // texels drawn: a cube of 40 px at 16 texels a face is a texel 1 px high
        let count = |px: &engine::textures::Pixels| {
            let mut p = Paint::new(400.0, 400.0);
            cube(&mut |x, y, w, h, c, g| p.rect(x, y, w, h, c, g), 0.0, 0.0, 40.0, [0.3; 3], [0.3; 3], 0, 1.0, [Some(px), Some(px)]);
            texels(&p.out, 1.0, 400.0)
        };
        let full = [[40, 120, 30, 255]; 256];
        let mut holed = full;
        for k in 0..128 {
            holed[k] = [0; 4];
        }
        assert_eq!(count(&full), 3 * 256);
        assert_eq!(count(&holed), 3 * 128, "the empty half of each face is not drawn");
    }

    #[test]
    fn the_ring_lights_its_share_of_dots_clockwise_from_the_top() {
        let lit = |f: f32| {
            let mut p = Paint::new(200.0, 200.0);
            ring(&mut p, 100.0, 100.0, 20.0, f);
            assert_eq!(p.out.len(), 2 * RING_DOTS, "a dot and its edge each");
            p.out.iter().filter(|r| r.colour[3] > 0.9).map(|r| (r.xy[0], r.xy[1])).collect::<Vec<_>>()
        };
        assert!(lit(0.0).is_empty());
        assert_eq!(lit(0.5).len(), RING_DOTS / 2);
        assert_eq!(lit(1.0).len(), RING_DOTS);
        // the first lit is at the top, the second right of it and lower (clip space: y up)
        let q = lit(0.1);
        assert!(q[0].1 > q[1].1 && q[0].0 < q[1].0, "{q:?}");
    }

    /// The developer, 2026-12-25: a waypoint's tag covered the cockpit's text. Drawn after it, it still lies under it.
    #[test]
    fn a_waypoint_lies_under_the_hud_s_words_and_over_the_hands() {
        let mut under = Under::new(1920.0, 1080.0);
        let mut words = Paint::new(1920.0, 1080.0);
        words.text(900.0, 150.0, "M: pick a world", [1.0; 4]);
        let (n, mut rects) = (words.out.len(), words.out);
        marker(&mut under.marks, (960.0, 184.0), (960.0, 184.0), [0.0, 1.0, 0.0], 1, "Home", "54738 km");
        let marks = under.marks.out.len();
        under.hands.rect(0.0, 0.0, 9.0, 9.0, [0.5; 4], 0);
        under.world.rect(0.0, 0.0, 9.0, 9.0, [0.25; 4], 0);
        edge_glow(&mut under.glow, [1.0, 0.0, 0.0], 0.5);
        let glow = under.glow.out.len();
        under.lay(&mut rects);
        assert_eq!(rects.len(), 1 + glow + 1 + marks + n);
        assert_eq!(rects[0].colour, [0.25; 4], "the world's own first");
        assert_eq!(rects[1 + glow].colour, [0.5; 4], "the hands over the glow");
        assert_eq!(rects[rects.len() - n].glyph, glyph('M'), "the words last");
        // and no tag or name is drawn among the words again
        let play = include_str!("play.rs");
        for f in ["hud::marker(", "hud::nametag(", "hud::hole_tag(", "hud::edge_glow(", "self.doze_draw(", "crate::path::draw(self, ", "crate::signals::draw(self, "] {
            let calls: Vec<&str> = play.split(f).skip(1).collect();
            assert!(!calls.is_empty() && calls.iter().all(|c| c.starts_with("&mut under.")), "{f} over the HUD's words");
        }
    }

    /// Every shape and colour the settings name is drawn, in the middle, at every size; "off" draws nothing.
    #[test]
    fn a_crosshair_for_every_choice_of_the_settings() {
        use crate::settings::{Kind, DEFS, S};
        let names = |s: S| if let Kind::Choice(n) = DEFS[s as usize].kind { n } else { panic!() };
        assert_eq!(names(S::CrossColour).len(), CROSS_COLOURS.len());
        for (k, name) in names(S::Crosshair).iter().enumerate() {
            for size in [0.5, 1.0, 2.0] {
                let mut p = Paint::new(1280.0, 720.0);
                crosshair_as(&mut p, k as u32, CROSS_COLOURS[1], size);
                assert_eq!(p.out.is_empty(), *name == "off", "{name}");
                let far = p.out.iter().flat_map(|r| [r.xy[0].abs() * 640.0, r.xy[2].abs() * 640.0, r.xy[1].abs() * 360.0, r.xy[3].abs() * 360.0]).fold(0.0, f32::max);
                assert!(far <= 11.0 * size + 1.1, "{name} at {size}: {far}");
                // as far to one side as to the other
                let side = |i: usize| p.out.iter().map(|r| r.xy[i]).fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a });
                assert!((side(0) + side(2)).abs() < 1e-3 && (side(1) + side(3)).abs() < 1e-3, "{name} off the middle");
            }
        }
    }

    #[test]
    fn the_layer_has_a_crosshair_and_nine_slots() {
        let slots = [Some(Slot { count: Some(12), wear: None }), None, Some(Slot { count: None, wear: Some(0.5) })];
        // each slot's look is drawn by the caller (the inventory's own choice of picture, flat painting or cube),
        // in the square the inventory gives a slot: 6 px in from its edge
        let mut asked = vec![];
        let r = layer(1280.0, 720.0, &slots, 0, false, None, Some(("Grass", 1.0)), &mut |p, k, x, y, s| {
            asked.push((k, x, y, s));
            p.rect(x, y, s, s, [1.0, 0.0, 1.0, 1.0], 0);
        });
        assert!(r.len() >= 2 + 1 + 9 * 2 + 4, "{}", r.len());
        assert!(r.iter().all(|r| r.xy[0] < r.xy[2] && r.xy[1] < r.xy[3] && r.xy.iter().all(|v| (-1.0..=1.0).contains(v))));
        assert!(r.iter().any(|r| r.glyph == 2) && r.iter().any(|r| r.glyph == 3), "the count 12 as digits");
        assert_eq!(asked.iter().map(|a| a.0).collect::<Vec<_>>(), [0, 2], "the filled slots only");
        assert_eq!(asked[0].3, 40.0, "the inventory's square in a 52 px slot");
        assert!((asked[1].1 - asked[0].1 - 2.0 * 58.0).abs() < 1e-3, "two slots on");
        assert_eq!(r.iter().filter(|r| r.colour == [1.0, 0.0, 1.0, 1.0]).count(), 2, "what it drew is in the layer");
    }
}

#[test]
fn a_wrapped_fields_chars_keep_their_place_in_the_text() {
    let s = "the bucket is placed as a block";
    let lines = wrap(s, 12);
    let idx = wrapped_index(s, &lines);
    let chars: Vec<char> = s.chars().collect();
    for (l, ix) in lines.iter().zip(&idx) {
        assert_eq!(l.chars().collect::<Vec<_>>(), ix.iter().map(|i| chars[*i]).collect::<Vec<_>>());
    }
    // the spaces at the breaks are the only chars no line holds
    let held: Vec<usize> = idx.concat();
    assert!((0..chars.len()).filter(|i| !held.contains(i)).all(|i| chars[i] == ' '));
    assert_eq!(held.len() + lines.len() - 1, chars.len());
}

#[test]
fn the_bug_forms_caret_stands_before_its_char_on_the_wrapped_line() {
    let s = "the bucket is placed as a block instead of scooping water and potatoes are not placed on the ground at all when right clicked";
    let caret = s.find("when").unwrap();
    let mut p = Paint::new(1920.0, 1080.0);
    bug_form(&mut p, 0, s, Marks { caret, blink: true, sel: None });
    // the caret: the one white rect no wider than a font pixel
    let bars: Vec<&Rect> = p.out.iter().filter(|r| r.glyph == 0 && r.colour == [1.0; 4] && (r.xy[2] - r.xy[0]) * 960.0 <= PX + 0.01).collect();
    assert_eq!(bars.len(), 1);
    // on the second line, before "when": the text's left edge plus its column
    let lines = wrap(s, 60);
    let col = lines[1].find("when").unwrap();
    let (pw, ph) = (60.0 * ADV * PX + 40.0, 17.0 * LINE + 50.0);
    let (x, y) = ((1920.0 - pw) / 2.0 + 20.0, (1080.0 - ph) / 2.0 + 20.0 + LINE * 6.6 + LINE);
    let at = ((bars[0].xy[0] + 1.0) * 960.0, (1.0 - bars[0].xy[3]) * 540.0);
    assert!((at.0 - (x + col as f32 * ADV * PX - PX)).abs() < 0.01 && (at.1 - (y - PX)).abs() < 0.01, "{at:?}");
    // the blink off: no bar
    let mut q = Paint::new(1920.0, 1080.0);
    bug_form(&mut q, 0, s, Marks { caret, blink: false, sel: None });
    assert_eq!(q.out.len(), p.out.len() - 1);
}

/// The first hint of a world stood over the temperature and the look-at panel, all three unreadable.
#[test]
fn a_hint_in_the_world_stands_under_the_compass_and_the_look_at_panel() {
    for w in [1280.0, 1920.0] {
        let mut p = Paint::new(w, 720.0);
        let y = compass(&mut p, 0.0, &[], &[("Terra".into(), [1.0; 3]), ("14.1".into(), [1.0; 3])]) + 10.0;
        // a machine's four lines, the most it says
        looking_at(&mut p, "crusher", [0.5; 3], [0.4; 3], 0, [None; 2], None, "Needs something to work on, Shaft -150 W, Wire -180 W, Hold G: help, Hold J: journal", y);
        let foot = p.out.iter().map(|r| r.xy[1].min(r.xy[3])).fold(f32::MAX, f32::min);
        let mut t = Paint::new(w, 720.0);
        tip(&mut t, "Got flint? Break a tree for logs. 2 flint above 2 logs make a workbench.", 1.0, TipAt::World);
        let head = t.out.iter().map(|r| r.xy[1].max(r.xy[3])).fold(f32::MIN, f32::max);
        assert!(head < foot, "{w}: the hint's top at {head} over the panel's foot at {foot}");
    }
    // nor over the goal's card and the pinned recipes, on any screen wide enough for both
    for w in [1180.0, 1280.0, 1920.0] {
        let mut t = Paint::new(w, 720.0);
        tip(&mut t, "Got flint? Break a tree for logs. 2 flint above 2 logs make a workbench.", 1.0, TipAt::World);
        let right = (t.out.iter().map(|r| r.xy[2]).fold(f32::MIN, f32::max) + 1.0) / 2.0 * w;
        assert!(right <= w - crate::book::CARD.0 - 12.0, "{w}: the hint ends at {right}");
    }
    // (the review) nor over the sleep vote, which the first night's hint may meet
    for h in [600.0, 720.0, 960.0, 1080.0, 1440.0] {
        let mut t = Paint::new(1920.0, h);
        tip(&mut t, "Night: light a torch or fire.", 1.0, TipAt::World);
        let head = (1.0 - t.out.iter().map(|r| r.xy[1].max(r.xy[3])).fold(f32::MIN, f32::max)) / 2.0 * h;
        assert!(head > 0.2 * h + 74.0, "{h}: at {head}, over the vote");
    }
}

#[test]
fn a_menu_with_more_rows_than_fit_says_so() {
    let rows: Vec<String> = (0..4).map(|k| format!("row {k}")).collect();
    let boxes = menu_boxes(1280.0, 720.0, &rows, &[]);
    let said = |first: usize, all: usize| {
        let mut p = Paint::new(1280.0, 720.0);
        more_rows(&mut p, &boxes, first, all);
        p.out.iter().filter(|r| r.glyph != 0).map(|r| r.xy[1] < 0.0).collect::<Vec<_>>()
    };
    assert!(said(0, 4).is_empty(), "all shown: nothing");
    assert!(said(0, 9).iter().any(|low| *low) && said(0, 9).iter().all(|low| *low), "more below: said under the rows");
    assert!(said(5, 9).iter().any(|low| !*low) && said(5, 9).iter().all(|low| !*low), "more above: over them");
    assert!(said(2, 9).iter().any(|low| *low) && said(2, 9).iter().any(|low| !*low), "both");
}
