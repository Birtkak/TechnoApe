//! Writing on a sign: its page opens as it is put down or used, and "Write it" sends the lines as `/sign` would (`engine::signs`, ADR 0419).
use crate::app::App;
use crate::menu::Menu;
use engine::blocks::BLOCKS;
use engine::net::ToServer;
use engine::signs::LINES;
use engine::world::Block;

/// The page's hint.
pub(crate) const HINT: &str = "Enter goes to the next line, after the last one the sign is written. A line holds sixteen letters.";
/// The row under the lines; Back is after it.
pub(crate) const WRITE: usize = LINES;
/// How many frames a sign just put down is waited for: the look falls on it once it stands.
const WAIT: u8 = 5;

/// The sign written on, and one just put down.
#[derive(Default)]
pub(crate) struct Signs {
    pub(crate) page: Option<(Block, [String; LINES])>,
    put: Option<(Block, u8)>,
    /// How many written signs the server has still to answer for.
    asked: u8,
}

/// Whether a sign's line takes `c`: `|` parts the lines in the command.
pub(crate) fn takes(c: char) -> bool {
    (' '..='~').contains(&c) && c != '|'
}

/// The command that writes `lines`, all empty: that wipes the sign.
fn command(lines: &[String; LINES]) -> String {
    format!("/sign {}", lines.join("|"))
}

/// The page's rows; the line typed into as `typed` has it.
pub(crate) fn rows(lines: &[String; LINES], typed: Option<(usize, String)>) -> Vec<String> {
    let line = |k: usize| typed.as_ref().filter(|t| t.0 == k).map_or(lines[k].clone(), |t| t.1.clone());
    (0..LINES).map(|k| format!("Line {}: {}", k + 1, line(k))).chain(["Write it".to_string(), "Back".into()]).collect()
}

pub(crate) fn is_sign(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.sign.is_some())
}

impl App {
    /// The page of the sign at `b` opens with what stands on it, its first line typed into.
    pub(crate) fn sign_open(&mut self, b: Block) {
        self.signs.page = Some((b, engine::signs::read(self.piles.get(&b).map_or(&[], |s| s))));
        self.set_menu(Some(Menu::Sign));
        self.sign_line(0);
    }

    pub(crate) fn sign_line(&mut self, k: usize) {
        if let Some((_, l)) = self.signs.page.as_ref().filter(|_| k < LINES) {
            self.edit = Some((k, l[k].clone()));
        }
    }

    /// A line typed is kept, and the next one `down` or up is typed into; after the last the sign is written (`write`).
    pub(crate) fn sign_next(&mut self, down: bool, write: bool) {
        let Some(k) = self.edit.as_ref().map(|e| e.0) else { return };
        self.submit();
        match (down, k + 1 < LINES) {
            (true, true) => self.sign_line(k + 1),
            (true, false) if write => self.menu_press(WRITE, false),
            (true, false) => self.sign_line(k),
            (false, _) => self.sign_line(k.saturating_sub(1)),
        }
    }

    /// Row `k` of the page pressed.
    pub(crate) fn sign_press(&mut self, k: usize) {
        if k < LINES {
            return self.sign_line(k);
        }
        if let Some((_, l)) = self.signs.page.as_ref().filter(|_| k == WRITE) {
            self.link.send(ToServer::Chat(command(l)));
            self.signs.asked = self.signs.asked.saturating_add(1);
        }
        self.set_menu(None);
    }

    /// Whether the chat's `line` is the server's word that a page's sign is written, which the sign itself shows.
    pub(crate) fn sign_answer(&mut self, line: &str) -> bool {
        let ours = self.signs.asked > 0 && matches!(line, "written" | "the sign is wiped");
        if ours {
            self.signs.asked -= 1;
        }
        ours
    }

    /// A block put down by hand at `b`: a sign is written on next.
    pub(crate) fn sign_put(&mut self, b: Block, m: u16) {
        if is_sign(m) {
            self.signs.put = Some((b, WAIT));
        }
    }

    /// Each frame: the page of a sign just put down opens, and one whose sign is gone closes.
    pub(crate) fn sign_frame(&mut self) {
        if self.menu == Some(Menu::Sign) && self.signs.page.as_ref().is_none_or(|p| !is_sign(self.world.block(p.0))) {
            self.set_menu(None);
        }
        let Some((b, left)) = self.signs.put.take() else { return };
        if self.menu.is_some() || self.texting() || self.dead.is_some() {
            return;
        }
        if self.aim.is_some_and(|a| a.0 == b) && is_sign(self.world.block(b)) {
            self.sign_open(b);
        } else if left > 0 {
            self.signs.put = Some((b, left - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::signs::WIDTH;

    /// What is typed on the page is what the server's command reads, a line with a space before it and an empty one too.
    #[test]
    fn the_lines_typed_are_the_lines_written() {
        let page = ["Iron ore".to_string(), String::new(), " <- this way".into(), "x".repeat(WIDTH)];
        let sent = command(&page);
        assert_eq!(engine::signs::lines(sent.strip_prefix("/sign ").unwrap()), page);
        assert!(engine::signs::lines(command(&Default::default()).strip_prefix("/sign ").unwrap()).iter().all(String::is_empty));
        // (a bar would part a line in two, and the sign has plain letters only)
        assert!(takes('a') && takes(' ') && takes('?') && !takes('|') && !takes('\n') && !takes('é'));
    }

    #[test]
    fn the_page_has_a_row_a_line_and_the_one_typed_into_as_typed() {
        let page = ["Iron".to_string(), "ore".into(), String::new(), String::new()];
        assert_eq!(rows(&page, None), ["Line 1: Iron", "Line 2: ore", "Line 3: ", "Line 4: ", "Write it", "Back"]);
        assert_eq!(rows(&page, Some((1, "or_".into())))[1], "Line 2: or_");
        assert_eq!(rows(&page, None)[WRITE], "Write it");
        assert!(is_sign(BLOCKS.id("wall sign 2")) && !is_sign(BLOCKS.id("planks")));
        assert!(HINT.contains("sixteen") && WIDTH == 16);
    }
}
