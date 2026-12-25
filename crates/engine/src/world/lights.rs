//! The cells that give light, as a map (read as one), kept by chunk too and with what changed last, so that neither the lamps round a camera nor
//! one who follows them all walks every light of a city each time one of them is lit.
use super::frames::next_id;
use super::*;
use std::collections::VecDeque;

/// Changes remembered (`since`): some seconds of a mending city's; past it all are read again.
const KEPT: usize = 4096;

pub struct Lights {
    id: u64,
    all: FxMap<Block, [f32; 3]>,
    by: FxMap<Key, Vec<Block>>,
    rev: u64,
    last: VecDeque<Block>,
}

impl Default for Lights {
    fn default() -> Self {
        Lights { id: next_id(), all: Default::default(), by: Default::default(), rev: 0, last: Default::default() }
    }
}

impl std::ops::Deref for Lights {
    type Target = FxMap<Block, [f32; 3]>;
    fn deref(&self) -> &Self::Target {
        &self.all
    }
}

impl Lights {
    /// Which world's they are and a number that changes with them: what `since` is asked with the next time. (Not the world's own `id`, which is
    /// another as each of its bodies comes in.)
    pub fn mark(&self) -> (u64, u64) {
        (self.id, self.rev)
    }

    /// Cell b gives this light from now on; no light at all takes it out.
    pub fn set(&mut self, b: Block, light: [f32; 3]) {
        if light != [0.0; 3] {
            match self.all.insert(b, light) {
                Some(was) if was == light => return,
                Some(_) => {}
                None => self.by.entry(b.chunk()).or_default().push(b),
            }
        } else {
            if self.all.remove(&b).is_none() {
                return;
            }
            let k = b.chunk();
            if let Some(v) = self.by.get_mut(&k) {
                v.retain(|c| *c != b);
                if v.is_empty() {
                    self.by.remove(&k);
                }
            }
        }
        self.rev += 1;
        if self.last.len() == KEPT {
            self.last.pop_front();
        }
        self.last.push_back(b);
    }

    /// These and no others from now on.
    pub fn put(&mut self, all: FxMap<Block, [f32; 3]>) {
        if all == self.all {
            return;
        }
        self.by.clear();
        for b in all.keys() {
            self.by.entry(b.chunk()).or_default().push(*b);
        }
        self.all = all;
        // (a step no `last` accounts for: whoever follows them reads all again)
        self.rev += 1;
        self.last.clear();
    }

    /// The cells whose light changed since `mark` was asked, some of them more than once. None: all of them may have.
    pub fn since(&self, (id, rev): (u64, u64)) -> Option<impl Iterator<Item = Block> + '_> {
        let new = self.rev.checked_sub(rev).filter(|n| id == self.id && *n <= self.last.len() as u64)?;
        Some(self.last.iter().rev().take(new as usize).copied())
    }
}

impl World {
    /// The cells that give light nearer than `reach` m to the camera, `cams` in each body's coordinates: each with its light, its middle and how far off.
    pub fn lights_near<'a>(&'a self, cams: &'a [DVec3], reach: f64) -> impl Iterator<Item = (Block, [f32; 3], DVec3, f64)> + 'a {
        let far = move |b: Block| {
            let x = self.block_centre(b);
            (x, (x - cams[b.body as usize]).length())
        };
        self.lights
            .by
            .iter()
            .filter(move |(k, v)| {
                // (a few are asked themselves)
                let b = v[0];
                v.len() < 4 || {
                    // no cell of a chunk is twice as far from its middle as this corner: 1.5 times where three faces meet, there the
                    // columns stand at 120 degrees
                    let o = b.pos - b.pos.rem_euclid(IVec3::splat(CS));
                    let (mid, corner) = (Block { pos: o + CS / 2, ..b }, Block { pos: o + CS - 1, ..b });
                    let (m, d) = far(mid);
                    debug_assert_eq!(mid.chunk(), **k);
                    d < reach + 2.0 * (self.block_centre(corner) - m).length() + 2.0
                }
            })
            .flat_map(|(_, v)| v.iter())
            .filter_map(move |b| {
                let (x, d) = far(*b);
                (d < reach).then(|| (*b, self.lights.all[b], x, d))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Those near a camera are the ones a walk over all finds, anywhere on a planet: at the cube's corners and edges, deep down and high up.
    #[test]
    fn the_near_ones_are_those_a_walk_over_all_finds() {
        for (n, warp) in [(768, 0.0), (768, 1.0), (96, 1.0)] {
            near_and_walk(World::of(&BODIES, crate::bodies::sizes(&BODIES, n, 96).into_iter().map(|n| (n, None)).collect(), 1, warp, 0), n);
        }
    }

    /// A camera just within reach of a chunk's outermost cells, on the far side of its middle, has them: the chunk is not passed over. Where three
    /// faces meet a chunk is a lozenge, and its long corners are half again as far out as its short ones.
    #[test]
    fn a_chunks_outermost_lamps_are_near_too() {
        for (n, warp) in [(768, 0.0), (6144, 0.0), (768, 1.0), (96, 1.0)] {
            let mut w = World::of(&BODIES, crate::bodies::sizes(&BODIES, n, 96).into_iter().map(|n| (n, None)).collect(), 1, warp, 0);
            let top = w.bodies[0].col_height(0, n / 2, n / 2) as i32;
            let last = n / CS - 1;
            for (i, j, k) in [(0, 0), (last, last), (0, last), (last, 0), (last / 2, last)].into_iter().flat_map(|(i, j)| [top / 2, top, top + 380].map(|k| (i, j, k / CS))) {
                let cell = |c: usize| Block { body: 0, face: 0, pos: IVec3::new(i, j, k) * CS + IVec3::new(c as i32 & 1, c as i32 >> 1 & 1, c as i32 >> 2) * (CS - 1) };
                w.lights.put((0..8).map(|c| (cell(c), [1.0; 3])).collect());
                let mid = w.block_centre(Block { pos: IVec3::new(i, j, k) * CS + CS / 2, ..cell(0) });
                for c in 0..8 {
                    let x = w.block_centre(cell(c));
                    let cams = vec![x + (x - mid).normalize() * 47.9; w.bodies.len()];
                    assert!(w.lights_near(&cams, 48.0).any(|l| l.0 == cell(c)), "{:?} of {n}, warp {warp}", cell(c));
                }
            }
        }
    }

    fn near_and_walk(mut w: World, n: i32) {
        let mut seed = 7u64;
        let mut r = |n: i32| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % n as u64) as i32
        };
        let mut found = 0;
        for q in 0..60 {
            // (a third of them at an edge or a corner of a face)
            let side = |v: i32| if q % 3 == 0 { v % 40 } else if q % 3 == 1 { n - 1 - v % 40 } else { v };
            let top = w.bodies[0].col_height(0, n / 2, n / 2) as i32;
            let at = Block { body: 0, face: r(6) as u8, pos: IVec3::new(side(r(n)), side(r(n)), 40 + r(top + 400)) };
            for _ in 0..200 {
                let pos = (at.pos + IVec3::new(r(140) - 70, r(140) - 70, r(140) - 70)).clamp(IVec3::ZERO, IVec3::new(n - 1, n - 1, i32::MAX));
                w.lights.set(Block { pos, ..at }, [1.0; 3]);
            }
            let cams = vec![w.block_centre(at); w.bodies.len()];
            let mut near: Vec<Block> = w.lights_near(&cams, 48.0).map(|l| l.0).collect();
            let mut walk: Vec<Block> = w.lights.keys().filter(|b| (w.block_centre(**b) - cams[0]).length() < 48.0).copied().collect();
            near.sort_unstable_by_key(|b| (b.face, b.pos.to_array()));
            walk.sort_unstable_by_key(|b| (b.face, b.pos.to_array()));
            assert_eq!(near, walk, "round {at:?}");
            found += near.len();
        }
        assert!(found > 500, "{found} at {n}");
    }

    /// One who follows the changes has what a walk over all has, and is told when it must read all again.
    #[test]
    fn the_changes_told_make_the_same_lights() {
        let mut l = Lights::default();
        let b = |k: i32| Block { body: 0, face: 0, pos: IVec3::new(k % 90, k / 90, 5) };
        let (mut mine, mut at) = (FxMap::default(), l.mark());
        for k in 0..3000 {
            l.set(b(k * 7 % 500), if k % 3 == 0 { [0.0; 3] } else { [k as f32; 3] });
            if k % 40 == 0 {
                for c in l.since(at).expect("few enough") {
                    match l.get(&c) {
                        Some(v) => _ = mine.insert(c, *v),
                        None => _ = mine.remove(&c),
                    }
                }
                at = l.mark();
                assert_eq!(mine, *l);
                assert_eq!(l.by.values().map(Vec::len).sum::<usize>(), l.len());
            }
        }
        let was = l.mark();
        l.set(b(1), [5.0; 3]);
        l.set(b(1), [5.0; 3]);
        assert_eq!(l.since(was).unwrap().count(), 1, "the same light again is no change");
        l.put([(b(3), [1.0; 3])].into_iter().collect());
        assert!(l.since(was).is_none() && l.since(l.mark()).unwrap().next().is_none());
        let was = l.mark();
        (0..KEPT as i32 + 1).for_each(|k| l.set(b(k), [2.0; 3]));
        assert!(l.since(was).is_none(), "more than are remembered");
    }
}
