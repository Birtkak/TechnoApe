//! The recipe window's Plan: what making so many of an item a minute takes, machine by machine down to what comes out of the world.
use crate::inventory::{cat_of, catalysts, Card};
use engine::items::ITEMS;
use engine::power::{Kind, MACHINES};
use engine::recipes::{Work, RECIPES};

/// The amounts a minute its buttons step through.
const AMOUNTS: [u32; 20] = [1, 2, 3, 5, 8, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240, 300, 450, 600, 900, 1200];

/// Where a step's item comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum From {
    /// `n` (not rounded) of the machine or fire `by` keep up; what else that asks for, in a few words.
    Machine { by: u16, n: f64, with: Option<With> },
    /// Out of the same machines as this other item, which has them counted.
    Beside(u16),
    /// No machine makes it.
    Hand,
    /// A machine leaves it of its fuel: a reactor its spent rods.
    Left(u16),
    World,
}

/// What a machine must have beside its inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum With {
    Crucible,
    Mould,
    /// A vacuum pump at its side.
    Pump,
    /// A sealed room with an air filter, and a vacuum pump.
    CleanRoom,
}

/// An item the product takes, and how many a minute, those that come back from other steps taken off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    pub item: u16,
    pub rate: f64,
    pub from: From,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    /// Products of the item a minute.
    pub rate: u32,
    /// The item first, each before what it takes, and what comes out of the world last.
    pub steps: Vec<Step>,
}

/// One recipe, as a machine works it: what one make gives (a container it leaves too) and takes (not its mould, which stays), and its seconds
/// in the machine `by`.
#[derive(Clone, Debug)]
struct Way {
    card: Card,
    gives: Vec<(u16, u16)>,
    takes: Vec<(u16, u16)>,
    secs: f64,
    by: Option<u16>,
    with: Option<With>,
}

fn by_card(card: Card) -> Way {
    match card {
        Card::Craft(k) => {
            let r = &RECIPES.rows[k];
            // (the plain assembler: the industrial one only makes the same faster)
            let by = RECIPES.furnaces.iter().find(|f| f.assembles);
            if let (Some(f), Some(w)) = (by, RECIPES.assembly.get(&r.name).and_then(|w| w.first())) {
                return Way { card, gives: vec![r.out], takes: w.inputs().collect(), secs: (w.secs / f.speed) as f64, by: Some(f.block), with: None };
            }
            let mut takes: Vec<(u16, u16)> = Vec::new();
            for (c, kept) in r.cells.iter().zip(&r.kept) {
                if let Some(&i) = c.as_ref().and_then(|c| c.first()).filter(|_| !kept) {
                    match takes.iter_mut().find(|t| t.0 == i) {
                        Some(t) => t.1 += 1,
                        None => takes.push((i, 1)),
                    }
                }
            }
            Way { card, gives: vec![r.out], takes, secs: 0.0, by: None, with: None }
        }
        Card::Work(k) => {
            let w = &RECIPES.works[k];
            let by = if w.crucible {
                RECIPES.furnaces.iter().find(|f| f.crucible.is_some_and(|c| c.1 >= w.heat)).map(|f| f.block)
            } else {
                catalysts(cat_of(card)).first().copied()
            };
            let speed = by.and_then(|b| RECIPES.furnace(b)).map_or(1.0, |f| if f.driven { f.speed } else { 1.0 });
            let with = match by.map(|b| ITEMS.name(b)) {
                _ if w.mould.is_some() => Some(With::Mould),
                _ if w.crucible => Some(With::Crucible),
                // (`server::cooling`: a fab in the open air spoils nearly every chip, and these stand still without a vacuum)
                Some("chip fab") => Some(With::CleanRoom),
                Some("crystal puller" | "helium extractor") => Some(With::Pump),
                _ => None,
            };
            Way { card, gives: w.outputs().chain(w.leaves.map(|l| (l, 1))).collect(), takes: w.inputs().collect(), secs: (w.secs / speed) as f64, by, with }
        }
    }
}

/// How `item` is made: as the journal says, but by a machine where that way is a hand's and a machine does it too; made by none, by the work
/// that leaves it (hydrogen of water split).
fn way(item: u16) -> Option<Way> {
    let told = crate::book::way_card(item).map(by_card);
    if told.as_ref().is_some_and(|w| w.by.is_some()) {
        return told;
    }
    // (not one that takes what the item itself is the making of: a plate melted back)
    let back = |w: &Work| w.inputs().any(|t| crate::book::way_card(t.0).is_some_and(|c| by_card(c).takes.iter().any(|y| y.0 == item)));
    let made = RECIPES.works.iter().position(|w| w.out.0 == item && !back(w));
    let left = || RECIPES.works.iter().position(|w| w.leaves == Some(item) && w.inputs().all(|i| i.0 != item));
    let work = made.or_else(|| if told.is_none() { left() } else { None }).map(|k| by_card(Card::Work(k)));
    work.filter(|w| w.by.is_some()).or(told)
}

/// `item` and all it takes, each before what it is made of, with its recipe's place in the list of recipes used; an item that goes into itself
/// by a round is taken from the world there.
fn order(item: u16) -> (Vec<(u16, Option<usize>)>, Vec<Way>) {
    #[derive(Default)]
    struct Walk {
        open: Vec<u16>,
        done: Vec<(u16, Option<usize>)>,
        ways: Vec<Way>,
    }
    fn visit(i: u16, w: &mut Walk) {
        if w.done.iter().any(|d| d.0 == i) {
            return;
        }
        w.open.push(i);
        let mine = way(i).filter(|x| !x.takes.iter().any(|t| w.open.contains(&t.0)));
        for t in mine.iter().flat_map(|x| &x.takes) {
            visit(t.0, w);
        }
        w.open.pop();
        let k = mine.map(|x| w.ways.iter().position(|o| o.card == x.card).unwrap_or_else(|| {
            w.ways.push(x);
            w.ways.len() - 1
        }));
        w.done.push((i, k));
    }
    let mut w = Walk::default();
    visit(item, &mut w);
    w.done.reverse();
    (w.done, w.ways)
}

/// How many times a minute each recipe is worked for `rate` of the first item, and how many of each item that asks for beyond what the other
/// recipes give back. One recipe's several outputs are made at once; what one step gives back (an emptied tank) another takes.
fn solve(items: &[(u16, Option<usize>)], ways: &[Way], rate: f64) -> (Vec<f64>, Vec<f64>) {
    let at = |i: u16| items.iter().position(|x| x.0 == i);
    let takes: Vec<Vec<(usize, f64)>> = ways.iter().map(|w| w.takes.iter().filter_map(|t| Some((at(t.0)?, t.1 as f64))).collect()).collect();
    let gives: Vec<Vec<(usize, f64)>> = ways.iter().map(|w| w.gives.iter().filter_map(|t| Some((at(t.0)?, t.1 as f64))).collect()).collect();
    let (mut makes, mut need) = (vec![0.0; ways.len()], vec![0.0; items.len()]);
    // (each round goes half the way to what the last one asks for: what comes back cannot make it swing)
    for _ in 0..2000 {
        need.fill(0.0);
        need[0] = rate;
        for (w, m) in makes.iter().enumerate() {
            takes[w].iter().for_each(|t| need[t.0] += m * t.1);
            gives[w].iter().filter(|g| items[g.0].1 != Some(w)).for_each(|g| need[g.0] -= m * g.1);
        }
        let mut off = 0.0f64;
        for (w, m) in makes.iter_mut().enumerate() {
            let to = gives[w].iter().filter(|g| items[g.0].1 == Some(w)).map(|g| need[g.0].max(0.0) / g.1).fold(0.0, f64::max);
            off = off.max((to - *m).abs() / (to + *m + 1e-9));
            *m = (*m + to) / 2.0;
        }
        if off < 1e-9 {
            break;
        }
    }
    (makes, need)
}

impl Plan {
    /// `rate` of `item` a minute; none asked: near what one machine makes.
    pub fn of(item: u16, rate: Option<u32>) -> Plan {
        let (items, ways) = order(item);
        let rate = rate.unwrap_or_else(|| {
            let first = items[0].1.map(|k| &ways[k]).filter(|w| w.secs > 0.0);
            let one = first.map_or(10.0, |w| w.gives.iter().find(|g| g.0 == item).map_or(1.0, |g| g.1 as f64) * 60.0 / w.secs);
            *AMOUNTS.iter().rfind(|a| **a as f64 <= one + 1e-6).unwrap_or(&AMOUNTS[0])
        });
        let (makes, need) = solve(&items, &ways, rate as f64);
        let mut steps: Vec<Step> = Vec::new();
        let mut counted: Vec<Option<u16>> = vec![None; ways.len()];
        for (&(i, k), &n) in items.iter().zip(&need) {
            // (all of it comes back from other steps, or it is only the beside of one)
            if n < 1e-6 {
                continue;
            }
            let from = match k.map(|k| (k, &ways[k])) {
                None => RECIPES.fuels.iter().find(|f| f.leaves == Some(i)).and_then(|f| f.only.first()).map_or(From::World, |b| From::Left(*b)),
                Some((_, Way { by: None, .. })) => From::Hand,
                Some((k, w)) => match (counted[k], w.by) {
                    (Some(other), _) => From::Beside(other),
                    (None, by) => {
                        counted[k] = Some(i);
                        From::Machine { by: by.unwrap_or_default(), n: makes[k] * w.secs / 60.0, with: w.with }
                    }
                },
            };
            steps.push(Step { item: i, rate: n, from });
        }
        steps.sort_by_key(|s| matches!(s.from, From::World | From::Left(_)));
        Plan { rate, steps }
    }

    /// The next amount up (`d` 1) or down (-1).
    pub fn next(&self, d: isize) -> u32 {
        if d > 0 {
            AMOUNTS.iter().copied().find(|a| *a > self.rate).unwrap_or(self.rate)
        } else {
            AMOUNTS.iter().copied().rfind(|a| *a < self.rate).unwrap_or(self.rate)
        }
    }

    /// The machines in all, and what they draw when all work, W.
    pub fn sum(&self) -> (u64, f64) {
        let each = self.steps.iter().filter_map(|s| if let From::Machine { by, n, .. } = s.from { Some((whole(n), by)) } else { None });
        each.fold((0, 0.0), |(n, w), (k, by)| {
            let watts = MACHINES.of(by).map_or(0.0, |m| if let Kind::Use { watts, .. } = m.kind { watts } else { 0.0 });
            (n + k, w + k as f64 * watts)
        })
    }
}

/// `n` machines as whole ones.
pub(crate) fn whole(n: f64) -> u64 {
    ((n - 1e-6).ceil() as u64).max(1)
}

/// How busy `n` machines' worth of work keeps the whole ones.
pub(crate) fn busy(n: f64) -> String {
    let share = 100.0 * n / whole(n) as f64;
    if share < 1.0 { "under 1 %".into() } else { format!("{share:.0} %") }
}

/// An amount a minute: 0.25, 2.5, 60.
pub(crate) fn amount(x: f64) -> String {
    let s = if x >= 99.95 { format!("{x:.0}") } else if x >= 1.0 { format!("{x:.1}") } else { format!("{x:.2}") };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// Watts in plain words.
pub(crate) fn watts(w: f64) -> String {
    if w >= 1e6 { format!("{} MW", amount(w / 1e6)) } else if w >= 1e3 { format!("{} kW", amount(w / 1e3)) } else { format!("{w:.0} W") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    /// Every item there is: its plan ends, holds each thing once, and as much of everything is made or found as is taken.
    #[test]
    fn every_plan_adds_up() {
        for &i in &ITEMS.shown {
            let p = Plan::of(i, Some(60));
            assert_eq!((p.steps[0].item, p.steps[0].rate), (i, 60.0), "{}", ITEMS.name(i));
            for (k, s) in p.steps.iter().enumerate() {
                assert!(s.rate.is_finite() && p.steps[..k].iter().all(|o| o.item != s.item), "{} in {}", ITEMS.name(s.item), ITEMS.name(i));
            }
            let (items, ways) = order(i);
            let (makes, need) = solve(&items, &ways, 60.0);
            for (&(x, k), n) in items.iter().zip(&need) {
                let sum = |of: fn(&Way) -> &Vec<(u16, u16)>| ways.iter().zip(&makes).flat_map(|(w, m)| of(w).iter().filter(|t| t.0 == x).map(move |t| t.1 as f64 * m)).sum::<f64>();
                let asked = sum(|w| &w.takes) + if x == i { 60.0 } else { 0.0 };
                let found = if k.is_none() { n.max(0.0) } else { 0.0 };
                assert!(sum(|w| &w.gives) + found >= asked * (1.0 - 1e-6), "{} in {}: {asked} asked", ITEMS.name(x), ITEMS.name(i));
            }
        }
    }

    /// (machine, how many, whole) and (rate) of `what` in the plan of `rate` `of`.
    fn step(of: &str, rate: u32, what: &str) -> (Option<(&'static str, u64)>, f64) {
        let p = Plan::of(item(of), Some(rate));
        let s = p.steps.iter().find(|s| s.item == item(what)).unwrap_or_else(|| panic!("no {what} in {of}: {p:?}"));
        (if let From::Machine { by, n, .. } = s.from { Some((ITEMS.name(by), whole(n))) } else { None }, s.rate)
    }

    /// Plans worked out by hand from data/recipes.toml.
    #[test]
    fn plans_are_those_worked_out_by_hand() {
        // a trip hammer beats 30 plates a minute, whose ingots are blown in blast furnaces
        assert_eq!(step("steel plate", 60, "steel plate"), (Some(("trip hammer", 2)), 60.0));
        assert_eq!(step("steel plate", 60, "steel ingot").0, Some(("blast furnace", 6)));
        // fifteen columns split the crude, their diesel and naphtha at once, and eight make the kerosene of it
        let p = Plan::of(item("kerosene"), Some(60));
        let columns: Vec<u64> = p.steps.iter().filter_map(|s| if let From::Machine { by, n, .. } = s.from { (ITEMS.name(by) == "refinery column").then(|| whole(n)) } else { None }).collect();
        assert_eq!((columns, step("kerosene", 60, "crude oil bucket").1.round()), (vec![8, 15], 30.0));
        assert!(p.steps.iter().any(|s| matches!(s.from, From::Beside(_))), "{p:?}");
        // hydrogen is no find: water split leaves it
        assert!(step("titanium ingot", 60, "hydrogen tank").0.is_some());
        // two of a methane rocket's tanks come back
        let n = way(item("methane rocket")).unwrap();
        assert_eq!(n.gives.iter().filter(|g| g.0 == item("empty tank")).map(|g| g.1).sum::<u16>(), 2);
        assert!(step("methane rocket", 60, "empty tank").1 < 100.0);
        assert_eq!(step("uranium rod", 1, "uranium rod").1, 1.0);
        // what it draws: a machine's watts times how many
        let q = Plan::of(item("diesel"), Some(60));
        let one = |n: &str| if let Kind::Use { watts, .. } = MACHINES.of(item(n)).unwrap().kind { watts } else { 0.0 };
        assert_eq!(q.sum(), (30, 30.0 * one("refinery column")));
    }

    /// The seconds are the game's own: machines of the engine, fed for five minutes, make what the plan says one makes.
    #[test]
    fn a_plan_s_machines_make_what_the_engine_s_do() {
        use engine::furnace::{Furnace, CRUCIBLE, INS, MOULD, OUTS};
        use engine::items::Stack;
        for name in ["beat copper plate", "saw log", "distil crude", "bronze", "cast pick head"] {
            let k = RECIPES.works.iter().position(|w| w.name == name).unwrap_or_else(|| panic!("no work {name}"));
            let (w, way) = (&RECIPES.works[k], by_card(Card::Work(k)));
            let def = RECIPES.furnace(way.by.unwrap()).unwrap();
            let mut f = Furnace { heat: def.top, burn: 1e9, flame: def.top, ..Default::default() }.whole();
            if w.crucible {
                (f.slots[CRUCIBLE], f.heat, f.flame) = (Some(Stack::new(def.crucible.unwrap().0, 1)), def.crucible.unwrap().1, def.crucible.unwrap().1);
            }
            f.slots[MOULD] = w.mould.map(|m| Stack::new(m, 1));
            let mut made = 0;
            for _ in 0..5 * 60 * 20 {
                for (s, i) in INS.into_iter().zip(w.inputs()) {
                    f.slots[s] = Some(Stack::new(i.0, i.1));
                }
                f.step(def, &RECIPES, 0.05, 1.0);
                made += OUTS.iter().filter_map(|&o| f.slots[o].take()).filter(|s| s.item == w.out.0).map(|s| s.n as u32).sum::<u32>();
            }
            let told = 5.0 * 60.0 / way.secs * w.out.1 as f64;
            assert!((made as f64 - told).abs() <= w.out.1 as f64 + told * 0.02, "{name}: {made} made, {told} told");
        }
    }

    /// One assembler's worth of conveyors is one assembler, and twice that two.
    #[test]
    fn a_machine_s_own_rate_takes_one_of_it() {
        assert_eq!(step("conveyor", 20, "conveyor").0, Some(("assembler", 1)));
        assert_eq!(step("conveyor", 45, "conveyor").0, Some(("assembler", 3)));
        let p = Plan::of(item("conveyor"), None);
        assert_eq!(p.rate, 20, "what one makes, 4 in 12 s");
        assert_eq!(p.steps.last().unwrap().from, From::World, "from the world last");
        assert!(p.next(1) > p.rate && p.next(-1) < p.rate);
    }

    /// What a hand and a machine both make, the machine does here.
    #[test]
    fn a_machine_goes_before_the_hand() {
        assert_eq!(step("copper plate", 30, "copper plate").0, Some(("trip hammer", 1)));
        assert_eq!(Plan::of(item("iron pick"), None).steps[0].from, From::Hand);
    }

    #[test]
    fn amounts_read_short() {
        assert_eq!([0.25, 2.5, 60.0, 100.0, 1234.4].map(amount), ["0.25", "2.5", "60", "100", "1234"]);
        assert_eq!([60.0, 4800.0, 1.5e6].map(watts), ["60 W", "4.8 kW", "1.5 MW"]);
        assert_eq!([0.001, 0.5, 3.0].map(busy), ["under 1 %", "50 %", "100 %"]);
        assert_eq!([0.2, 1.0, 1.01].map(whole), [1, 1, 2]);
    }
}
