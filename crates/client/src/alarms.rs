//! Alarms from far factories ([draft], `engine::alarms`): a new one is said once on a card, and the factory's key then goes there; those that stand are
//! rows under their worlds in the map's Factory view, where a click goes there and a right click lets one go.
use crate::menu::Menu;
use crate::places::{Pick, Row, View, RED};
use crate::settings::Act;
use crate::App;
use engine::alarms::{Alarm, What};
use engine::factory::Why;
use engine::net::ToServer;
use engine::notice::{Notice, Tone, TODO};
use engine::world::Block;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Nearer than this one sees the factory oneself, m.
const FAR: f64 = 300.0;
/// How long the factory's key goes to the alarm just said.
const CALL: Duration = Duration::from_secs(30);
/// One that comes back within this of being said is not said again.
const AGAIN: Duration = Duration::from_secs(900);

#[derive(Default)]
pub(crate) struct State {
    /// What stands, as the server last told it.
    pub list: Vec<Alarm>,
    said: HashMap<(u16, u16), Instant>,
    /// The bodies whose nights were told of.
    nights: HashSet<u16>,
    /// The one just said.
    call: Option<(Alarm, Instant)>,
}

/// Whether it is only the sun that is gone from the panels.
fn night(a: &Alarm) -> bool {
    a.why == Why::NoSun && !matches!(a.what, What::Stopped(_))
}

/// What is said of `new`, the first by name: a title, and a line on what is behind it, how many more there are and the `key` that goes there.
fn say(new: &[Alarm], name: &str, key: Option<String>) -> Option<(String, String)> {
    let a = new.first()?;
    let more = (new.len() > 1).then(|| format!("And {} more.", new.len() - 1));
    let why = a.because().map(|w| w[..1].to_uppercase() + &w[1..] + ".");
    let line = |parts: [&Option<String>; 3]| parts.into_iter().flatten().map(String::as_str).collect::<Vec<_>>().join(" ");
    let go = key.map(|k| format!("{k}: go there"));
    let all = line([&why, &more, &go]);
    Some((a.says(name), if all.chars().count() <= TODO { all } else { line([&None, &more, &go]) }))
}

impl State {
    /// Those to be said now, of the ones `far` away: not said lately. They count as said.
    fn fresh(&mut self, now: Instant, far: impl Fn(&Alarm) -> bool) -> Vec<Alarm> {
        let list = &self.list;
        // (one that stands stays said)
        self.said.retain(|id, at| list.iter().any(|a| a.id() == *id) || now - *at < AGAIN);
        let new: Vec<Alarm> = list.iter().filter(|a| !self.said.contains_key(&a.id()) && far(a) && !(night(a) && self.nights.contains(&a.body))).copied().collect();
        // (the night on a world of panels comes every day: said once, it stands on the map alone from then on)
        self.nights.extend(new.iter().filter(|a| night(a)).map(|a| a.body));
        self.said.extend(new.iter().map(|a| (a.id(), now)));
        new
    }

    /// The alarm the factory's key goes to at `now`, while it stands.
    fn called(&mut self, now: Instant) -> Option<Alarm> {
        let (a, at) = self.call.take()?;
        self.list.iter().find(|x| x.id() == a.id()).filter(|_| now - at < CALL).copied()
    }
}

impl App {
    /// Each frame: what is new and far away is said, once.
    pub(crate) fn alarms_frame(&mut self) {
        if self.alarms.list.is_empty() {
            return;
        }
        let mut state = std::mem::take(&mut self.alarms);
        let now = Instant::now();
        let new = state.fresh(now, |a| self.alarm_far(a));
        if let Some(a) = new.first() {
            let name = &self.world.bodies[a.body as usize].name;
            let key = self.settings.binds[Act::Factory as usize].iter().flatten().next().map(|b| b.label());
            let said = say(&new, name, key);
            state.call = Some((*a, now));
            if let Some((title, todo)) = said {
                self.notice(Notice::new(Tone::Care, "alarm", title, todo));
            }
        }
        self.alarms = state;
    }

    fn alarm_far(&self, a: &Alarm) -> bool {
        let b = a.body as usize;
        self.world.whereabouts(self.me.pos).0 != b || self.world.block_centre(a.at).distance(self.me.pos) > FAR
    }

    /// The factory's key with no page open: to the alarm just said, if one was. Whether it went.
    pub(crate) fn alarm_called(&mut self) -> bool {
        let Some(a) = self.alarms.called(Instant::now()) else { return false };
        self.alarm_go(a.body, a.id().1);
        true
    }

    /// To an alarm's machine: into the player drone there, else the map close over it. It is marked in the world either way.
    pub(crate) fn alarm_go(&mut self, body: u16, id: u16) {
        let Some(a) = self.alarms.list.iter().find(|a| a.id() == (body, id)).copied() else { return };
        let text = a.because().map_or(a.short(), |w| format!("{}: {w}", a.short()));
        if self.fly_drone_at(a.at) {
            self.factory_mark(a.at, text);
            if self.menu == Some(Menu::Globe) {
                self.set_menu(None);
            }
            return;
        }
        if self.menu != Some(Menu::Globe) {
            self.act("map");
        }
        if self.menu == Some(Menu::Globe) {
            self.globe_view(View::Factory);
            self.factory_show(a.at, text);
        }
    }

    /// The player drone nearest to `at` on its body entered; false: none stands there. (The drone's own thread brings it: until then there is none.)
    fn fly_drone_at(&mut self, _at: Block) -> bool {
        false
    }

    /// alarm:<body> and alarm:<body>:<item> (acts=): an alarm shown that no factory gave, for pictures.
    pub(crate) fn alarm_shown(&mut self, what: &str) {
        let (body, item) = what.split_once(':').unwrap_or((what, ""));
        let Some(b) = self.world.bodies.iter().position(|b| b.name.eq_ignore_ascii_case(body)) else { return self.note(format!("no body '{body}'")) };
        let at = self.world.block_at(self.world.bodies[b].stand_point(glam::DVec3::new(0.6, 0.64, 0.48).normalize()));
        let item = engine::items::ITEMS.named(item);
        self.alarms.list.push(Alarm { body: b as u16, what: item.map_or(What::Dark, What::Stopped), why: if item.is_some() { Why::Done } else { Why::NoFuel }, item: 0, n: 4, at });
    }

    /// The alarms of body `b` as rows under its name.
    pub(crate) fn alarm_rows(&self, b: usize, depth: usize) -> Vec<Row> {
        let row = |a: &Alarm| Row { pick: Pick::Alarm(a.body, a.id().1), name: a.short(), note: Default::default(), icon: Some(([RED[0], RED[1], RED[2]], 1)), depth, at: None };
        self.alarms.list.iter().filter(|a| a.body as usize == b).map(row).collect()
    }

    /// A right click on the map: on an alarm's row it lets that one go. Whether it did.
    pub(crate) fn alarm_drop(&mut self) -> bool {
        let Some(Pick::Alarm(body, id)) = self.globe_row_under() else { return false };
        self.link.send(ToServer::Hush(body, id));
        self.alarms.list.retain(|a| a.id() != (body, id));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark(body: u16) -> Alarm {
        Alarm { body, what: What::Dark, why: Why::NoFuel, item: 0, n: 4, at: Block { body, face: 0, pos: glam::IVec3::ZERO } }
    }

    /// A trouble is said once however long it stands and flickers, one near only once it is far, several in one line, and the key goes to the
    /// one said while it is fresh.
    #[test]
    fn a_trouble_is_said_once() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let mut st = State { list: vec![dark(1), dark(2)], ..Default::default() };
        assert_eq!(st.fresh(t, |a| a.body == 1), vec![dark(1)]);
        assert!(st.fresh(t + s(9999), |a| a.body == 1).is_empty(), "it stands");
        assert_eq!(st.fresh(t + s(9999), |_| true), vec![dark(2)], "left behind");
        st.list.clear();
        assert!(st.fresh(t + s(10_000), |_| true).is_empty());
        st.list = vec![dark(2)];
        assert!(st.fresh(t + s(10_100), |_| true).is_empty(), "back at once");
        st.list.clear();
        st.fresh(t + s(11_000), |_| true);
        st.list = vec![dark(2)];
        assert_eq!(st.fresh(t + s(11_001), |_| true).len(), 1, "back much later");
        st.call = Some((dark(2), t));
        assert_eq!(st.called(t + s(5)), Some(dark(2)));
        assert_eq!(st.called(t + s(5)), None, "once");
        st.call = Some((dark(2), t));
        assert_eq!(st.called(t + s(60)), None, "the key is the map's again");
        st.call = Some((dark(1), t));
        assert_eq!(st.called(t + s(5)), None, "over meanwhile");
        let night = Alarm { why: Why::NoSun, ..dark(3) };
        for (at, n) in [(20_000, 1), (30_000, 0)] {
            st.list = vec![night];
            assert_eq!(st.fresh(t + s(at), |_| true).len(), n, "a night is told of once");
            st.list.clear();
            st.fresh(t + s(at + 1000), |_| true);
        }
        st.list = vec![dark(3)];
        assert_eq!(st.fresh(t + s(40_000), |_| true).len(), 1, "out of fuel is another matter");
    }

    #[test]
    fn what_is_said_is_one_line() {
        let p = Some("P".to_string());
        let two = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(say(&[dark(1)], "Mars", p.clone()), two("Mars has no power", "A generator is out of fuel. P: go there"));
        assert_eq!(say(&[dark(1), dark(2), dark(3)], "Mars", None), two("Mars has no power", "A generator is out of fuel. And 2 more."));
        assert_eq!(say(&[Alarm { why: Why::NoPower, ..dark(1) }], "Mars", p), two("Mars has no power", "P: go there"));
        assert_eq!(say(&[], "Mars", None), None);
    }
}
