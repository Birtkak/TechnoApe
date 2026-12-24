//! The home's sea follows its water (ADR 0660 a sea that rises with its water, `engine::world::tide`): what melts, boils away or
//! is brought in moves its level. A world of generation `RISING_SEA` on; an older one's sea keeps its level.
use engine::notice::{Notice, Tone};
use super::*;
use engine::liquid::U;
use engine::world::tide::{Basin, STEPS_A_LAYER};

/// The key the tide is saved under among the reaches' water (as `liquid::POURED`: no new tail in the save).
pub(crate) const SAVED: u32 = engine::liquid::POURED - 1;

/// The home's basin and what players were last told its sea does.
pub(crate) struct Tide {
    basin: Basin,
    /// The step they were told it goes to.
    told: i32,
    /// The air's landings (`Weather::landings`) as it was last asked.
    seen: u64,
    next: Option<Next>,
}

/// A step the sea is about to go: to where, the built-on columns there were, sorted, how many of them are looked at
/// (`World::store_low`), and those it will cover.
struct Next {
    to: i32,
    cols: Vec<Col>,
    done: usize,
    low: Vec<Col>,
}

/// Built-on columns looked at a tick before the sea rises over them: some 0.4 us each, a base of 90,000 in under a second.
const LOOK: usize = 2000;

impl Tide {
    pub(crate) fn of(world: &World) -> Option<Tide> {
        let b = world.bodies.first().filter(|b| b.gen >= engine::world::RISING_SEA)?;
        Some(Tide { basin: Basin::of(b)?, told: 0, seen: 0, next: None })
    }
}

/// `k` steps of the tide in metres, as a player reads it.
fn metres(k: i32) -> String {
    format!("{:.1} m", k.abs() as f64 / STEPS_A_LAYER as f64)
}

impl Server {
    /// The units the home's sea has gained since its map was baked, with what still waits to go to the air's account.
    fn sea_gained(&self) -> Option<i64> {
        Some(self.weather.as_ref()?.sea_gained() + self.world.water.sea_extra)
    }

    /// The sea goes on towards where its water puts it: asked once as each job of the air lands, some ten seconds apart.
    pub(super) fn follow_sea(&mut self) {
        let (Some(landings), Some(t)) = (self.weather.as_ref().map(|w| w.landings), self.tide.as_mut()) else { return };
        if let Some(mut n) = t.next.take() {
            let end = (n.done + LOOK).min(n.cols.len());
            n.low.extend(self.world.store_low(0, n.to, &n.cols[n.done..end]));
            if end < n.cols.len() {
                t.next = Some(Next { done: end, ..n });
                return;
            }
            // (those given back since, and those built on since)
            self.world.store_low(0, n.to, &n.low);
            let new: Vec<Col> = self.world.built_low(0, n.to).into_iter().filter(|c| n.cols.binary_search(c).is_err()).collect();
            self.world.store_low(0, n.to, &new);
            self.world.move_tide(0, n.to);
            for c in &mut self.clients {
                c.link.send(ToClient::Tide { body: 0, steps: n.to });
            }
        }
        if std::mem::replace(&mut t.seen, landings) == landings {
            return;
        }
        let Some(units) = self.sea_gained() else { return };
        let (now, t) = (self.world.bodies[0].tide(), self.tide.as_mut().unwrap());
        let (to, end) = (t.basin.next(now, units), t.basin.step_of(units));
        if to == now {
            return;
        }
        let mut cols = self.world.built_low(0, to);
        cols.sort_unstable();
        t.next = Some(Next { to, cols, done: 0, low: Vec::new() });
        // (told before it moves, and again only when its end is another by half a layer: low ground floods)
        if (end - t.told).abs() >= STEPS_A_LAYER / 2 {
            t.told = end;
            let (rising, side) = (end > now, if end >= 0 { "over" } else { "under" });
            self.announce(Notice::new(if rising { Tone::Care } else { Tone::Info }, "sea", format!("The sea is {}", if rising { "rising" } else { "falling" }), format!("To {} {side} where it began{}", metres(end), if rising { ". Shut low rooms" } else { "" })));
        }
    }

    /// The home's sea `m` over where it first stood from the start, its water in it (`sea=`, to look at one).
    /// shortcut: not in a recording, which starts from the save or the new world.
    pub fn lay_sea(&mut self, m: f64) {
        self.sea_command(Some(&m.to_string()));
        let to = (m * STEPS_A_LAYER as f64).round() as i32;
        if self.tide.as_ref().is_some_and(|t| t.basin.step_of(self.sea_gained().unwrap_or(0)) == to) {
            let cols = self.world.built_low(0, to);
            self.world.store_low(0, to, &cols);
            self.world.move_tide(0, to);
        }
    }

    /// `/sea [m]`: water for the home's sea to stand `m` over (or under) where it first stood; it goes there by itself.
    pub(super) fn sea_command(&mut self, arg: Option<&str>) -> String {
        const USAGE: &str = "usage: /sea <m>, -60 to 20: the sea so far over or under where it first stood (0: back)";
        let (Some(units), Some(t)) = (self.sea_gained(), self.tide.as_ref()) else {
            return "this world's sea keeps its level (a new world's moves with its water)".into();
        };
        let now = self.world.bodies[0].tide();
        let Some(arg) = arg else {
            return format!("the sea stands {} {} where it first stood\n{USAGE}", metres(now), if now >= 0 { "over" } else { "under" });
        };
        let Some(m) = arg.trim_start_matches('+').trim_end_matches('m').parse::<f64>().ok().filter(|m| (engine::world::tide::LOWEST as f64..=engine::world::tide::HIGHEST as f64).contains(m)) else {
            return format!("not a level: {arg}\n{USAGE}");
        };
        let more = t.basin.units((m * STEPS_A_LAYER as f64).round() as i32) - units;
        // (water brought in from nowhere, or taken there: counted so, `water_ledger`)
        self.world.water.sea_extra += more;
        self.made += more;
        format!("{:.2e} m\u{b3} of water {} the sea: it starts to move within some ten seconds", (more as f64 / U as f64).abs(), if more >= 0 { "into" } else { "out of" })
    }
}
