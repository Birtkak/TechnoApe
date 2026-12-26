//! What the pinned recipes still take out of the world: their parts, the parts' parts and so on down to ore, logs and what else no
//! recipe makes, less what is held on the way.
use crate::book::{alike, by_bits, finds_only, takes_of, way_card, Take};
use crate::inventory::Card;
use engine::recipes::{Work, RECIPES};
use std::collections::HashMap;

/// What is still to be found, and whether some part is still to be made of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Gather {
    /// Each item no recipe makes, and how many more of it, the most first.
    pub find: Vec<(u16, u32)>,
    /// A part a recipe takes is made by a recipe itself and not held: `find` says more than the recipe's own list.
    pub parts: bool,
}

struct Walk<'a> {
    /// What is held and not yet counted on, with what a make gives beyond what was asked.
    spare: HashMap<u16, u32>,
    ways: &'a mut HashMap<u16, Option<Card>>,
    /// The items being made up the line: one that goes into itself is found there.
    open: Vec<u16>,
    find: Vec<(u16, u32)>,
}

impl Walk<'_> {
    fn use_up(&mut self, any: &[u16], n: u32) -> u32 {
        any.iter().fold(n, |left, i| {
            let s = self.spare.entry(*i).or_default();
            let k = left.min(*s);
            *s -= k;
            left - k
        })
    }

    /// Takes `t` out of what is spare, and has the rest of it made or found; whether some of it is to be made.
    fn take(&mut self, t: &Take) -> bool {
        if t.once {
            // (a tool serves every make: held or made for one, it stays)
            if t.any.iter().any(|i| self.spare.get(i).is_some_and(|n| *n > 0)) {
                return false;
            }
            let made = self.get(t.any[0], t.n);
            *self.spare.entry(t.any[0]).or_default() += t.n;
            return made;
        }
        let left = self.use_up(&t.any, t.n);
        left > 0 && self.get(t.any[0], left)
    }

    /// `n` more of `item` to find.
    fn look_for(&mut self, item: u16, n: u32) {
        match self.find.iter_mut().find(|f| f.0 == item) {
            Some(f) => f.1 += n,
            None if n > 0 => self.find.push((item, n)),
            None => {}
        }
    }

    /// Makes by `v` out of what is spare towards `left` of `item`; how many are left then.
    fn held_into(&mut self, v: &Work, item: u16, left: u32) -> u32 {
        let have = self.spare.get(&v.input.0).copied().unwrap_or(0) / (v.input.1 as u32).max(1);
        let makes = left.div_ceil(each(v, item)).min(have);
        if makes == 0 {
            return left;
        }
        self.use_up(&[v.input.0], makes * v.input.1 as u32);
        left - self.made(v, item, makes, left)
    }

    fn get(&mut self, item: u16, n: u32) -> bool {
        let way = *self.ways.entry(item).or_insert_with(|| way_card(item));
        let Some(card) = way.filter(|_| !self.open.contains(&item)) else {
            self.look_for(item, n);
            return false;
        };
        // (another ore of the same metal in the pack does as well: hematite where the recipe shown takes bog iron)
        let mut left = n;
        if let Card::Work(k) = card {
            for v in alike(&RECIPES.works[k]).filter(|v| v.input.0 != item && each(v, item) > 0) {
                left = self.held_into(v, item, left);
            }
            // (then by way of nuggets, of the gravel or bog iron that is held, or that the pick in the pack alone finds)
            for (u, v) in by_bits(&RECIPES.works[k]).filter(|(_, v)| each(v, item) > 0) {
                let short = (left.div_ceil(each(v, item)) * v.input.1 as u32).saturating_sub(self.spare.get(&v.input.0).copied().unwrap_or(0));
                let (all, one) = (short.div_ceil(u.out.1 as u32), u.input.1.max(1) as u32);
                let have = self.spare.get(&u.input.0).copied().unwrap_or(0) / one;
                let makes = if finds_only(u.input.0, &|i| self.spare.get(&i).copied().unwrap_or(0)) { all } else { all.min(have) };
                if left > 0 && makes > 0 {
                    let lacks = self.use_up(&[u.input.0], makes * one);
                    self.look_for(u.input.0, lacks);
                    self.made(u, v.input.0, makes, 0);
                    left = self.held_into(v, item, left);
                }
            }
            if left == 0 {
                return true;
            }
        }
        let makes = match card {
            Card::Craft(k) => left.div_ceil(RECIPES.rows[k].out.1.max(1) as u32),
            Card::Work(k) => left.div_ceil(each(&RECIPES.works[k], item).max(1)),
        };
        self.open.push(item);
        for t in takes_of(card, makes) {
            self.take(&t);
        }
        self.open.pop();
        match card {
            Card::Craft(k) => *self.spare.entry(item).or_default() += makes * RECIPES.rows[k].out.1.max(1) as u32 - left,
            Card::Work(k) => _ = self.made(&RECIPES.works[k], item, makes, left),
        }
        true
    }

    /// So many makes of `w` done, up to `want` of `item` out of them used: the rest of it, what comes out beside it and the emptied tanks are
    /// spare. How many were used.
    fn made(&mut self, w: &Work, item: u16, makes: u32, want: u32) -> u32 {
        for (i, k) in w.outputs().chain(w.leaves.map(|l| (l, 1))) {
            *self.spare.entry(i).or_default() += makes * k as u32;
        }
        want - self.use_up(&[item], want)
    }
}

/// How many of `item` a make of `w` gives, as what it is for or beside it.
fn each(w: &Work, item: u16) -> u32 {
    w.outputs().chain(w.leaves.map(|l| (l, 1))).filter(|o| o.0 == item).map(|o| o.1 as u32).sum()
}

/// What a recipe makes, and how many a make.
pub(crate) fn gives(c: Card) -> (u16, u16) {
    match c {
        Card::Craft(k) => RECIPES.rows[k].out,
        Card::Work(k) => RECIPES.works[k].out,
    }
}

impl Gather {
    /// What so many makes of each recipe still take, with `held` in the pack. The fires' fuel is not counted.
    pub fn of(makes: &[(Card, u32)], held: &[(u16, u32)]) -> Gather {
        let mut ways = HashMap::new();
        let mut w = Walk { spare: HashMap::new(), ways: &mut ways, open: Vec::new(), find: Vec::new() };
        held.iter().for_each(|(i, n)| *w.spare.entry(*i).or_default() += n);
        let mut parts = false;
        for &(card, n) in makes.iter().filter(|m| m.1 > 0) {
            // (what it makes is not made to make itself)
            w.open.push(gives(card).0);
            for t in takes_of(card, n) {
                parts |= w.take(&t);
            }
            w.open.pop();
            // (what the pinned work itself leaves beside what it is for serves the next)
            if let Card::Work(k) = card {
                let v = &RECIPES.works[k];
                v.also.iter().copied().chain(v.leaves.map(|l| (l, 1))).for_each(|(i, k)| *w.spare.entry(i).or_default() += n * k as u32);
            }
        }
        w.find.sort_by_key(|f| std::cmp::Reverse(f.1));
        Gather { find: w.find, parts }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::items::ITEMS;

    fn item(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    fn of(what: &str, makes: u32, held: &[(&str, u32)]) -> (Vec<(&'static str, u32)>, bool) {
        let held: Vec<_> = held.iter().map(|(n, k)| (item(n), *k)).collect();
        let g = Gather::of(&[(way_card(item(what)).unwrap(), makes)], &held);
        (g.find.iter().map(|(i, n)| (ITEMS.name(*i), *n)).collect(), g.parts)
    }

    #[test]
    fn a_recipe_is_followed_down_to_what_the_world_gives() {
        assert_eq!(of("workbench", 1, &[]), (vec![("flint", 2), ("log", 2)], false), "its own list says it all");
        let (chest, parts) = of("chest", 1, &[]);
        assert!(parts && chest.contains(&("log", 2)) && chest.contains(&("malachite rubble", 2)), "{chest:?}");
        // what a make gives beyond the need serves the next: never more for two together than for two apart
        let (two, _) = of("chest", 2, &[]);
        let n = |v: &[(&str, u32)], i: &str| v.iter().find(|x| x.0 == i).map_or(0, |x| x.1);
        assert!(two.iter().all(|&(i, k)| k <= 2 * n(&chest, i)) && n(&two, "log") > n(&chest, "log"), "{two:?}");
    }

    #[test]
    fn what_is_held_is_taken_off_at_every_step() {
        // the parts of the recipe itself held: nothing more to find or to make
        let chest = way_card(item("chest")).unwrap();
        let parts: Vec<_> = takes_of(chest, 1).iter().map(|t| (t.any[0], t.n)).collect();
        assert_eq!(Gather::of(&[(chest, 1)], &parts), Gather::default());
        // the raw things held: no more to find, but parts to make
        let raw = Gather::of(&[(chest, 1)], &[]).find;
        assert_eq!(Gather::of(&[(chest, 1)], &raw), Gather { find: vec![], parts: true });
        // one of them short
        let mut less = raw.clone();
        less[0].1 -= 1;
        assert_eq!(Gather::of(&[(chest, 1)], &less).find, [(raw[0].0, 1)]);
        // a second pin does not count on what the first uses up
        assert!(!Gather::of(&[(chest, 1), (chest, 1)], &raw).find.is_empty());
    }

    #[test]
    fn what_comes_out_beside_another_thing_is_counted_once() {
        let g = |n: u32| {
            let mut ways = HashMap::new();
            let mut w = Walk { spare: HashMap::new(), ways: &mut ways, open: Vec::new(), find: Vec::new() };
            w.take(&Take { any: vec![item("depleted uranium")], n, once: false });
            (w.find.clone(), w.spare.get(&item("depleted uranium")).copied().unwrap_or(0), w.spare.get(&item("enriched uranium")).copied().unwrap_or(0))
        };
        // one make gives seven of it and one enriched
        let (one, spare, rich) = g(7);
        assert_eq!((spare, rich), (0, 1), "{one:?}");
        assert_eq!(g(3).1, 4);
        assert_eq!(g(1).0, one, "one make either way");
        assert!(g(8).0[0].1 > one[0].1);
    }

    #[test]
    fn another_ore_of_the_same_metal_in_the_pack_does_as_well() {
        let (none, _) = of("steel ingot", 1, &[]);
        assert!(!none.is_empty());
        assert_eq!(of("steel ingot", 1, &[("hematite rubble", 4)]), (vec![], true));
        // (by way of nuggets too: three bog iron an ingot, less what nuggets there are)
        let ingots = |held: &[(&str, u32)]| {
            let mut ways = HashMap::new();
            let mut w = Walk { spare: held.iter().map(|(n, k)| (item(n), *k)).collect(), ways: &mut ways, open: Vec::new(), find: Vec::new() };
            let made = w.take(&Take { any: vec![item("iron ingot")], n: 3, once: false });
            (w.find.iter().map(|(i, n)| (ITEMS.name(*i), *n)).collect::<Vec<_>>(), made)
        };
        assert_eq!(ingots(&[]), (vec![("hematite rubble", 3)], true));
        assert_eq!(ingots(&[("bog iron", 9)]), (vec![], true));
        assert_eq!(ingots(&[("bog iron", 8), ("iron nugget", 3)]), (vec![], true));
        assert_eq!(ingots(&[("bog iron", 8)]), (vec![("hematite rubble", 1)], true));
        // (a flint pick and no hammer: the ore that it finds)
        assert_eq!(ingots(&[("flint pick", 1)]), (vec![("bog iron", 9)], true));
        assert_eq!(ingots(&[("flint pick", 1), ("bog iron", 2), ("iron nugget", 1), ("hematite rubble", 1)]), (vec![("bog iron", 4)], true));
        assert_eq!(ingots(&[("flint pick", 1), ("copper hammer", 1)]), ingots(&[]));
        let (chest, _) = of("chest", 1, &[("flint pick", 1)]);
        assert!(chest.contains(&("copper gravel", 18)) && !chest.iter().any(|f| f.0 == "malachite rubble"), "{chest:?}");
        // a pack with too little of it: the rest is still to be found
        let (more, _) = of("steel ingot", 6, &[]);
        let (less, _) = of("steel ingot", 6, &[("hematite rubble", 4)]);
        let n = |v: &[(&str, u32)]| v.iter().map(|x| x.1).sum::<u32>();
        assert!(n(&less) < n(&more) && n(&less) > 0, "{less:?} of {more:?}");
    }

    /// The works alike make the same thing, but not all give the same beside it: one that does not is of no use for that.
    #[test]
    fn what_is_held_goes_only_into_a_work_that_gives_the_thing() {
        let mut seen = 0;
        for i in ITEMS.all() {
            let Some(Card::Work(k)) = way_card(i) else { continue };
            for v in alike(&RECIPES.works[k]).filter(|v| v.input.0 != i) {
                let mut ways = HashMap::new();
                let held = v.input.1 as u32;
                let mut w = Walk { spare: HashMap::from([(v.input.0, held)]), ways: &mut ways, open: Vec::new(), find: Vec::new() };
                w.take(&Take { any: vec![i], n: 1, once: false });
                assert!(w.spare[&v.input.0] == held || w.find.is_empty(), "{} used up for {} and nothing made", ITEMS.name(v.input.0), ITEMS.name(i));
                seen += 1;
            }
        }
        assert!(seen > 20);
    }

    /// Every recipe ends, in things no recipe makes or that go into themselves, and quickly: it runs as the pack changes.
    #[test]
    fn every_recipe_comes_down_to_something() {
        let t = std::time::Instant::now();
        for i in ITEMS.all() {
            if let Some(c) = way_card(i) {
                assert!(!Gather::of(&[(c, 1)], &[]).find.is_empty(), "{}", ITEMS.name(i));
            }
        }
        assert!(t.elapsed().as_secs_f64() < 2.0, "{:?} for all", t.elapsed());
    }
}
