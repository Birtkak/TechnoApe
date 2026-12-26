//! The text fields' keys (bugs/2026-11-29_15-21-22): a caret that moves, a selection, undo and redo, the
//! clipboard and word jumps, for whichever field has the focus (the chat, the bug report's form, a slider's number
//! or a name, the recipe list's search). The text itself stays a `String` where it was; `Field` holds the rest.

/// A key on a text field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Left,
    Right,
    Home,
    End,
    Back,
    Delete,
    SelectAll,
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
}

/// The caret and selection of the focused field, in chars; `anchor` is where a selection started.
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub caret: usize,
    pub anchor: Option<usize>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// letters are being typed: they join the step to undo that the run's first one kept
    run: bool,
    /// which field this is (`sync`), and its text as last left
    of: usize,
    seen: String,
}

fn byte(t: &str, c: usize) -> usize {
    t.char_indices().nth(c).map_or(t.len(), |(b, _)| b)
}

/// The start of the word before char `c` (Ctrl+Left, Ctrl+Backspace).
fn word_left(t: &[char], mut c: usize) -> usize {
    while c > 0 && t[c - 1].is_whitespace() {
        c -= 1;
    }
    while c > 0 && !t[c - 1].is_whitespace() {
        c -= 1;
    }
    c
}

/// The end of the word after char `c` (Ctrl+Right, Ctrl+Delete).
fn word_right(t: &[char], mut c: usize) -> usize {
    while c < t.len() && !t[c].is_whitespace() {
        c += 1;
    }
    while c < t.len() && t[c].is_whitespace() {
        c += 1;
    }
    c
}

impl Field {
    /// A field with its caret at the end of `t`, as it is opened.
    pub fn at_end(t: &str) -> Field {
        Field { caret: t.chars().count(), ..Field::default() }
    }

    /// The selection, from..to in chars, when one is not empty.
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|a| *a != self.caret).map(|a| (a.min(self.caret), a.max(self.caret)))
    }

    /// The text was changed from outside (a completion, a recalled line, a cleared field): the caret to its end.
    fn fit(&mut self, t: &str) {
        let n = t.chars().count();
        self.caret = self.caret.min(n);
        self.anchor = self.anchor.map(|a| a.min(n));
    }

    fn keep(&mut self, t: &str) {
        if self.undo.last().is_none_or(|u| u.0 != t) {
            self.undo.push((t.to_string(), self.caret));
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// Takes out the selection, if any; true when there was one.
    fn cut_selection(&mut self, t: &mut String) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        t.replace_range(byte(t, a)..byte(t, b), "");
        (self.caret, self.anchor) = (a, None);
        true
    }

    /// Types `s` at the caret (over the selection), keeping to `max` chars; `ok` filters the chars a field takes.
    pub fn insert(&mut self, t: &mut String, s: &str, max: usize, ok: impl Fn(char) -> bool) {
        self.fit(t);
        // typed chars are one step to undo a word at a time (with the spaces after it); a paste or typing over a
        // selection is a step of its own
        let one = s.chars().count() == 1 && self.selection().is_none();
        let new_word = !s.starts_with(char::is_whitespace) && t[..byte(t, self.caret)].ends_with(char::is_whitespace);
        if !(one && self.run && !new_word) {
            self.keep(t);
        }
        self.run = one;
        self.cut_selection(t);
        let room = max.saturating_sub(t.chars().count());
        let add: String = s.chars().filter(|c| !c.is_control() && ok(*c)).take(room).collect();
        t.insert_str(byte(t, self.caret), &add);
        self.caret += add.chars().count();
        self.redo.clear();
    }

    /// A key that is not a typed char; `shift` extends the selection, `ctrl` jumps by words. What Copy and Cut
    /// take comes back, for the clipboard; Paste takes `paste`.
    pub fn key(&mut self, t: &mut String, k: Key, shift: bool, ctrl: bool, paste: Option<&str>, max: usize, ok: impl Fn(char) -> bool) -> Option<String> {
        self.fit(t);
        self.run = false;
        let chars: Vec<char> = t.chars().collect();
        let n = chars.len();
        let moved = |f: &mut Field, to: usize| {
            if shift {
                f.anchor.get_or_insert(f.caret);
            } else {
                f.anchor = None;
            }
            f.caret = to;
        };
        match k {
            Key::Left | Key::Right if !shift && self.selection().is_some() => {
                let (a, b) = self.selection().unwrap();
                (self.caret, self.anchor) = (if k == Key::Left { a } else { b }, None);
            }
            Key::Left => moved(self, if ctrl { word_left(&chars, self.caret) } else { self.caret.saturating_sub(1) }),
            Key::Right => moved(self, if ctrl { word_right(&chars, self.caret) } else { (self.caret + 1).min(n) }),
            Key::Home => moved(self, 0),
            Key::End => moved(self, n),
            Key::SelectAll => (self.anchor, self.caret) = (Some(0), n),
            Key::Back | Key::Delete => {
                let sel = self.selection();
                let (a, b) = sel.unwrap_or(match (k, ctrl) {
                    (Key::Back, false) => (self.caret.saturating_sub(1), self.caret),
                    (Key::Back, true) => (word_left(&chars, self.caret), self.caret),
                    (_, false) => (self.caret, (self.caret + 1).min(n)),
                    (_, true) => (self.caret, word_right(&chars, self.caret)),
                });
                if a < b {
                    self.keep(t);
                    t.replace_range(byte(t, a)..byte(t, b), "");
                    (self.caret, self.anchor) = (a, None);
                }
            }
            Key::Copy | Key::Cut => {
                let (a, b) = self.selection()?;
                let s: String = chars[a..b].iter().collect();
                if k == Key::Cut {
                    self.keep(t);
                    self.cut_selection(t);
                }
                return Some(s);
            }
            Key::Paste => {
                // a pasted line break is a space: every field is one paragraph
                let s = paste?.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
                self.keep(t);
                self.insert(t, &s, max, ok);
                // its own step to undo, not joined to the typing after it
                self.keep(t);
            }
            Key::Undo | Key::Redo => {
                let (from, to) = if k == Key::Undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
                // the newest kept step that differs from the text now
                while let Some((s, c)) = from.pop() {
                    if s != *t {
                        to.push((std::mem::replace(t, s), self.caret));
                        (self.caret, self.anchor) = (c, None);
                        break;
                    }
                }
            }
        }
        None
    }

    /// Follows the focused field `of` with text `t`: another field starts afresh with the caret at its end; a
    /// text changed from outside (a completion, a recalled line) puts the caret at its end.
    pub fn sync(&mut self, of: usize, t: &str) {
        if of != self.of {
            *self = Field { of, ..Field::at_end(t) };
        } else if t != self.seen {
            // a new text (the chat opened again, a line recalled): the old one's steps are no undo for it
            *self = Field { of, ..Field::at_end(t) };
        }
    }

    /// Notes the text as left after a key.
    pub fn left(&mut self, t: &str) {
        self.seen.clear();
        self.seen.push_str(t);
    }

    /// The text as a row's label shows it (a menu's name field): `_` at the caret, the selection in brackets.
    pub fn label(&self, t: &str) -> String {
        let (caret, sel) = self.place(t);
        let n = t.chars().count();
        let mut s = String::new();
        for (k, c) in t.chars().chain(['\0']).enumerate() {
            if sel.is_some_and(|(a, b)| a == k || b == k) {
                s.push(if sel.unwrap().0 == k { '[' } else { ']' });
            }
            if k == caret {
                s.push('_');
            }
            if k < n {
                s.push(c);
            }
        }
        s
    }

    /// What the field draws: the caret (when the blink shows it) and the selection.
    pub fn marks(&self, t: &str, blink: bool) -> crate::hud::Marks {
        let (caret, sel) = self.place(t);
        crate::hud::Marks { caret, blink, sel }
    }

    /// The caret and selection on `t` as drawn: a text no key has been on yet (a field just opened) has its caret
    /// at the end.
    pub(crate) fn place(&self, t: &str) -> (usize, Option<(usize, usize)>) {
        if t == self.seen {
            (self.caret, self.selection())
        } else {
            (t.chars().count(), None)
        }
    }
}

/// A key on the focused field as an act (`key:[ctrl+][shift+]<name>`), or none for a key it does not take;
/// `letter` is the key's own letter as the layout has it (Ctrl+A on any layout).
pub fn key_act(code: winit::keyboard::KeyCode, letter: Option<char>, ctrl: bool, shift: bool) -> Option<String> {
    use winit::keyboard::KeyCode as K;
    // a layout without Latin letters: the key where QWERTY has it
    let qwerty = match code {
        K::KeyA => Some('a'),
        K::KeyZ => Some('z'),
        K::KeyY => Some('y'),
        K::KeyC => Some('c'),
        K::KeyX => Some('x'),
        K::KeyV => Some('v'),
        _ => None,
    };
    let letter = letter.filter(char::is_ascii_alphabetic).or(qwerty);
    let name = match (code, letter.filter(|_| ctrl)) {
        (K::ArrowLeft, _) => "left",
        (K::ArrowRight, _) => "right",
        (K::Home, _) => "home",
        (K::End, _) => "end",
        (K::Backspace, _) => "back",
        (K::Delete, _) => "delete",
        (_, Some('a')) => "all",
        (_, Some('z')) if shift => "redo",
        (_, Some('z')) => "undo",
        (_, Some('y')) => "redo",
        (_, Some('c')) => "copy",
        (_, Some('x')) => "cut",
        (_, Some('v')) => "paste",
        _ => return None,
    };
    Some(format!("key:{}{}{name}", if ctrl { "ctrl+" } else { "" }, if shift { "shift+" } else { "" }))
}

/// An act's key (`key_act`'s, or `back`): the key, shift, ctrl.
pub fn parse_act(a: &str) -> Option<(Key, bool, bool)> {
    if a == "back" {
        return Some((Key::Back, false, false));
    }
    let r = a.strip_prefix("key:")?;
    let (ctrl, r) = r.strip_prefix("ctrl+").map_or((false, r), |r| (true, r));
    let (shift, r) = r.strip_prefix("shift+").map_or((false, r), |r| (true, r));
    let k = match r {
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "back" => Key::Back,
        "delete" => Key::Delete,
        "all" => Key::SelectAll,
        "undo" => Key::Undo,
        "redo" => Key::Redo,
        "copy" => Key::Copy,
        "cut" => Key::Cut,
        "paste" => Key::Paste,
        _ => return None,
    };
    Some((k, shift, ctrl))
}

/// The clipboard's text (Windows; elsewhere none).
pub fn clipboard() -> Option<String> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::*;
        const CF_UNICODETEXT: u32 = 13;
        OpenClipboard(None).ok()?;
        let out = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = windows::Win32::Foundation::HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let n = (0..GlobalSize(g) / 2).take_while(|k| *p.add(*k) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        out
    }
    #[cfg(not(windows))]
    None
}

/// Puts `s` on the clipboard (Windows).
pub fn set_clipboard(s: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::*;
        const CF_UNICODETEXT: u32 = 13;
        let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        // shortcut: opened with no window, which Windows' docs say may refuse the data (it takes it on Windows 11,
        // checked by Ctrl+C then the shell's Get-Clipboard); give it the window's handle if one ever refuses
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            let set = !p.is_null() && {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                SetClipboardData(CF_UNICODETEXT, Some(windows::Win32::Foundation::HANDLE(g.0))).is_ok()
            };
            // the clipboard owns it once set; else it is ours to free
            if !set {
                let _ = windows::Win32::Foundation::GlobalFree(Some(g));
            }
        }
        let _ = CloseClipboard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(f: &mut Field, t: &mut String, s: &str) {
        for c in s.chars() {
            f.insert(t, &c.to_string(), usize::MAX, |_| true);
        }
    }

    #[test]
    fn ctrl_a_then_typing_replaces_everything_and_ctrl_z_brings_it_back() {
        let (mut f, mut t) = (Field::default(), String::new());
        typed(&mut f, &mut t, "the hand vanished");
        f.key(&mut t, Key::SelectAll, false, true, None, usize::MAX, |_| true);
        assert_eq!(f.selection(), Some((0, 17)));
        typed(&mut f, &mut t, "x");
        assert_eq!(t, "x");
        f.key(&mut t, Key::Undo, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "the hand vanished");
        f.key(&mut t, Key::Redo, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "x");
        // Ctrl+A then Backspace empties it
        f.key(&mut t, Key::SelectAll, false, true, None, usize::MAX, |_| true);
        f.key(&mut t, Key::Back, false, false, None, usize::MAX, |_| true);
        assert_eq!((t.as_str(), f.caret), ("", 0));
    }

    #[test]
    fn undo_takes_back_a_word_at_a_time() {
        let (mut f, mut t) = (Field::default(), String::new());
        typed(&mut f, &mut t, "no swing on click");
        f.key(&mut t, Key::Undo, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "no swing on ");
        f.key(&mut t, Key::Undo, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "no swing ");
    }

    #[test]
    fn ctrl_arrows_jump_words_and_ctrl_backspace_takes_one() {
        let (mut f, mut t) = (Field::default(), String::new());
        typed(&mut f, &mut t, "fire looks leafy");
        f.key(&mut t, Key::Left, false, true, None, usize::MAX, |_| true);
        assert_eq!(f.caret, 11);
        f.key(&mut t, Key::Left, false, true, None, usize::MAX, |_| true);
        assert_eq!(f.caret, 5);
        f.key(&mut t, Key::Right, false, true, None, usize::MAX, |_| true);
        assert_eq!(f.caret, 11);
        typed(&mut f, &mut t, "too ");
        assert_eq!(t, "fire looks too leafy");
        f.key(&mut t, Key::End, false, false, None, usize::MAX, |_| true);
        f.key(&mut t, Key::Back, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "fire looks too ");
        // shift with ctrl selects the word before
        f.key(&mut t, Key::Left, true, true, None, usize::MAX, |_| true);
        assert_eq!(f.selection(), Some((11, 15)));
    }

    #[test]
    fn cut_copy_and_paste_go_through_the_selection() {
        let (mut f, mut t) = (Field::default(), String::new());
        typed(&mut f, &mut t, "a bucket é");
        f.key(&mut t, Key::Home, false, false, None, usize::MAX, |_| true);
        f.key(&mut t, Key::Right, true, true, None, usize::MAX, |_| true);
        assert_eq!(f.key(&mut t, Key::Copy, false, true, None, usize::MAX, |_| true).as_deref(), Some("a "));
        assert_eq!(f.key(&mut t, Key::Cut, false, true, None, usize::MAX, |_| true).as_deref(), Some("a "));
        assert_eq!(t, "bucket é");
        f.key(&mut t, Key::End, false, false, None, usize::MAX, |_| true);
        f.key(&mut t, Key::Paste, false, true, Some("of\r\nwater"), usize::MAX, |_| true);
        assert_eq!(t, "bucket éof water");
        f.key(&mut t, Key::Undo, false, true, None, usize::MAX, |_| true);
        assert_eq!(t, "bucket é", "a paste is one step to undo");
        // nothing selected: Copy gives nothing, the clipboard stays
        assert_eq!(f.key(&mut t, Key::Copy, false, true, None, usize::MAX, |_| true), None);
        // a field's limit and its chars hold for typing
        let (mut g, mut n) = (Field::default(), "1".to_string());
        g.sync(1, &n);
        g.insert(&mut n, "2a.5x9", 4, |c| c.is_ascii_digit() || c == '.');
        assert_eq!(n, "12.5");
    }

    #[test]
    fn another_field_or_a_changed_text_puts_the_caret_at_the_end() {
        let (mut f, mut t) = (Field::default(), "/help".to_string());
        f.sync(2, &t);
        assert_eq!(f.caret, 5);
        f.key(&mut t, Key::Home, false, false, None, usize::MAX, |_| true);
        f.left(&t);
        f.sync(2, &t);
        assert_eq!(f.caret, 0, "the same text: the caret stays");
        // the chat's completion changed it
        t = "/helpers ".into();
        f.sync(2, &t);
        assert_eq!(f.caret, 9);
        f.sync(1, "bug");
        assert_eq!((f.caret, f.selection()), (3, None));
        // the chat sent and opened again empty: Ctrl+Z does not bring the sent line back
        let mut c = String::new();
        f.sync(2, &c);
        f.insert(&mut c, "/time set 0", usize::MAX, |_| true);
        f.left(&c);
        c.clear();
        f.sync(2, &c);
        f.key(&mut c, Key::Undo, false, true, None, usize::MAX, |_| true);
        assert_eq!(c, "");
    }

    #[test]
    fn the_keys_read_the_layouts_letter() {
        use winit::keyboard::KeyCode as K;
        // AZERTY: the key marked A is where QWERTY's Q is
        assert_eq!(key_act(K::KeyQ, Some('a'), true, false).as_deref(), Some("key:ctrl+all"));
        assert_eq!(key_act(K::KeyA, Some('a'), false, false), None, "a letter without Ctrl types");
        assert_eq!(key_act(K::ArrowLeft, None, true, true).as_deref(), Some("key:ctrl+shift+left"));
        assert_eq!(parse_act("key:ctrl+shift+left"), Some((Key::Left, true, true)));
        assert_eq!(parse_act("back"), Some((Key::Back, false, false)));
        assert_eq!(key_act(K::KeyZ, Some('z'), true, true).as_deref(), Some("key:ctrl+shift+redo"));
    }
}
