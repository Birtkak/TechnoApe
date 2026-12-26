//! "What's new" on the title screen (data/news.toml): what each day's update brought, the newest first, the lines not seen before lit. How
//! many were seen is kept in the settings file (`S::NewsSeen`); 0: the page was never opened.
use crate::app::App;
use crate::hud;
use crate::settings::{ACTS, S};
use serde::Deserialize;

pub(crate) const HINT: &str = "What each update brought. The wheel or the arrow keys scroll. Esc goes back.";
/// The most letters of a line as the file has it.
const WIDTH: usize = 48;

#[derive(Deserialize)]
struct File {
    day: Vec<Day>,
}

#[derive(Deserialize)]
struct Day {
    date: String,
    lines: Vec<String>,
}

/// The days of data/news.toml, built in.
fn days() -> &'static [Day] {
    static L: std::sync::OnceLock<Vec<Day>> = std::sync::OnceLock::new();
    L.get_or_init(|| toml::from_str::<File>(include_str!("../../../data/news.toml")).unwrap_or_else(|e| panic!("data/news.toml: {e}")).day)
}

fn total() -> usize {
    days().iter().map(|d| d.lines.len()).sum()
}

/// How many lines came since `seen` were there; none for who never looked: all would be.
fn fresh(seen: usize, total: usize) -> usize {
    if seen == 0 { 0 } else { total.saturating_sub(seen) }
}

/// `line` with each `{act}` as its key by `key`.
fn keyed(line: &str, key: &dyn Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, (act, after))) = rest.split_once('{').and_then(|(b, r)| Some((b, r.split_once('}')?))) {
        out += before;
        out += &key(act);
        rest = after;
    }
    out + rest
}

/// The page's rows and their tones: a heading a day, its lines, the first `new` of them all lit, then the credits and Back, `cols` letters at the most.
pub(crate) fn rows(new: usize, cols: usize, key: &dyn Fn(&str) -> String) -> Vec<(String, u8)> {
    let mut k = 0;
    let mut out = Vec::new();
    for d in days() {
        out.push((d.date.clone(), 2));
        for l in &d.lines {
            out.push((crate::book::fit(&keyed(l, key), cols), if k < new { 5 } else { 3 }));
            k += 1;
        }
    }
    out.extend(["Credits", "Back"].map(|t| (t.to_string(), 0)));
    out
}

impl App {
    /// The title's row, with how many lines are new (one line high: more has no room on a UI 600 high).
    pub(crate) fn news_row(&self) -> String {
        match fresh(self.settings.get(S::NewsSeen) as usize, total()) {
            0 => "What's new".into(),
            n => format!("What's new ({n})"),
        }
    }

    /// Opens the page: what is new now stays lit while it is open, and is seen from now on.
    pub(crate) fn news_open(&mut self) {
        self.news_new = fresh(self.settings.get(S::NewsSeen) as usize, total());
        self.settings.set(S::NewsSeen, total() as f64);
        self.save_settings();
        self.set_menu(Some(crate::menu::Menu::News));
    }

    pub(crate) fn news_rows(&self) -> Vec<(String, u8)> {
        let key = |act: &str| {
            let bound = ACTS.iter().position(|a| a.key == act).and_then(|k| self.settings.binds[k].iter().flatten().next().map(|b| b.label()));
            bound.unwrap_or("(no key)".into())
        };
        rows(self.news_new, hud::menu_cols(self.ui_size().0), &key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_short_and_names_real_actions() {
        let default = |act: &str| {
            let a = ACTS.iter().find(|a| a.key == act).unwrap_or_else(|| panic!("no action '{act}'"));
            a.binds[0].unwrap().label()
        };
        for l in days().iter().flat_map(|d| &d.lines) {
            let shown = keyed(l, &default);
            assert!(!shown.contains(['{', '}']) && (4..=WIDTH).contains(&shown.chars().count()), "{shown}: {} letters", shown.chars().count());
        }
        let mut all: Vec<&String> = days().iter().flat_map(|d| &d.lines).collect();
        all.sort();
        assert!(all.windows(2).all(|w| w[0] != w[1]), "a line twice");
        assert!(total() > 0 && days().iter().all(|d| !d.lines.is_empty()));
    }

    #[test]
    fn the_new_lines_are_the_first_ones() {
        assert_eq!((fresh(0, 40), fresh(40, 40), fresh(37, 40), fresh(50, 40)), (0, 0, 3, 0));
        let r = rows(2, 60, &|_| "K".into());
        assert_eq!(r.iter().map(|r| r.1).take(5).collect::<Vec<_>>(), [2, 5, 5, 3, 3]);
        assert!(r[1].0.starts_with("K: "), "{:?}", r[1]);
        assert_eq!(r[r.len() - 2..].iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["Credits", "Back"]);
        assert_eq!(keyed("{a} and {b}: x {", &|a| a.to_uppercase()), "A and B: x {");
    }
}
