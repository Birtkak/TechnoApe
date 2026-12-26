//! Server: what the factories made while a player was away ([draft]), one card a while after they come back. A server
//! goes on without them; what is said is what was made less what machines used of it, so a line's plates are told and not the ore that went into them.
//! shortcut: kept in memory, so a server started again meanwhile says nothing.
use super::*;
use engine::notice::{Notice, Tone};

/// Away shorter than this is no time away, s.
const AWAY_S: u64 = 600;
/// The card waits so long after the player is in: their client is still loading the ground, s.
const SETTLE_S: u64 = 20;
/// The most letters of a card's second line (`docs/design/telling.md`).
const LINE: usize = 60;

#[derive(Default)]
pub(super) struct Away {
    /// By name: the tick they left, and what each item had come to (`Output::kept`).
    left: HashMap<String, (u64, BTreeMap<u16, i64>)>,
    /// Who is in again and not told yet: at which tick they are, and their client. Till then `left` keeps theirs, also if they leave once more.
    back: Vec<(u64, u32)>,
}

/// "3 h" of so many seconds: hours from an hour on, days from two days on.
fn long(s: u64) -> String {
    match s {
        0..3600 => format!("{} min", s / 60),
        3600..172_800 => format!("{} h", s / 3600),
        _ => format!("{} days", s / 86_400),
    }
}

/// Whether `item` is an emptied bucket or tank: a machine hands one back for each it drains, and pipes fill it again uncounted.
fn emptied(item: u16) -> bool {
    ITEMS.name(item).starts_with("empty ") || ITEMS.all().filter_map(|i| ITEMS.get(i)).any(|d| d.full.as_ref().is_some_and(|f| f.1 == item) || d.breathes.is_some_and(|b| b.0 == item))
}

/// The card for `secs` away in which each item came from `was` to `now`; None: too short, or nothing more of anything.
fn card(secs: u64, was: &BTreeMap<u16, i64>, now: &BTreeMap<u16, i64>) -> Option<Notice> {
    if secs < AWAY_S {
        return None;
    }
    let mut more: Vec<(i64, u16)> = now.iter().map(|(k, n)| (n - was.get(k).unwrap_or(&0), *k)).filter(|m| m.0 > 0 && ITEMS.known(m.1) && !emptied(m.1)).collect();
    more.sort_unstable_by_key(|m| (std::cmp::Reverse(m.0), m.1));
    let mut line = format!("In {}:", long(secs));
    let rest = |n: usize| if n == 0 { String::new() } else { format!(", {n} more kind{}", if n == 1 { "" } else { "s" }) };
    let mut told = 0;
    for (n, item) in &more {
        let next = format!("{line}{} {n} {}", if told == 0 { "" } else { "," }, ITEMS.name(*item));
        if next.chars().count() + rest(more.len() - told - 1).chars().count() > LINE {
            break;
        }
        (line, told) = (next, told + 1);
    }
    (told > 0).then(|| Notice::new(Tone::Good, "away", "Made while you were away", line + &rest(more.len() - told)))
}

impl Server {
    /// The player `name` leaves: from now on it is counted.
    pub(super) fn went_away(&mut self, name: &str) {
        let (tick, kept) = (self.tick, self.factory.kept());
        // (one who is not told yet of the time before is told of both together)
        self.away.left.entry(name.into()).or_insert((tick, kept));
    }

    /// Client i, whose name the server knows, is in again.
    pub(super) fn came_back(&mut self, i: usize) {
        self.away.back.push((self.tick + SETTLE_S * TICK_HZ as u64, self.clients[i].player.id));
    }

    /// The cards whose time has come.
    pub(super) fn tell_away(&mut self) {
        let now = self.tick;
        for (_, id) in self.away.back.extract_if(.., |b| b.0 <= now) {
            let Some(c) = self.clients.iter().find(|c| c.player.id == id) else { continue };
            let Some((at, was)) = self.away.left.remove(&c.player.name) else { continue };
            if let Some(n) = card(now.saturating_sub(at) / TICK_HZ as u64, &was, &self.factory.kept()) {
                c.tell(n);
            }
        }
    }
}

impl Server {
    /// The journals of all who play here put together (`pages`): of those in the game every tick, of those away when it is worked out anew.
    pub(super) fn share_pages(&mut self) {
        use engine::journal::{share, JOURNAL};
        if self.pages.is_empty() {
            self.pages = JOURNAL.fresh();
            self.absent.values().for_each(|p| share(&mut self.pages, &JOURNAL.load(&p.journal)));
        }
        self.clients.iter().for_each(|c| share(&mut self.pages, &c.journal));
    }

    /// Whether anybody of this world has done the journal's page named so.
    pub(super) fn page_done(&self, page: &str) -> bool {
        use engine::journal::{State, JOURNAL};
        JOURNAL.index(page).is_some_and(|k| self.pages.get(k) == Some(&State::Known))
    }
}

#[test]
fn the_card_tells_the_most_kept_and_fits() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let of = |v: &[(&str, i64)]| v.iter().map(|(n, k)| (id(n), *k)).collect::<BTreeMap<_, _>>();
    let was = of(&[("flint", 5), ("oak log", 9)]);
    let now = of(&[("flint", 5), ("oak log", 4), ("copper ingot", 30), ("stick", 200)]);
    let n = card(3 * 3600 + 5, &was, &now).unwrap();
    assert_eq!((n.title.as_str(), n.todo.as_str()), ("Made while you were away", "In 3 h: 200 stick, 30 copper ingot"));
    assert!(card(AWAY_S - 1, &was, &now).is_none(), "too short");
    assert!(card(9000, &was, &was).is_none(), "nothing more");
    assert!(card(9000, &was, &of(&[("bucket", 40)])).is_none(), "the same bucket, filled by a pipe and handed back");
    // of everything there is a great deal: it fits, and counts the rest
    let all: BTreeMap<u16, i64> = ITEMS.all().map(|i| (i, 1_234_567)).collect();
    let n = card(50 * 86_400, &BTreeMap::new(), &all).unwrap();
    assert!(n.todo.chars().count() <= LINE && n.todo.ends_with("more kinds") && n.todo.starts_with("In 50 days: 1234567 "), "{}", n.todo);
    assert_eq!((long(600), long(7200), long(172_800)), ("10 min".into(), "2 h".into(), "2 days".into()));
}
