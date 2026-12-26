//! Server: how the holder of things whose window is open does, in a line over it (`ToClient::Doing`, [draft]): what it needs next, or that it
//! works. The panel of the block looked at says as much for a machine; it is hidden while a window is open, and some of these (a mass driver
//! with no clear way, a chest no robot reaches) had it told nowhere.
use super::*;
use engine::factory::Why;
use crate::robots as robots_net;
use glam::IVec3;
use engine::robots::{self, Chest, BATTERY, REACH_M, STORE};

/// Ticks between looks while a window is open.
const EVERY: u64 = TICK_HZ as u64;

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// `s` seconds as a player counts them.
fn lasting(s: f64) -> String {
    match s {
        s if s < 60.0 => "less than a minute".into(),
        s if s < 7200.0 => plural((s / 60.0) as usize, "minute"),
        s if s < 360_000.0 => plural((s / 3600.0) as usize, "hour"),
        _ => "over 100 hours".into(),
    }
}

/// How many robots lie in `slots`.
fn robots_in(slots: &[Slot]) -> usize {
    slots.iter().flatten().filter(|s| robots::kind_of(s.item).is_some()).map(|s| s.n as usize).sum()
}

impl Server {
    /// Every player with a holder's window open is told how it does: as it opens, then once a second if that changed. `opened`: the clients
    /// whose window opened this tick.
    pub(super) fn tell_doing(&mut self, opened: &[usize]) {
        for i in 0..self.clients.len() {
            let Some(at) = self.clients[i].chest else { continue };
            let new = opened.contains(&i);
            if !new && !self.tick.is_multiple_of(EVERY) {
                continue;
            }
            let line = match self.aboard_at(at, self.clients[i].phys.pos) {
                Some((k, c)) => self.doing_aboard(k, c),
                None if self.exists(at) => self.doing(at),
                None => String::new(),
            };
            let said = (line, self.label(i, at));
            let c = &mut self.clients[i];
            if new || c.sent_doing != said {
                c.link.send(ToClient::Doing { at, line: said.0.clone(), name: said.1.clone() });
                c.sent_doing = said;
            }
        }
    }

    /// How the holder at `b` does; empty: nothing to say of it.
    pub(super) fn doing(&mut self, b: Block) -> String {
        let (k, m) = (key(b), self.world.block(b));
        // (a yard's store has no block of its own where it is kept)
        if engine::tether::is_pad(m) || self.is_store(b) {
            return self.pad_line(b);
        }
        // (an ore cart is opened by the rail it stands on, which has no window of its own)
        if BLOCKS.get(m).is_none_or(|d| d.window.as_deref() != Some("chest")) {
            return String::new();
        }
        if engine::ship::is_loader(m) {
            return self.loader_line(b);
        }
        if engine::tether::is_elevator(m) {
            return self.hold_line(b);
        }
        if engine::ship::cargo_loader(m).is_some() {
            return self.cargo_line(b);
        }
        if let Some(kind) = robots::chest(m) {
            return self.chest_reached(b, kind);
        }
        // (a mass driver asks for power only while it could throw: what keeps it from that comes first)
        if luna::is_driver(m) {
            if let Some(why) = self.cannot_throw(b) {
                return why.into();
            }
        }
        let holds_none = |s: &Server| s.chests.get(&k).is_none_or(|s| !luna::has_oxygen(s));
        let keeps_air = luna::is_habitat(m) || engine::ship::is_air(m);
        if keeps_air && holds_none(self) {
            return "Needs an oxygen tank with oxygen in it".into();
        }
        // (an air unit and a catcher work on more than half their power; a station sends robots while it has a charge for one, and
        // says itself how much it lacks)
        let share = self.elec.shares_at(k);
        let enough = (keeps_air || luna::is_catcher(m)) && share.is_some_and(|s| s > 0.5) || robots::is_station(m) && self.bots.store(b) >= BATTERY;
        if let Some((why, item)) = self.stands_still(b).filter(|w| !(enough && matches!(w.0, Why::NoPower | Why::Slow) || robots::is_station(m) && w.0 == Why::NoInput)) {
            if why == Why::NoSun {
                return engine::power::no_sun(&self.world, b);
            }
            return why.needs((item != 0).then(|| ITEMS.name(item)));
        }
        match () {
            _ if keeps_air => match self.rooms.get(&k).map(|r| r.len()) {
                Some(n) => format!("Keeps {} of room in air", plural(n, "block")),
                None if self.beside_kept(b) => "Another air unit keeps this room: this one is a spare".into(),
                None if self.finds_room(b) => "Needs a fuller oxygen tank: this room takes more than is left".into(),
                None => "Needs a closed room: shut the doors and close every gap".into(),
            },
            _ if luna::is_driver(m) => self.throws(b),
            _ if luna::is_catcher(m) => "Ready to catch what a mass driver on another world throws".into(),
            _ if robots::is_station(m) => self.station_line(b),
            _ => String::new(),
        }
    }

    /// How the holder in cell `at` of the flying ship `k` does: its life support, and a robot station, whose builder robots mend the ship.
    pub(super) fn doing_aboard(&self, k: usize, at: IVec3) -> String {
        let s = &self.ships[k];
        let Some(body) = self.world.rigid.get(s.body) else { return String::new() };
        let m = body.cell(at);
        if robots::is_station(m) {
            let patches = s.chests.iter().any(|c| items::count(&c.1, *engine::dangers::PATCH_ID) > 0);
            return match (self.has_robot(s), patches) {
                (false, _) => "Needs a builder robot: aboard it mends the ship",
                (true, false) => "Needs hull patches in a chest aboard: a builder robot closes holes with them",
                (true, true) => "A builder robot aboard mends the ship, with the hull patches in a chest",
            }
            .into();
        }
        if !engine::ship::is_air(m) {
            return String::new();
        }
        // (`Server::air_ship` looks at so many)
        let units = || s.chests.iter().filter(|c| engine::ship::is_air(body.cell(c.0))).take(ships::UNITS);
        if s.chests.iter().filter(|c| engine::ship::is_air(body.cell(c.0))).position(|c| c.0 == at).is_some_and(|n| n >= ships::UNITS) {
            return format!("Does nothing: a ship runs {} of these at the most", ships::UNITS);
        }
        if s.hurts.burnt(at) {
            return "Its wiring burnt out: mend it".into();
        }
        if !units().any(|c| c.0 == at && luna::has_oxygen(&c.1)) {
            return "Needs an oxygen tank with oxygen in it".into();
        }
        let open = |c: IVec3| engine::pipes::FACES.iter().any(|d| !body.solid(c + *d));
        if !open(at) {
            return "Walled in: leave one side of it open to the cabin".into();
        }
        let cabin = engine::ship::cabin(body, at, luna::ROOM_MAX);
        if cabin.is_empty() {
            return "Needs a closed cabin: shut the doors and close every gap, or wall it smaller".into();
        }
        // (filling it takes more than what one of them has left; before the first look at it nothing is filled)
        if s.airs.is_some() && !cabin.is_subset(&s.cabin) {
            return "Needs a fuller oxygen tank: this cabin takes more than is left".into();
        }
        // (every life support in this cabin feeds it; an empty cabin is told as one breathing it would find it)
        let feeds = |c: IVec3| engine::pipes::FACES.iter().any(|d| cabin.contains(&(c + *d)));
        let kg: f64 = units().filter(|c| !s.hurts.burnt(c.0) && feeds(c.0)).map(|c| luna::oxygen(&c.1).max(0.0)).sum();
        let inside = self.clients.iter().filter(|c| c.vitals.dead.is_none() && !c.creative && !c.spectator && ships::breathes(body, &cabin, c.phys.pos)).count();
        let each_s = inside.max(1) as f64 * luna::BREATH_KG + self.leaks(s, &cabin);
        format!("Keeps the cabin in air for {}", lasting(kg / each_s))
    }

    /// Whether robots come to the robot chest at `b`.
    fn chest_reached(&mut self, b: Block, kind: Chest) -> String {
        self.robot_nets();
        let Some(net) = self.bots.net_of(b) else {
            return format!("Needs a robot station within {REACH_M:.0} blocks");
        };
        let robots = self.at_home(net) + self.away_from(net);
        match () {
            _ if kind == Chest::Request && self.chests.get(&key(b)).is_none_or(|s| s.iter().take(robots::asks(self.world.block(b))).all(Option::is_none)) => "Put one of what you want in the top row".into(),
            _ if robots == 0 => "Needs robots: the robot stations that reach it have none".into(),
            _ => format!("Served by {}", plural(robots, "robot")),
        }
    }

    /// The robots lying in the stations of `net`.
    fn at_home(&self, net: &robots_net::Net) -> usize {
        net.stations().filter_map(|b| self.chests.get(&key(b))).map(|s| robots_in(s)).sum()
    }

    /// The robots of `net` in the air.
    fn away_from(&self, net: &robots_net::Net) -> usize {
        self.bots.set_out().filter(|from| net.reaches(from.body, self.world.block_centre(*from))).count()
    }

    /// The robots at home in the station at `b`, its store, and the robot chests they serve.
    fn station_line(&mut self, b: Block) -> String {
        if let Some(l) = self.bots.lack(key(b)) {
            return if l.item == robots::item_of(robots::Kind::Builder) { "Needs builder robots: work is laid out for them".into() } else { format!("Needs {} more {} in its chests", l.n, ITEMS.name(l.item)) };
        }
        self.robot_nets();
        let home = self.chests.get(&key(b)).map_or(0, |s| robots_in(s));
        let (chests, away) = self.bots.net_at(b).map_or((0, 0), |n| (n.chests.len(), self.away_from(n)));
        if home == 0 && away == 0 {
            return "Needs robots: put cargo robots or builder robots in it".into();
        }
        let charge = self.bots.store(b) / STORE * 100.0;
        format!("{} at home, charged {charge:.0}%, {} in reach", plural(home, "robot"), if chests == 0 { "no robot chest".into() } else { plural(chests, "robot chest") })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_is_told_in_whole_minutes_or_hours() {
        assert_eq!([20.0, 60.0, 7100.0, 7200.0, 90_000.0, 4e6].map(super::lasting), ["less than a minute", "1 minute", "118 minutes", "2 hours", "25 hours", "over 100 hours"]);
    }

    #[test]
    fn one_is_no_plural() {
        assert_eq!([0, 1, 2].map(|n| super::plural(n, "robot")), ["0 robots", "1 robot", "2 robots"]);
    }
}
