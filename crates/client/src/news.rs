//! "What's new" on the title screen (data/news.toml): what each day's update brought, the newest first, the lines not seen before lit. The
//! lines seen are kept in `news_seen.txt` beside the settings.
use crate::app::App;
use crate::hud;
use crate::menu::Menu;
use crate::settings::ACTS;
use serde::Deserialize;

pub(crate) const HINT: &str = "What each update brought. The wheel or the arrow keys scroll. Esc goes back.";
/// The most letters of a line as the file has it.
const WIDTH: usize = 48;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[derive(Deserialize)]
struct File {
    news: Vec<Line>,
}

#[derive(Deserialize)]
struct Line {
    /// "2026-12-26".
    day: String,
    text: String,
}

fn parse(s: &str) -> Result<Vec<Line>, String> {
    let mut v = toml::from_str::<File>(s).map_err(|e| e.to_string())?.news;
    if let Some(l) = v.iter().find(|l| date(&l.day).is_none()) {
        return Err(format!("'{}' is no day", l.day));
    }
    v.sort_by(|a, b| b.day.cmp(&a.day));
    Ok(v)
}

/// "2026-12-26" as "26 December".
fn date(day: &str) -> Option<String> {
    let (_, md) = day.split_once('-').filter(|_| day.len() == 10)?;
    let (m, d) = md.split_once('-')?;
    Some(format!("{} {}", d.parse::<u32>().ok().filter(|d| (1..=31).contains(d))?, MONTHS.get(m.parse::<usize>().ok()?.checked_sub(1)?)?))
}

/// The lines of data/news.toml, built in, the newest day first.
fn lines() -> &'static [Line] {
    static L: std::sync::OnceLock<Vec<Line>> = std::sync::OnceLock::new();
    L.get_or_init(|| parse(include_str!("../../../data/news.toml")).unwrap_or_else(|e| panic!("data/news.toml: {e}")))
}

/// What of the news was seen.
#[derive(Default)]
pub(crate) struct News {
    file: Option<String>,
    /// The lines seen, as the file has them; None: the page was never opened here.
    seen: Option<Vec<String>>,
    /// The ones that were new as the page was opened: lit until it is opened again.
    lit: Vec<&'static str>,
}

impl News {
    pub(crate) fn read(file: Option<String>) -> News {
        let seen = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.lines().map(String::from).collect());
        News { file, seen, lit: Vec::new() }
    }

    fn fresh<'a>(&self, all: &'a [Line]) -> Vec<&'a str> {
        all.iter().map(|l| l.text.as_str()).filter(|t| self.seen.as_ref().is_none_or(|s| s.iter().all(|x| x != t))).collect()
    }

    /// The title's row, with how many lines are new (one line high: more has no room on a UI 600 high); none counted for who has yet to
    /// make a first world (`newcomer`), to whom all of it is new.
    fn row(&self, all: &[Line], newcomer: bool) -> String {
        match self.fresh(all).len() {
            n if n > 0 && !(newcomer && self.seen.is_none()) => format!("What's new ({n})"),
            _ => "What's new".into(),
        }
    }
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

/// The page's rows and their tones: a heading a day, its lines, those of `lit` in green, then the credits and Back, `cols` letters at the most.
pub(crate) fn rows(lit: &[&str], cols: usize, key: &dyn Fn(&str) -> String) -> Vec<(String, u8)> {
    let mut out = Vec::new();
    let mut day = "";
    for l in lines() {
        if l.day != day {
            day = &l.day;
            out.push((date(day).unwrap_or_default(), 2));
        }
        out.push((crate::book::fit(&keyed(&l.text, key), cols), if lit.contains(&l.text.as_str()) { hud::ACTION } else { 3 }));
    }
    out.extend(["Credits", "Back"].map(|t| (t.to_string(), 0)));
    out
}

impl App {
    pub(crate) fn news_row(&self) -> String {
        self.news.row(lines(), self.worlds.is_empty() && self.reading.is_none())
    }

    /// Opens the page: what is new now stays lit while it is open, and is seen from now on.
    pub(crate) fn news_open(&mut self) {
        // (all of it green says nothing)
        self.news.lit = if self.news.seen.is_some() { self.news.fresh(lines()) } else { Vec::new() };
        let seen: Vec<String> = lines().iter().map(|l| l.text.clone()).collect();
        if let Some(Err(e)) = self.news.file.as_ref().map(|f| crate::menu::write_over(f, &(seen.join("\n") + "\n"))) {
            self.note(format!("what was seen of the news could not be saved: {e}"));
        }
        self.news.seen = Some(seen);
        self.set_menu(Some(Menu::News));
    }

    pub(crate) fn news_rows(&self) -> Vec<(String, u8)> {
        let key = |act: &str| {
            let bound = ACTS.iter().position(|a| a.key == act).and_then(|k| self.settings.binds[k].iter().flatten().next().map(|b| b.label()));
            bound.unwrap_or("(no key)".into())
        };
        rows(&self.news.lit, hud::menu_cols(self.ui_size().0), &key)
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
        for l in lines() {
            let shown = keyed(&l.text, &default);
            assert!(!shown.contains(['{', '}']) && (4..=WIDTH).contains(&shown.chars().count()), "{shown}: {} letters", shown.chars().count());
        }
        let mut all: Vec<&str> = lines().iter().map(|l| l.text.as_str()).collect();
        all.sort();
        assert!(!all.is_empty() && all.windows(2).all(|w| w[0] != w[1]), "a line twice");
    }

    #[test]
    fn the_days_stand_newest_first_wherever_a_line_was_added() {
        let line = |d: &str, t: &str| format!("{{ day = \"{d}\", text = \"{t}\" }},\n");
        let v = parse(&format!("news = [\n{}{}{}]", line("2026-12-09", "a"), line("2027-01-02", "b"), line("2026-12-09", "c"))).unwrap();
        assert_eq!(v.iter().map(|l| l.text.as_str()).collect::<String>(), "bac");
        assert_eq!(date(&v[0].day).unwrap(), "2 January");
        assert!(parse(&format!("news = [{}]", line("2026-13-09", "a"))).is_err() && parse(&format!("news = [{}]", line("today", "a"))).is_err());
        assert_eq!(keyed("{a} and {b}: x {", &|a| a.to_uppercase()), "A and B: x {");
    }

    #[test]
    fn a_line_is_new_until_the_page_was_open() {
        let all = parse("news = [{ day = \"2026-12-09\", text = \"a\" }, { day = \"2026-12-08\", text = \"b\" }]").unwrap();
        let mut n = News::default();
        assert_eq!((n.row(&all, true), n.row(&all, false)), ("What's new".into(), "What's new (2)".into()));
        // (a line added under an older day, and one taken away, count right)
        n.seen = Some(vec!["a".into(), "gone".into()]);
        assert_eq!((n.fresh(&all), n.row(&all, true)), (vec!["b"], "What's new (1)".into()));
        n.seen = Some(vec!["a".into(), "b".into()]);
        assert_eq!(n.row(&all, false), "What's new");
        let first = lines()[0].text.as_str();
        let r = rows(&[first], 60, &|_| "K".into());
        assert_eq!(r.iter().map(|r| r.1).take(3).collect::<Vec<_>>(), [2, hud::ACTION, 3]);
        assert_eq!(r[r.len() - 2..].iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["Credits", "Back"]);
    }
}
