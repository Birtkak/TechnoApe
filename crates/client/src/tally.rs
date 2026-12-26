//! Beside the menu's rows ([draft], the developer 2026-12-26: "More menu's"): who is playing and where, and what one did in this world.
use crate::hud::Section;
use crate::menu::Menu;
use crate::app::App;
use crate::{hud, nav};
use engine::net::{Player, ToServer};
use engine::tally::Tally;
use engine::world::World;
use glam::DVec3;
use std::time::{Duration, Instant};

/// The most players named; the rest are a number.
const NAMED: usize = 10;
/// The most letters of a name shown: with how far off they are it stays one line.
const LETTERS: usize = 20;

/// A whole number with its thousands apart: 12,480.
fn grouped(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(k, c)| (k > 0 && (s.len() - k) % 3 == 0).then_some(',').into_iter().chain([c])).collect()
}

fn played(secs: f64) -> String {
    let m = (secs.max(0.0) / 60.0) as u64;
    if m >= 60 { format!("{} h {:02} min", grouped(m / 60), m % 60) } else { format!("{m} min") }
}

fn did(t: &Tally) -> Section {
    let rows = vec![
        ("Played", played(t.secs), 0),
        ("Walked", nav::far_text(t.walked), 0),
        ("Blocks dug", grouped(t.dug), 0),
        ("Blocks placed", grouped(t.placed), 0),
        ("Crafted", grouped(t.made), 0),
        ("Deaths", grouped(t.deaths as u64), 0),
    ];
    Section { title: "You in this world", rows, graph: None }
}

/// Who else plays, the nearest first, in `room` rows: how far off on one's own world, else the name of theirs. None when alone.
fn others(w: &World, players: &[Player], me: u32, at: DVec3, room: usize) -> Option<Section> {
    let here = w.frame_at(at);
    let mut v: Vec<(f64, String)> = players
        .iter()
        .filter(|p| p.id != me)
        .map(|p| {
            let (pos, name) = (DVec3::from_array(p.pos), if p.name.is_empty() { format!("player {}", p.id) } else { p.name.chars().take(LETTERS).collect() });
            let on = w.frame_at(pos);
            let (far, place) = if on == here { (pos.distance(at), nav::far_text(pos.distance(at))) } else { (f64::INFINITY, w.bodies.get(on).map_or("in space".into(), |b| b.name.clone())) };
            (far, format!("{name}  {place}"))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let named = if v.len() <= room.min(NAMED) { v.len() } else { room.saturating_sub(1).min(NAMED) };
    let more = v.len() - named;
    let mut rows: Vec<_> = v.into_iter().take(named).map(|p| ("", p.1, 0)).collect();
    if more > 0 {
        rows.push(("", format!("and {more} more"), 0));
    }
    (!rows.is_empty()).then_some(Section { title: "Playing with you", rows, graph: None })
}

impl App {
    /// While the menu is open what one did is asked for once a second.
    pub(crate) fn tally_frame(&mut self) {
        if self.menu != Some(Menu::Pause) {
            self.tally_asked = None;
        } else if self.tally_asked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.tally_asked = Some(Instant::now());
            self.link.send(ToServer::Tally);
        }
    }

    /// The panel's parts, from `top` on in a window `h` high: what one did is always there whole.
    pub(crate) fn tally_sections(&self, h: f32, top: f32) -> Vec<Section> {
        let mine = did(self.tally.as_ref().unwrap_or(&Tally::default()));
        let room = hud::rows_left(h, top, &mine);
        others(&self.world, &self.globe.others, self.globe.id, self.me.pos, room).into_iter().chain([mine]).collect()
    }
}

#[test]
fn numbers_read_as_people_write_them() {
    assert_eq!([0, 999, 1000, 12_480, 1_234_567].map(grouped), ["0", "999", "1,000", "12,480", "1,234,567"]);
    assert_eq!([0.0, 59.0, 3599.0, 3600.0, 11_530.0].map(played), ["0 min", "0 min", "59 min", "1 h 00 min", "3 h 12 min"]);
}

#[test]
fn players_are_listed_the_nearest_first_and_by_their_world() {
    let rows = &engine::bodies::BODIES;
    let w = World::of(rows, engine::bodies::sizes(rows, 768, 256).into_iter().map(|n| (n, None)).collect(), 1, 0.0, engine::world::GENERATION);
    let me = w.bodies[0].centre + DVec3::Z * w.bodies[0].layer_r(100.0);
    let p = |id: u32, name: &str, off: f64| Player { id, name: name.into(), pos: (me + DVec3::X * off).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand: 0, wear: [0; 5], off: 0 };
    assert!(others(&w, &[p(1, "me", 0.0)], 1, me, 20).is_none(), "alone: no list");
    let rows = |v: &[Player]| others(&w, v, 1, me, 20).unwrap().rows.into_iter().map(|r| r.1).collect::<Vec<_>>();
    assert_eq!(rows(&[p(1, "me", 0.0), p(2, "Anna", 40.0), p(3, "", 12.0), p(4, "Ben", 1e13)]), ["player 3  12 m", "Anna  40 m", "Ben  in space"]);
    let many: Vec<Player> = (2..16).map(|k| p(k, "x", k as f64)).collect();
    assert_eq!((rows(&many).len(), rows(&many).pop().unwrap()), (NAMED + 1, "and 4 more".to_string()));
    // the smallest window's: both parts fit under the menu's title, with long names
    let long: Vec<Player> = (2..16).map(|k| p(k, "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", k as f64)).collect();
    for h in [576.0, 600.0, 720.0, 1080.0] {
        let (top, mine) = ((h * 0.36_f32).floor(), did(&Tally { walked: 123_456.0, ..Default::default() }));
        let list = [others(&w, &long, 1, me, hud::rows_left(h, top, &mine)).unwrap(), mine];
        assert_eq!(hud::screen_from(&mut hud::Paint::new(1024.0, h), &list, 440.0, top, 0), 0, "{h}: all of it is shown");
        assert!(list[0].rows.len() >= 3 && list[0].rows.iter().all(|r| r.1.chars().count() <= 36), "{h}");
    }
}
