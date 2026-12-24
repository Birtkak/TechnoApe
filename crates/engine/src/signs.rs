//! A sign's text (ADR 0419, family 4): four lines of sixteen characters, plain ASCII. The server keeps it under the
//! sign's cell as a holder's slots are kept (among the chests', told as a pile's): each slot is one stack of the
//! sign's own item whose payload is eight of the text's bytes, so a save and the wire hold it with no new format.
//! Such a stack is never an item to take: `is_text` tells it from a sign lying in a real chest (payload 0).
use crate::blocks::BLOCKS;
use crate::items::{Slot, Stack};

pub const LINES: usize = 4;
pub const WIDTH: usize = 16;
/// The slots a text takes: eight bytes a slot.
pub const SLOTS: usize = LINES * WIDTH / 8;

/// A sign's lines from what a player typed: split at `|`, printable ASCII only (no control characters), each cut at
/// `WIDTH`, lines past the fourth dropped, trailing spaces removed.
pub fn lines(text: &str) -> [String; LINES] {
    let mut out: [String; LINES] = Default::default();
    for (k, line) in text.split('|').take(LINES).enumerate() {
        out[k] = line.chars().filter(|c| (' '..='~').contains(c)).take(WIDTH).collect::<String>().trim_end().to_string();
    }
    out
}

/// The lines as slots of `item` (the sign's own): None where a slot's eight bytes are all empty.
pub fn slots(item: u16, lines: &[String; LINES]) -> Vec<Slot> {
    let mut bytes = [0u8; LINES * WIDTH];
    for (k, l) in lines.iter().enumerate() {
        let b = l.as_bytes();
        bytes[k * WIDTH..k * WIDTH + b.len().min(WIDTH)].copy_from_slice(&b[..b.len().min(WIDTH)]);
    }
    bytes.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).map(|payload| (payload != 0).then_some(Stack { item, n: 1, payload })).collect()
}

/// The lines the slots hold, as `lines` would give them again (what a client is sent is not trusted to be clean).
pub fn read(slots: &[Slot]) -> [String; LINES] {
    let bytes: Vec<u8> = (0..SLOTS).flat_map(|k| slots.get(k).copied().flatten().map_or(0, |s| s.payload).to_le_bytes()).collect();
    let text: Vec<String> = bytes.chunks(WIDTH).map(|l| l.iter().take_while(|b| **b != 0).map(|b| *b as char).collect()).collect();
    lines(&text.join("|"))
}

/// Whether a stack is a piece of a sign's text (or a dial's rule, `dials::Rule`, or a switch's settings, `signal`, kept the same way), not a thing:
/// a sign's item with a payload.
pub fn is_text(s: &Stack) -> bool {
    s.payload != 0 && (crate::signal::is_mark(s) || BLOCKS.get(s.item).is_some_and(|d| d.sign.is_some() || d.dial.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_cleaned_and_comes_back_from_its_slots() {
        let l = lines("Hello, world!|  a line that is far too long  |tab\there \u{7f}\u{e9}\u{1f600}|4|5");
        assert_eq!(l, ["Hello, world!".to_string(), "  a line that is".into(), "tabhere".into(), "4".into()]);
        let sign = BLOCKS.id("wooden sign");
        let s = slots(sign, &l);
        assert_eq!((s.len(), read(&s)), (SLOTS, l.clone()));
        assert!(s.iter().flatten().all(|st| is_text(st) && st.n == 1 && st.item == sign));
        // nothing written: no slot at all; a sign lying in a chest is a thing, not text
        assert!(slots(sign, &lines("")).iter().all(Option::is_none) && slots(sign, &lines(" | ")).iter().all(Option::is_none));
        assert!(!is_text(&Stack::new(sign, 1)) && !is_text(&Stack { item: BLOCKS.id("planks"), n: 1, payload: 7 }));
        // what a client is sent is cleaned again: bytes that are no text are dropped
        let dirty = vec![Some(Stack { item: sign, n: 1, payload: u64::from_le_bytes(*b"ok\x07\xff!\0zz") })];
        assert_eq!(read(&dirty)[0], "ok!");
    }
}
