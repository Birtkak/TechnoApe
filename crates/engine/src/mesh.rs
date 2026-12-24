//! Binary greedy mesher: occupancy bitmasks per column, faces culled 34 cells at a time with shifts,
//! then a greedy merge per slice over 32-bit rows (same material only).
//! Quad = 8 bytes: lo = x6 y6 z6 (w-1)5 (h-1)5 dir3, hi = block id's low 8 bits | ao8 << 8 | the id's high 4
//! bits << 16 (`id_bits`, 12 bits in all, `blocks::IDS`): ambient occlusion at each
//! corner, 2 bits (0 open .. 3 a corner shut in), corner (u, v) at bits 2 * (u + 2v) (ADR 0022); a joining
//! block's face (lamps, casings) has join4 << 24: the sides u-, u+, v-, v+ that meet the same block's open face (ADR 0085), and
//! corner4 << 20: the corners (u, v) at bits u + 2v whose two sides are joined and whose diagonal cell is not (level 0 only);
//! a face of cracked rock has crack4 << 20: the sides u-, u+, v-, v+ that run along a crack (ADR 0094).
use crate::world::{pidx, CS, P};

/// Quads of one chunk, grouped by face direction (0..6 = +x,-x,+y,-y,+z,-z), then `cut` quads of cutout blocks (ADR
/// 0069), then `water` quads of the generated sea's surface (`world::sea_quads`).
pub struct Mesh {
    pub quads: Vec<[u32; 2]>,
    pub counts: [u32; 6],
    pub cut: u32,
    /// How many of `cut` a ray may pass through an empty texel of (fancy leaves: all; fast: none, ADR 0088).
    pub ray_cut: u32,
    /// How many `cut` open on air (bit 25), first among them: the client grows fluff cards on these alone (ADR 0103).
    pub fluff: u32,
    /// Glass quads (ADR 0081), after the cutout ones: drawn blended after the light, the BLAS's second geometry.
    pub glass: u32,
    /// Still model quads (ADR 0068, 0082: clutter), after glass, before water: their own pipeline, not in the BLAS.
    pub still: u32,
    /// How many of `still`, last among them, are low plants' (`clutter::Still::low`).
    pub low: u32,
    pub water: u32,
}

/// One bit per block id, set for a block that is not opaque (cutout or glass, `blocks::See`): the mesher's inner
/// loop reads this, not the row. `GLASS`: the same for glass alone (ADR 0081).
static SEE: crate::live::Live<Box<[u64; 1024]>> = crate::live::Live::new(|| bits(|id| !crate::blocks::BLOCKS.opaque(id)));
static GLASS: crate::live::Live<Box<[u64; 1024]>> = crate::live::Live::new(|| bits(|id| crate::blocks::BLOCKS.glass(id)));
static JOINS: crate::live::Live<Box<[u64; 1024]>> = crate::live::Live::new(|| bits(|id| crate::blocks::BLOCKS.joins(id)));
static WOOD: crate::live::Live<Box<[u64; 1024]>> = crate::live::Live::new(|| bits(|id| crate::blocks::BLOCKS.wood(id)));
/// The loose blocks that fall (sand, gravel, rubble; ADR 0079), whose tops are drawn as slopes (ADR 0101). Every
/// id, not only the placeable: rubble is made by digging.
static FALLS: crate::live::Live<Box<[u64; 1024]>> = crate::live::Live::new(|| {
    let mut t = Box::new([0u64; 1024]);
    for id in (0..=u16::MAX).filter(|&id| crate::blocks::BLOCKS.get(id).is_some_and(|d| d.falls)) {
        t[id as usize >> 6] |= 1 << (id & 63);
    }
    t
});
/// Block rows reloaded (`live::apply`, ADR 0134): the tables are made again before chunks are meshed.
pub(crate) fn tables_again() {
    SEE.again();
    GLASS.again();
    JOINS.again();
    WOOD.again();
    FALLS.again();
}
fn bits(f: impl Fn(u16) -> bool) -> Box<[u64; 1024]> {
    let mut t = Box::new([0u64; 1024]);
    for d in crate::blocks::BLOCKS.placeable().filter(|d| f(d.id)) {
        t[d.id as usize >> 6] |= 1 << (d.id & 63);
    }
    t
}
/// Block `id`'s bits in a quad's second word: its low 8 at 0-7, its high 4 at 16-19 (shader_vertex.wgsl `id_bits`).
pub const fn id_bits(id: u16) -> u32 {
    (id as u32 & 255) | (id as u32 >> 8) << 16
}
/// The block id a quad's second word carries (`id_bits`; shader_vertex.wgsl `quad_id`).
pub const fn quad_id(hi: u32) -> u16 {
    (hi & 255 | hi >> 8 & 0xf00) as u16
}

/// Far colour (`world::FAR_COVER`): each land quad of a far column's top block (`top`, the tile's `g`) takes that
/// column's byte from `leaf` (`HeightTile::leaf`) into bits 24-31, free above level 0; a quad over differing bytes is
/// cut to one column. Other blocks take none.
pub fn leaves_onto(m: &mut Mesh, leaf: &[u8; P * P], top: &[[u16; 3]; P * P]) {
    let land = m.counts.iter().sum::<u32>() as usize;
    let mut out = Vec::with_capacity(m.quads.len());
    let mut at = 0;
    for d in 0..6 {
        let from = out.len();
        for &[lo, hi] in &m.quads[at..at + m.counts[d] as usize] {
            let (x, y, w, h) = (lo & 63, lo >> 6 & 63, (lo >> 18 & 31) + 1, (lo >> 23 & 31) + 1);
            // the padded columns it lies over, nx by ny from (x0, y0): an x face runs along y (its w) and a y face
            // along x (its h), a + face on its cell's far side; and the extent that goes when it is cut
            let (x0, y0, nx, ny, cut) = match d {
                0 => (x, y + 1, 1, w, 31 << 18),
                1 => (x + 1, y + 1, 1, w, 31 << 18),
                2 => (x + 1, y, h, 1, 31 << 23),
                3 => (x + 1, y + 1, h, 1, 31 << 23),
                _ => (x + 1, y + 1, w, h, 31 << 18 | 31 << 23),
            };
            let l = |k: u32| {
                let c = (x0 + k % nx) as usize + (y0 + k / nx) as usize * P;
                // (the id with its cover: a block of the ground's kind built under a canopy carries none)
                if top[c][0] as u32 == quad_id(hi) as u32 | (hi >> 20 & 15) << 12 { leaf[c] as u32 } else { 0 }
            };
            if (1..nx * ny).all(|k| l(k) == l(0)) {
                out.push([lo, hi | l(0) << 24]);
            } else {
                out.extend((0..nx * ny).map(|k| [(lo & !cut) + k % nx + ((k / nx) << 6), hi | l(k) << 24]));
            }
        }
        at += m.counts[d] as usize;
        m.counts[d] = (out.len() - from) as u32;
    }
    out.extend_from_slice(&m.quads[land..]);
    m.quads = out;
}

fn is_in(t: &[u64; 1024], c: u16) -> bool {
    t[c as usize >> 6] >> (c & 63) & 1 == 1
}

/// `lattice` > 1 merges faces into quads inside cells of a lattice that many cells wide (`Body::lattice`, ADR 0025 I2);
/// 1 merges nothing. Every solid block but glass hides the faces behind it at every coarse level.
pub fn mesh(cells: &[u16; P * P * P], lattice: usize) -> Mesh {
    mesh_cut(cells, lattice, Cut::Solid, true)
}

/// How level 0 meshes cutout blocks (leaves; ADR 0069, 0088).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    /// As any block: they hide what is behind them, their quads lie with the rest (coarse levels).
    Solid,
    /// Fast leaves: the faces between two cutout blocks go, an opaque block's behind one stays.
    Shell,
    /// Fancy leaves: a face is culled only against an opaque neighbour.
    Full,
}

/// `mesh` with level 0's cutout rule, `cut`. With `Shell` and `Full`, cutout quads go last as `cut`, for the pipeline
/// that leaves empty texels out. Glass (ADR 0081) hides only its own kind and is hidden only by what hides; its quads
/// go after `cut`. `glass`: whether cells may hold glass; a `Solid` chunk without edits passes false.
pub fn mesh_cut(cells: &[u16; P * P * P], lattice: usize, cut: Cut, glass: bool) -> Mesh {
    mesh_cracked(cells, lattice, cut, glass, None, &[], None)
}

/// `mesh_cut` and `cracks` (per cell its joint faces and bedding line, `stream::cracks`, padded as `cells`) draw each
/// crack on the faces beside it, which never merge. Bits 20-31: the crack's on rock and twigs' (ADR 0090) on cutout
/// blocks. `held`: padded cells meshed as air that slopes take as loose blocks (ADR 0101). `raw`: cells before the
/// skirts (`world::generate_raw`), read by slopes and joining blocks; None reads `cells`.
pub fn mesh_cracked(cells: &[u16; P * P * P], lattice: usize, cut: Cut, glass: bool, cracks: Option<&[[u8; 5]; P * P * P]>, held: &[usize], raw: Option<&[u16; P * P * P]>) -> Mesh {
    mesh_as(cells, lattice, cut, glass, cracks, held, raw, crate::fall::SLOPES_AND_SLIDES)
}

/// `mesh_cracked` with the slopes on or off (ADR 0106: off; the tests keep ADR 0101's slopes running).
#[allow(clippy::too_many_arguments)]
fn mesh_as(cells: &[u16; P * P * P], lattice: usize, cut: Cut, glass: bool, cracks: Option<&[[u8; 5]; P * P * P]>, held: &[usize], raw: Option<&[u16; P * P * P]>, slopes_on: bool) -> Mesh {
    let cutout = cut != Cut::Solid;
    // cols[a][v*P+u] = bits along axis a; u = (a+1)%3, v = (a+2)%3. opq: the same of the cells that hide what is
    // behind them, and gls of glass, made only for a chunk with glass or (fancy) cutout blocks
    let mut cols = [[0u64; P * P]; 3];
    let mut opq_cols: Vec<[u64; P * P]> = Vec::new();
    let mut gls_cols: Vec<[u64; P * P]> = Vec::new();
    let (see_t, glass_t, falls_t): (&[u64; 1024], &[u64; 1024], &[u64; 1024]) = (&SEE, &GLASS, &FALLS);
    let (mut any_see, mut glass_seen, mut any_fall) = (false, false, false);
    for z in 0..P {
        for y in 0..P {
            for x in 0..P {
                let c = cells[pidx(x, y, z)];
                if c != 0 {
                    cols[0][z * P + y] |= 1 << x; // a=x: u=y, v=z
                    cols[1][x * P + z] |= 1 << y; // a=y: u=z, v=x
                    cols[2][y * P + x] |= 1 << z; // a=z: u=x, v=y
                    if (cutout || glass) && is_in(see_t, c) {
                        any_see = true;
                        glass_seen |= glass && is_in(glass_t, c);
                    }
                    any_fall |= slopes_on && is_in(falls_t, c);
                }
            }
        }
    }
    let slope = if any_fall && slopes_on { slopes(raw.unwrap_or(cells), falls_t, held) } else { None };
    let (mut any_cut, mut any_glass) = (false, false);
    if glass_seen || cutout && any_see {
        // a second pass, only in a chunk with glass or cutout blocks
        opq_cols = vec![[0u64; P * P]; 3];
        gls_cols = vec![[0u64; P * P]; 3];
        for z in 0..P {
            for y in 0..P {
                for x in 0..P {
                    let c = cells[pidx(x, y, z)];
                    if c == 0 {
                        continue;
                    }
                    let glass = is_in(glass_t, c);
                    let cut = !glass && cutout && is_in(see_t, c);
                    if glass {
                        any_glass = true;
                        gls_cols[0][z * P + y] |= 1 << x;
                        gls_cols[1][x * P + z] |= 1 << y;
                        gls_cols[2][y * P + x] |= 1 << z;
                    } else if cut {
                        any_cut = true;
                    } else {
                        opq_cols[0][z * P + y] |= 1 << x;
                        opq_cols[1][x * P + z] |= 1 << y;
                        opq_cols[2][y * P + x] |= 1 << z;
                    }
                }
            }
        }
    }
    let cut_t = see_t;
    let root = if any_cut { roots(cells, cut_t) } else { Vec::new() };
    let opq: &[[u64; P * P]] = if any_cut || any_glass { &opq_cols } else { &cols };
    let mut groups: [Vec<[u32; 2]>; 8] = Default::default();
    let mut planes = vec![[0u32; 32]; 32]; // planes[depth][v] = bits over u
    for a in 0..3 {
        for s in 0..2 {
            let dir = a * 2 + s;
            for p in planes.iter_mut() {
                *p = [0; 32];
            }
            for v in 0..CS as usize {
                for u in 0..CS as usize {
                    let col = cols[a][(v + 1) * P + (u + 1)];
                    let o = opq[a][(v + 1) * P + (u + 1)];
                    let mut f = if s == 0 { col & !(o >> 1) } else { col & !(o << 1) };
                    if any_cut && cut == Cut::Shell {
                        // fast leaves: a cutout block's face against a cutout block goes (a crown has no inner
                        // faces), an opaque block's behind one stays, seen through its holes (ADR 0088)
                        let ct = col & !o & !gls_cols[a][(v + 1) * P + (u + 1)];
                        f &= !(ct & if s == 0 { ct >> 1 } else { ct << 1 });
                    }
                    if any_glass {
                        // a glass face whose neighbour is the same glass goes (a glass wall has no inner faces)
                        let gl = gls_cols[a][(v + 1) * P + (u + 1)];
                        let mut g = f & gl & if s == 0 { gl >> 1 } else { gl << 1 };
                        while g != 0 {
                            let d = g.trailing_zeros() as usize;
                            g &= g - 1;
                            let (n, k) = (if s == 0 { d + 1 } else { d - 1 }, (u + 1, v + 1));
                            let at = |d: usize| match a {
                                0 => pidx(d, k.0, k.1),
                                1 => pidx(k.1, d, k.0),
                                _ => pidx(k.0, k.1, d),
                            };
                            if cells[at(d)] == cells[at(n)] {
                                f &= !(1 << d);
                            }
                        }
                    }
                    if let (Some(sl), true) = (&slope, a < 2) {
                        // a loose block's side against a loose neighbour whose top may slope down there (ADR 0101)
                        f |= sl.extra[dir][(v + 1) * P + (u + 1)];
                    }
                    let mut bits = (f >> 1) & 0xFFFF_FFFF;
                    while bits != 0 {
                        let d = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        planes[d][v] |= 1 << u;
                    }
                }
            }
            let mat = |u: usize, v: usize, d: usize| -> u16 {
                let (u, v, d) = (u + 1, v + 1, d + 1);
                match a {
                    0 => cells[pidx(d, u, v)],
                    1 => cells[pidx(v, d, u)],
                    _ => cells[pidx(u, v, d)],
                }
            };
            // the cells in front of the face touching each corner: two sides and the diagonal, as voxel games
            // have always done it; the padding holds every one
            let occ = |u: usize, v: usize, d: usize| -> bool {
                let i = match a {
                    0 => pidx(d, u, v),
                    1 => pidx(v, d, u),
                    _ => pidx(u, v, d),
                };
                cells[i] != 0
            };
            let ao = |u: usize, v: usize, d: usize| -> u32 {
                let fd = if s == 0 { d + 2 } else { d };
                let mut bits = 0;
                for cv in 0..2 {
                    for cu in 0..2 {
                        let (pu, pv) = (u + 2 * cu, v + 2 * cv);
                        let (s1, s2, c) = (occ(pu, v + 1, fd), occ(u + 1, pv, fd), occ(pu, pv, fd));
                        let o = if s1 && s2 { 3 } else { s1 as u32 + s2 as u32 + c as u32 };
                        bits |= o << (2 * (cu + 2 * cv));
                    }
                }
                bits
            };
            // the padded index of the face's cell at plane coordinates (u, v, d), each already + 1
            let at = |u: usize, v: usize, d: usize| match a {
                0 => pidx(d, u, v),
                1 => pidx(v, d, u),
                _ => pidx(u, v, d),
            };
            // the face's lowered corners (ADR 0101): bit du + 2 dv, as the occlusion's corners
            let drops = |u: usize, v: usize, d: usize| -> u32 {
                let Some(sl) = &slope else { return 0 };
                face_drops(sl.drops[at(u + 1, v + 1, d + 1)], dir)
            };
            // the face's crack edges: its cell's crack faces across the plane's two axes, u-, u+, v-, v+
            let (au, av) = ((a + 1) % 3, (a + 2) % 3);
            // and, on a side face, the bedding line across it (bits 24-31, `crack::bed`)
            let edges = |u: usize, v: usize, d: usize| -> u32 {
                let Some(k) = cracks else { return 0 };
                let (u, v, d) = (u + 1, v + 1, d + 1);
                let k = &k[at(u, v, d)];
                let f = k[0] as u32;
                let bed = if dir < 4 { k[1 + dir] as u32 } else { 0 };
                (f >> (2 * au + 1) & 1) | (f >> (2 * au) & 1) << 1 | (f >> (2 * av + 1) & 1) << 2 | (f >> (2 * av) & 1) << 3 | bed << 4
            };
            let joins_t: &[u64; 1024] = &JOINS;
            // the culling rule above, for one cell: it hides a face behind it (glass and fancy cutout blocks do not);
            // not by `any_glass` and `any_cut`, which miss a pane only `raw` holds
            let hides = |c: u16| c != 0 && !(glass && is_in(glass_t, c)) && !(cutout && is_in(cut_t, c));
            for d in 0..CS as usize {
                let rows = &mut planes[d];
                for v in 0..CS as usize {
                    while rows[v] != 0 {
                        let u = rows[v].trailing_zeros() as usize;
                        let m = mat(u, v, d);
                        let o = ao(u, v, d);
                        // a joining block's faces merge with those of the same sides alone (the middle of a wall). Not on
                        // coarse levels, whose quads carry the leaves over them there; the shader draws it with no frame
                        let jm = cutout && is_in(joins_t, m);
                        let sides = |u: usize, v: usize| if jm { join_bits(raw.unwrap_or(cells), a, s, u, v, d, m, &hides) } else { 0 };
                        let j = sides(u, v);
                        let ck = edges(u, v, d);
                        // a crack's edges win over a slope (both ride on bits 20-23)
                        let dr = if ck == 0 { drops(u, v, d) } else { 0 };
                        // a cutout block's face never merges either: each carries its own way to wood and its
                        // own fluff (ADR 0090); nor does a sloped one
                        let merge = lattice > 1 && o == 0 && ck == 0 && dr == 0 && !(any_cut && is_in(cut_t, m));
                        // a merged quad has one occlusion per corner: only open faces merge
                        let open = |u: usize, v: usize| ao(u, v, d) == 0 && edges(u, v, d) == 0 && drops(u, v, d) == 0;
                        let alike = |u: usize, v: usize| mat(u, v, d) == m && open(u, v) && sides(u, v) == j;
                        let mut w = 1;
                        if merge {
                            // never across a lattice line
                            while u + w < 32 && !(u + w).is_multiple_of(lattice) && rows[v] >> (u + w) & 1 == 1 && alike(u + w, v) {
                                w += 1;
                            }
                        }
                        let mask = (((1u64 << w) - 1) << u) as u32;
                        let mut h = 1;
                        if merge {
                            while v + h < 32 && (v + h) % lattice != 0 && rows[v + h] & mask == mask && (u..u + w).all(|i| alike(i, v + h)) {
                                h += 1;
                            }
                        }
                        for r in &mut rows[v..v + h] {
                            *r &= !mask;
                        }
                        // position of the quad's min corner in cells; + faces sit on the far side of the cell
                        let dd = d + if s == 0 { 1 } else { 0 };
                        let (x, y, z) = match a {
                            0 => (dd, u, v),
                            1 => (v, dd, u),
                            _ => (u, v, dd),
                        };
                        let lo = x as u32 | (y as u32) << 6 | (z as u32) << 12 | ((w - 1) as u32) << 18
                            | ((h - 1) as u32) << 23 | (dir as u32) << 28 | ((dr != 0) as u32) << 31;
                        let g = if any_glass && is_in(glass_t, m) {
                            7
                        } else if any_cut && is_in(cut_t, m) {
                            6
                        } else {
                            dir
                        };
                        // a joining block is never cutout nor bedded rock and does not fall (`blocks::Registry::parse`): bits 20-27 are free
                        let mut j = j;
                        if g == 6 {
                            j |= twig_bits(root[match a { 0 => pidx(d + 1, u + 1, v + 1), 1 => pidx(v + 1, d + 1, u + 1), _ => pidx(u + 1, v + 1, d + 1) }], a) << 20;
                            // bit 25: it opens on air (the client's fluff grows there only)
                            j |= ((!occ(u + 1, v + 1, if s == 0 { d + 2 } else { d })) as u32) << 25;
                        }
                        groups[g].push([lo, id_bits(m) | o << 8 | j | (ck | dr) << 20]);
                    }
                }
            }
        }
    }
    // The cutout faces that open on air first: the client's fluff passes draw those alone (ADR 0103).
    let n_fluff = groups[6].iter().filter(|q| q[1] >> 25 & 1 == 1).count() as u32;
    let mut counts = [0u32; 6];
    let mut quads = Vec::with_capacity(groups.iter().map(|g| g.len()).sum());
    for (i, g) in groups.iter().enumerate() {
        if i < 6 {
            counts[i] = g.len() as u32;
        }
        if i == 6 {
            quads.extend(g.iter().filter(|q| q[1] >> 25 & 1 == 1));
            quads.extend(g.iter().filter(|q| q[1] >> 25 & 1 == 0));
        } else {
            quads.extend_from_slice(g);
        }
    }
    let n_cut = groups[6].len() as u32;
    Mesh { quads, counts, cut: n_cut, ray_cut: if cut == Cut::Full { n_cut } else { 0 }, fluff: n_fluff, glass: groups[7].len() as u32, still: 0, low: 0, water: 0 }
}

/// The slopes of a chunk's loose blocks (ADR 0101), from its padded cells.
struct Slope {
    /// Per padded cell, the corners of its top lowered by a cell: bit cx + 2 cy, corner (cx, cy) the grid point
    /// at x + cx, y + cy.
    drops: Vec<u8>,
    /// Side faces drawn although a loose neighbour hides them, per direction 0..4, as the mesher's columns
    /// (`cols[a]`, bits along the axis): where the neighbour's top may slope away below this block's.
    extra: Box<[[u64; P * P]; 4]>,
}

/// A loose block with open air over it draws its top as a slope (ADR 0101): a corner comes down a cell where its grid
/// point may sink: of the four cells around it at the block's layer, one open, the others loose blocks, the four above
/// open. A point depends only on itself, so faces agree across chunks (the padding holds all four). A block whose four
/// corners would all sink keeps its top (a lone block or a one-wide ridge). Where a neighbour's top sinks and this
/// one's does not, the side between them shows, with its own corners' heights.
fn slopes(cells: &[u16; P * P * P], falls_t: &[u64; 1024], held: &[usize]) -> Option<Slope> {
    // a held cell reads as a loose block (`HELD`), though it is meshed as air
    const HELD: u16 = u16::MAX;
    let cell = |i: usize| if held.contains(&i) { HELD } else { cells[i] };
    let loose = |c: u16| c == HELD || c != 0 && is_in(falls_t, c);
    // grid point (x, y) at the top of layer z: x, y the cell after it, 1..P-1
    let sinks = |x: usize, y: usize, z: usize| {
        let around = [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)];
        around.iter().all(|&(i, j)| cell(pidx(i, j, z + 1)) == 0)
            && around.iter().any(|&(i, j)| cell(pidx(i, j, z)) == 0)
            && around.iter().all(|&(i, j)| { let c = cell(pidx(i, j, z)); c == 0 || loose(c) })
    };
    let mut out: Option<Slope> = None;
    for z in 1..P - 1 {
        for y in 1..P - 1 {
            for x in 1..P - 1 {
                if !(cells[pidx(x, y, z)] != 0 && loose(cells[pidx(x, y, z)])) || cell(pidx(x, y, z + 1)) != 0 {
                    continue;
                }
                let mut d = 0u8;
                for c in 0..4 {
                    d |= (sinks(x + (c & 1), y + (c >> 1), z) as u8) << c;
                }
                // each side (+x, -x, +y, -y) and its two corners
                let edge = [0b1010u8, 0b0101, 0b1100, 0b0011];
                let near = [pidx(x + 1, y, z), pidx(x - 1, y, z), pidx(x, y + 1, z), pidx(x, y - 1, z)];
                let extra: Vec<usize> = (0..4).filter(|&s| d & edge[s] != 0 && loose(cell(near[s]))).collect();
                if d == 15 {
                    d = 0;
                }
                if d == 0 && extra.is_empty() {
                    continue;
                }
                let sl = out.get_or_insert_with(|| Slope { drops: vec![0; P * P * P], extra: Box::new([[0; P * P]; 4]) });
                sl.drops[pidx(x, y, z)] = d;
                for s in extra {
                    // a = x: u = y, v = z; a = y: u = z, v = x (the mesher's columns)
                    if s < 2 {
                        sl.extra[s][z * P + y] |= 1 << x;
                    } else {
                        sl.extra[s][x * P + z] |= 1 << y;
                    }
                }
            }
        }
    }
    out
}

/// A cell's lowered top corners (`Slope::drops`) as its face `dir` has them: bit du + 2 dv of the face's corner
/// (u, v as the mesher lays a face's plane out); a side's top edge comes down with the top, its foot never.
fn face_drops(d: u8, dir: usize) -> u32 {
    let at = |cx: u32, cy: u32| (d as u32 >> (cx + 2 * cy)) & 1;
    match dir {
        4 => d as u32,
        // +x, -x: u = y, v = z, the top's corners at dv = 1
        0 => at(1, 0) << 2 | at(1, 1) << 3,
        1 => at(0, 0) << 2 | at(0, 1) << 3,
        // +y, -y: u = z, v = x, the top's corners at du = 1
        2 => at(0, 1) << 1 | at(1, 1) << 3,
        3 => at(0, 0) << 1 | at(1, 0) << 3,
        _ => 0,
    }
}

/// Each padded cell's way to wood through cutout blocks (ADR 0090): the world direction 0..6 (+x, -x, +y, -y,
/// +z, -z) of the neighbour that leads to it, bits 0-2 (7: none within `TWIG_REACH` steps), and the steps less
/// one, bits 3-4. A cutout block on an opaque block that is not wood roots there, below it (-z), one step: a
/// shrub's twigs grow from the ground. Only in a chunk with cutout blocks, so a short walk over its cells.
const TWIG_REACH: u8 = 3;
fn roots(cells: &[u16; P * P * P], cut_t: &[u64; 1024]) -> Vec<u8> {
    let (wood_t, glass_t): (&[u64; 1024], &[u64; 1024]) = (&WOOD, &GLASS);
    let step = [1isize, -1, P as isize, -(P as isize), (P * P) as isize, -((P * P) as isize)];
    // the neighbour of cell i (at x, y, z) the way k, inside the padded grid
    let next = |i: usize, k: usize| -> Option<usize> {
        let (x, y, z) = (i % P, i / P % P, i / (P * P));
        let c = [x, y, z][k / 2];
        (if k.is_multiple_of(2) { c + 1 < P } else { c > 0 }).then(|| (i as isize + step[k]) as usize)
    };
    let mut root = vec![7u8; P * P * P];
    let mut ring = Vec::new();
    let is_cut = |c: u16| c != 0 && is_in(cut_t, c) && !is_in(glass_t, c);
    // the padding too: a crown across a chunk's edge roots through its neighbour's cells there.
    // shortcut: wood more than the padding away is not seen, so a bare crown's blocks at a chunk edge may lose
    // their twigs; mesh with a halo of TWIG_REACH cells if that shows
    for i in 0..P * P * P {
        if !is_cut(cells[i]) {
            continue;
        }
        let k = (0..6).find(|&k| next(i, k).is_some_and(|j| is_in(wood_t, cells[j]))).or_else(|| {
            let under = cells[next(i, 5)?];
            (under != 0 && !is_cut(under) && !is_in(glass_t, under)).then_some(5)
        });
        if let Some(k) = k {
            root[i] = k as u8;
            ring.push(i);
        }
    }
    // outward a ring at a time; a cell takes the first way it is reached by
    for n in 1..TWIG_REACH {
        let mut out = Vec::new();
        for &i in &ring {
            for k in 0..6 {
                let Some(j) = next(i, k) else { continue };
                if root[j] == 7 && is_cut(cells[j]) {
                    root[j] = (k ^ 1) as u8 | n << 3; // back toward i
                    out.push(j);
                }
            }
        }
        ring = out;
    }
    root
}

/// A cell's way to wood (`roots`) as its face of axis `a` carries it: side u-, u+, v-, v+ (1..4), 5 behind or in front,
/// 0 none (as every coarse quad); steps less one above, in bits 20-24 of the quad's high word.
fn twig_bits(r: u8, a: usize) -> u32 {
    let k = (r & 7) as usize;
    if k == 7 {
        return 0;
    }
    // wood above (+z, k 4) folds the painting like wood behind: hinged there the twigs would hang down as streamers
    let side = match (k / 2 + 3 - a) % 3 {
        _ if k == 4 => 5,
        0 => 5,
        // an odd world direction is the negative one: the u- or v- side
        1 => 1 + (!k as u32 & 1),
        _ => 3 + (!k as u32 & 1),
    };
    side | ((r >> 3) as u32) << 3
}

/// The sides of joining block `m`'s face at (u, v, d) of axis `a`, side `s` that meet the same block whose face
/// there is drawn too (`hides`: the mesher's culling rule): u-, u+, v-, v+ as bits 24-27 (ADR 0085); and the corners
/// where a frame turns inward, both sides joined and the diagonal not, (u, v) at bits 20 + u + 2v. Out of the mesher's loop: few blocks join.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn join_bits(cells: &[u16; P * P * P], a: usize, s: usize, u: usize, v: usize, d: usize, m: u16, hides: &dyn Fn(u16) -> bool) -> u32 {
    // padded coordinates: the face's cell is (u + 1, v + 1, d + 1), the cell in front of it fd
    let fd = if s == 0 { d + 2 } else { d };
    let cell = |u: usize, v: usize, d: usize| match a {
        0 => cells[pidx(d, u, v)],
        1 => cells[pidx(v, d, u)],
        _ => cells[pidx(u, v, d)],
    };
    let same = |nu: usize, nv: usize| cell(nu, nv, d + 1) == m && !hides(cell(nu, nv, fd));
    let on = [same(u, v + 1), same(u + 2, v + 1), same(u + 1, v), same(u + 1, v + 2)];
    let sides: u32 = (0..4).map(|i| (on[i] as u32) << i).sum();
    let corners: u32 = (0..4).map(|c| ((on[c & 1] && on[2 + (c >> 1)] && !same(u + 2 * (c & 1), v + 2 * (c >> 1))) as u32) << c).sum();
    sides << 24 | corners << 20
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_cell_has_six_faces_and_slab_merges() {
        let mut c = Box::new([0u16; P * P * P]);
        c[pidx(5, 5, 5)] = 3;
        let m = mesh(&c, 8);
        assert_eq!(m.counts, [1; 6]);
        let mut c = Box::new([0u16; P * P * P]);
        for z in 1..33 {
            for x in 1..33 {
                c[pidx(x, 1, z)] = 1;
            }
        }
        let m = mesh(&c, 8);
        assert_eq!(m.counts[2], 16); // the top merged into 8x8 quads, one per lattice cell
        let m = mesh(&c, 1);
        assert_eq!(m.counts[2], 1024);
    }

    /// The slow path, face by face: each solid cell's face whose neighbour does not hide it, as (cell, dir,
    /// block). `hides` is the rule: before ADR 0069 any solid neighbour, with cutout blocks an opaque one.
    fn faces_one_by_one(c: &[u16; P * P * P], hides: impl Fn(u16, u16) -> bool) -> Vec<([usize; 3], u32, u16)> {
        let mut out = Vec::new();
        for z in 1..P - 1 {
            for y in 1..P - 1 {
                for x in 1..P - 1 {
                    let m = c[pidx(x, y, z)];
                    if m == 0 {
                        continue;
                    }
                    for (dir, (dx, dy, dz)) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].into_iter().enumerate() {
                        let n = c[pidx((x as i32 + dx) as usize, (y as i32 + dy) as usize, (z as i32 + dz) as usize)];
                        if !hides(m, n) {
                            out.push(([x - 1, y - 1, z - 1], dir as u32, m));
                        }
                    }
                }
            }
        }
        out.sort();
        out
    }
    /// A quad of one cell (lattice 1 merges nothing) as (the cell it belongs to, dir, block).
    fn face_of(q: &[u32; 2]) -> ([usize; 3], u32, u16) {
        let dir = (q[0] >> 28) & 7;
        let mut p = [(q[0] & 63) as usize, (q[0] >> 6 & 63) as usize, (q[0] >> 12 & 63) as usize];
        if dir % 2 == 0 {
            p[dir as usize / 2] -= 1; // a + face sits on the far side of its cell
        }
        (p, dir, quad_id(q[1]))
    }

    /// Far colour's spike: the quads of a cell that carries a canopy's cover take its column's leaves, and a quad
    /// over columns of different leaves is cut into one a column.
    #[test]
    fn a_covered_cells_quads_take_their_columns_leaves() {
        // covered cells two high on plain ground, every column its own leaves: their top and upper sides merge
        let mut c = [0u16; P * P * P];
        let mut leaf = [0u8; P * P];
        let l = |x: usize, y: usize| 1 + ((x * 7 + y * 13) % 200) as u32;
        for y in 0..P {
            for x in 0..P {
                c[pidx(x, y, 1)] = 3;
                leaf[x + y * P] = l(x, y) as u8;
                if (9..17).contains(&x) && (9..17).contains(&y) {
                    c[pidx(x, y, 2)] = 3 | 9 << 12;
                    c[pidx(x, y, 3)] = 3 | 9 << 12;
                }
            }
        }
        // something built on the ground, of another block than the columns' top
        c[pidx(3, 3, 2)] = 5;
        // and a block of the ground's own kind built on a covered column: no cover in it, so not the column's top
        c[pidx(10, 10, 4)] = 3;
        // and a pane of glass, which the mesher lists after the land
        c[pidx(20, 20, 2)] = crate::blocks::BLOCKS.id("glass");
        let mut m = mesh(&c, 8);
        assert!(m.quads.iter().filter(|q| q[0] >> 28 & 7 == 4 && q[1] >> 20 & 15 != 0).count() < 16, "the tops merge");
        // the tile's tops: the covered columns' carry their cover, as the cells do
        let top: [[u16; 3]; P * P] = std::array::from_fn(|k| [if (9..17).contains(&(k % P)) && (9..17).contains(&(k / P)) { 3 | 9 << 12 } else { 3 }; 3]);
        let tail = m.quads[m.counts.iter().sum::<u32>() as usize..].to_vec();
        leaves_onto(&mut m, &leaf, &top);
        assert!(!tail.is_empty() && m.quads[m.counts.iter().sum::<u32>() as usize..] == tail[..], "what is not land stays as it was");
        assert!(m.quads.iter().filter(|q| quad_id(q[1]) == 5).all(|q| q[1] >> 24 == 0), "what is not the column's top takes none");
        let land = m.counts.iter().sum::<u32>() as usize;
        assert_eq!(land + tail.len(), m.quads.len());
        assert!(m.quads[..land].windows(2).all(|w| w[0][0] >> 28 & 7 <= w[1][0] >> 28 & 7), "still grouped by face");
        // a quad's (x, y) to its padded column, by face: a + face sits on its cell's far side
        for (d, dx, dy, n) in [(0, 0, 1, 16), (1, 1, 1, 16), (2, 1, 0, 16), (3, 1, 1, 16), (4, 1, 1, 63)] {
            let qs: Vec<[u32; 2]> = m.quads.iter().copied().filter(|q| q[0] >> 28 & 7 == d && q[1] >> 20 & 15 != 0).collect();
            assert_eq!(qs.len(), n, "face {d}: a quad a column");
            for q in qs {
                let (x, y) = ((q[0] & 63) as usize, (q[0] >> 6 & 63) as usize);
                assert_eq!((q[1] >> 24, q[1] >> 20 & 15, quad_id(q[1])), (l(x + dx, y + dy), 9, 3), "face {d} at {x} {y}");
            }
        }
        // uncovered ground takes its columns' bytes too (there a patch's share, `biomes::Rows::far_code`)
        let (built, plain): (Vec<[u32; 2]>, Vec<[u32; 2]>) = m.quads.iter().copied().filter(|q| q[0] >> 28 & 7 == 4 && q[1] >> 20 & 15 == 0 && quad_id(q[1]) == 3).partition(|q| (q[0] & 63, q[0] >> 6 & 63) == (9, 9));
        assert_eq!(built.iter().map(|q| q[1] >> 24).collect::<Vec<_>>(), [0], "the ground's kind without the column's cover takes none");
        assert!(plain.len() > 64 && plain.iter().all(|q| q[0] >> 18 & 1023 == 0 && q[1] >> 24 == l((q[0] & 63) as usize + 1, (q[0] >> 6 & 63) as usize + 1)), "the ground's tops, a quad a column");
    }

    #[test]
    fn a_cells_cover_rides_into_its_quads_and_stops_their_merge() {
        // far colour's spike: the four bits over a far cell's block id (`world::FAR_COVER`)
        let mut c = [0u16; P * P * P];
        for x in 1..5 {
            c[pidx(x, 1, 1)] = 3 | if x < 3 { 4 } else { 9 } << 12;
        }
        let m = mesh(&c, 8);
        let tops: Vec<(u32, u16, u32)> = m.quads.iter().filter(|q| q[0] >> 28 & 7 == 4).map(|q| (q[1] >> 20 & 15, quad_id(q[1]), q[0] >> 18 & 31)).collect();
        assert_eq!(tops, [(4, 3, 1), (9, 3, 1)], "cover, block, width - 1");
    }

    /// ADR 0094: a crack along the top of one cell of a row draws on its two side faces' upper edges (u+ of a y face:
    /// u is z there) and stops them merging; its own top lies on the plane and draws nothing; the rest merge as before.
    #[test]
    fn a_crack_marks_the_edges_of_the_faces_beside_it_and_stops_their_merge() {
        let mut c = [0u16; P * P * P];
        let mut k = [[0u8; 5]; P * P * P];
        for x in 1..6 {
            c[pidx(x, 1, 1)] = 3;
        }
        k[pidx(3, 1, 1)][0] = crate::crack::PL;
        let plain = mesh_cut(&c, 8, Cut::Solid, false);
        let m = mesh_cracked(&c, 8, Cut::Solid, false, Some(&k), &[], None);
        let cracked: Vec<[u32; 2]> = m.quads.iter().copied().filter(|q| q[1] >> 20 != 0).collect();
        assert_eq!(cracked.len(), 2, "{cracked:?}");
        for q in &cracked {
            assert_eq!((q[1] >> 20, q[0] >> 18 & 1023), (2, 0), "u+ only, one cell");
            assert!([2, 3].contains(&(q[0] >> 28 & 7)), "the y faces");
        }
        assert_eq!(m.quads.len(), plain.quads.len() + 4, "each y face split in three");
        assert_eq!(mesh_cracked(&c, 8, Cut::Solid, false, None, &[], None).quads, plain.quads);
        // a bedding line on the cell's +j face rides on bits 24-31 of that face alone, and stops its merge too
        let mut k = [[0u8; 5]; P * P * P];
        k[pidx(3, 1, 1)][1 + 2] = 0xa5;
        let m = mesh_cracked(&c, 8, Cut::Solid, false, Some(&k), &[], None);
        let lined: Vec<[u32; 2]> = m.quads.iter().copied().filter(|q| q[1] >> 20 != 0).collect();
        assert_eq!(lined.len(), 1, "{lined:?}");
        assert_eq!((lined[0][1] >> 24, lined[0][1] >> 20 & 15, lined[0][0] >> 28 & 7, lined[0][0] >> 18 & 1023), (0xa5, 0, 2, 0));
    }

    /// Ids to 4095 ride in a quad (`id_bits`: 0-7 and 16-19) beside occlusion (8-15) and crack, slope, twig, join and
    /// bedding bits (20-31), and come back whole; blocks 300 and 4095 mesh as them.
    #[test]
    fn a_quad_carries_a_12_bit_block_id_beside_its_other_bits() {
        for id in 0..crate::blocks::IDS as u16 {
            assert_eq!(id_bits(id) & 0xfff0_ff00, 0, "{id}: clear of the other bits");
            assert_eq!(quad_id(id_bits(id) | 0xfff0_ff00), id, "{id}");
        }
        let mut c = [0u16; P * P * P];
        let mut k = [[0u8; 5]; P * P * P];
        for x in 1..6 {
            c[pidx(x, 1, 1)] = 4095;
            c[pidx(x, 5, 5)] = 300;
        }
        k[pidx(3, 1, 1)][0] = crate::crack::PL;
        k[pidx(3, 1, 1)][1 + 2] = 0xa5;
        let m = mesh_cracked(&c, 8, Cut::Solid, false, Some(&k), &[], None);
        assert!(m.quads.iter().all(|q| [300, 4095].contains(&quad_id(q[1]))));
        assert_eq!(m.quads.iter().filter(|q| quad_id(q[1]) == 300).count(), 6, "a merged row: six faces");
        let lined: Vec<[u32; 2]> = m.quads.iter().copied().filter(|q| q[1] >> 24 != 0).collect();
        assert_eq!(lined.len(), 1, "{lined:?}");
        assert_eq!((quad_id(lined[0][1]), lined[0][1] >> 24, lined[0][1] >> 20 & 15), (4095, 0xa5, 2), "its id, its bedding line and its crack");
    }

    /// ADR 0090: a cutout face carries where its way to wood leads (bits 20-22: 1..4 u-, u+, v-, v+, 5 behind, 0 none
    /// within three blocks) and how far (bits 23-24, steps less one), so a bare crown's twigs grow from the log.
    #[test]
    fn leaf_faces_know_the_way_to_the_wood() {
        let b = &crate::blocks::BLOCKS;
        let (log, leaves, stone) = (b.id("log"), b.id("broadleaf leaves"), b.id("stone"));
        let mut c = Box::new([0u16; P * P * P]);
        for z in 10..13 {
            c[pidx(10, 10, z)] = log;
        }
        for x in 11..15 {
            c[pidx(x, 10, 11)] = leaves; // a row out from the log along +x: 1, 2, 3 steps, then none
        }
        c[pidx(10, 11, 11)] = leaves; // beside the log on +y
        c[pidx(20, 20, 20)] = leaves; // alone in the air
        c[pidx(10, 10, 9)] = leaves; // under the log
        c[pidx(5, 5, 5)] = stone;
        c[pidx(5, 5, 6)] = leaves; // a shrub on the ground
        c[pidx(0, 28, 11)] = log; // in the padding: the neighbour chunk's log and leaf
        c[pidx(0, 29, 11)] = leaves;
        c[pidx(1, 29, 11)] = leaves;
        for (cut, lattice) in [(Cut::Shell, 1), (Cut::Full, 1), (Cut::Shell, 8), (Cut::Full, 8)] {
            let m = mesh_cut(&c, lattice, cut, false);
            // a cutout face never merges: each is one cell's (level 0 meshes on a lattice of up to 8)
            assert!(m.quads[m.quads.len() - m.cut as usize..].iter().all(|q| (q[0] >> 18) & 1023 == 0), "{cut:?} {lattice}: merged");
            let twig = |at: [usize; 3], dir: u32| {
                let q = m.quads.iter().find(|q| { let (p, d, _) = face_of(q); p.map(|v| v + 1) == at && d == dir }).unwrap_or_else(|| panic!("no face {dir} at {at:?}"));
                ((q[1] >> 20) & 7, (q[1] >> 23) & 3)
            };
            // +y face (a = y: u = z, v = x): the log at -x is v-; +z face (u = x, v = y): u-
            assert_eq!(twig([11, 10, 11], 2), (3, 0), "{cut:?}");
            assert_eq!(twig([11, 10, 11], 4), (1, 0));
            assert_eq!(twig([12, 10, 11], 4), (1, 1), "two steps on, the same way");
            assert_eq!(twig([13, 10, 11], 5), (1, 2));
            assert_eq!(twig([14, 10, 11], 4).0, 0, "four steps: none");
            assert_eq!(twig([14, 10, 11], 0).0, 0);
            assert_eq!(twig([10, 11, 11], 2), (5, 0), "the log behind the face");
            assert_eq!(twig([10, 11, 11], 4), (3, 0), "+z face of the leaf on +y: the log at -y is v-");
            assert_eq!(twig([20, 20, 20], 4).0, 0, "no wood, no ground");
            // wood above: the twigs fold from the face's middle (reach up and out), never hang from the top edge
            assert_eq!(twig([10, 10, 9], 0), (5, 0), "wood above a side face folds");
            assert_eq!(twig([10, 10, 9], 3), (5, 0));
            assert_eq!(twig([5, 5, 6], 4), (5, 0), "a shrub roots in the ground under it");
            assert_eq!(twig([5, 5, 6], 0), (3, 0), "+x face (u = y, v = z): the ground at -z is v-");
            assert_eq!(twig([1, 29, 11], 4), (1, 1), "rooted through the next chunk's leaf, in the padding");
            // bit 25: the face opens on air, where the client grows its fluff (fancy leaves keep inner faces)
            let open = |at: [usize; 3], dir: u32| m.quads.iter().find(|q| { let (p, d, _) = face_of(q); p.map(|v| v + 1) == at && d == dir }).map(|q| q[1] >> 25 & 1);
            assert_eq!(open([11, 10, 11], 2), Some(1));
            assert_eq!(open([11, 10, 11], 0), if cut == Cut::Full { Some(0) } else { None }, "against a leaf");
        }
    }

    /// ADR 0085: a joining block's face carries which in-plane neighbours are the same block with that face open (bits
    /// 24-27: u-, u+, v-, v+), so the frame is drawn on the outer edge only.
    #[test]
    fn lamps_know_their_neighbours_in_the_wall() {
        let b = &crate::blocks::BLOCKS;
        let (lamp, stone) = (b.id("lamp"), b.id("stone"));
        let mut c = Box::new([0u16; P * P * P]);
        // a row of three lamps along x at y = 5, z = 5, stone beside the last; a stone in front (+z) of the first
        for x in 5..8 {
            c[pidx(x, 5, 5)] = lamp;
        }
        c[pidx(8, 5, 5)] = stone;
        c[pidx(5, 5, 6)] = stone;
        let m = mesh_cut(&c, 8, Cut::Shell, false);
        let mask = |cell: [usize; 3], dir: u32| {
            let q = m.quads.iter().find(|q| face_of(q).0 == cell && face_of(q).1 == dir).expect("face");
            q[1] >> 24
        };
        // +y faces (a = y: u = z, v = x): the middle lamp joins both ways along x (v), the first only to +x
        assert_eq!(mask([4, 4, 4], 2), 8);
        assert_eq!(mask([5, 4, 4], 2), 4 | 8);
        assert_eq!(mask([6, 4, 4], 2), 4); // stone beyond is not a lamp
        // +z faces (a = z: u = x, v = y): the first lamp's is covered, so the second does not join to it
        assert_eq!(mask([5, 4, 4], 4), 2);
        // stone carries no mask
        assert!(m.quads.iter().filter(|q| face_of(q).2 == stone).all(|q| q[1] >> 16 == 0));

        // a column of three lamps along y, their -x faces (a = x: u = y, v = z; front at x - 1): a glass pane in
        // front of the middle one leaves its face drawn, so it still joins both ways (as fancy leaves would)
        let glass = b.id("glass");
        let mut c = Box::new([0u16; P * P * P]);
        for y in 10..13 {
            c[pidx(10, y, 10)] = lamp;
        }
        c[pidx(9, 11, 10)] = glass;
        let m = mesh_cut(&c, 8, Cut::Shell, true);
        let mask = |cell: [usize; 3], dir: u32| {
            let q = m.quads.iter().find(|q| face_of(q).0 == cell && face_of(q).1 == dir).expect("face");
            q[1] >> 24
        };
        assert_eq!(mask([9, 9, 9], 1), 2);
        assert_eq!(mask([9, 10, 9], 1), 1 | 2);
        assert_eq!(mask([9, 11, 9], 1), 1);
        // the same with the pane cleared by the skirts, held only by the cells before them
        let raw = c.clone();
        c[pidx(9, 11, 10)] = 0;
        let m = mesh_cracked(&c, 8, Cut::Shell, true, None, &[], Some(&raw));
        let q = m.quads.iter().find(|q| face_of(q).0 == [9, 9, 9] && face_of(q).1 == 1).expect("face");
        assert_eq!(q[1] >> 24, 2);
    }

    /// A wall of casings with a notch: the frame's inner corner is told (bits 20-23) to the one face whose two sides are joined and
    /// whose diagonal is open; the faces in the middle, all alike, are one quad; and the quads cover what one a face would. A coarse
    /// level's carry none of it: its bits are the canopy's there (`leaves_onto`).
    #[test]
    fn a_wall_of_casings_turns_its_frame_inward_and_merges_its_middle() {
        let casing = crate::blocks::BLOCKS.id("boiler casing");
        let mut c = Box::new([0u16; P * P * P]);
        // 6 by 6 on the lattice's first cell (x, z), one cell deep, without the one at x = 6, z = 6
        for z in 1..7 {
            for x in 1..7 {
                c[pidx(x, 5, z)] = if (x, z) == (6, 6) { 0 } else { casing };
            }
        }
        // each quad of the +y faces laid out cell by cell: (z, x) -> its bits
        let faces = |m: &Mesh| {
            let mut out = std::collections::BTreeMap::new();
            for q in m.quads.iter().filter(|q| q[0] >> 28 & 7 == 2) {
                for (w, h) in (0..=q[0] >> 18 & 31).flat_map(|w| (0..=q[0] >> 23 & 31).map(move |h| (w, h))) {
                    assert_eq!(out.insert(((q[0] >> 12 & 63) + w, (q[0] & 63) + h), q[1] >> 20), None, "a face drawn twice");
                }
            }
            out
        };
        let (one, merged) = (mesh_cut(&c, 1, Cut::Shell, false), mesh_cut(&c, 8, Cut::Shell, false));
        assert_eq!(faces(&one), faces(&merged), "merged as one a face");
        let f = faces(&one);
        assert_eq!(f.len(), 35);
        assert_eq!(f[&(4, 4)], 15 << 4 | 8, "the notch is over its u+ v+ corner");
        assert_eq!(f[&(2, 2)], 15 << 4, "a middle one");
        assert_eq!(f[&(0, 0)], (2 | 8) << 4, "the corner by the origin");
        assert_eq!(f.values().filter(|b| **b & 15 != 0).count(), 1);
        let n = |m: &Mesh| m.quads.iter().filter(|q| q[0] >> 28 & 7 == 2).count();
        assert!(n(&one) == 35 && n(&merged) <= 14, "{} quads", n(&merged));
        assert!(mesh(&c, 8).quads.iter().all(|q| q[1] >> 20 == 0), "a coarse level's");
    }

    /// ADR 0069: with cutout blocks a face is culled only against an opaque neighbour; without, the mesher is
    /// the old one. Both against the slow path, on a chunk of stone, leaves, shrub and air at random.
    #[test]
    fn faces_are_culled_only_against_opaque_neighbours() {
        let b = &crate::blocks::BLOCKS;
        let (stone, leaves, shrub) = (b.id("stone"), b.id("broadleaf leaves"), b.id("shrub"));
        let mut c = Box::new([0u16; P * P * P]);
        let mut h = 12345u32;
        for v in c.iter_mut() {
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            *v = [0, 0, stone, leaves, leaves, shrub][(h % 6) as usize];
        }
        let fancy = mesh_cut(&c, 1, Cut::Full, true);
        let mut got: Vec<_> = fancy.quads.iter().map(face_of).collect();
        got.sort();
        assert_eq!(got, faces_one_by_one(&c, |_, n| b.opaque(n)), "fancy");
        let n_opq = fancy.quads.len() - fancy.cut as usize;
        assert_eq!(fancy.ray_cut, fancy.cut, "fancy: a ray passes their holes");
        assert!(fancy.cut > 0 && fancy.quads[n_opq..].iter().all(|q| !b.opaque(quad_id(q[1]))), "the cutout quads come last");
        assert!(fancy.quads[..n_opq].iter().all(|q| b.opaque(quad_id(q[1]))));
        // those that open on air first, `fluff` of them: the client's fluff passes draw only these (ADR 0103)
        let (cuts, n) = (&fancy.quads[n_opq..], fancy.fluff as usize);
        let open = |q: &[u32; 2]| q[1] >> 25 & 1 == 1;
        assert!(n > 0 && n < cuts.len(), "a crown has open and inner faces: {n} of {}", cuts.len());
        assert!(cuts[..n].iter().all(open) && !cuts[n..].iter().any(open));
        let solid = mesh(&c, 1);
        let mut got: Vec<_> = solid.quads.iter().map(face_of).collect();
        got.sort();
        assert_eq!(got, faces_one_by_one(&c, |_, n| n != 0), "a coarse level is the old mesher");
        assert_eq!(solid.cut, 0);
        {
            let fast = mesh_cut(&c, 1, Cut::Shell, true);
            let mut got: Vec<_> = fast.quads.iter().map(face_of).collect();
            got.sort();
            // fast: a cutout block hides its own kind's faces (no inner faces in a crown), never an opaque
            // block's: the ground under a shrub shows through its holes
            assert_eq!(got, faces_one_by_one(&c, |me, n| b.opaque(n) || n != 0 && !b.opaque(me)), "fast");
            // its cutout blocks' quads go last too: the client draws their holes open (ADR 0088)
            let n_opq = fast.quads.len() - fast.cut as usize;
            assert_eq!(fast.ray_cut, 0, "fast: whole blocks to a ray");
            assert!(fast.cut > 0 && fast.quads[n_opq..].iter().all(|q| !b.opaque(quad_id(q[1]))), "fast: the cutout quads come last");
            assert!(fast.quads[..n_opq].iter().all(|q| b.opaque(quad_id(q[1]))));
        }
        // a chunk with no cutout block meshes the same either way
        let rock: Box<[u16; P * P * P]> = Box::new(c.map(|v| if v == 0 { 0 } else { stone }));
        assert_eq!(mesh_cut(&rock, 8, Cut::Full, true).quads, mesh(&rock, 8).quads);
    }

    /// ADR 0081: a glass face is culled against an opaque neighbour or the same glass; nothing is culled against
    /// glass; the glass quads go last, after the cutout ones, fast or fancy.
    #[test]
    fn glass_is_culled_only_against_opaque_or_its_own_kind() {
        let b = &crate::blocks::BLOCKS;
        let (stone, leaves, glass, green) = (b.id("stone"), b.id("broadleaf leaves"), b.id("glass"), b.id("green glass"));
        let mut c = Box::new([0u16; P * P * P]);
        let mut h = 777u32;
        for v in c.iter_mut() {
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            *v = [0, 0, stone, leaves, glass, glass, green][(h % 7) as usize];
        }
        for fancy in [true, false] {
            let m = mesh_cut(&c, 1, if fancy { Cut::Full } else { Cut::Shell }, true);
            let mut got: Vec<_> = m.quads.iter().map(face_of).collect();
            got.sort();
            // what hides a face: an opaque block, the same glass, or (fast) a cutout block a cutout block's
            let cut = |c: u16| c != 0 && !b.opaque(c) && !b.glass(c);
            let hides = |me: u16, n: u16| n == me && b.glass(me) || b.opaque(n) || !fancy && cut(me) && cut(n);
            assert_eq!(got, faces_one_by_one(&c, hides), "fancy {fancy}");
            let g0 = m.quads.len() - m.glass as usize;
            assert!(m.glass > 0 && m.quads[g0..].iter().all(|q| b.glass(quad_id(q[1]))), "the glass quads come last");
            assert!(m.quads[..g0].iter().all(|q| !b.glass(quad_id(q[1]))));
            assert!(m.cut > 0, "the cutout quads are grouped fast or fancy");
        }
    }

    /// A quad's two triangles in cells, as shader.wgsl's `quad_corner` places them (ADR 0101): a sloped quad
    /// (bit 31) lowers corner (du, dv) by a cell where bit 20 + du + 2 dv is set, and splits along the other
    /// diagonal when its (0, 0) and (1, 1) corners differ.
    fn triangles(q: &[u32; 2]) -> [[[i32; 3]; 3]; 2] {
        let lo = q[0];
        let p = [(lo & 63) as i32, (lo >> 6 & 63) as i32, (lo >> 12 & 63) as i32];
        let (w, h, dir, sloped) = ((lo >> 18 & 31) as i32 + 1, (lo >> 23 & 31) as i32 + 1, (lo >> 28 & 7) as usize, lo >> 31 == 1);
        let drop = |du: u32, dv: u32| if sloped { (q[1] >> (20 + du + 2 * dv) & 1) as i32 } else { 0 };
        let alt = sloped && drop(0, 0) != drop(1, 1);
        let (cu, cv) = if alt { ([0, 1, 0, 1, 1, 0], [0, 0, 1, 0, 1, 1]) } else { ([0, 1, 1, 0, 1, 0], [0, 0, 1, 0, 1, 1]) };
        let a = dir / 2;
        let corner = |k: usize| {
            let (du, dv) = if dir % 2 == 1 { (cv[k], cu[k]) } else { (cu[k], cv[k]) };
            let mut c = p;
            c[(a + 1) % 3] += du as i32 * w;
            c[(a + 2) % 3] += dv as i32 * h;
            c[2] -= drop(du, dv);
            c
        };
        [[corner(0), corner(1), corner(2)], [corner(3), corner(4), corner(5)]]
    }

    /// ADR 0101: a loose block's top slopes down a cell at the corners where the ground beside it is a step lower;
    /// a lone block, a ridge one wide and a corner against stone keep theirs; its sides' top edges follow.
    #[test]
    fn a_loose_tops_corners_come_down_toward_a_lower_step() {
        let b = &crate::blocks::BLOCKS;
        let (stone, sand) = (b.id("stone"), b.id("sand"));
        let mut c = Box::new([0u16; P * P * P]);
        for x in 3..30 {
            for y in 3..30 {
                c[pidx(x, y, 5)] = stone;
            }
        }
        // a terrace four wide, three deep; a lone block; a ridge one wide; sand against a stone
        for x in 6..=9 {
            for y in 6..=8 {
                c[pidx(x, y, 6)] = sand;
            }
        }
        c[pidx(20, 20, 6)] = sand;
        for x in 14..=18 {
            c[pidx(x, 25, 6)] = sand;
        }
        c[pidx(20, 12, 6)] = sand;
        c[pidx(21, 12, 6)] = stone;
        let m = sloped(&c);
        let quad = |cell: [usize; 3], dir: u32| *m.quads.iter().find(|q| face_of(q).0 == cell.map(|v| v - 1) && face_of(q).1 == dir).expect("face");
        let drops = |cell: [usize; 3], dir: u32| {
            let q = quad(cell, dir);
            if q[0] >> 31 == 1 { q[1] >> 20 & 15 } else { 0 }
        };
        assert_eq!(drops([8, 8, 6], 4), 0b1100, "the +y edge: its two +y corners down");
        assert_eq!(drops([8, 7, 6], 4), 0, "inside the terrace");
        assert_eq!(drops([9, 8, 6], 4), 0b1110, "the outer corner: all but the inner corner down");
        assert_eq!(drops([20, 20, 6], 4), 0, "a lone block stays a block");
        assert_eq!(drops([16, 25, 6], 4), 0, "a ridge one wide stays");
        assert_eq!(drops([20, 12, 6], 4), 0b0101, "the corners at the stone stay up");
        // the side under the +y edge comes down to nothing; the +x side of the outer corner keeps one corner up
        assert_eq!(drops([8, 8, 6], 2), 0b1010, "a +y side (u = z, v = x): both top corners down");
        assert_eq!(drops([9, 8, 6], 0), 0b1100, "a +x side (u = y, v = z): both top corners down");        // the drawn corners: the edge's top runs from the cell's top at its back to a cell lower at its front
        let ts = triangles(&quad([8, 8, 6], 4));
        let mut zs: Vec<[i32; 3]> = ts.iter().flatten().copied().collect();
        zs.sort();
        zs.dedup();
        assert_eq!(zs, vec![[7, 7, 6], [7, 8, 5], [8, 7, 6], [8, 8, 5]], "the ramp's corners in chunk cells (0-based)");
        // a block gliding into the edge (meshed as air, held): its neighbour keeps the shape it has with it there
        c[pidx(7, 8, 6)] = 0;
        let held = mesh_as(&c, 1, Cut::Solid, false, None, &[pidx(7, 8, 6)], None, true);
        let d = |m: &Mesh| { let q = m.quads.iter().find(|q| face_of(q).0 == [7, 7, 5] && face_of(q).1 == 4).unwrap(); if q[0] >> 31 == 1 { q[1] >> 20 & 15 } else { 0 } };
        assert_eq!(d(&held), 0b1100, "held: as with the block there");
        assert_ne!(d(&sloped(&c)), 0b1100, "not held: it slopes toward the hole");
    }

    /// `mesh` with ADR 0101's slopes on, whatever the switch says (ADR 0106).
    fn sloped(c: &[u16; P * P * P]) -> Mesh {
        mesh_as(c, 1, Cut::Solid, true, None, &[], None, true)
    }

    /// ADR 0106: with the slopes off, a step of sand on sand meshes as plain blocks: no sloped quad.
    #[test]
    fn a_sand_step_has_no_sloped_quad() {
        let sand = crate::blocks::BLOCKS.id("sand");
        let mut c = Box::new([0u16; P * P * P]);
        for x in 3..30 {
            for y in 3..30 {
                c[pidx(x, y, 5)] = sand;
                if x < 16 {
                    c[pidx(x, y, 6)] = sand;
                }
            }
        }
        let sloped = mesh(&c, 1).quads.iter().filter(|q| q[0] >> 31 == 1).count();
        assert_eq!(sloped, 0, "{sloped} sloped quads on a step");
    }

    /// ADR 0101: a flat sand floor stays flat at the chunk's border: `generate` skirts the padding (air under air), and
    /// slopes read the neighbours' padding (the grid on the sea floor of the `high` view).
    #[test]
    fn a_flat_loose_floor_has_no_slopes_at_the_chunks_border() {
        let sand = crate::blocks::BLOCKS.id("sand");
        let mut raw = Box::new([0u16; P * P * P]);
        for i in 0..P * P * 8 {
            raw[i] = sand;
        }
        let mut c = raw.clone();
        crate::world::skirt(&mut c);
        let m = mesh_as(&c, 1, Cut::Solid, false, None, &[], Some(&raw), true);
        let sloped = m.quads.iter().filter(|q| q[0] >> 31 == 1).count();
        assert_eq!(sloped, 0, "{sloped} sloped quads on a flat floor");
    }

    /// ADR 0101: with slopes the terrain is still closed: every edge of a drawn triangle is met by another (an even
    /// count), over random heaps of sand and gravel with stones among them, across the edge between two chunks.
    #[test]
    fn slopes_leave_no_gap_within_or_between_chunks() {
        use std::collections::HashMap;
        let b = &crate::blocks::BLOCKS;
        let (stone, sand, gravel) = (b.id("stone"), b.id("sand"), b.id("gravel"));
        // two chunks along x: padded cells 0..66, the second's padded x 0 the first's 32
        const W: usize = 66;
        let mut world = vec![0u16; W * P * P];
        let wi = |x: usize, y: usize, z: usize| x + y * W + z * W * P;
        let mut h = 9u32;
        let mut rnd = |n: u32| {
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            h % n
        };
        for x in 4..62 {
            for y in 4..30 {
                world[wi(x, y, 4)] = stone;
                let top = rnd(4) as usize;
                for z in 5..5 + top {
                    world[wi(x, y, z)] = if rnd(9) == 0 { stone } else if rnd(3) == 0 { gravel } else { sand };
                }
            }
        }
        let mut edges: HashMap<([i32; 3], [i32; 3]), u32> = HashMap::new();
        let mut sloped = 0;
        for (k, x0) in [(0, 0), (1, 32)] {
            let mut c = Box::new([0u16; P * P * P]);
            for z in 0..P {
                for y in 0..P {
                    for x in 0..P {
                        c[pidx(x, y, z)] = world[wi(x0 + x, y, z)];
                    }
                }
            }
            let m = super::tests::sloped(&c);
            for q in &m.quads {
                sloped += (q[0] >> 31) as usize;
                for t in triangles(q) {
                    let t = t.map(|p| [p[0] + 32 * k, p[1], p[2]]);
                    let (e1, e2) = (t[1].map(|v| v as i64), t[2].map(|v| v as i64));
                    let o = t[0].map(|v| v as i64);
                    let (a, b) = ([e1[0] - o[0], e1[1] - o[1], e1[2] - o[2]], [e2[0] - o[0], e2[1] - o[1], e2[2] - o[2]]);
                    if [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] == [0, 0, 0] {
                        continue; // a side brought down to nothing
                    }
                    for (p, r) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                        *edges.entry(if p < r { (p, r) } else { (r, p) }).or_default() += 1;
                    }
                }
            }
        }
        assert!(sloped > 100, "{sloped} sloped quads");
        let open: Vec<_> = edges.iter().filter(|(_, n)| *n % 2 == 1).map(|(e, _)| *e).collect();
        assert!(open.is_empty(), "{} edges met once, as {:?}", open.len(), &open[..open.len().min(6)]);
    }

    #[test]
    fn a_floor_by_a_wall_is_occluded_at_the_wall() {
        // a floor at y = 1, a wall along x = 6 on top of it: the floor cell at x = 5 has its +x corners shut
        let mut c = Box::new([0u16; P * P * P]);
        for z in 1..33 {
            for x in 1..33 {
                c[pidx(x, 1, z)] = 1;
            }
            c[pidx(6, 2, z)] = 1;
        }
        let m = mesh(&c, 1);
        let top = |x: u32, z: u32| m.quads.iter().find(|q| (q[0] >> 28) & 7 == 2 && q[0] & 63 == x && (q[0] >> 12) & 63 == z).unwrap()[1];
        // a=y: u = z, v = x; corners with v = 1 (x + 1) touch the wall
        let ao = top(4, 10) >> 8;
        assert_eq!(ao & 0b11, 0);
        assert_eq!((ao >> 4) & 0b11, 2); // the wall beside and diagonal
        assert_eq!(top(1, 10) >> 8, 0, "open floor");
    }
}

/// How many blocks each of the mesher's tables holds (see-through, glass, joining, wood, falling): for the test
/// that they follow a reload of the rows (ADR 0134).
#[doc(hidden)]
pub fn table_counts() -> [u32; 5] {
    [&SEE, &GLASS, &JOINS, &WOOD, &FALLS].map(|t| t.iter().map(|w| w.count_ones()).sum())
}
