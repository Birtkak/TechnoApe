//! A base laid out on the map ([draft], the developer, 2026-12-26: "nothing to do during spaceflights"): on the way to another world, at a place its
//! ship has scanned (`site`), a blueprint or a single block is taken from the blueprints' window and held over the map's blocks (`sharp`), each column a
//! square; a click lays it out as ghosts there (`server::ahead`). Ghosts laid out anywhere show on the map in blue (`Tints`).
use crate::app::App;
use crate::globe::{self, Column};
use crate::menu::Menu;
use crate::places::{line, Act, Card, Line, Pick, Sign, View, GREY, RED, WHITE};
use engine::blocks::BLOCKS;
use engine::blueprint::{Blueprint, Order};
use engine::net::ToServer;
use engine::world::{Block, World};
use glam::{DVec3, IVec3};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;

/// The time a frame of the map spends on how high the ground stands under the one in hand.
const BUDGET: Duration = Duration::from_millis(2);
/// The room left round the ship beside its hull, m: it stands a few metres off its place.
const ASIDE: f64 = 8.0;
/// Pixels a metre the map comes to as a blueprint is taken in hand: a small base is some hundred across.
const NEAR: f64 = 8.0;
/// More columns than this under the one in hand, and only its rim is shown on the map.
const RIM: usize = 4096;
/// The columns the ground's height is taken from.
const SAMPLE: usize = 256;

/// The colour of a ghost on the map, and of what does not fit, and how much of it there is over the ground's own.
const GHOST: [f32; 3] = [0.35, 0.72, 1.0];
const WRONG: [f32; 3] = [1.0, 0.25, 0.2];
const SHARE: f32 = 0.55;

/// What the map's blocks are tinted with: the ghosts laid out, by cell, and over them the one in hand.
#[derive(Default)]
pub struct Tints {
    laid: BTreeMap<(Column, i32), u16>,
    hand: BTreeMap<Column, [f32; 3]>,
}

impl Tints {
    /// Cell `b` is to become `m` (none: nothing any more); its column, to be shown anew.
    pub fn set(&mut self, b: Block, m: Option<u16>) -> Column {
        let k = (b.body, b.face, b.pos.x, b.pos.y);
        match m.filter(|m| *m != engine::blocks::AIR) {
            Some(m) => self.laid.insert((k, b.pos.z), m),
            None => self.laid.remove(&(k, b.pos.z)),
        };
        k
    }

    /// The one in hand covers `new`; every column that shows something else for it.
    pub fn hold(&mut self, new: BTreeMap<Column, [f32; 3]>) -> Vec<Column> {
        let old = std::mem::replace(&mut self.hand, new);
        let changed = old.iter().filter(|(k, c)| self.hand.get(k) != Some(c)).map(|(k, _)| *k);
        let came = self.hand.keys().filter(|k| !old.contains_key(k)).copied();
        changed.chain(came).collect()
    }

    /// The colour over column `k`, from its highest ghost, and its share.
    pub fn over(&self, k: Column) -> Option<([f32; 3], f32)> {
        if let Some(c) = self.hand.get(&k) {
            return Some((*c, 0.75));
        }
        let m = *self.laid.range((k, i32::MIN)..=(k, i32::MAX)).next_back()?.1;
        let c = BLOCKS.get(m).map_or([0.5; 3], |d| d.colour);
        Some((std::array::from_fn(|i| 0.4 * c[i] + 0.6 * GHOST[i]), SHARE))
    }

    pub fn none(&self) -> bool {
        self.laid.is_empty() && self.hand.is_empty()
    }
}

/// One being laid out from the map.
pub(crate) enum Lay {
    /// One is being chosen in the blueprints' window.
    Choose,
    Hand(Box<Hand>),
}

pub(crate) struct Hand {
    print: Blueprint,
    /// The server has it.
    told: bool,
    turn: u8,
    flip: bool,
    /// As it is turned: that, its cells and its columns with the lowest cell of each.
    now: Blueprint,
    columns: BTreeMap<(i32, i32), i32>,
    /// Those the map shows: all, or of a big one its rim.
    shown: Vec<((i32, i32), i32)>,
    /// The column its middle is over, and the first free cell of each looked at so far.
    at: Option<Block>,
    tops: HashMap<Column, i32>,
    seen: Option<Seen>,
}

/// How the one in hand stands where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    /// The layer its lowest cells go in.
    z: i32,
    /// Columns where something is in its way, and whether the ship comes down on it.
    blocked: usize,
    ship: bool,
    /// Whether that ground is scanned.
    known: bool,
}

impl Hand {
    fn new(print: Blueprint) -> Hand {
        let mut h = Hand { now: print.clone(), print, told: false, turn: 0, flip: false, columns: BTreeMap::new(), shown: Vec::new(), at: None, tops: HashMap::new(), seen: None };
        h.shape();
        h
    }

    fn shape(&mut self) {
        self.now = self.print.turned(self.turn, self.flip);
        self.columns.clear();
        for c in &self.now.cells {
            let z = self.columns.entry((c.at[0] as i32, c.at[1] as i32)).or_insert(c.at[2] as i32);
            *z = (*z).min(c.at[2] as i32);
        }
        let big = self.columns.len() > RIM;
        let rim = |(x, y): (i32, i32)| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|d| !self.columns.contains_key(&(x + d.0, y + d.1)));
        self.shown = self.columns.iter().filter(|(k, _)| !big || rim(**k)).map(|(k, z)| (*k, *z)).collect();
        self.seen = None;
    }

    /// Its columns in the world with its middle over `at`, each with its lowest cell's layer in it.
    fn under(&self, at: Block) -> impl Iterator<Item = (Column, i32)> + '_ {
        let o = self.now.corner(at, 0);
        self.columns.iter().map(move |((x, y), z)| ((o.body, o.face, o.pos.x + x, o.pos.y + y), *z))
    }

    /// Looks at the ground under it until `until`; how it stands once all of it is known.
    fn look(&mut self, w: &World, land: Option<(DVec3, f64)>, scanned: impl Fn(DVec3) -> bool, until: Instant) -> Option<Seen> {
        let at = self.at?;
        if let Some(s) = self.seen {
            return Some(s);
        }
        let b = &w.bodies[at.body as usize];
        let on = |k: &Column| (0..b.n).contains(&k.2) && (0..b.n).contains(&k.3);
        let mid = |k: &Column| b.dir(k.1 as usize, k.2 as f64 + 0.5, k.3 as f64 + 0.5);
        let all: Vec<(Column, i32)> = self.under(at).collect();
        let mut n = 0;
        for (k, _) in &all {
            if on(k) && !self.tops.contains_key(k) {
                if n % 8 == 7 && Instant::now() > until {
                    return None;
                }
                n += 1;
                let over = b.centre + mid(k) * (b.radius + engine::world::AMP + engine::world::BUILD_HEADROOM);
                self.tops.insert(*k, engine::landing::top(w, over).z);
            }
        }
        // (as high as most of the ground under its lowest cells)
        let low: Vec<i32> = all.iter().filter(|(k, z)| *z == 0 && on(k)).map(|(k, _)| self.tops[k]).collect();
        let z = most(low.iter().step_by(low.len() / SAMPLE + 1).copied())?;
        let blocked = all.iter().filter(|(k, up)| !on(k) || self.tops[k] > z + up).count();
        let middle = mid(&(at.body, at.face, at.pos.x, at.pos.y));
        let far = self.now.size().as_dvec3().length() * 2.0;
        // (a big one far from there is not gone through)
        let ship = land.is_some_and(|(d, reach)| {
            let near = |m: DVec3, r: f64| m.angle_between(d) * b.radius < reach + ASIDE + r;
            near(middle, far) && all.iter().any(|(k, _)| on(k) && near(mid(k), 0.0))
        });
        self.seen = Some(Seen { z, blocked, ship, known: scanned(middle) });
        self.seen
    }

    /// The columns it colours on the map.
    fn tints(&self) -> BTreeMap<Column, [f32; 3]> {
        let Some(at) = self.at else { return BTreeMap::new() };
        let o = self.now.corner(at, 0);
        let seen = self.seen;
        let wrong = |k: &Column, up: i32| seen.is_some_and(|s| s.ship || !s.known || self.tops.get(k).is_none_or(|t| *t > s.z + up));
        let shown = self.shown.iter().map(|((x, y), up)| ((o.body, o.face, o.pos.x + x, o.pos.y + y), *up));
        shown.map(|(k, up)| (k, if wrong(&k, up) { WRONG } else { GHOST })).collect()
    }
}

/// The number there is most of, of two the higher.
fn most(v: impl Iterator<Item = i32>) -> Option<i32> {
    let mut n: BTreeMap<i32, usize> = BTreeMap::new();
    v.for_each(|z| *n.entry(z).or_default() += 1);
    n.into_iter().max_by_key(|(z, n)| (*n, *z)).map(|m| m.0)
}

/// What the card says of the one in hand.
fn says(seen: Option<Seen>) -> Option<Line> {
    match seen {
        None => Some(line(Sign::Time, "Looking...", GREY)),
        Some(Seen { known: false, .. }) => Some(line(Sign::Warn, "Not scanned yet", RED)),
        Some(Seen { ship: true, .. }) => Some(line(Sign::Warn, "Your ship lands here", RED)),
        Some(Seen { blocked: 0, .. }) => None,
        Some(Seen { blocked, .. }) => Some(line(Sign::Warn, format!("Ground in the way: {blocked}"), RED)),
    }
}

impl App {
    /// The card's key: the blueprints' window opens, and what is taken there comes back to the map.
    pub(crate) fn lay_open(&mut self) {
        self.lay_stop();
        self.prints_open();
        self.blue.or_blocks();
        self.globe.lay = Some(Lay::Choose);
    }

    /// Whether the blueprints' window is open to lay one out on the map.
    pub(crate) fn lay_choosing(&self) -> bool {
        matches!(self.globe.lay, Some(Lay::Choose))
    }

    /// Back on the map, with `p` in hand or nothing.
    pub(crate) fn lay_back(&mut self, p: Option<Blueprint>) {
        self.globe.lay = p.map(|p| Lay::Hand(Box::new(Hand::new(p))));
        self.set_menu(Some(Menu::Globe));
        self.globe.picked = Some(Pick::Site);
        if self.globe.lay.is_some() {
            self.audio.play("ui.pick", None, 1.0, 1.1, false);
            if let Some((b, rel)) = self.site_spot() {
                let (lat, lon) = crate::nav::geo(rel, self.globe.zeros[b]);
                let (lw, lh) = self.ui_size();
                let zoom = NEAR * self.world.bodies[b].radius / globe::fit(lw.min(lh) as f64);
                (self.globe.body, self.globe.view.lat, self.globe.view.lon) = (b, lat.clamp(-89.0, 89.0), lon);
                self.globe.zoom = self.globe.zoom.max(zoom).min(self.globe_most());
            }
        }
    }

    /// The one in hand is put away; false: there was none.
    pub(crate) fn lay_stop(&mut self) -> bool {
        let had = self.globe.lay.take().is_some();
        self.globe.tint(BTreeMap::new());
        had
    }

    pub(crate) fn lay_held(&self) -> Option<&Hand> {
        if let Some(Lay::Hand(h)) = &self.globe.lay { Some(h) } else { None }
    }

    /// A frame of it: the one in hand follows the pointer over the map.
    pub(crate) fn lay_frame(&mut self) {
        if !matches!(self.globe.lay, Some(Lay::Hand(_))) {
            if self.lay_choosing() && self.menu != Some(Menu::Prints) {
                self.globe.lay = None;
            }
            return;
        }
        let b = self.globe.body;
        // (the trip is over, or another world or view is looked at)
        if self.menu != Some(Menu::Globe) || self.globe.page != View::Travel || self.world_ahead() != Some(b) {
            self.lay_stop();
            return;
        }
        // (its ground is on its way in: `frame::edits`)
        if !self.world.loaded(b) {
            return;
        }
        let (lw, lh) = self.ui_size();
        let away = crate::places::sheet(&self.globe_shown(), lw, lh).covers(self.pointer) || globe::system(self.globe.zoom);
        let at = self.globe.pick(b, &self.globe.view, self.pointer.0 as f64, self.pointer.1 as f64).filter(|_| !away).map(|d| {
            let (f, i, j) = self.world.bodies[b].locate(d);
            Block { body: b as u16, face: f as u8, pos: IVec3::new(i.floor() as i32, j.floor() as i32, 0) }
        });
        let land = self.site_land(b);
        let world = &self.world;
        let (seen, r) = (self.globe.scanned.clone(), world.bodies[b].radius);
        let known = |d: DVec3| seen.iter().any(|s| s.0 == b && s.1.angle_between(d) * r <= engine::voyage::VOYAGE.scan.reach(r));
        let Some(Lay::Hand(h)) = self.globe.lay.as_mut() else { return };
        let was = (h.at, h.seen);
        if h.at != at {
            (h.at, h.seen) = (at, None);
        }
        h.look(world, land, known, Instant::now() + BUDGET);
        if was != (h.at, h.seen) || h.at.is_none() {
            let t = h.tints();
            self.globe.tint(t);
        }
    }

    /// A click on the map with one in hand; false: none is.
    pub(crate) fn lay_click(&mut self) -> bool {
        let Some(Lay::Hand(h)) = self.globe.lay.as_mut() else { return false };
        // (not under the ship, nor before the ground there is known)
        if let (Some(at), Some(s)) = (h.at, h.seen.filter(|s| !s.ship && s.known)) {
            if !std::mem::replace(&mut h.told, true) {
                self.link.send(ToServer::Plan(Order::Hold(h.print.clone())));
            }
            self.link.send(ToServer::Plan(Order::Stamp { to: Block { pos: at.pos.with_z(s.z), ..at }, turn: h.turn, flip: h.flip, lift: 0, force: false }));
            self.audio.play("ui.pick", None, 1.0, 1.0, false);
        }
        true
    }

    /// A key on the map with one in hand; false: it does what it does otherwise.
    pub(crate) fn lay_key(&mut self, code: KeyCode, letter: Option<char>) -> bool {
        if self.menu != Some(Menu::Globe) || self.lay_held().is_none() {
            return false;
        }
        match (code, letter) {
            (KeyCode::Escape, _) => self.act("globe:lay:stop"),
            (_, Some('r')) => self.act(if self.shift { "globe:lay:back" } else { "globe:lay:turn" }),
            (_, Some('f')) => self.act("globe:lay:flip"),
            (_, Some('z')) if self.ctrl => self.link.send(ToServer::Plan(if self.shift { Order::Redo } else { Order::Undo })),
            (_, Some('y')) if self.ctrl => self.link.send(ToServer::Plan(Order::Redo)),
            _ => return false,
        }
        true
    }

    /// `globe:lay` opens the window, `globe:lay:turn`, `back`, `flip` and `stop` are the keys, `globe:lay:block:<name>` takes a single block (films).
    pub(crate) fn lay_act(&mut self, what: &str) {
        if let Some(m) = what.strip_prefix("block:").and_then(|n| BLOCKS.placeable().find(|d| d.name == n)).map(|d| d.id) {
            return self.lay_back(Some(Blueprint::one(m)));
        }
        match what {
            "" => return self.lay_open(),
            "stop" => {
                self.lay_stop();
                return;
            }
            _ => {}
        }
        let Some(Lay::Hand(h)) = self.globe.lay.as_mut() else { return };
        match what {
            "turn" => h.turn = (h.turn + 1) % 4,
            "back" => h.turn = (h.turn + 3) % 4,
            // (as `blueprint::print_tool`: a mirrored one turns the other way about)
            "flip" => (h.flip, h.turn) = (!h.flip, (4 - h.turn) % 4),
            _ => return,
        }
        h.shape();
        let t = h.tints();
        self.globe.tint(t);
    }

    /// The card while one is in hand.
    pub(crate) fn lay_card(&self) -> Option<Card> {
        let h = self.lay_held()?;
        let keys = [("Click: lay it out", WHITE), ("R: turn   F: flip", WHITE), ("Ctrl+Z: undo", WHITE)];
        let lines = keys.into_iter().map(|(t, c)| line(Sign::Bare, t, c)).chain(h.at.map_or(!self.world.loaded(self.globe.body), |_| true).then(|| says(h.seen)).flatten()).collect();
        Some(Card { title: h.print.name.clone(), lines, acts: vec![(Act::Lay, "Take another".into()), (Act::Done, "Done".into())], pic: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::BRIEF;

    fn world() -> World {
        let rows = &engine::bodies::BODIES;
        World::of(rows, engine::bodies::sizes(rows, 768, 256).into_iter().map(|n| (n, None)).collect(), 1, 0.0, engine::world::GENERATION)
    }

    /// Held over the ground a wall stands on most of it, says where that is higher, and is red under the ship; turned it covers other columns.
    #[test]
    fn one_in_hand_stands_on_the_ground() {
        let w = world();
        let chest = BLOCKS.id("chest");
        let cells = (0..5).map(|x| engine::blueprint::Cell { at: [x, 0, 0], block: chest, sets: None }).collect();
        let mut h = Hand::new(Blueprint::of("wall", cells, Vec::new()));
        let b = &w.bodies[0];
        let at = Block { body: 0, face: 2, pos: IVec3::new(b.n / 2, b.n / 2, 0) };
        h.at = Some(at);
        let later = || Instant::now() + Duration::from_secs(60);
        let s = h.look(&w, None, |_| true, later()).expect("known");
        let tops: Vec<i32> = h.under(at).map(|(k, _)| h.tops[&k]).collect();
        assert_eq!(tops.len(), 5);
        assert_eq!(s.blocked, tops.iter().filter(|t| **t > s.z).count());
        assert!(tops.contains(&s.z) && !s.ship);
        assert_eq!(h.tints().values().filter(|c| **c == WRONG).count(), s.blocked);
        let flat: Vec<Column> = h.tints().into_keys().collect();
        let d = b.dir(2, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
        h.seen = None;
        assert!(h.look(&w, Some((d, 3.0)), |_| true, later()).unwrap().ship);
        assert!(h.tints().values().all(|c| *c == WRONG));
        h.turn = 1;
        h.shape();
        assert!(h.seen.is_none() && h.tints().into_keys().filter(|k| !flat.contains(k)).count() == 4);
    }

    /// The largest there may be costs a frame little: only its rim is shown, and its ground is looked at a bit at a time.
    #[test]
    fn a_huge_one_in_hand_holds_no_frame_up() {
        let w = world();
        let chest = BLOCKS.id("chest");
        let cells = (0..128 * 128 * 2).map(|k| engine::blueprint::Cell { at: [(k % 128) as i16, (k / 128 % 128) as i16, (k / 16384) as i16], block: chest, sets: None }).collect();
        let mut h = Hand::new(Blueprint::of("floor", cells, Vec::new()));
        let b = &w.bodies[0];
        h.at = Some(Block { body: 0, face: 2, pos: IVec3::new(b.n / 2, b.n / 2, 0) });
        let (mut longest, mut frames) = (Duration::ZERO, 0);
        while h.seen.is_none() && frames < 20_000 {
            let t = Instant::now();
            h.look(&w, None, |_| true, t + BUDGET);
            longest = longest.max(t.elapsed());
            frames += 1;
        }
        let t = Instant::now();
        let n = h.tints().len();
        println!("{frames} frames, the longest {longest:?}; its {n} columns shown in {:?}", t.elapsed());
        assert!(h.seen.is_some() && n == 4 * 127);
        assert!(t.elapsed() < Duration::from_millis(100) && longest < Duration::from_millis(200));
    }

    /// A column shows its highest ghost, the one in hand over it, and nothing once both are gone.
    #[test]
    fn a_column_shows_its_ghosts() {
        let mut t = Tints::default();
        let at = |z| Block { body: 1, face: 0, pos: IVec3::new(4, 5, z) };
        let (low, high) = (BLOCKS.id("chest"), BLOCKS.id("snow"));
        let k = t.set(at(9), Some(high));
        let shown = t.over(k);
        t.set(at(3), Some(low));
        assert_eq!(t.over(k), shown);
        t.set(at(9), None);
        assert!(t.over(k).is_some() && t.over(k) != shown);
        assert_eq!(t.hold(BTreeMap::from([(k, WRONG)])), vec![k]);
        assert_eq!(t.over(k).unwrap().0, WRONG);
        assert!(t.hold(BTreeMap::from([(k, WRONG)])).is_empty(), "nothing changed");
        assert_eq!(t.hold(BTreeMap::new()), vec![k]);
        t.set(at(3), None);
        assert!(t.over(k).is_none() && t.none());
    }

    #[test]
    fn its_card_is_brief() {
        for s in [None, Some(Seen { ship: true, known: true, ..Default::default() }), Some(Seen::default()), Some(Seen { known: true, blocked: 1, ..Default::default() }), Some(Seen { known: true, blocked: 16000, ..Default::default() })] {
            assert!(says(s).expect("a line").text.len() <= BRIEF);
        }
        assert!(says(Some(Seen { known: true, ..Default::default() })).is_none());
        assert_eq!(most([3, 4, 4, 3, 9].into_iter()), Some(4));
    }
}
