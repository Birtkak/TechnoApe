//! Server: a ship reaches another world ([draft]). A trip of minutes ended in a small card, "Landed on Mars", and its crew found out what waits outside by
//! opening the hatch. Now those aboard are told large where they are, whether anybody was there before, and what the air, the cold and the pull
//! outside do to each of them in what they wear; everyone else hears who got there (crates/client/src/liftoff.rs shows it).
use super::*;
use engine::items::Suit;
use engine::liftoff::{Check, Go, Told};
use engine::notice::{Notice, Tone};
use engine::vitals::{Harm, Level, COMFORT};
use ships::Ship;

/// A suit with less air than this is called short of it, s.
const SHORT_S: f64 = 300.0;
/// Pulls within this share of home's are not worth a line.
const SAME_PULL: f64 = 0.1;

/// What waits outside a ship that has just come down, the same for all aboard.
#[derive(Clone, Debug)]
pub(super) struct Outside {
    harms: Vec<(Harm, Level)>,
    pa: f64,
    /// As an ape feels it, C.
    felt: f64,
    /// The pull, as a share of home's.
    pull: f64,
}

/// The air out there to who wears `suit`, `payload` of it used.
fn air(o: &Outside, suit: Option<(Suit, u64)>) -> Check {
    let (go, say) = match suit {
        _ if o.harms.is_empty() => (Go::Go, "fit to breathe".into()),
        Some((s, used)) => {
            let mut left = o.harms.clone();
            vitals::suit_keeps(&s, used, o.pa, &mut left);
            let secs = items::suit_left(&s, used).0;
            if !left.is_empty() {
                (Go::No, format!("{}: only a hard suit with power holds it", what(&left)))
            } else if secs <= 0.0 {
                (Go::No, format!("{}, and your suit is empty: fill it first", what(&o.harms)))
            } else if secs < SHORT_S {
                (Go::Care, format!("{}, and your suit is almost empty: fill it first", what(&o.harms)))
            } else {
                (Go::Go, format!("{}. Your suit has some {:.0} minutes", what(&o.harms), secs / 60.0))
            }
        }
        None if o.harms.iter().any(|h| matches!(h.0, Harm::Crush | Harm::Scald)) => (Go::No, format!("{}: stay in without a hard suit", what(&o.harms))),
        None if o.harms.iter().any(|h| h.1 == Level::Deadly) => (Go::No, format!("{}: put on a space suit first", what(&o.harms))),
        None => (Go::Care, format!("{}: a space suit helps", what(&o.harms))),
    };
    Check::new("Air", go, say)
}

/// The worst of these harms in a few words.
fn what(harms: &[(Harm, Level)]) -> &'static str {
    let is = |h: Harm| harms.iter().any(|x| x.0 == h);
    if is(Harm::Vacuum) {
        "next to none"
    } else if is(Harm::Scald) && is(Harm::Crush) {
        "it cooks and crushes"
    } else if is(Harm::Scald) {
        "it burns the skin"
    } else if is(Harm::Crush) {
        "it crushes"
    } else if is(Harm::NoO2) {
        "no oxygen in it"
    } else if is(Harm::LowO2) {
        "too thin"
    } else {
        "not fit to breathe"
    }
}

/// The heat or cold out there to who wears `suit`; nothing said of a mild day. `bare`: the air keeps them in anyway, so no more than how it feels.
fn heat(o: &Outside, suit: Option<(Suit, u64)>, warmth: f64, bare: bool) -> Option<Check> {
    let (cold, hot) = (o.felt < COMFORT.0 - warmth, o.felt > COMFORT.1);
    if !cold && !hot {
        return None;
    }
    let on = suit.is_some_and(|(s, used)| items::suit_left(&s, used).1 > 0.0 && if cold { s.heater > 0.0 } else { s.cooler > 0.0 });
    let (name, todo) = if cold { ("Cold", "dress warmly, or don't stay long") } else { ("Heat", "don't stay long") };
    // (whole degrees, and no "-0")
    let felt = format!("feels like {} °C", o.felt.round() as i64);
    if bare {
        return Some(Check::new(name, Go::Care, felt));
    }
    let say = if on { "your suit keeps it off while its battery lasts" } else { todo };
    Some(Check::new(name, if on { Go::Go } else { Go::Care }, format!("{felt}: {say}")))
}

/// What the pull out there does to a jump and a fall; nothing where it is much as at home.
fn pull(o: &Outside, home: &str) -> Option<Check> {
    let k = o.pull;
    if (k - 1.0).abs() < SAME_PULL {
        return None;
    }
    let what = if k > 1.0 { "you jump lower, fall harder" } else if k < 0.05 { "one jump carries you far" } else { "you jump higher, fall softer" };
    Some(Check::new("Weight", if k > 1.0 { Go::Care } else { Go::Go }, format!("{} of {home}'s: {what}", percent(k))))
}

fn percent(k: f64) -> String {
    if k < 0.01 { "under 1%".into() } else { format!("{:.0}%", k * 100.0) }
}

impl Server {
    /// What waits outside at `p`, asked before the ship's blocks stand there and shelter it.
    pub(super) fn outside(&self, p: DVec3) -> Outside {
        let live = tick::felt_live(&self.world, skies::Skies { home: self.weather.as_ref(), others: &self.airs }, p);
        let felt = self.world.felt(p, live);
        // (a world without air is no pressure at all: its cells answer with home's)
        let (pa, mix, smoke) = if self.world.rows[self.world.nearest(p)].gases.is_some() { self.open_air(p) } else { (0.0, [0.0; 4], 0.0) };
        let mut harms = vitals::harms(pa, mix, smoke, true);
        let molar: f64 = (0..4).map(|k| mix[k] * engine::gas::SPECIES[k].molar).sum();
        harms.extend(vitals::scald(felt.air, pa * molar / (8.314 * (felt.air + 273.15).max(1.0))).map(|l| (Harm::Scald, l)));
        let home = &self.world.bodies[0];
        let g = self.world.gravity(home.centre + DVec3::Z * home.radius).length().max(0.01);
        Outside { harms, pa, felt: felt.temp, pull: self.world.gravity(p).length() / g }
    }

    /// Whether the open air over `bed` kills who wakes there with nothing on, and whether a room, a ship or a station keeps better air round it.
    pub(super) fn bed_air(&self, bed: Block) -> (bool, bool) {
        // (by the free cell over it: deep in a small world the cells are thin, and the eyes of who stands on it touch the roof)
        let over = Block { pos: bed.pos + glam::IVec3::Z, ..bed };
        let eye = self.world.block_centre(over);
        let kept = self.world.rooms.contains(&over) || self.room_waits(over) || self.ship_air(eye) || self.yard_air(eye) || self.in_station(eye).is_some_and(|s| s.0);
        (self.outside(eye).harms.iter().any(|h| h.1 == Level::Deadly), kept)
    }

    /// What one is told who makes `bed` its home.
    pub(super) fn home_line(&self, bed: Block) -> &'static str {
        match self.bed_air(bed) {
            (true, false) => "This is your home now, but there is no air to breathe: you wake here only once a room keeps some",
            _ => "This is your home now: you wake here if you die",
        }
    }

    /// Whether nobody of this world has been at body `b` yet, on its `ground` or no nearer than round it: no ship was noted there, and no journal, here or away, knows
    /// it (worlds of before the note).
    pub(super) fn untrodden(&self, b: usize, ground: bool) -> bool {
        use engine::journal::{Place, JOURNAL};
        let place = Place::Body(b);
        !self.reached.contains(&(self.world.rows[b].name.clone(), ground)) && !self.clients.iter().any(|c| JOURNAL.knows(&c.journal, place)) && !self.absent.values().any(|a| JOURNAL.knows(&JOURNAL.load(&a.journal), place))
    }

    /// Ship `s` comes to body `to` from another, its trip over: whether it is the first ever is found now, while no journal of its own crew says so yet.
    pub(super) fn came(&self, s: &mut Ship, to: usize) {
        s.came = Some(ships::Came { to: to as u16, first: to != 0 && self.untrodden(to, false), first_down: to != 0 && self.untrodden(to, true) });
    }

    /// The crew of ship `s`, and of the small ships that stand on it, has reached body `b`: told large to each of them, and in a card to everyone else. `outside`: what
    /// waits there, on the ground, and whether its fuel takes it home (`way_home`); without it the ship circles there, and `why` says why.
    pub(super) fn arrived(&mut self, s: &mut Ship, b: usize, outside: Option<(&Outside, Option<Check>)>, why: &str) {
        let came = s.came.take().filter(|c| c.to as usize == b);
        let on = |o: &Ship| o.aboard.is_some_and(|a| a.host == s.body);
        let crew: BTreeMap<u32, String> = std::iter::once(&*s).chain(self.ships.iter().filter(|o| on(o))).flat_map(|s| self.crew(s)).map(|c| (c.player.id, c.player.name.clone())).collect();
        // (a ship that flew on without its people is nobody's arrival)
        if crew.is_empty() {
            return;
        }
        let (name, home) = (self.world.rows[b].name.clone(), self.world.rows[0].name.clone());
        let first = came.is_some_and(|c| if outside.is_some() { c.first_down } else { c.first });
        if b != 0 {
            self.reached.insert((name.clone(), false));
            if outside.is_some() {
                self.reached.insert((name.clone(), true));
            }
        }
        let line = match (first, &outside) {
            _ if b == 0 && outside.is_some() => "Welcome home".into(),
            (true, Some(_)) => "Nobody has ever landed here before you".into(),
            (true, None) => format!("Nobody has ever been here before you. {why}"),
            (false, Some(_)) => "Touchdown".into(),
            (false, None) => why.to_string(),
        };
        for c in &self.clients {
            if crew.contains_key(&c.player.id) {
                let suit = items::suit_worn(&c.slots).map(|(k, s)| (s, c.slots[k].map_or(0, |s| s.payload)));
                let list = outside.as_ref().map_or(Vec::new(), |(o, back)| {
                    let air = air(o, suit);
                    let heat = heat(o, suit, items::warmth(&c.slots), air.go == Go::No);
                    // (in creative the tanks need no filling)
                    [Some(air), heat, pull(o, &home), back.clone().filter(|_| !c.creative)].into_iter().flatten().collect()
                });
                // (at home only what is amiss)
                let list: Vec<Check> = list.into_iter().filter(|c| b != 0 || c.go != Go::Go).collect();
                c.link.send(ToClient::LiftOff(Told::Arrived { body: s.body, world: name.clone(), line: line.clone(), outside: list }));
            } else if came.is_some() {
                let who = liftoff::names(&crew.values().map(|n| if n.is_empty() { "a player" } else { n.as_str() }).collect::<Vec<_>>());
                let title = if outside.is_some() { format!("Landed on {name}") } else { format!("Arrived at {name}") };
                c.tell(Notice::new(if first { Tone::Good } else { Tone::Info }, "arrival", title, if first { format!("{who}: the first ever") } else { who }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worn(name: &str) -> Option<(Suit, u64)> {
        items::ITEMS.get(items::ITEMS.named(name).unwrap()).unwrap().suit.map(|s| (s, 0))
    }

    /// The same place is told to each by what they wear.
    #[test]
    fn what_waits_outside_is_said_by_the_suit_worn() {
        let luna = Outside { harms: vitals::harms(0.0, [0.0; 4], 0.0, true), pa: 0.0, felt: -120.0, pull: 0.166 };
        let bare = air(&luna, None);
        assert_eq!((bare.go, bare.say.as_str()), (Go::No, "next to none: put on a space suit first"));
        let suit = worn("space suit");
        assert_eq!(air(&luna, suit).go, Go::Go, "{:?}", air(&luna, suit));
        let (s, _) = suit.unwrap();
        assert_eq!(air(&luna, Some((s, items::suit_payload(&s, 60.0, s.battery_j)))).go, Go::Care, "a minute of air");
        assert_eq!(air(&luna, Some((s, items::suit_payload(&s, 0.0, s.battery_j)))).go, Go::No, "and none");
        assert_eq!(heat(&luna, suit, 0.0, false).unwrap().go, Go::Go);
        assert_eq!(heat(&luna, Some((s, items::suit_payload(&s, s.air_s, 0.0))), 0.0, false).unwrap().go, Go::Care, "a flat battery");
        assert_eq!(heat(&luna, None, 0.0, true).unwrap().say, "feels like -120 °C");
        assert!(pull(&luna, "Terra").unwrap().say.starts_with("17% of Terra's"));
        // Venus: a soft suit is not enough
        let mut mix = [0.0; 4];
        (mix[engine::gas::N2], mix[engine::gas::CO2]) = (0.035, 0.965);
        let mut harms = vitals::harms(9.2e6, mix, 0.0, true);
        harms.push((Harm::Scald, Level::Deadly));
        let venus = Outside { harms, pa: 9.2e6, felt: 460.0, pull: 0.9 };
        assert!(air(&venus, None).go == Go::No && air(&venus, suit).go == Go::No && air(&venus, worn("hard suit")).go == Go::Go, "{:?}", air(&venus, worn("hard suit")));
        // a mild day at home: nothing but the air
        let home = Outside { harms: Vec::new(), pa: 101e3, felt: 20.0, pull: 1.0 };
        assert!(air(&home, None).go == Go::Go && heat(&home, None, 0.0, false).is_none() && pull(&home, "Terra").is_none());
    }
}
