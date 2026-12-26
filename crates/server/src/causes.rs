//! Server: what holds the others up ([draft], the overview of `factory`): a row of machines that stand still is followed from what it made to those that
//! wait for that, and from a generator to those its network leaves dark. What waits for nobody is where to begin; it is told first, with how many wait on it.
use super::*;
use engine::factory::{Stuck, Why};
use engine::recipes::RECIPES;
use std::collections::HashSet;

/// A body's rows, as they are gathered, and the machines in them.
#[derive(Default)]
pub(super) struct Rows {
    pub rows: Vec<Stuck>,
    found: Vec<Found>,
    /// Those at work.
    work: Vec<(PileKey, u16)>,
}

/// A machine that stands still: where, its block, its row, and the item it lacks (0: none known).
struct Found {
    k: PileKey,
    m: u16,
    row: usize,
    lacks: u16,
}

/// Machines of one row that one thing would start again: how many, what they make and what they lack.
#[derive(Clone, Debug, Default)]
struct Group {
    row: usize,
    n: u32,
    makes: BTreeSet<u16>,
    lacks: BTreeSet<u16>,
}

/// Where a row stands in the list: what others wait for or nobody holds up, what waits on another row, what is only full, what a switch holds.
fn place(s: &Stuck) -> u8 {
    match s.why {
        Why::Held => 3,
        _ if s.held => 1,
        why if why.rests() && s.holds == 0 => 2,
        _ => 0,
    }
}

/// Counts for each row how many machines wait on it, however far down the line, marks those that all wait on another, and puts first what to mend first.
/// `to`: the groups each group holds up.
fn follow(rows: &mut [Stuck], groups: &[Group], to: &[BTreeSet<usize>]) {
    let all: Vec<BTreeSet<usize>> = (0..groups.len())
        .map(|k| {
            let (mut found, mut next) = (BTreeSet::new(), vec![k]);
            while let Some(a) = next.pop() {
                next.extend(to[a].iter().copied().filter(|b| found.insert(*b)));
            }
            found
        })
        .collect();
    let mut on: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); rows.len()];
    // (how many of each row wait: on one that does not wait on them in turn, as in a ring)
    let mut wait = vec![0; rows.len()];
    for (k, g) in groups.iter().enumerate() {
        on[g.row].extend(all[k].iter().filter(|b| groups[**b].row != g.row));
        if (0..groups.len()).any(|a| all[a].contains(&k) && !all[k].contains(&a)) {
            wait[g.row] += g.n;
        }
    }
    for (k, s) in rows.iter_mut().enumerate() {
        s.holds = on[k].iter().map(|b| groups[*b].n).sum();
        s.held = wait[k] >= s.n;
    }
    rows.sort_by_key(|s| (place(s), std::cmp::Reverse(s.n + s.holds), s.why, s.machine, s.item));
}

/// Whether machine `m` gives power or steam by a fire or a fuel of its own.
fn gives_power(m: u16) -> bool {
    RECIPES.furnace(m).is_some_and(|d| d.generates || engine::boiler::formed(d.block)) || luna::is_reactor(m)
}

impl Rows {
    pub fn works(&mut self, at: Block, m: u16) {
        self.work.push((key(at), m));
    }

    /// The machine `m` at `at` is one of row `row`.
    pub fn stands(&mut self, row: usize, at: Block, m: u16) {
        self.found.push(Found { k: key(at), m, row, lacks: self.rows[row].item });
    }
}

impl Server {
    /// The rows in the order to mend them.
    pub(super) fn causes(&self, r: Rows) -> Vec<Stuck> {
        let Rows { mut rows, found, work } = r;
        let nets = self.nets_of(&rows, &found);
        let mut groups: Vec<Group> = Vec::new();
        let mut place: HashMap<(usize, Option<usize>), usize> = HashMap::new();
        let (mut gives, mut dark): (BTreeMap<usize, BTreeSet<usize>>, Vec<(usize, usize)>) = Default::default();
        // (how many of what makes an item stand still, and how many work)
        let mut makers: HashMap<u16, (u32, u32)> = HashMap::new();
        for f in &found {
            let why = rows[f.row].why;
            let on = nets.get(&f.k).map_or(&[][..], |v| v);
            let net = on.first().copied().filter(|_| matches!(why, Why::NoPower | Why::Slow));
            let g = *place.entry((f.row, net)).or_insert_with(|| {
                groups.push(Group { row: f.row, ..Default::default() });
                dark.extend(net.map(|n| (n, groups.len() - 1)));
                groups.len() - 1
            });
            groups[g].n += 1;
            // (what a switch holds is meant to stand; a blueprint that lacks an item waits for a player as much as for a line)
            if why == Why::Held || engine::robots::is_station(f.m) {
                continue;
            }
            if why == Why::NoInput && f.lacks != 0 {
                groups[g].lacks.insert(f.lacks);
            } else if why == Why::NoFuel {
                groups[g].lacks.extend(self.factory.last(f.k, f.m).map(|l| l.fuel).filter(|i| *i != 0));
            }
            if gives_power(f.m) {
                on.iter().for_each(|n| _ = gives.entry(*n).or_default().insert(g));
                continue;
            }
            for &i in self.makes_now(f.k, f.m) {
                groups[g].makes.insert(i);
                makers.entry(i).or_default().0 += 1;
            }
        }
        let wanted: HashSet<u16> = groups.iter().flat_map(|g| g.lacks.iter().copied()).collect();
        if !wanted.is_empty() {
            for &(k, m) in &work {
                for i in self.makes_now(k, m).iter().filter(|i| wanted.contains(i)) {
                    makers.entry(*i).or_default().1 += 1;
                }
            }
        }
        // (one worn out drill of fifty is not why its ore is short)
        let short = |i: &u16| makers.get(i).is_some_and(|m| m.0 >= m.1);
        let mut to = vec![BTreeSet::new(); groups.len()];
        for (b, g) in groups.iter().enumerate() {
            for i in g.lacks.iter().filter(|i| short(i)) {
                groups.iter().enumerate().filter(|(_, a)| a.makes.contains(i)).for_each(|(a, _)| _ = to[a].insert(b));
            }
        }
        for (net, b) in dark {
            gives.get(&net).into_iter().flatten().for_each(|a| _ = to[*a].insert(b));
        }
        follow(&mut rows, &groups, &to);
        rows
    }

    /// What the machine `m` at `k` makes: its chosen recipe, else what it made last.
    pub(super) fn makes_now(&self, k: PileKey, m: u16) -> &[u16] {
        let chosen = RECIPES.furnace(m).filter(|d| d.assembles).and_then(|_| self.furnaces.get(&k)?.choice.as_ref()).and_then(|c| RECIPES.assembly.get(c)?.first());
        match chosen {
            Some(w) => std::slice::from_ref(&w.out.0),
            None => self.factory.last(k, m).map_or(&[], |l| &l.made),
        }
    }

    /// The networks that those of `found` with no power stand on, and that its generators and boilers would feed.
    fn nets_of(&self, rows: &[Stuck], found: &[Found]) -> HashMap<PileKey, Vec<usize>> {
        let mut on: HashMap<PileKey, Vec<usize>> = HashMap::new();
        let dark = |f: &&Found| matches!(rows[f.row].why, Why::NoPower | Why::Slow);
        let Some(nets) = self.elec.nets().filter(|_| found.iter().any(|f| dark(&f)) && found.iter().any(|f| gives_power(f.m))) else { return on };
        // each cell to look for, and the machine it speaks for
        let mut at: HashMap<PileKey, Vec<PileKey>> = found.iter().filter(|f| dark(f) || gives_power(f.m)).map(|f| (f.k, vec![f.k])).collect();
        // (a boiler is on no wire itself: its turbines and generators are, in its walls or along its shaft)
        for f in found.iter().filter(|f| RECIPES.furnace(f.m).is_some_and(|d| engine::boiler::formed(d.block))) {
            let own: HashSet<PileKey> = engine::multiblocks::cells_of(&self.world, unkey(f.k)).into_iter().map(key).chain([f.k]).collect();
            let shafts = self.shafts.nets().filter(|n| n.iter().any(|c| own.contains(&key(c.0)))).flatten().map(|c| key(c.0));
            for c in shafts.chain(own.iter().copied()).collect::<HashSet<_>>() {
                at.entry(c).or_default().push(f.k);
            }
        }
        for (n, cells) in nets.enumerate() {
            for k in cells.iter().filter_map(|b| at.get(&key(*b))).flatten() {
                let v = on.entry(*k).or_default();
                if v.last() != Some(&n) {
                    v.push(n);
                }
            }
        }
        on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of (how many, why) with one group each, and `more` groups: (row, how many of it are in this one instead).
    fn told(rows: &[(u32, Why)], more: &[(usize, u32)], edges: &[(usize, usize)]) -> Vec<(u32, u32, bool)> {
        let mut r: Vec<Stuck> = rows.iter().map(|&(n, why)| Stuck { machine: 1, why, item: n as u16, n, at: Block { body: 0, face: 0, pos: glam::IVec3::ZERO }, holds: 0, held: false }).collect();
        let mut g: Vec<Group> = rows.iter().enumerate().map(|(row, s)| Group { row, n: s.0, ..Default::default() }).collect();
        for &(row, n) in more {
            g[row].n -= n;
            g.push(Group { row, n, ..Default::default() });
        }
        let mut to = vec![BTreeSet::new(); g.len()];
        edges.iter().for_each(|e| _ = to[e.0].insert(e.1));
        follow(&mut r, &g, &to);
        r.iter().map(|s| (s.n, s.holds, s.held)).collect()
    }

    /// One drill that ran dry holds up the whole line behind it and comes before it, however many stand there; then what is only full, then a switch's.
    #[test]
    fn the_first_in_line_comes_first() {
        let rows = [(40, Why::NoInput), (9, Why::NoInput), (1, Why::Done), (60, Why::Full), (70, Why::Held), (3, Why::Hot)];
        assert_eq!(told(&rows, &[], &[(2, 1), (1, 0)]), [(1, 49, false), (3, 0, false), (9, 40, true), (40, 0, true), (60, 0, false), (70, 0, false)]);
    }

    /// Two that wait on each other are both where to begin, and what is behind them waits; a third that starts the ring comes first.
    #[test]
    fn a_ring_ends() {
        let rows = [(5, Why::NoInput), (4, Why::NoInput), (40, Why::NoInput), (1, Why::NoFuel)];
        let ring = [(0, 1), (1, 0), (1, 2)];
        assert_eq!(told(&rows[..3], &[], &ring), [(4, 45, false), (5, 44, false), (40, 0, true)]);
        assert_eq!(told(&rows, &[], &[ring[0], ring[1], ring[2], (3, 0)]), [(1, 49, false), (4, 45, true), (5, 44, true), (40, 0, true)]);
    }

    /// Of the machines without power, one row, a generator has only those on its own network, and only what waits for those; and the row waits only when all of it does.
    #[test]
    fn a_generator_holds_its_own_network() {
        // (a hundred on the other network, whose iron 200 wait for; two generators on the first)
        let rows = [(103, Why::NoPower), (1, Why::NoFuel), (2, Why::NoFuel), (200, Why::NoInput)];
        assert_eq!(told(&rows, &[(0, 100)], &[(1, 0), (2, 0), (4, 3)]), [(103, 200, false), (2, 3, false), (1, 3, false), (200, 0, true)]);
    }
}
