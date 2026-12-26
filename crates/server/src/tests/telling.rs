//! The rule of docs/design/telling.md held to the server's own code: short cards, and a chat that is for players and commands.
use engine::notice::{TITLE, TODO};

fn sources() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "rs"));
    files.map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&p).unwrap())).collect()
}

/// The strings written out in `s`, up to where its call ends (`));`); None for one made by `format!`.
fn written(s: &str) -> Vec<Option<String>> {
    let call = &s[..s.find("));").unwrap_or(s.len())];
    let parts: Vec<&str> = call.split('"').collect();
    // (what stands between two strings is a comma and no more, or one of the three is no plain string)
    if parts.iter().step_by(2).skip(1).any(|gap| !["", ", "].contains(gap)) || parts[0].matches(',').count() != 1 {
        return Vec::new();
    }
    parts.chunks(2).filter(|c| c.len() == 2).map(|c| Some(c[1].to_string())).collect()
}

/// A card is read at a glance: a title of at most 32 letters and one line of at most 60 on what to do.
#[test]
fn a_card_is_short() {
    let mut long = Vec::new();
    for (file, text) in sources() {
        for at in text.split("Notice::new(Tone::").skip(1) {
            // (about, title, what to do; one of the three made by `format!` is not held to it)
            if let [Some(_), Some(title), rest @ ..] = &written(at)[..] {
                if title.chars().count() > TITLE || matches!(rest, [Some(todo)] if todo.chars().count() > TODO) {
                    long.push(format!("{file}: {title} / {rest:?}"));
                }
            }
        }
    }
    assert!(long.is_empty(), "too long for a card: {long:#?}");
}

/// Nothing but answers to commands, who comes and goes, deaths, sleep and strikes set off by hand is written to the chat.
#[test]
fn the_chat_is_for_players_and_commands() {
    let may = ["acidrain.rs", "boilers.rs", "commands.rs", "lazy.rs", "lib.rs", "lightning.rs", "piles.rs", "roles.rs", "skyfall.rs", "tick.rs"];
    let talks: Vec<String> = sources().into_iter().filter(|(f, t)| !may.contains(&f.as_str()) && (t.contains("ToClient::Chat(") || t.contains("self.say("))).map(|s| s.0).collect();
    assert!(talks.is_empty(), "{talks:?} write to the chat: send a card (docs/design/telling.md)");
}
