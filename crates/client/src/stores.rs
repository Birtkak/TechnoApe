//! What the chests of this world hold, in the inventory's item list, and where an item lies: its chests marked in the world (`engine::stores`).
use crate::app::App;
use crate::menu::Menu;
use crate::nav::{self, Waypoint};
use engine::items::ITEMS;
use engine::net::ToServer;
use engine::notice::{Notice, Tone};
use engine::stores::{Found, Told};
use engine::world::Block;
use std::time::{Duration, Instant};

/// The list is asked for anew this often while it is open.
const AGAIN: Duration = Duration::from_secs(1);
/// A chest asked for and not told of is asked for again (the server hears one such ask in 0.2 s), and let go.
const RETRY: Duration = Duration::from_millis(300);
const GIVE_UP: Duration = Duration::from_secs(3);
/// How long the marks stand, and how many at most: the nearest.
const MARKED: Duration = Duration::from_secs(120);
const MARKS: usize = 5;
/// How long the item's tooltip says that no chest has it.
const SAID: Duration = Duration::from_secs(6);
/// `nav::COLOURS`' orange, as the factory's mark.
const ORANGE: usize = 7;

#[derive(Default)]
pub(crate) struct State {
    /// The item list shows what the chests hold, not every recipe.
    pub on: bool,
    asked: Option<Instant>,
    /// The body the server last told of and its items, the most first.
    pub told: Option<(u16, Vec<(u16, u32)>)>,
    /// The item looked for, since when, and when it was last asked.
    want: Option<(u16, Instant, Instant)>,
    /// What the last search that found nothing here says at its item, and since when.
    said: Option<(u16, String, Instant)>,
    /// The chests marked in the world, and since when.
    pub marks: Vec<(Block, Waypoint)>,
    since: Option<Instant>,
}

impl State {
    /// The stored items whose name holds `query`, the most first.
    pub fn list(&self, query: &str) -> Vec<u16> {
        let q = query.to_lowercase();
        self.told.iter().flat_map(|t| &t.1).map(|i| i.0).filter(|i| ITEMS.name(*i).to_lowercase().contains(&q)).collect()
    }

    pub fn n(&self, item: u16) -> u32 {
        self.told.iter().flat_map(|t| &t.1).find(|i| i.0 == item).map_or(0, |i| i.1)
    }

    /// The line at `item`'s tooltip after a search that found none.
    pub fn said(&self, item: u16) -> Option<&str> {
        self.said.as_ref().filter(|s| s.0 == item && s.2.elapsed() < SAID).map(|s| s.1.as_str())
    }

    /// The marks whose time is up, and that of the chest now open, taken away.
    fn clear(&mut self, open: Option<Block>, now: Instant) {
        if self.since.is_some_and(|t| now.duration_since(t) > MARKED) {
            self.marks.clear();
        }
        self.marks.retain(|m| Some(m.0) != open);
        if self.marks.is_empty() {
            self.since = None;
        }
    }
}

/// A count in a square's corner: 999, 1k, 12k, 3M.
pub(crate) fn short(n: u32) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=999_999 => format!("{}k", n / 1000),
        _ => format!("{}M", n / 1_000_000),
    }
}

/// The card once chests are marked: the nearest is `far` m away.
fn card(f: &Found, far: f64) -> Notice {
    let many = if f.chests == 1 { "1 chest".to_string() } else { format!("{} chests", f.chests) };
    let near = nav::far_text(far);
    let title: String = ITEMS.name(f.item).chars().take(engine::notice::TITLE).collect();
    Notice::new(Tone::Info, "stores", title, format!("{} in {many}, {} {near} away", f.n, if f.chests == 1 { "marked:" } else { "marked: the nearest" }))
}

/// What is said of an item no chest of this world holds; `name` names a body.
fn none(f: &Found, name: impl Fn(u16) -> String) -> String {
    let mut away: Vec<(u32, String)> = f.away.iter().map(|(b, n)| (*n, format!("{n} on {}", name(*b)))).collect();
    away.sort_by_key(|a| std::cmp::Reverse(a.0));
    let v: Vec<String> = away.into_iter().map(|a| a.1).take(2).chain((f.aboard > 0).then(|| format!("{} in ships in flight", f.aboard))).collect();
    if v.is_empty() { "In no chest".into() } else { format!("In no chest here, but {}", v.join(", ")) }
}

impl App {
    /// The item list turned from recipes to what the chests hold, or back.
    pub(crate) fn stores_turn(&mut self) {
        self.stores.on = !self.stores.on;
        self.stores.asked = None;
        self.inv_scroll = 0;
        self.audio.play("ui.tick", None, 1.0, 1.0, false);
    }

    /// Whether the item list shows what the chests hold now.
    pub(crate) fn stores_on(&self) -> bool {
        self.stores.on && self.crafting()
    }

    /// The chests that hold `item` asked for: `stores_told` marks them.
    pub(crate) fn find_item(&mut self, item: u16) {
        let now = Instant::now();
        self.stores.want = Some((item, now, now));
        self.stores.said = None;
        self.link.send(ToServer::Stores(Some(item)));
    }

    /// Each frame: the list asked for while it is in view, a search not heard asked again, old marks gone.
    pub(crate) fn stores_frame(&mut self) {
        let now = Instant::now();
        let open = self.chest.as_ref().map(|c| c.0);
        self.stores.clear(open, now);
        if let Some((item, since, last)) = self.stores.want {
            if now.duration_since(since) > GIVE_UP {
                self.stores.want = None;
                self.stores.said = Some((item, "The server did not answer".into(), now));
            } else if now.duration_since(last) > RETRY {
                self.stores.want = Some((item, since, now));
                self.link.send(ToServer::Stores(Some(item)));
            }
        } else if self.menu == Some(Menu::Inventory) && self.stores_on() && self.stores.asked.is_none_or(|t| now.duration_since(t) > AGAIN) {
            self.stores.asked = Some(now);
            // (another world's list is not shown for this one's)
            let here = self.world.near(self.me.pos) as u16;
            self.stores.told.take_if(|t| t.0 != here);
            self.link.send(ToServer::Stores(None));
        }
    }

    pub(crate) fn stores_told(&mut self, t: Told) {
        let f = match t {
            Told::All { body, items } => {
                self.stores.told = Some((body, items));
                return;
            }
            Told::Found(f) => f,
        };
        if self.stores.want.take_if(|w| w.0 == f.item).is_none() {
            return;
        }
        if f.spots.is_empty() {
            let s = none(&f, |b| self.world.bodies[b as usize].name.to_string());
            self.stores.said = Some((f.item, s, Instant::now()));
            return;
        }
        let mark = |&(b, n): &(Block, u32)| {
            let rel = self.world.block_centre(b) - self.world.bodies[b.body as usize].centre;
            (b, Waypoint { view: nav::View::Always, ..Waypoint::new(format!("{n} {}", ITEMS.name(f.item)), b.body as usize, rel, ORANGE) })
        };
        self.stores.marks = f.spots.iter().take(MARKS).map(mark).collect();
        self.stores.since = Some(Instant::now());
        let far = self.waypoint_far(&self.stores.marks[0].1).unwrap_or(0.0);
        self.notices.put(card(&f, far), Instant::now());
        // out of the window, to see where to go
        if self.menu == Some(Menu::Inventory) {
            self.act("inventory");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    #[test]
    fn the_stored_list_is_the_servers_by_the_search() {
        let s = State { told: Some((0, vec![(item("stick"), 1500), (item("flint"), 3)])), ..Default::default() };
        assert_eq!(s.list(""), [item("stick"), item("flint")]);
        assert_eq!(s.list("FLI"), [item("flint")]);
        assert_eq!((s.n(item("stick")), s.n(item("workbench"))), (1500, 0));
        assert_eq!([0, 999, 1000, 12_900, 3_000_000].map(short), ["0", "999", "1k", "12k", "3M"]);
    }

    #[test]
    fn a_card_fits_whatever_the_item_and_none_says_where_else() {
        let at = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
        for &i in &ITEMS.shown {
            for chests in [1, 250] {
                let c = card(&Found { item: i, spots: vec![(at, 1)], chests, n: 123_456, ..Default::default() }, 9_900.0);
                assert!(c.title.chars().count() <= engine::notice::TITLE && c.todo.chars().count() <= engine::notice::TODO, "{}: {}", c.title, c.todo);
            }
        }
        let f = Found { item: item("stick"), away: vec![(1, 4), (2, 40), (3, 9)], ..Default::default() };
        assert_eq!(none(&f, |b| format!("w{b}")), "In no chest here, but 40 on w2, 9 on w3");
        assert_eq!(none(&Found { aboard: 7, away: vec![], ..f.clone() }, |_| String::new()), "In no chest here, but 7 in ships in flight");
        assert_eq!(none(&Found { away: vec![], ..f }, |_| String::new()), "In no chest");
    }

    #[test]
    fn a_mark_goes_when_its_chest_is_opened_and_all_go_in_time() {
        let at = |x| Block { body: 0, face: 0, pos: glam::IVec3::new(x, 0, 0) };
        let mark = |x| (at(x), Waypoint::new(String::new(), 0, glam::DVec3::X, ORANGE));
        let now = Instant::now();
        let mut s = State { marks: vec![mark(1), mark(2)], since: Some(now), ..Default::default() };
        s.clear(Some(at(1)), now);
        assert_eq!(s.marks.len(), 1);
        s.clear(None, now + MARKED + Duration::from_secs(1));
        assert!(s.marks.is_empty() && s.since.is_none());
    }
}
