//! What the machines of each body made and used of every item over time ([draft], the Factory view's graph): ten minutes, an hour and ten hours in
//! `POINTS` points each, and all of it since the world began. Saved with the world (`Save::named`).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// The points of a span.
pub const POINTS: usize = 60;
/// The seconds a point of each span holds.
pub const SPANS: [u32; 3] = [10, 60, 600];

/// Stands for power among the items: its line counts kJ.
pub const POWER: u16 = crate::blocks::AIR;

/// Made and used.
pub type Moved = (u32, u32);

/// The last points of a span: the newest is point `at`, still filling.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Ring {
    at: u64,
    v: VecDeque<Moved>,
}

impl Ring {
    fn add(&mut self, at: u64, n: Moved) {
        let gone = at.saturating_sub(self.at);
        if gone > POINTS as u64 {
            self.v.clear();
        } else if !self.v.is_empty() {
            self.v.extend((0..gone).map(|_| (0, 0)));
        }
        self.at = at;
        if self.v.is_empty() {
            self.v.push_back((0, 0));
        }
        while self.v.len() > POINTS + 1 {
            self.v.pop_front();
        }
        let e = self.v.back_mut().expect("just filled");
        (e.0, e.1) = (e.0.saturating_add(n.0), e.1.saturating_add(n.1));
    }

    /// The `POINTS` points before point `now`, the oldest first.
    fn before(&self, now: u64) -> Vec<Moved> {
        let of = |p: u64| (self.at.checked_sub(p)).and_then(|k| self.v.len().checked_sub(1 + k as usize)).map_or((0, 0), |k| self.v[k]);
        (0..POINTS as u64).map(|k| (now + k).checked_sub(POINTS as u64).filter(|p| *p <= self.at).map_or((0, 0), of)).collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Line {
    ever: (u64, u64),
    spans: [Ring; SPANS.len()],
}

/// What is told of one item: all made and used, and each span's points, the oldest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub item: u16,
    pub ever: (u64, u64),
    pub spans: [Vec<Moved>; SPANS.len()],
}

impl Graph {
    pub fn fits(&self) -> bool {
        (self.item == POWER || crate::items::ITEMS.known(self.item)) && self.spans.iter().all(|s| s.len() == POINTS)
    }
}

/// Every item's line by body and item, and the seconds counted so far (the world's own clock may be set, this only goes on).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Output {
    secs: u64,
    lines: BTreeMap<(u16, u16), Line>,
}

impl Output {
    /// `secs` seconds have gone by in which each body and item moved so much.
    pub fn turn(&mut self, secs: u32, moved: impl Iterator<Item = ((u16, u16), Moved)>) {
        for (k, n) in moved {
            let l = self.lines.entry(k).or_default();
            (l.ever.0, l.ever.1) = (l.ever.0.saturating_add(n.0 as u64), l.ever.1.saturating_add(n.1 as u64));
            for (r, s) in l.spans.iter_mut().zip(SPANS) {
                r.add(self.secs / s as u64, n);
            }
        }
        self.secs = self.secs.saturating_add(secs as u64);
    }

    pub fn graph(&self, body: u16, item: u16) -> Graph {
        let none = Line::default();
        let l = self.lines.get(&(body, item)).unwrap_or(&none);
        // (the point still filling comes last, as much as it will hold at this pace: else a new factory shows nothing for ten minutes)
        let span = |k: usize| {
            let (each, gone) = (SPANS[k] as u64, self.secs % SPANS[k] as u64);
            let mut v = l.spans[k].before(self.secs.div_ceil(each));
            if let Some(m) = v.last_mut().filter(|_| gone > 0) {
                let whole = |n: u32| (n as u64 * each / gone).min(u32::MAX as u64) as u32;
                *m = (whole(m.0), whole(m.1));
            }
            v
        };
        Graph { item, ever: l.ever, spans: std::array::from_fn(span) }
    }

    /// The items the machines of `body` ever moved, the most made first.
    pub fn items(&self, body: u16) -> Vec<u16> {
        let mut v: Vec<_> = self.lines.range((body, 0)..=(body, u16::MAX)).filter(|(k, _)| k.1 != POWER).map(|(k, l)| (std::cmp::Reverse(l.ever.0.max(l.ever.1)), k.1)).collect();
        v.sort_unstable();
        v.into_iter().map(|e| e.1).collect()
    }

    /// All that was ever made on every body.
    pub fn all(&self) -> u64 {
        self.lines.iter().filter(|(k, _)| k.1 != POWER).map(|(_, l)| l.ever.0).sum()
    }

    /// What each item came to on every body together: all made less all that machines used of it.
    pub fn kept(&self) -> BTreeMap<u16, i64> {
        let mut v = BTreeMap::new();
        for (k, l) in self.lines.iter().filter(|(k, _)| k.1 != POWER) {
            *v.entry(k.1).or_default() += l.ever.0 as i64 - l.ever.1 as i64;
        }
        v
    }

    /// As it is saved: points too old to be shown left out; nothing where nothing was made.
    pub fn file(&self) -> Output {
        if self.lines.is_empty() {
            return Output::default();
        }
        let mut o = self.clone();
        for l in o.lines.values_mut() {
            for (r, s) in l.spans.iter_mut().zip(SPANS) {
                if self.secs / s as u64 > r.at + POINTS as u64 {
                    *r = Ring::default();
                }
            }
        }
        o
    }

    /// A saved one checked: its items as `now` has them (None: gone), its bodies below `bodies`, its points no more and no later than they can be.
    pub fn check(&mut self, bodies: usize, now: impl Fn(u16) -> Option<u16>) {
        let secs = self.secs;
        self.lines = std::mem::take(&mut self.lines)
            .into_iter()
            .filter(|((b, _), l)| (*b as usize) < bodies && l.spans.iter().zip(SPANS).all(|(r, s)| r.v.len() <= POINTS + 1 && r.at <= secs / s as u64))
            .filter_map(|((b, i), l)| Some(((b, if i == POWER { i } else { now(i)? }), l)))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u32 = crate::factory::BUCKET_S;

    fn run(o: &mut Output, turns: u32, n: Option<Moved>) {
        (0..turns).for_each(|_| o.turn(S, n.map(|n| ((0, 7), n)).into_iter()));
    }

    /// Against a list of every turn there was, kept whole: each point of each span is the sum of its own seconds, whatever came and went; the last, not over yet, at its pace so far.
    #[test]
    fn a_point_is_the_sum_of_its_seconds() {
        let (mut o, mut all) = (Output::default(), Vec::new());
        for (turns, n) in [(30, Some((3, 1))), (900, None), (500, Some((2, 0))), (7, None), (8300, Some((1, 4))), (20, None)] {
            run(&mut o, turns, n);
            all.extend((0..turns).map(|_| n.unwrap_or_default()));
            let g = o.graph(0, 7);
            for (k, s) in SPANS.iter().enumerate() {
                let each = (s / S) as usize;
                let now = all.len().div_ceil(each);
                let sum = |p: usize| {
                    let of = &all[p * each..all.len().min((p + 1) * each)];
                    let m = of.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
                    (m.0 * each as u32 / of.len() as u32, m.1 * each as u32 / of.len() as u32)
                };
                let slow: Vec<Moved> = (0..POINTS).map(|p| (now + p).checked_sub(POINTS).map_or((0, 0), sum)).collect();
                assert_eq!(g.spans[k], slow, "span {k} after {}", all.len());
            }
            assert_eq!(g.ever.0, all.iter().map(|m| m.0 as u64).sum::<u64>());
        }
        assert_eq!(o.graph(1, 7).ever, (0, 0), "another body's");
    }

    /// Saved and read it goes on as if it never stopped; items that are gone and lines no server wrote are left out.
    #[test]
    fn it_goes_on_after_a_save() {
        let mut o = Output::default();
        run(&mut o, 400, Some((3, 1)));
        o.turn(S, [((1, 9), (5, 0))].into_iter());
        run(&mut o, 200, None);
        let mut back: Output = postcard::from_bytes(&postcard::to_allocvec(&o.file()).unwrap()).unwrap();
        back.check(2, Some);
        for o in [&mut o, &mut back] {
            run(o, 3, Some((1, 1)));
        }
        assert_eq!((back.graph(0, 7), back.graph(1, 9)), (o.graph(0, 7), o.graph(1, 9)));
        assert_eq!(back.items(0), [7]);
        back.check(1, |i| (i != 7).then_some(i));
        assert!(back.lines.is_empty());
        let mut bad = o.clone();
        bad.lines.values_mut().for_each(|l| l.spans[0].at += 1 << 40);
        bad.check(2, Some);
        assert!(bad.lines.is_empty());
    }
}
