//! A body pulls with the mass it has left (ADR 0661 a body's mass counts what is dug; worlds of generation `COUNTED_MASS` on): the server
//! weighs every block dug and placed against the one generation put there, and the pull follows. A small moon dug half away pulls half.
use super::*;
use std::sync::atomic::Ordering::SeqCst;

/// What the edits of each body weigh against its generated ground, kg, kept by the server alone (`World::weigh`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weigh {
    pub kg: Vec<i64>,
    /// Cells first edited (-1) or given back (1) whose generated block is still to be weighed: asked a few a tick, since a strike's
    /// thousands would ask as many heights at once.
    pub due: std::collections::VecDeque<(Block, i8)>,
}

/// What a cell of block `m` weighs, kg: a turned block as the upright one, a cut piece by the share of its block it keeps.
pub fn block_kg(m: u16, cuts: &crate::cut::Cuts) -> i64 {
    let whole = |m: u16| crate::recipes::mass(BLOCKS.get(m).map_or(m, |d| d.upright()));
    match cuts.get(m) {
        Some(c) => whole(c.block) * c.shape.count() as f64 / crate::cut::Shape::FULL.count() as f64,
        None => whole(m),
    }
    .round() as i64
}

impl Weigh {
    pub fn of(kg: &[(u16, i64)], due: Vec<(Block, i8)>) -> Weigh {
        let mut w = Weigh { due: due.into(), ..Default::default() };
        kg.iter().for_each(|&(b, x)| w.add(b, x));
        w
    }
    /// The bodies whose weight differs, for the save.
    pub fn told(&self) -> Vec<(u16, i64)> {
        self.kg.iter().enumerate().filter(|x| *x.1 != 0).map(|(b, &x)| (b as u16, x)).collect()
    }
    fn add(&mut self, body: u16, kg: i64) {
        let b = body as usize;
        if b < crate::bodies::MAX && kg != 0 {
            if self.kg.len() <= b {
                self.kg.resize(b + 1, 0);
            }
            self.kg[b] += kg;
        }
    }
    /// Whether cells of body `i` wait to be weighed: till then its new blocks count and what they replaced does not.
    pub fn waits(&self, i: u16) -> bool {
        self.due.iter().any(|d| d.0.body == i)
    }
    /// Cell `b` held edit `old` (None: its generated block) and now holds `new`.
    pub(super) fn edited(&mut self, b: Block, old: Option<u16>, new: Option<u16>, cuts: &crate::cut::Cuts) {
        let kg = |m: Option<u16>| m.map_or(0, |m| block_kg(m, cuts));
        self.add(b.body, kg(new) - kg(old));
        if old.is_none() != new.is_none() {
            self.due.push_back((b, if old.is_none() { -1 } else { 1 }));
        }
    }
}

impl Body {
    /// The share of its mass as made that it pulls with now.
    pub fn mass_left(&self) -> f64 {
        self.mass_with(self.gone())
    }
    /// The share of its mass as made it has with edits that weigh `kg` over its generated ground, a hundredth at least.
    pub fn mass_with(&self, kg: i64) -> f64 {
        if kg == 0 { 1.0 } else { (1.0 + kg as f64 * self.interior.heavy / self.interior.mass).max(0.01) }
    }
    pub fn gone(&self) -> i64 {
        self.tiles.gone.load(SeqCst)
    }
    /// It pulls as with edits that weigh `kg` over its generated ground: the server lays and tells the same (`Server::weigh`).
    pub fn set_gone(&self, kg: i64) {
        self.tiles.gone.store(kg, SeqCst);
    }
}

impl World {
    /// Weighs up to `n` cells that wait for it (`Weigh::due`). shortcut: a cell is a cubic metre whatever its
    /// height, what lies in chests or on a back is off its body, and a strike's reshaped land weighs what it did; the moons' ways keep
    /// their periods.
    pub fn weigh_due(&mut self, n: usize) {
        let Some(mut w) = self.weigh.take() else { return };
        // (a crater's cells come column by column, and its column's height is the dear part)
        let mut last: Option<(Block, f64)> = None;
        for _ in 0..n.min(w.due.len()) {
            let (b, sign) = w.due.pop_front().unwrap();
            if !self.loaded(b.body as usize) {
                w.due.push_back((b, sign));
                continue;
            }
            let column = Block { pos: b.pos.with_z(0), ..b };
            let height = last.filter(|l| l.0 == column).map_or_else(|| self.column_height(b), |l| l.1);
            last = Some((column, height));
            w.add(b.body, sign as i64 * block_kg(self.generated_under(b, height), &self.cuts));
        }
        self.weigh = Some(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocks dug, built, changed and put back weigh what a recount of the edits against the generated ground says, and nothing once all is
    /// as it was; the pull at the ground, over it and in it goes by the mass left.
    #[test]
    fn edits_weigh_what_they_take_and_the_pull_follows() {
        let mut w = World::new(768, 32, 3);
        w.weigh = Some(Default::default());
        let recount = |w: &World| {
            let mut kg = 0;
            for (k, cells) in &w.edits {
                for (&pos, &m) in cells {
                    let b = Block { body: k.body, face: k.face, pos };
                    kg += block_kg(m, &w.cuts) - block_kg(w.generated_block(b), &w.cuts);
                }
            }
            kg
        };
        let kg = |w: &World| w.weigh.as_ref().unwrap().kg.first().copied().unwrap_or(0);
        let top = w.block_at(w.bodies[0].centre + DVec3::X * (w.bodies[0].height(DVec3::X) - 0.5));
        let (stone, other) = (crate::blocks::BLOCKS.id("stone"), crate::blocks::BLOCKS.id("granite"));
        let mut was = Vec::new();
        for (n, d) in (0..6).flat_map(|x| (0..6).flat_map(move |y| (-3..4).map(move |z| IVec3::new(x, y, z)))).enumerate() {
            let b = Block { pos: top.pos + d, ..top };
            was.push((b, w.edit(b)));
            w.set_block(b, [AIR, other, stone][n % 3]);
            if n % 5 == 0 {
                w.set_block(b, stone);
            }
        }
        let due = w.weigh.as_ref().unwrap().due.len();
        assert_eq!(due, was.len(), "each cell's ground is weighed once");
        w.weigh_due(due / 2);
        w.weigh_due(due);
        assert!(w.weigh.as_ref().unwrap().due.is_empty() && kg(&w) != 0);
        assert_eq!(kg(&w), recount(&w));
        for (b, e) in was {
            w.put_edit(b, e);
        }
        w.weigh_due(due);
        assert_eq!((kg(&w), recount(&w)), (0, 0), "all put back weighs as made");

        let id = |n: &str| BLOCKS.id(n);
        let kg_of = |m: u16| block_kg(m, &w.cuts);
        assert!(kg_of(id("conveyor")) > 0 && kg_of(id("conveyor 1")) == kg_of(id("conveyor")) && kg_of(id("ladder 3")) == kg_of(id("ladder")));
        let slab = w.cuts.id(crate::cut::Cut { block: stone, turn: 0, shape: crate::cut::Shape::preset("slab").unwrap() }).unwrap().0;
        assert_eq!(block_kg(slab, &w.cuts), block_kg(stone, &w.cuts) / 2, "a slab is half its block");

        let (b, r) = (w.bodies[0].clone(), w.bodies[0].radius);
        let at = |w: &World| [0.5, 1.0, 1.5].map(|x| w.gravity(b.centre + DVec3::Z * r * x).length());
        let (full, g, mass) = (at(&w), w.surface_g(0), w.mass(0));
        b.set_gone(-(b.interior.mass / b.interior.heavy / 4.0) as i64);
        for (a, f) in at(&w).into_iter().zip(full) {
            assert!((a / f - 0.75).abs() < 0.02, "{a} of {f}");
        }
        assert!((w.surface_g(0) / g - 0.75).abs() < 1e-6 && (w.mass(0) / mass - 0.75).abs() < 1e-6);
        b.set_gone(i64::MIN / 4);
        assert_eq!(b.mass_left(), 0.01, "never nothing");
    }
}
