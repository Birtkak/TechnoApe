//! The BlockCutter's pieces (ADR 0415): a block cut into any shape on a 16 x 16 x 16 grid. A cell holding a piece
//! names an entry of the world's table (`Cuts`): its id is `BASE` + the entry, and the entry is the block it was
//! cut from, the shape and its quarter turn. Every piece reads as the `cut block` row (`blocks::Registry::get`), so
//! the edits, the saves, the wire and the mesher's hiding of models take it as any block; its drawing (the client's
//! models), its collision (`phys::in_ground`) and its place and dig (the server) read the entry.
use serde::{Deserialize, Serialize};

/// Small cubes a piece's edge (a texel of a block's 16 px painting each).
pub const N: usize = 16;
/// The first id of a piece: past every block's (`blocks::IDS`), under every item's (`items::ITEM_BASE`).
pub const BASE: u16 = crate::blocks::IDS as u16;
/// How many pieces a world's table holds.
pub const MAX: usize = (crate::items::ITEM_BASE - BASE) as usize;
/// The block row every piece reads as.
pub const ROW: &str = "cut block";
/// The designs every cutter lists first, by name (`preset`).
pub const PRESETS: [&str; 3] = ["slab", "stairs", "vertical slab"];
/// A player's own designs: at most this many, a name at most `NAME` characters.
pub const DESIGNS: usize = 64;
pub const NAME: usize = 24;

/// Whether id `id` (a cell's block or an item) is a piece.
pub fn is(id: u16) -> bool {
    (BASE..crate::items::ITEM_BASE).contains(&id)
}

/// A shape: one bit a small cube, x the cell's model x (the grid's j), y up, z its z (the grid's i), as the client's
/// models lie in a cell (`cell_axes`). Two halves of 32 words, as serde reads arrays of at most 32.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Debug)]
pub struct Shape(pub [[u64; 32]; 2]);

impl Default for Shape {
    fn default() -> Shape {
        Shape([[0; 32]; 2])
    }
}

fn at(x: usize, y: usize, z: usize) -> usize {
    x + N * (z + N * y)
}

impl Shape {
    pub const FULL: Shape = Shape([[u64::MAX; 32]; 2]);

    pub fn get(&self, x: usize, y: usize, z: usize) -> bool {
        let k = at(x, y, z);
        self.0[k >> 11][(k >> 6) & 31] >> (k & 63) & 1 == 1
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, on: bool) {
        let k = at(x, y, z);
        let w = &mut self.0[k >> 11][(k >> 6) & 31];
        if on {
            *w |= 1 << (k & 63);
        } else {
            *w &= !(1 << (k & 63));
        }
    }

    /// How many small cubes it keeps.
    pub fn count(&self) -> u32 {
        self.0.iter().flatten().map(|w| w.count_ones()).sum()
    }

    /// A shape of the cubes where `f` says so.
    pub fn of(f: impl Fn(usize, usize, usize) -> bool) -> Shape {
        let mut s = Shape::default();
        for (x, y, z) in cubes() {
            if f(x, y, z) {
                s.set(x, y, z, true);
            }
        }
        s
    }

    /// A design every cutter has (`PRESETS`), as it lies for a player looking along +z (the grid's +i): the
    /// stairs' high step and the vertical slab away from them.
    pub fn preset(name: &str) -> Option<Shape> {
        let h = N / 2;
        match name {
            "slab" => Some(Shape::of(|_, y, _| y < h)),
            "stairs" => Some(Shape::of(|_, y, z| y < h || z >= h)),
            "vertical slab" => Some(Shape::of(|_, _, z| z >= h)),
            _ => None,
        }
    }

    /// Turned `k` quarter turns about up, as a placer's look turns it (`edit::TURNS`): one takes +z (the grid's +i)
    /// to +x (its +j).
    pub fn turned(&self, k: u8) -> Shape {
        let mut s = *self;
        for _ in 0..k % 4 {
            let was = s;
            s = Shape::of(|x, y, z| was.get(N - 1 - z, y, x));
        }
        s
    }

    /// The cubes merged into boxes, each its least corner and its size in small cubes: rows along x, those along z,
    /// those up, each the longest run of what is left (what the drawing and the collision take, not the fewest).
    pub fn boxes(&self) -> Vec<([u8; 3], [u8; 3])> {
        let mut left = *self;
        let mut out = Vec::new();
        for (x, y, z) in cubes() {
            if !left.get(x, y, z) {
                continue;
            }
            let w = (x..N).take_while(|&a| left.get(a, y, z)).count();
            let row = |l: &Shape, y: usize, z: usize| (x..x + w).all(|a| l.get(a, y, z));
            let d = (z..N).take_while(|&c| row(&left, y, c)).count();
            let h = (y..N).take_while(|&b| (z..z + d).all(|c| row(&left, b, c))).count();
            for (a, b, c) in (y..y + h).flat_map(|b| (z..z + d).flat_map(move |c| (x..x + w).map(move |a| (a, b, c)))) {
                left.set(a, b, c, false);
            }
            out.push(([x as u8, y as u8, z as u8], [w as u8, h as u8, d as u8]));
        }
        out
    }
}

/// Every small cube's place, y then z then x.
pub fn cubes() -> impl Iterator<Item = (usize, usize, usize)> {
    (0..N).flat_map(|y| (0..N).flat_map(move |z| (0..N).map(move |x| (x, y, z))))
}

/// One piece: the block it was cut from, its shape as designed and its quarter turn in the world (0 as an item).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Debug)]
pub struct Cut {
    pub block: u16,
    pub turn: u8,
    pub shape: Shape,
}

/// Whether block `d` can go into a cutter: a full solid cube that stays where it is put (no liquid, plant, machine,
/// falling block or piece).
pub fn cuttable(d: &crate::blocks::Def) -> bool {
    d.solid && d.see == crate::blocks::See::Opaque && d.model.is_none() && !d.falls && !d.hangs && d.window.is_none() && d.name != ROW && d.rubble_of.is_none()
}

/// A world's pieces: the server makes an entry the first time a piece is cut or turned, and tells its clients
/// (`net::ToClient::Cuts`); entries are never taken out, so an id names one piece for the world's life. Each
/// entry's boxes, turned, are made once.
#[derive(Default, Clone, Debug)]
pub struct Cuts {
    list: Vec<Cut>,
    index: std::collections::HashMap<Cut, u16>,
    boxes: Vec<Vec<([u8; 3], [u8; 3])>>,
}

impl Cuts {
    /// Piece `id`'s entry.
    pub fn get(&self, id: u16) -> Option<&Cut> {
        self.list.get(id.checked_sub(BASE)? as usize)
    }

    /// Every entry with its id, in order: what a save keeps and a joining client is told.
    pub fn all(&self) -> impl Iterator<Item = (u16, Cut)> + '_ {
        self.list.iter().enumerate().map(|(k, c)| (BASE + k as u16, *c))
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The id of piece `c`, its entry made if it has none; None when the table is full or the shape is empty.
    /// The second value: whether the entry is new (the clients are to be told).
    pub fn id(&mut self, c: Cut) -> Option<(u16, bool)> {
        if let Some(&id) = self.index.get(&c) {
            return Some((id, false));
        }
        if self.list.len() >= MAX || c.shape.count() == 0 {
            return None;
        }
        let id = BASE + self.list.len() as u16;
        self.put(id, c);
        Some((id, true))
    }

    /// Sets entry `id` as the server told it (a client), or as a save kept it. Entries between are left empty.
    pub fn put(&mut self, id: u16, c: Cut) {
        let Some(k) = id.checked_sub(BASE).map(usize::from).filter(|&k| k < MAX) else { return };
        let empty = Cut { block: 0, turn: 0, shape: Shape::default() };
        while self.list.len() <= k {
            self.list.push(empty);
            self.boxes.push(Vec::new());
        }
        if let Some(old) = Some(self.list[k]).filter(|o| o.shape.count() > 0) {
            self.index.remove(&old);
        }
        self.list[k] = c;
        self.boxes[k] = c.shape.turned(c.turn).boxes();
        self.index.insert(c, id);
    }

    /// The same piece as piece `id`, turned `k` quarter turns from as it was designed (a place, `edit::look_turn`).
    pub fn turned(&mut self, id: u16, k: u8) -> Option<(u16, bool)> {
        let c = *self.get(id)?;
        self.id(Cut { turn: k % 4, ..c })
    }

    /// Piece `id`'s boxes in its cell, turned as it lies: corner and size in small cubes, x along the grid's j, y
    /// up, z along its i. None for an id with no entry (a whole cell).
    pub fn boxes(&self, id: u16) -> Option<&[([u8; 3], [u8; 3])]> {
        self.boxes.get(id.checked_sub(BASE)? as usize).map(Vec::as_slice).filter(|b| !b.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The presets have the cubes they should: a slab and a vertical slab half the cell, the stairs three quarters,
    /// its step away from the placer.
    #[test]
    fn the_presets_have_their_cubes() {
        let n = (N * N * N) as u32;
        let slab = Shape::preset("slab").unwrap();
        assert_eq!(slab.count(), n / 2);
        assert!(slab.get(3, 7, 9) && !slab.get(3, 8, 9));
        let stairs = Shape::preset("stairs").unwrap();
        assert_eq!(stairs.count(), n * 3 / 4);
        assert!(stairs.get(0, 15, 15) && !stairs.get(0, 15, 0) && stairs.get(0, 0, 0));
        let v = Shape::preset("vertical slab").unwrap();
        assert_eq!(v.count(), n / 2);
        assert!(v.get(0, 15, 8) && !v.get(0, 15, 7));
        assert!(PRESETS.iter().all(|p| Shape::preset(p).is_some()) && Shape::preset("cube").is_none());
    }

    /// A quarter turn takes +z to +x; four bring it back; the count stays.
    #[test]
    fn a_turn_takes_the_far_side_round() {
        let v = Shape::preset("vertical slab").unwrap();
        let one = v.turned(1);
        assert!(one.get(15, 0, 0) && !one.get(0, 0, 0), "the far half (+z) now at +x");
        assert_eq!(one.count(), v.count());
        assert_eq!(v.turned(4), v);
        assert_eq!(v.turned(2), Shape::of(|_, _, z| z < N / 2));
    }

    /// The boxes cover the shape exactly, none overlapping, and a slab is one box.
    #[test]
    fn the_boxes_cover_the_shape_once() {
        let mut odd = Shape::preset("stairs").unwrap();
        for (x, y, z) in [(0, 0, 0), (5, 3, 9), (15, 15, 15), (7, 12, 2)] {
            odd.set(x, y, z, !odd.get(x, y, z));
        }
        for s in [Shape::FULL, Shape::preset("slab").unwrap(), odd, Shape::of(|x, y, z| (x + y + z) % 2 == 0)] {
            let mut seen = Shape::default();
            for ([x, y, z], [w, h, d]) in s.boxes() {
                for (a, b, c) in (y..y + h).flat_map(|b| (z..z + d).flat_map(move |c| (x..x + w).map(move |a| (a, b, c)))) {
                    let (a, b, c) = (a as usize, b as usize, c as usize);
                    assert!(s.get(a, b, c) && !seen.get(a, b, c), "a box on a cube cut away or another box's");
                    seen.set(a, b, c, true);
                }
            }
            assert_eq!(seen, s);
        }
        assert_eq!(Shape::preset("slab").unwrap().boxes(), vec![([0, 0, 0], [16, 8, 16])]);
    }

    /// A table names one piece once; a turn is another entry, with its boxes turned; a save's or the server's
    /// entries put in read back the same.
    #[test]
    fn the_table_names_a_piece_once() {
        let mut t = Cuts::default();
        let c = Cut { block: 5, turn: 0, shape: Shape::preset("stairs").unwrap() };
        let (a, new) = t.id(c).unwrap();
        assert!(new && is(a) && !is(5) && !is(crate::items::ITEM_BASE));
        assert_eq!(t.id(c), Some((a, false)));
        let (b, _) = t.turned(a, 1).unwrap();
        assert_ne!(a, b);
        assert_eq!(t.get(b).unwrap().turn, 1);
        assert_eq!(t.turned(b, 0), Some((a, false)), "turned back is the item again");
        // the slab's one box turned is still one, the stairs' high step now along +x
        assert!(t.boxes(b).unwrap().iter().any(|&(at, size)| at[0] == 8 && size[1] == 8 && at[1] == 8));
        assert!(t.id(Cut { shape: Shape::default(), ..c }).is_none(), "an empty shape is no piece");
        let mut back = Cuts::default();
        for (id, c) in t.all() {
            back.put(id, c);
        }
        assert_eq!(back.get(b), t.get(b));
        assert_eq!(back.id(c), Some((a, false)));
    }

    /// A piece's entry goes through postcard (the save, the wire) and comes back the same.
    #[test]
    fn a_piece_round_trips_through_postcard() {
        let c = Cut { block: 7, turn: 3, shape: Shape::of(|x, y, z| x * y % 5 == z % 3) };
        let bytes = postcard::to_allocvec(&(BASE + 4, c)).unwrap();
        assert_eq!(postcard::from_bytes::<(u16, Cut)>(&bytes).unwrap(), (BASE + 4, c));
    }
}
