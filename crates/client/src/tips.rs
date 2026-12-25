//! First-hour hints (the developer's queue, 2026-11-30): one line over the hotbar for a few seconds the first time
//! something happens to this player (data/hints.toml). What was shown is kept in the settings file as a mask over
//! `TRIGGERS` (`S::HintsSeen`), so a hint shows once per player and install; `S::Hints` turns them off.

use serde::Deserialize;

/// The triggers, in a fixed order: a hint's bit in `S::HintsSeen` is its place here, whatever the file's order.
/// (thirst was the second until 2026-11-30, when it went: a seen mask of before shifts by one, a hint shown again at most)
pub const TRIGGERS: [&str; 6] = ["flint", "cold", "heat", "night", "death", "inventory"];

/// How long a hint stays, seconds (the last half second fading).
pub const SHOW_S: f32 = 7.0;

#[derive(Deserialize)]
struct File {
    hint: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    trigger: String,
    text: String,
}

/// The hints' lines, by trigger (`TRIGGERS`' order); every trigger has one and no row names another.
pub fn parse(s: &str) -> Result<Vec<String>, String> {
    let f: File = toml::from_str(s).map_err(|e| e.to_string())?;
    let mut lines = vec![None; TRIGGERS.len()];
    for r in f.hint {
        let k = TRIGGERS.iter().position(|t| *t == r.trigger).ok_or(format!("hint trigger '{}' is none of {TRIGGERS:?}", r.trigger))?;
        if lines[k].replace(r.text).is_some() {
            return Err(format!("hint trigger '{}' has two rows", r.trigger));
        }
    }
    lines.into_iter().zip(TRIGGERS).map(|(l, t)| l.filter(|l| !l.trim().is_empty()).ok_or(format!("hint trigger '{t}' has no line"))).collect()
}

/// The hints of data/hints.toml, built in.
pub fn lines() -> &'static [String] {
    static L: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    L.get_or_init(|| parse(include_str!("../../../data/hints.toml")).unwrap_or_else(|e| panic!("data/hints.toml: {e}")))
}

/// The first trigger that holds now (`now[k]` for `TRIGGERS[k]`) and has not been shown (`seen`'s bit k clear).
pub fn first_new(seen: u32, now: [bool; 6]) -> Option<usize> {
    (0..TRIGGERS.len()).find(|&k| now[k] && seen & (1 << k) == 0)
}

/// What holds of `now` for one who is not on their own feet on Terra (`home` false: another world, a drone flown): cold, heat and night have
/// their answers there alone, no fire burns on Luna and a drone needs no bed.
pub fn at_home(now: [bool; 6], home: bool) -> [bool; 6] {
    std::array::from_fn(|k| now[k] && (home || !matches!(TRIGGERS[k], "cold" | "heat" | "night")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file has one line a trigger; a row with an unknown trigger, a second row or a missing one is refused.
    #[test]
    fn every_trigger_has_one_line_in_the_file() {
        assert_eq!(lines().len(), TRIGGERS.len());
        assert!(!TRIGGERS.contains(&"thirst"), "no thirst (the developer, 2026-11-30: one need, hunger)");
        assert!(lines().iter().all(|l| l.len() < 120), "one short line each");
        assert!(parse("[[hint]]\ntrigger = \"swim\"\ntext = \"x\"\n").unwrap_err().contains("swim"));
        let all: String = TRIGGERS.iter().map(|t| format!("[[hint]]\ntrigger = \"{t}\"\ntext = \"x\"\n")).collect();
        assert!(parse(&all).is_ok());
        assert!(parse(&(all.clone() + "[[hint]]\ntrigger = \"night\"\ntext = \"y\"\n")).unwrap_err().contains("two rows"));
        assert!(parse(&all.replace("trigger = \"death\"\ntext = \"x\"", "trigger = \"death\"\ntext = \"\"")).unwrap_err().contains("death"));
    }

    /// Each hint once: the first that holds and was not seen, in the triggers' order; a seen one never again.
    #[test]
    fn a_hint_shows_the_first_time_only() {
        let mut now = [false; 6];
        assert_eq!(first_new(0, now), None);
        now[3] = true;
        now[1] = true;
        assert_eq!(first_new(0, now), Some(1), "cold before night");
        assert_eq!(first_new(1 << 1, now), Some(3));
        assert_eq!(first_new((1 << 1) | (1 << 3), now), None, "both seen");
    }

    /// A night on Luna, through a drone or in a suit, says nothing of torches and beds, and the hint is still to come on Terra.
    #[test]
    fn the_hints_of_nature_are_terras() {
        let all = [true; 6];
        assert_eq!(at_home(all, true), all);
        let shown: Vec<_> = TRIGGERS.iter().zip(at_home(all, false)).filter(|t| t.1).map(|t| *t.0).collect();
        assert_eq!(shown, ["flint", "death", "inventory"]);
    }
}
