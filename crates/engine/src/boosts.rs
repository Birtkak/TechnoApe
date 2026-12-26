//! Small upgrades an ape makes for itself (`data/boosts.toml`; the developer, 2026-12-26: "small upgrades every 20 to 30 minutes"): made from what
//! is in the pack, theirs for good. The server keeps them by the player's name; the client is told its own and steps, digs and aims by the same numbers.
use crate::items::{self, Slot, ITEMS};
use crate::journal::JOURNAL;
use crate::phys;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    boost: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    title: String,
    icon: String,
    says: String,
    #[serde(default)]
    from: f64,
    each: f64,
    show: f64,
    step: Vec<StepRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRow {
    after: String,
    cost: Vec<(String, u16)>,
}

/// What an upgrade makes better: its place in `BOOSTS`, by its row's name.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hands,
    Legs,
    Reach,
    Pickup,
    Landing,
    Belly,
    Breath,
    Healing,
    Care,
}

pub const KINDS: [Kind; 9] = [Kind::Hands, Kind::Legs, Kind::Reach, Kind::Pickup, Kind::Landing, Kind::Belly, Kind::Breath, Kind::Healing, Kind::Care];
const NAMES: [&str; KINDS.len()] = ["hands", "legs", "reach", "pickup", "landing", "belly", "breath", "healing", "care"];

pub struct Boost {
    pub name: String,
    pub title: String,
    pub icon: u16,
    says: String,
    from: f64,
    each: f64,
    show: f64,
    pub steps: Vec<Step>,
}

pub struct Step {
    /// The journal's entry that has to be done first.
    pub after: usize,
    pub cost: Vec<(u16, u16)>,
}

/// The most steps of one upgrade.
pub const MOST: usize = 6;

impl Boost {
    /// What `n` steps of it come to, in the player's words; with none, what it is without.
    pub fn says(&self, n: u8) -> String {
        let v = self.from + n as f64 * self.each * self.show;
        // (whole numbers without a point, the rest as short as they are)
        let v = (v * 100.0).round() / 100.0;
        self.says.replace("{}", &v.to_string())
    }
}

fn parse(text: &str) -> Result<Vec<Boost>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/boosts.toml: {e}"))?;
    if f.boost.len() != NAMES.len() || f.boost.iter().zip(NAMES).any(|(b, n)| b.name != n) {
        return Err(format!("data/boosts.toml: the upgrades are {NAMES:?}, in this order"));
    }
    f.boost
        .into_iter()
        .map(|r| {
            let bad = |why: &str| format!("data/boosts.toml: '{}': {why}", r.name);
            let item = |n: &str| ITEMS.named(n).ok_or_else(|| bad(&format!("no item '{n}'")));
            if !(r.each > 0.0 && r.each <= 100.0 && r.show > 0.0 && r.from >= 0.0) || !r.says.contains("{}") {
                return Err(bad("each and show over 0, and {} in what it says"));
            }
            if r.step.is_empty() || r.step.len() > MOST {
                return Err(bad("1 to 6 steps"));
            }
            let steps = r
                .step
                .iter()
                .map(|s| {
                    let after = JOURNAL.index(&s.after).filter(|&k| JOURNAL.entries[k].main).ok_or_else(|| bad(&format!("'{}' is no main entry of the journal", s.after)))?;
                    let cost = s.cost.iter().map(|(n, k)| Ok((item(n)?, *k))).collect::<Result<Vec<_>, String>>()?;
                    let once = cost.iter().enumerate().all(|(i, c)| cost[..i].iter().all(|o| o.0 != c.0));
                    if cost.is_empty() || cost.len() > 4 || !once || cost.iter().any(|&(i, n)| n == 0 || n > ITEMS.stack(i).max(1)) {
                        return Err(bad("a step costs one to four kinds of thing, a stack of each at most"));
                    }
                    Ok(Step { after, cost })
                })
                .collect::<Result<Vec<_>, String>>()?;
            if steps.windows(2).any(|w| w[0].after >= w[1].after) {
                return Err(bad("its steps come one after another along the journal"));
            }
            Ok(Boost { icon: item(&r.icon)?, name: r.name, title: r.title, says: r.says, from: r.from, each: r.each, show: r.show, steps })
        })
        .collect()
}

pub static BOOSTS: LazyLock<Vec<Boost>> = LazyLock::new(|| parse(include_str!("../../../data/boosts.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The steps of each upgrade a player has, in `KINDS`' order; none has none.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Boosts([u8; KINDS.len()]);

impl Boosts {
    pub fn has(&self, k: Kind) -> u8 {
        self.0[k as usize].min(BOOSTS[k as usize].steps.len() as u8)
    }

    /// The step of `k` to be had next; None: it has them all.
    pub fn next(&self, k: Kind) -> Option<&'static Step> {
        BOOSTS[k as usize].steps.get(self.has(k) as usize)
    }

    pub fn add(&mut self, k: Kind) {
        self.0[k as usize] = (self.has(k) + 1).min(BOOSTS[k as usize].steps.len() as u8);
    }

    /// The steps had and all there are.
    pub fn count(&self) -> (usize, usize) {
        (KINDS.iter().map(|k| self.has(*k) as usize).sum(), BOOSTS.iter().map(|b| b.steps.len()).sum())
    }

    /// The upgrade to go for now, of those whose entry of the journal is `done`: one whose things are all in `slots`, else the one that has been open
    /// longest.
    pub fn goal(&self, done: impl Fn(usize) -> bool, slots: &[Slot]) -> Option<Kind> {
        let mut open: Vec<(usize, Kind)> = KINDS.iter().filter_map(|&k| Some((self.next(k)?.after, k))).filter(|x| done(x.0)).collect();
        open.sort_by_key(|x| x.0);
        open.iter().find(|x| self.next(x.1).is_some_and(|s| affords(slots, &s.cost))).or(open.first()).map(|x| x.1)
    }

    /// What one who starts with these entries of the journal `done` has made (`/start`): all that is open by then but the last three steps.
    pub fn on_the_way(done: impl Fn(usize) -> bool) -> Boosts {
        let mut open: Vec<(usize, usize)> = BOOSTS.iter().enumerate().flat_map(|(i, b)| b.steps.iter().map(move |s| (s.after, i))).filter(|x| done(x.0)).collect();
        open.sort_unstable();
        open.truncate(open.len().saturating_sub(3));
        let mut b = Boosts::default();
        open.iter().for_each(|x| b.0[x.1] += 1);
        b
    }

    /// For the save: by name, so that an upgrade may come or go.
    pub fn named(&self) -> Vec<(String, u8)> {
        KINDS.iter().filter(|k| self.has(**k) > 0).map(|&k| (NAMES[k as usize].to_string(), self.has(k))).collect()
    }

    pub fn read(v: &[(String, u8)]) -> Boosts {
        Boosts(std::array::from_fn(|i| v.iter().find(|x| x.0 == NAMES[i]).map_or(0, |x| x.1.min(BOOSTS[i].steps.len() as u8))))
    }

    /// A told one that no server of this build sends.
    pub fn fits(&self) -> bool {
        self.0.iter().zip(BOOSTS.iter()).all(|(n, b)| *n as usize <= b.steps.len())
    }

    fn by(&self, k: Kind) -> f64 {
        self.has(k) as f64 * BOOSTS[k as usize].each
    }

    /// A dig that takes `secs` as such, with these hands.
    pub fn dig(&self, secs: f32) -> f32 {
        secs / (1.0 + self.by(Kind::Hands) as f32)
    }

    /// The share the walk is faster by (`phys::Input::haste`).
    pub fn haste(&self) -> f32 {
        self.by(Kind::Legs) as f32
    }

    /// How far from the eye it digs, builds and looks at things, m.
    pub fn reach(&self) -> f64 {
        BOOSTS[Kind::Reach as usize].from + self.by(Kind::Reach)
    }

    /// How far from its feet it picks up what lies there, m.
    pub fn pickup(&self) -> f64 {
        BOOSTS[Kind::Pickup as usize].from + self.by(Kind::Pickup)
    }

    /// The fall that costs nothing, m: at the least so much that running into a wall on these legs does not hurt.
    pub fn safe_fall(&self) -> f64 {
        let run = phys::WALK * phys::SPRINT * phys::ROAD * (1.0 + self.by(Kind::Legs));
        (BOOSTS[Kind::Landing as usize].from + self.by(Kind::Landing)).max(run * run / (2.0 * phys::G))
    }

    /// The share of its hunger's drain that is left.
    pub fn hunger(&self) -> f64 {
        1.0 - self.by(Kind::Belly)
    }

    /// How many times as long as `vitals::Choke::lasts` its breath lasts.
    pub fn breath(&self) -> f64 {
        1.0 + self.by(Kind::Breath) / BOOSTS[Kind::Breath as usize].from
    }

    /// How many times as fast health comes back.
    pub fn healing(&self) -> f64 {
        1.0 + self.by(Kind::Healing)
    }

    /// Whether use number `n` of a tool costs it nothing: so many of every hundred that it lasts as much longer as it says.
    pub fn spares(&self, n: u32) -> bool {
        let share = 1.0 - 1.0 / (1.0 + self.by(Kind::Care));
        ((n as f64 + 1.0) * share + 1e-9).floor() > (n as f64 * share + 1e-9).floor()
    }
}

/// How many of `item` are held to pay with: whole ones only, as a recipe takes them (`recipes::make`; no oxygen tank breathed from).
pub fn held(slots: &[Slot], item: u16) -> u32 {
    let whole: Vec<Slot> = slots.iter().map(|s| s.filter(|s| s.item == item && s.payload == 0)).collect();
    items::count(&whole, item)
}

/// Whether all of `cost` is in the slots of an ape's own that count for making things.
pub fn affords(slots: &[Slot], cost: &[(u16, u16)]) -> bool {
    cost.iter().all(|&(i, n)| held(slots, i) >= n as u32)
}

/// Takes `cost` out of the slots, all of it or nothing.
pub fn pay(slots: &mut [Slot], cost: &[(u16, u16)]) -> bool {
    if !affords(slots, cost) {
        return false;
    }
    for &(i, n) in cost {
        // (those partly used set aside, so that `items::take` finds the whole ones)
        let used: Vec<(usize, Slot)> = slots.iter_mut().enumerate().filter(|(_, s)| s.is_some_and(|s| s.item == i && s.payload != 0)).map(|(k, s)| (k, s.take())).collect();
        items::take(slots, i, n as u32);
        used.into_iter().for_each(|(k, s)| slots[k] = s);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Boosts {
        Boosts(std::array::from_fn(|i| BOOSTS[i].steps.len() as u8))
    }

    #[test]
    fn a_step_makes_its_own_thing_better_and_says_how_much() {
        let mut b = Boosts::default();
        assert_eq!((b.dig(1.0), b.haste(), b.reach(), b.pickup(), b.safe_fall(), b.hunger(), b.breath(), b.healing()), (1.0, 0.0, 8.0, 1.5, 3.0, 1.0, 1.0, 1.0), "none: as before");
        KINDS.iter().for_each(|k| b.add(*k));
        assert!((b.dig(1.15) - 1.0).abs() < 1e-6 && b.reach() == 9.0 && b.pickup() == 2.0 && b.hunger() == 0.9 && b.breath() == 1.5 && b.healing() == 1.25);
        let says: Vec<String> = BOOSTS.iter().map(|x| x.says(1)).collect();
        assert_eq!(says, ["Dig 15 % faster", "Walk 6 % faster", "Reach 9 blocks", "Pick-up 2 blocks", "Fall 4.5 blocks unhurt", "Hunger 10 % slower", "Hold breath 45 s", "Heal 25 % faster", "Last 25 % longer"]);
        assert_eq!(BOOSTS[Kind::Breath as usize].from, crate::vitals::Choke::Water.lasts(), "what it says is what it is");
        assert_eq!(BOOSTS[Kind::Landing as usize].from, crate::vitals::SAFE_FALL);
        // (no step past the last)
        (0..20).for_each(|_| KINDS.iter().for_each(|k| b.add(*k)));
        assert!(b == all() && KINDS.iter().all(|k| b.next(*k).is_none()) && b.count().0 == b.count().1);
        assert!(b.reach() + 1.0 < crate::net::REACH - 2.0, "the server's own reach is measured from the feet");
    }

    /// A run into a wall never hurts, however quick the legs.
    #[test]
    fn quick_legs_do_not_break_on_a_wall() {
        for n in 0..=MOST as u8 {
            let b = Boosts::read(&[("legs".into(), n)]);
            let run = phys::WALK * phys::SPRINT * phys::ROAD * (1.0 + b.haste() as f64);
            assert_eq!(crate::vitals::impact_past(run, b.safe_fall()), 0, "{n} steps: {run} m/s");
        }
    }

    #[test]
    fn a_tool_lasts_as_much_longer_as_it_says() {
        let b = Boosts::read(&[("care".into(), 2)]);
        let worn = (0..1500).filter(|n| !b.spares(*n)).count();
        assert!((999..=1001).contains(&worn), "half as long again: {worn}");
        assert!((0..100).all(|n| !Boosts::default().spares(n)));
    }

    #[test]
    fn they_are_kept_by_name_and_what_no_build_knows_is_dropped() {
        let b = Boosts::read(&[("reach".into(), 2), ("tail".into(), 3), ("breath".into(), 200)]);
        assert_eq!((b.has(Kind::Reach), b.has(Kind::Breath), b.count().0), (2, 3, 5));
        assert_eq!(Boosts::read(&b.named()), b);
        assert!(b.fits() && !Boosts([9; KINDS.len()]).fits());
    }

    #[test]
    fn only_whole_things_pay() {
        let tank = ITEMS.named("oxygen tank").unwrap();
        let breathed = Some(items::Stack { payload: 5, ..items::Stack::new(tank, 1) });
        let mut slots: Vec<Slot> = vec![None; items::APE_SLOTS];
        slots[0] = breathed;
        assert!(!affords(&slots, &[(tank, 1)]) && !pay(&mut slots, &[(tank, 1)]));
        slots[1] = Some(items::Stack::new(tank, 1));
        assert!(pay(&mut slots, &[(tank, 1)]));
        assert_eq!(slots[..2], [breathed, None]);
    }

    /// The goal is one that can be made at once, else the one open longest; none before its page of the journal is done.
    #[test]
    fn the_next_one_to_go_for_is_one_that_can_be_made() {
        let b = Boosts::default();
        assert_eq!(b.goal(|_| false, &[]), None);
        let upto = |n: &str| { let k = JOURNAL.index(n).unwrap(); move |e: usize| e <= k };
        assert_eq!(b.goal(upto("iron-tools"), &[]), Some(Kind::Hands));
        let held: Vec<Slot> = b.next(Kind::Legs).unwrap().cost.iter().map(|&(i, n)| Some(items::Stack::new(i, n))).collect();
        assert_eq!(b.goal(upto("iron-tools"), &held), Some(Kind::Legs));
        assert_eq!(b.goal(upto("copper-tools"), &held), Some(Kind::Hands), "not open yet");
    }
}
