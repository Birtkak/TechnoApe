//! What the chests of this world hold, in the inventory's item list, and where an item lies: the chests and machines that hold it framed in the
//! world, seen through walls, the nearest marked with how many (`engine::stores`).
use crate::app::App;
use crate::hud::Paint;
use crate::menu::Menu;
use crate::nav::{self, Waypoint};
use engine::items::ITEMS;
use engine::net::ToServer;
use engine::notice::{Notice, Tone};
use engine::stores::{Found, Told};
use engine::world::Block;
use glam::{DVec3, Mat4};
use std::time::{Duration, Instant};

/// The list is asked for anew this often while it is open.
const AGAIN: Duration = Duration::from_secs(1);
/// A chest asked for and not told of is asked for again (the server hears one such ask in 0.2 s), and let go.
const RETRY: Duration = Duration::from_millis(300);
const GIVE_UP: Duration = Duration::from_secs(3);
/// How long the marks stand, and how many at most: the nearest.
const MARKED: Duration = Duration::from_secs(120);
const MARKS: usize = 5;
/// The least a frame round a container measures on the screen, however far off, px.
const LEAST: f32 = 14.0;
/// Within this one sees that a marked chest is no longer there, m.
const GONE_M: f64 = 32.0;
/// How long the item's tooltip says that nothing has it.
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
    /// The nearest chests and machines that hold it, marked in the world with how many; all of them told of, framed; and since when.
    pub marks: Vec<(Block, Waypoint)>,
    lit: Vec<Block>,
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

    /// Nothing here holds `item`, `words` say: what is marked of an earlier search would pass for it, and goes.
    fn nowhere(&mut self, item: u16, words: String, now: Instant) {
        self.said = Some((item, words, now));
        self.marks.clear();
        self.lit.clear();
        self.since = None;
    }

    /// The marks and frames whose time is up, and those of what was `found` (opened, or gone), taken away.
    fn clear(&mut self, found: impl Fn(Block) -> bool, now: Instant) {
        if self.since.is_some_and(|t| now.duration_since(t) > MARKED) {
            self.marks.clear();
            self.lit.clear();
        }
        self.marks.retain(|m| !found(m.0));
        self.lit.retain(|b| !found(*b));
        if self.lit.is_empty() {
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
    let many = if f.chests == 1 { "1 place".to_string() } else { format!("{} places", f.chests) };
    let near = nav::far_text(far);
    let title: String = ITEMS.name(f.item).chars().take(engine::notice::TITLE).collect();
    Notice::new(Tone::Info, "stores", title, format!("{} in {many}, {} {near} away", f.n, if f.chests == 1 { "marked:" } else { "marked: the nearest" }))
}

/// What is said of an item no chest or machine of this world holds; `name` names a body.
fn none(f: &Found, name: impl Fn(u16) -> String) -> String {
    let mut away: Vec<(u32, String)> = f.away.iter().map(|(b, n)| (*n, format!("{n} on {}", name(*b)))).collect();
    away.sort_by_key(|a| std::cmp::Reverse(a.0));
    let v: Vec<String> = away.into_iter().map(|a| a.1).take(2).chain((f.aboard > 0).then(|| format!("{} in ships in flight", f.aboard))).collect();
    if v.is_empty() { "In no chest or machine".into() } else { format!("None here, but {}", v.join(", ")) }
}

/// The lines on a screen of `w` by `h` that frame the cell with these corners (bit 0, 1, 2 of the index: along x, y, z), from the eye: its
/// edges, or a square of `LEAST` px where they would be too small to see. None behind the eye.
fn frame(corners: &[DVec3; 8], vp: &Mat4, w: f32, h: f32) -> Vec<((f32, f32), (f32, f32))> {
    let at = |p: DVec3| {
        let c = *vp * p.as_vec3().extend(1.0);
        (c.w > 0.1).then(|| ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h))
    };
    let seen = corners.map(at);
    if let Some(all) = seen.iter().copied().collect::<Option<Vec<_>>>() {
        let (lo, hi) = all.iter().fold(((f32::MAX, f32::MAX), (f32::MIN, f32::MIN)), |(l, m), p| ((l.0.min(p.0), l.1.min(p.1)), (m.0.max(p.0), m.1.max(p.1))));
        if hi.0 < 0.0 || hi.1 < 0.0 || lo.0 > w || lo.1 > h {
            return Vec::new();
        }
        if hi.0 - lo.0 < LEAST && hi.1 - lo.1 < LEAST {
            let (x, y, r) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0, LEAST / 2.0);
            let c = [(x - r, y - r), (x + r, y - r), (x + r, y + r), (x - r, y + r)];
            return (0..4).map(|k| (c[k], c[(k + 1) % 4])).collect();
        }
    }
    let near = |p: (f32, f32)| (-w..2.0 * w).contains(&p.0) && (-h..2.0 * h).contains(&p.1);
    (0..8usize)
        .flat_map(|k| [1, 2, 4].into_iter().filter(move |b| k & b == 0).map(move |b| (k, k | b)))
        .filter_map(|(a, b)| Some((seen[a]?, seen[b]?)))
        .filter(|(a, b)| near(*a) && near(*b))
        .collect()
}

/// A frame round every chest and machine that holds what was looked for, through what stands before it, brighter and fainter in turn.
pub(crate) fn draw(app: &App, p: &mut Paint, vp: &Mat4, eye: DVec3) {
    let (Some(since), Some(on)) = (app.stores.since, app.world.bodies.get(app.world.frame_at(eye))) else { return };
    let [r, g, b] = nav::colour(ORANGE);
    let bright = 0.75 + 0.25 * (since.elapsed().as_secs_f32() * std::f32::consts::TAU).cos();
    for c in app.stores.lit.iter().filter(|c| app.world.bodies.get(c.body as usize).is_some_and(|b| std::ptr::eq(b, on))) {
        let corners = std::array::from_fn(|k| {
            let q = c.pos.as_dvec3() + DVec3::new((k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2) as f64);
            on.centre + on.dir(c.face as usize, q.x, q.y) * on.layer_r(q.z) - eye
        });
        for (from, to) in frame(&corners, vp, p.w, p.h) {
            // (a wide faint line under the sharp one: a glow, to be seen from the corner of the eye)
            p.line(from, to, 11.0, [r, g, b, 0.22 * bright]);
            p.line(from, to, 3.5, [r, g, b, bright]);
        }
    }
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

    /// The chests and machines that hold `item` asked for: `stores_told` marks them.
    pub(crate) fn find_item(&mut self, item: u16) {
        let now = Instant::now();
        self.stores.want = Some((item, now, now));
        self.stores.said = None;
        self.link.send(ToServer::Stores(Some(item)));
    }

    /// Each frame: the list asked for while it is in view, a search not heard asked again, old marks gone.
    pub(crate) fn stores_frame(&mut self) {
        let now = Instant::now();
        let (chest, machine) = (self.chest.as_ref().map(|c| c.0), self.furnace.as_ref().map(|f| f.0));
        let (world, me) = (&self.world, self.me.pos);
        // (one dug away since is gone; far off its ground may not be here yet, and says nothing)
        let gone = |b: Block| world.block(b) == engine::blocks::AIR && world.block_centre(b).distance(me) < GONE_M;
        self.stores.clear(|b| Some(b) == chest || Some(b) == machine || gone(b), now);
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
            return self.stores.nowhere(f.item, s, Instant::now());
        }
        let mark = |&(b, n): &(Block, u32)| {
            let rel = self.world.block_centre(b) - self.world.bodies[b.body as usize].centre;
            (b, Waypoint { view: nav::View::Always, ..Waypoint::new(format!("{n} {}", ITEMS.name(f.item)), b.body as usize, rel, ORANGE) })
        };
        self.stores.marks = f.spots.iter().take(MARKS).map(mark).collect();
        self.stores.lit = f.spots.iter().map(|s| s.0).collect();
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
        assert_eq!(none(&f, |b| format!("w{b}")), "None here, but 40 on w2, 9 on w3");
        assert_eq!(none(&Found { aboard: 7, away: vec![], ..f.clone() }, |_| String::new()), "None here, but 7 in ships in flight");
        assert_eq!(none(&Found { away: vec![], ..f }, |_| String::new()), "In no chest or machine");
    }

    #[test]
    fn a_mark_goes_when_its_chest_is_opened_and_all_go_in_time() {
        let at = |x| Block { body: 0, face: 0, pos: glam::IVec3::new(x, 0, 0) };
        let mark = |x| (at(x), Waypoint::new(String::new(), 0, glam::DVec3::X, ORANGE));
        let now = Instant::now();
        let mut s = State { marks: vec![mark(1), mark(2)], lit: vec![at(1), at(2), at(3)], since: Some(now), ..Default::default() };
        s.clear(|b| b == at(1), now);
        assert_eq!((s.marks.len(), s.lit.len()), (1, 2));
        // (a chest past the marked ones is framed on)
        s.clear(|b| b == at(2), now);
        assert!(s.marks.is_empty() && s.lit == [at(3)] && s.since.is_some());
        s.clear(|_| false, now + MARKED + Duration::from_secs(1));
        assert!(s.lit.is_empty() && s.since.is_none());
        // a search that finds nothing leaves nothing of the one before
        let mut s = State { marks: vec![mark(1)], lit: vec![at(1)], since: Some(now), ..Default::default() };
        s.nowhere(item("flint"), "In no chest or machine".into(), now);
        assert!(s.marks.is_empty() && s.lit.is_empty() && s.since.is_none() && s.said(item("flint")).is_some());
    }

    /// The frame round a container is its cell's twelve edges close by, a square no smaller than `LEAST` far off, and none behind the eye.
    #[test]
    fn a_frame_is_seen_near_and_far_and_not_behind() {
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(1.2, 1.6, 0.1);
        let vp = proj * glam::camera::rh::view::look_to_mat4(glam::Vec3::ZERO, -glam::Vec3::Z, glam::Vec3::Y);
        let cube = |z: f64| std::array::from_fn(|k| DVec3::new((k & 1) as f64 - 0.5, (k >> 1 & 1) as f64 - 0.5, (k >> 2) as f64 - 0.5 + z));
        let near = frame(&cube(-4.0), &vp, 1280.0, 800.0);
        assert_eq!(near.len(), 12);
        let far = frame(&cube(-900.0), &vp, 1280.0, 800.0);
        assert_eq!(far.len(), 4);
        for (a, b) in far {
            assert!(((a.0 - b.0).abs() + (a.1 - b.1).abs() - LEAST).abs() < 0.1, "{a:?} {b:?}");
        }
        assert!(frame(&cube(4.0), &vp, 1280.0, 800.0).is_empty());
        // one stood in: its edges before the eye still show, none runs across the view from behind it
        assert!(frame(&cube(0.0), &vp, 1280.0, 800.0).iter().all(|(a, b)| [a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite())));
    }
}
