//! Where a ship's cabin lets its air out: the door left open, or the fewest blocks that would close it. The launch checklist says it in words
//! (`server::liftoff`), and the drawing beside it marks the place (`client::shipcheck`).
use crate::blocks::{AIR, BLOCKS};
use crate::pipes::FACES;
use crate::rigid::Rigid;
use crate::ship;
use glam::{DVec3, IVec3};
use std::collections::{HashMap, HashSet, VecDeque};

/// The most blocks a hole is said to be; one larger is an open side.
const MOST: usize = 40;
/// A cell with this many open ways out to the edge of the ship, of its six, is outside it: a gap in a wall has one, in an upright edge two.
const OUTSIDE: usize = 3;

/// What lets the air out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// `n` doors stand open, the first of them `door`.
    Open { door: u16, n: usize },
    /// Nothing stands there.
    Hole,
    /// Block `m` stands there, and is no wall.
    Through(u16),
    /// More than `MOST` blocks are missing.
    Wide,
    /// The life support has no room round it at all.
    Bare,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Leak {
    pub why: Why,
    /// The cells of the ship's body it is at.
    pub spots: Vec<IVec3>,
}

/// The door that shuts as the block `m`, which stands open: a wall once it is shut.
fn open_door(m: u16) -> Option<u16> {
    let d = BLOCKS.get(m).filter(|d| !d.solid)?;
    d.opens.filter(|o| BLOCKS.solid(*o))
}

fn within(b: &Rigid, c: IVec3) -> bool {
    c.cmpge(IVec3::ZERO).all() && c.cmplt(b.dims).all()
}

/// Where the cabin of ship `b` leaks. None: a life support aboard stands in a closed one, or there is none.
pub fn find(b: &Rigid) -> Option<Leak> {
    let units: Vec<IVec3> = crate::trim::cells(b).filter(|c| ship::is_air(c.1)).map(|c| c.0).collect();
    if units.is_empty() || units.iter().any(|u| !ship::cabin(b, *u, ship::MOST).is_empty()) {
        return None;
    }
    let shut = |c: IVec3| b.solid(c) || open_door(b.cell(c)).is_some();
    let room: HashSet<IVec3> = units.iter().flat_map(|u| ship::closed(b.dims, shut, *u, ship::MOST)).collect();
    if !room.is_empty() {
        return Some(doors(b, &room));
    }
    Some(hole(b, &units, shut))
}

/// The open doors of `room`, shut but for them, that lead out of the ship (one to a closet lets nothing out).
fn doors(b: &Rigid, room: &HashSet<IVec3>) -> Leak {
    let beside: HashSet<IVec3> = room.iter().flat_map(|c| FACES.map(|d| *c + d)).filter(|c| open_door(b.cell(*c)).is_some()).collect();
    let out = |from: IVec3| {
        let (mut seen, mut todo) = (HashSet::from([from]), vec![from]);
        while let Some(c) = todo.pop() {
            if !within(b, c) {
                return true;
            }
            todo.extend(FACES.map(|d| c + d).into_iter().filter(|n| !b.solid(*n) && !room.contains(n) && seen.insert(*n)));
        }
        false
    };
    let mut spots: Vec<IVec3> = beside.into_iter().filter(|c| out(*c)).collect();
    spots.sort_unstable_by_key(|c| (c.z, c.y, c.x));
    // (a door two blocks tall is one)
    let feet: Vec<IVec3> = spots.iter().copied().filter(|c| !spots.contains(&(*c - IVec3::Z))).collect();
    let door = feet.first().map_or(AIR, |c| b.cell(*c));
    Leak { why: Why::Open { door, n: feet.len() }, spots }
}

/// How many of its six ways out are open from cell `c` to the edge of the ship.
fn ways(b: &Rigid, shut: &impl Fn(IVec3) -> bool, c: IVec3) -> usize {
    FACES.iter().filter(|d| (1..).map(|k| c + **d * k).take_while(|n| within(b, *n)).all(|n| !shut(n))).count()
}

/// The fewest blocks that keep the air round `units` from the open, the outermost where there is a choice: a least cut between the cells deep inside
/// and those outside (each cell of air may be filled once).
fn hole(b: &Rigid, units: &[IVec3], shut: impl Fn(IVec3) -> bool) -> Leak {
    let outside = |c: IVec3| !within(b, c) || ways(b, &shut, c) >= OUTSIDE;
    let from: Vec<IVec3> = units.iter().flat_map(|u| FACES.map(|d| *u + d)).filter(|c| !shut(*c) && !outside(*c)).collect();
    if from.is_empty() {
        return Leak { why: Why::Bare, spots: units.to_vec() };
    }
    // the cells of air that are not outside, nearest first, and which of them lead there
    let (mut at, mut cells, mut far): (HashMap<IVec3, usize>, Vec<IVec3>, Vec<usize>) = Default::default();
    let mut todo = VecDeque::new();
    for c in from {
        if !at.contains_key(&c) {
            at.insert(c, cells.len());
            cells.push(c);
            far.push(0);
            todo.push_back(at[&c]);
        }
    }
    let first = cells.len();
    let (mut next, mut ends, mut nearest): (Vec<Vec<usize>>, Vec<bool>, usize) = (Vec::new(), Vec::new(), usize::MAX);
    while let Some(k) = todo.pop_front() {
        let (mut to, mut end) = (Vec::new(), false);
        for n in FACES.map(|d| cells[k] + d) {
            if shut(n) {
                continue;
            }
            if let Some(j) = at.get(&n) {
                to.push(*j);
            } else if outside(n) {
                end = true;
                nearest = nearest.min(far[k] + 1);
            } else if cells.len() < ship::MOST {
                at.insert(n, cells.len());
                to.push(cells.len());
                todo.push_back(cells.len());
                cells.push(n);
                far.push(far[k] + 1);
            }
        }
        next.push(to);
        ends.push(end);
    }
    // deep inside: no way out in a straight line, and nearer to the life support than the open is, or joined to such cells
    let hidden: Vec<bool> = cells.iter().map(|c| ways(b, &shut, *c) == 0).collect();
    let mut deep: Vec<bool> = (0..cells.len()).map(|k| hidden[k] && far[k] < nearest).collect();
    let mut todo: Vec<usize> = (0..cells.len()).filter(|k| deep[*k]).collect();
    while let Some(k) = todo.pop() {
        for &j in &next[k] {
            if hidden[j] && !deep[j] {
                deep[j] = true;
                todo.push(j);
            }
        }
    }
    let cut = least_cut(first, &next, &ends, &deep);
    let why = match &cut {
        None => Why::Wide,
        Some(v) => v.iter().map(|k| b.cell(cells[*k])).find(|m| *m != AIR).map_or(Why::Hole, Why::Through),
    };
    let cut = cut.unwrap_or_else(|| (0..cells.len()).filter(|k| ends[*k]).collect());
    let mut spots: Vec<IVec3> = cut.into_iter().map(|k| cells[k]).collect();
    spots.sort_unstable_by_key(|c| (c.z, c.y, c.x));
    Leak { why, spots }
}

/// The fewest of the cells that part the first `first` of them from those that `end` outside, none of them `deep`; None: over `MOST`, or no such.
/// Each cell is two nodes, in (2k) and out (2k + 1), with one unit of flow between them: as much flow gets out as cells are needed to stop it.
fn least_cut(first: usize, next: &[Vec<usize>], ends: &[bool], deep: &[bool]) -> Option<Vec<usize>> {
    let n = next.len();
    let (from, out) = (2 * n, 2 * n + 1);
    const MUCH: usize = usize::MAX / 2;
    // (each edge beside its way back: `k ^ 1`)
    let (mut edges, mut of): (Vec<(usize, usize)>, Vec<Vec<usize>>) = (Vec::new(), vec![Vec::new(); 2 * n + 2]);
    let mut join = |a: usize, b: usize, room: usize| {
        of[a].push(edges.len());
        edges.push((b, room));
        of[b].push(edges.len());
        edges.push((a, 0));
    };
    for k in 0..n {
        join(2 * k, 2 * k + 1, if deep[k] { MUCH } else { 1 });
        next[k].iter().for_each(|j| join(2 * k + 1, 2 * j, MUCH));
        if ends[k] {
            join(2 * k + 1, out, MUCH);
        }
        if k < first || deep[k] {
            join(from, 2 * k, MUCH);
        }
    }
    for _ in 0..=MOST {
        let mut by = vec![usize::MAX; 2 * n + 2];
        let mut todo = VecDeque::from([from]);
        while let Some(a) = todo.pop_front().filter(|_| by[out] == usize::MAX) {
            for &e in &of[a] {
                let (b, room) = edges[e];
                if room > 0 && b != from && by[b] == usize::MAX {
                    by[b] = e;
                    todo.push_back(b);
                }
            }
        }
        if by[out] == usize::MAX {
            // from outside back along what has room left: the cells whose own unit is spent there
            let (mut seen, mut todo) = (vec![false; 2 * n + 2], vec![out]);
            seen[out] = true;
            while let Some(a) = todo.pop() {
                for &e in &of[a] {
                    let b = edges[e].0;
                    if edges[e ^ 1].1 > 0 && !seen[b] {
                        seen[b] = true;
                        todo.push(b);
                    }
                }
            }
            return Some((0..n).filter(|k| seen[2 * k + 1] && !seen[2 * k]).collect());
        }
        let mut a = out;
        while a != from {
            let e = by[a];
            edges[e].1 -= 1;
            edges[e ^ 1].1 += 1;
            a = edges[e ^ 1].0;
        }
    }
    None
}

/// A block's name without its turn: what one of it drops as.
fn name(m: u16) -> &'static str {
    let Some(d) = BLOCKS.get(m) else { return "block" };
    d.drops.and_then(|m| BLOCKS.get(m)).unwrap_or(d).name.as_str()
}

impl Leak {
    /// Where it is from the seat in cell `seat`, the ship's nose along `nose`: "3 blocks left of the seat".
    fn place(&self, seat: IVec3, nose: DVec3) -> String {
        let mid = self.spots.iter().map(|c| c.as_dvec3()).sum::<DVec3>() / self.spots.len().max(1) as f64 - seat.as_dvec3();
        let (ahead, right) = (mid.dot(nose), mid.dot(nose.cross(DVec3::Z)));
        let (far, way) = [(ahead, "in front of"), (-ahead, "behind"), (right, "right of"), (-right, "left of"), (mid.z, "above"), (-mid.z, "below")].into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).expect("six ways");
        let n = far.round().max(1.0);
        format!("{n:.0} block{} {way} the seat", if n > 1.0 { "s" } else { "" })
    }

    /// Its line in the launch checklist.
    pub fn says(&self, seat: IVec3, nose: DVec3) -> String {
        match self.why {
            Why::Open { door, n: 0 | 1 } => format!("the {} is open: close it, or the cabin's air gets out", name(door)),
            Why::Open { door, n } => format!("{n} doors stand open, one a {}: close them, or the cabin's air gets out", name(door)),
            Why::Hole if self.spots.len() == 1 => format!("the cabin has a hole, {}: put a block of hull in it", self.place(seat, nose)),
            Why::Hole => format!("the cabin has a hole of {} blocks, {}: fill it with hull", self.spots.len(), self.place(seat, nose)),
            Why::Through(m) => format!("the {} lets the cabin's air out, {}: put hull there", name(m), self.place(seat, nose)),
            Why::Wide => "one side of the cabin is open: close it with hull".into(),
            Why::Bare => "the life support stands in the open: build a closed cabin round it".into(),
        }
    }

    /// The card those aboard get: what is the matter, and what to do.
    pub fn card(&self) -> (String, &'static str) {
        match self.why {
            Why::Open { door, n: 0 | 1 } => (format!("No air: {} open", name(door)), "Close it, or wear a suit"),
            Why::Open { .. } => ("No air: doors are open".into(), "Close them, or wear a suit"),
            _ => ("No air: the cabin has a hole".into(), "Fill it, or wear a suit"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DQuat;

    /// A cabin 7 x 7 x 5 of hull in a body with room round it, its life support on the floor in a corner; `put` changes it.
    fn cabin(put: &[([i32; 3], &str)]) -> Rigid {
        let dims = IVec3::new(11, 11, 9);
        let mut all = crate::rigid::Bodies::default();
        let id = all.spawn(dims, vec![BLOCKS.id("ship hull"); (11 * 11 * 9) as usize], DVec3::ZERO, DQuat::IDENTITY, false);
        let mut r = all.get(id).unwrap().clone();
        let (lo, hi) = (IVec3::splat(2), IVec3::new(8, 8, 6));
        for k in 0..r.cells.len() as i32 {
            let c = IVec3::new(k % 11, k / 11 % 11, k / 121);
            let (inside, wall) = (c.cmpge(lo).all() && c.cmple(hi).all(), c.cmpeq(lo).any() || c.cmpeq(hi).any());
            r.cells[k as usize] = if inside && wall { BLOCKS.id("ship hull") } else { AIR };
        }
        r.set_cell(IVec3::new(3, 3, 3), BLOCKS.id("ship life support"));
        for (c, n) in put {
            r.set_cell(IVec3::from_array(*c), if n.is_empty() { AIR } else { BLOCKS.id(n) });
        }
        r
    }

    fn at(put: &[([i32; 3], &str)]) -> (Why, Vec<[i32; 3]>) {
        let k = find(&cabin(put)).expect("a leak");
        (k.why, k.spots.iter().map(|c| c.to_array()).collect())
    }

    #[test]
    fn a_closed_cabin_has_no_leak() {
        assert_eq!(find(&cabin(&[])), None);
        assert_eq!(find(&cabin(&[([3, 3, 3], ""), ([2, 5, 4], "")])), None, "no life support, no air to lose");
    }

    #[test]
    fn a_hole_is_found_wherever_it_is() {
        for c in [[2, 5, 4], [8, 3, 3], [5, 8, 5], [5, 5, 6], [5, 5, 2], [4, 3, 2], [2, 4, 3]] {
            assert_eq!(at(&[(c, "")]), (Why::Hole, vec![c]));
        }
        // (a window of 3 x 3: more blocks than the life support has open sides)
        let gone: Vec<[i32; 3]> = (3..=5).flat_map(|z| (4..=6).map(move |y| [8, y, z])).collect();
        assert_eq!(at(&gone.iter().map(|c| (*c, "")).collect::<Vec<_>>()), (Why::Hole, gone));
        // (two at once, far apart)
        assert_eq!(at(&[([5, 5, 2], ""), ([2, 5, 4], "")]), (Why::Hole, vec![[5, 5, 2], [2, 5, 4]]));
    }

    #[test]
    fn a_ladder_in_the_wall_is_no_wall() {
        assert_eq!(at(&[([2, 5, 4], "iron ladder")]), (Why::Through(BLOCKS.id("iron ladder")), vec![[2, 5, 4]]));
    }

    /// An open door out is what leaks, both its halves; one between two rooms is not. With a hole besides, the hole is told first.
    #[test]
    fn an_open_door_is_named() {
        let (foot, head) = ("open airlock hatch", "open airlock hatch top");
        let hatch = [([2, 5, 3], foot), ([2, 5, 4], head)];
        assert_eq!(at(&hatch), (Why::Open { door: BLOCKS.id(foot), n: 1 }, vec![[2, 5, 3], [2, 5, 4]]));
        // a wall across the cabin with an open hatch in it, and the hatch out open on the life support's side
        let mut two: Vec<([i32; 3], &str)> = (3..=7).flat_map(|y| (3..=5).map(move |z| ([6, y, z], "ship hull"))).collect();
        two.extend([([6, 5, 3], foot), ([6, 5, 4], head)]);
        assert_eq!(find(&cabin(&two)), None);
        two.extend(hatch);
        assert_eq!(at(&two), (Why::Open { door: BLOCKS.id(foot), n: 1 }, vec![[2, 5, 3], [2, 5, 4]]));
        two.push(([5, 5, 6], ""));
        assert_eq!(at(&two), (Why::Hole, vec![[5, 5, 6]]));
    }

    #[test]
    fn a_side_gone_and_a_life_support_outside_are_told_apart() {
        let side: Vec<([i32; 3], &str)> = (2..=8).flat_map(|y| (2..=8).map(move |x| ([x, y, 6], ""))).collect();
        let (why, spots) = at(&side);
        assert!(matches!(why, Why::Hole | Why::Wide) && !spots.is_empty(), "{why:?} {spots:?}");
        assert_eq!(at(&[([3, 3, 3], "ship hull"), ([5, 5, 7], "ship life support")]).0, Why::Bare);
    }

    /// What is told says which way from the seat, and a card's title fits on a card.
    #[test]
    fn it_says_where() {
        let k = |put: &[([i32; 3], &str)]| find(&cabin(put)).unwrap();
        let seat = IVec3::new(5, 5, 3);
        let says = |c: [i32; 3]| k(&[(c, "")]).says(seat, DVec3::X);
        for (c, way) in [([8, 5, 3], "3 blocks in front of the seat"), ([2, 5, 3], "3 blocks behind the seat"), ([5, 8, 3], "3 blocks left of the seat"), ([5, 2, 3], "3 blocks right of the seat"), ([5, 5, 6], "3 blocks above the seat"), ([5, 5, 2], "1 block below the seat")] {
            assert!(says(c).contains(way), "{}", says(c));
        }
        let hatch = k(&[([2, 5, 3], "open airlock hatch"), ([2, 5, 4], "open airlock hatch top")]);
        assert_eq!(hatch.says(seat, DVec3::X), "the airlock hatch is open: close it, or the cabin's air gets out");
        for l in [hatch, k(&[([2, 5, 4], "")])] {
            let (title, todo) = l.card();
            assert!(title.chars().count() <= 32 && todo.chars().count() <= 60, "{title}");
        }
    }
}
