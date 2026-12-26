//! A notice: how the game tells a player that something happened, or why a press did nothing (docs/design/telling.md). The client shows it
//! as a card with what is the matter over what to do about it (crates/client/src/notices.rs). The chat is left to what players type,
//! answers to commands, and who comes and goes.
use serde::{Deserialize, Serialize};

/// The letters a title and what to do may have: a card is read at a glance (a test holds the cards written out in the server to it; one made of
/// names and lists may run on, to four lines).
pub const TITLE: usize = 32;
pub const TODO: usize = 60;

/// `s` seconds still to wait, in few letters: "40 s", "12 min", "2 h 5 min"; never less than it is.
pub fn wait(s: f64) -> String {
    let s = s.max(1.0).ceil();
    match s {
        _ if s <= 90.0 => format!("{s:.0} s"),
        _ if s <= 5400.0 => format!("{:.0} min", (s / 60.0).ceil()),
        _ => {
            let min = (s / 60.0).ceil() as u64;
            format!("{} h{}", min / 60, if min % 60 > 0 { format!(" {} min", min % 60) } else { String::new() })
        }
    }
}

/// How bad it is: the card's colour, and how long it stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tone {
    /// News that asks nothing.
    Info,
    /// It worked.
    Good,
    /// Something the player asked for did not happen, or needs a look.
    Care,
    /// Something is lost or about to hurt.
    Bad,
}

impl Tone {
    /// How long a card stays, s.
    pub fn stays(self) -> f32 {
        match self {
            Tone::Info | Tone::Good => 7.0,
            Tone::Care => 10.0,
            Tone::Bad => 14.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub tone: Tone,
    /// What it is about ("ship", "alarm:mars-power"): a new notice about the same replaces the card of the one before.
    pub about: String,
    /// What is the matter.
    pub title: String,
    /// What to do about it; empty: nothing.
    pub todo: String,
}

impl Notice {
    pub fn new(tone: Tone, about: impl Into<String>, title: impl Into<String>, todo: impl Into<String>) -> Notice {
        Notice { tone, about: about.into(), title: title.into(), todo: todo.into() }
    }

    /// The card about `about` taken off: what it said no longer holds, and what holds now one sees.
    pub fn over(about: impl Into<String>) -> Notice {
        Notice::new(Tone::Info, about, "", "")
    }

    pub fn is_over(&self) -> bool {
        self.title.is_empty() && self.todo.is_empty()
    }

    /// How long its card stays, s: longer to read more.
    pub fn stays(&self) -> f32 {
        self.tone.stays() + self.todo.chars().count().saturating_sub(TODO) as f32 / 12.0
    }

    /// The whole of it on one line, for the opened chat, the log and a report.
    pub fn line(&self) -> String {
        if self.todo.is_empty() { self.title.clone() } else { format!("{}. {}", self.title, self.todo) }
    }
}

/// `s` with its first letter large and no full stop at its end.
fn clean(s: &str) -> String {
    let s = s.trim().trim_end_matches(['.', ',', ';', ':']);
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

impl Notice {
    /// A card of a line made elsewhere: its first sentence, or if that is long for a title what stands before a colon, over the rest of it.
    pub fn told(tone: Tone, about: impl Into<String>, line: &str) -> Notice {
        let cut = line.find(". ").filter(|k| line[..*k].chars().count() <= TITLE);
        let cut = cut.or_else(|| [". ", ": ", "; "].iter().filter_map(|s| line.find(s)).min());
        let (title, todo) = cut.map_or((line, ""), |k| (&line[..k], &line[k + 2..]));
        Notice::new(tone, about, clean(title), clean(todo))
    }
}

/// Things told in a row: "a, b and c".
pub fn and(list: &[String]) -> String {
    match list {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_cut_into_what_is_the_matter_and_what_to_do() {
        let told = |s| { let n = Notice::told(Tone::Care, "x", s); (n.title, n.todo) };
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(told("the line is full of oil"), two("The line is full of oil", ""));
        assert_eq!(told("Too low to fly by hand: the computer flies."), two("Too low to fly by hand", "The computer flies"));
        assert_eq!(told("Docked. No fuel here, it has 3.5 %. Bring some."), two("Docked", "No fuel here, it has 3.5 %. Bring some"));
        assert_eq!(told("Luna: No map yet. Launch a luna probe first."), two("Luna: No map yet", "Launch a luna probe first"));
        assert_eq!(told("No air: life support needs an oxygen tank. Wear a suit."), two("No air", "Life support needs an oxygen tank. Wear a suit"));
        assert_eq!(told(""), two("", ""));
    }

    #[test]
    fn a_wait_is_never_told_too_short() {
        let said: Vec<String> = [0.2, 39.5, 90.0, 91.0, 5400.0, 5401.0, 7200.0, 8900.0].map(wait).into();
        assert_eq!(said, ["1 s", "40 s", "90 s", "2 min", "90 min", "1 h 31 min", "2 h", "2 h 29 min"]);
    }
}
