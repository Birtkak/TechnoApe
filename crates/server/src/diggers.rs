//! Server: the machines that dig a whole shape ([draft], docs/plans/electric-to-space.md). The quarry takes a square hole down ahead of itself, a layer at
//! a time; the tunnel borer three by three straight ahead. Each goes over its cells in order, a block at a time by its power share, leaves what
//! it cannot dig (liquid, something built, rock past its grade), and puts what it digs into the holder, belt or chute behind it (`drills::mined`).
//! shortcut: nothing of it is saved; after a load it runs over the cells it already dug, some seconds.
use super::*;
use engine::power::MACHINES;
use glam::IVec3;

/// Cells looked at in one go at most, and the seconds it rests after a whole round found nothing.
const LOOKS: u32 = 256;
const REST_S: u64 = 10;

/// What a digger digs (taste defaults).
struct Shape {
    /// Its cells in all, and the way to the `i`th, as (ahead, aside, up).
    cells: u32,
    cell: fn(i32) -> (i32, i32, i32),
    /// The least grade of tool whose rock it takes, and its speed against a block's hardness, as a pick's.
    grade: u8,
    speed: f32,
    /// It takes ice and frost alone (`ice`).
    ice: bool,
}

/// 9 by 9, 48 deep from its own level: one part in two of a flat vein under it. Stone at six blocks a second.
const QUARRY: Shape = Shape { cells: 81 * 48, cell: |i| (1 + i % 9, i / 9 % 9 - 4, -(i / 81)), grade: 3, speed: 45.0, ice: false };
/// 3 by 3, 64 ahead, the machine at the middle of its mouth.
const BORER: Shape = Shape { cells: 9 * 64, cell: |i| (1 + i / 9, i % 3 - 1, 1 - i / 3 % 3), grade: 3, speed: 30.0, ice: false };
/// 3 by 3, 64 down beside it, through ice alone: two blocks a second of the hard ice of Jupiter's moons. What freezes over in its shaft it bores again.
const ICE_BORER: Shape = Shape { cells: 9 * 64, cell: |i| (1 + i % 3, i / 3 % 3 - 1, -(i / 9)), grade: 3, speed: 4.4, ice: true };

/// Whether block `m` is ice or frost, of any of the icy worlds.
fn ice(m: u16) -> bool {
    static ICES: std::sync::LazyLock<Vec<u16>> = std::sync::LazyLock::new(|| ["ice", "dusty ice", "frost", "hard ice", "brown ice", "old dark ice", "grey ice", "heavy ice", "nitrogen ice", "burnt ice", "ammonia ice", "stained ice", "ice slush", "slush crust"].map(|n| BLOCKS.id(n)).to_vec());
    ICES.contains(&m)
}

/// A digger's work: the next cell of its shape, how many it looked at since it last found rock, the seconds on the block it is at, and the
/// tick it looks again after finding none.
#[derive(Default, Clone, Copy)]
pub(super) struct Dig {
    next: u32,
    empty: u32,
    secs: f32,
    rests: u64,
}

/// The shape block `m` digs, any turn of it; None for any other block.
fn shape(m: u16) -> Option<&'static Shape> {
    // (kept: asked of every machine by wire every tick)
    static IDS: std::sync::LazyLock<[u16; 3]> = std::sync::LazyLock::new(|| ["quarry", "tunnel borer", "ice borer"].map(|n| BLOCKS.id(n)));
    let d = BLOCKS.get(m)?.upright();
    if d == IDS[0] { Some(&QUARRY) } else if d == IDS[1] { Some(&BORER) } else if d == IDS[2] { Some(&ICE_BORER) } else { None }
}

pub(super) fn is_digger(m: u16) -> bool {
    shape(m).is_some()
}

impl Server {
    /// The `i`th cell of the digger at `b`; None off its face or under the floor.
    fn dig_cell(&self, b: Block, s: &Shape, i: u32) -> Option<Block> {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        let (ahead, aside, up) = (s.cell)(i as i32);
        let c = Block { pos: b.pos + IVec3::new(t[0], t[1], 0) * ahead + IVec3::new(-t[1], t[0], 0) * aside + IVec3::Z * up, ..b };
        let n = self.world.bodies[b.body as usize].n;
        ((0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y) && !self.world.closed_floor(c)).then_some(c)
    }

    /// The block of `c`, if a digger of shape `s` can dig it.
    fn digs(&self, c: Block, s: &Shape) -> Option<u16> {
        let m = self.world.block(c);
        let d = BLOCKS.get(m)?;
        (d.solid && (!s.ice || ice(m)) && d.hardness > 0.0 && !d.flame && (d.tool.is_none() || d.grade <= s.grade) && !self.built(c) && MACHINES.of(m).is_none() && self.world.fluid_surface(self.world.block_centre(c)).is_none()).then_some(m)
    }

    /// Whether the digger at `b` has something to dig and room for it: it looks on from where it was, `LOOKS` cells at a time, and draws on
    /// while it looks.
    pub(super) fn dig_next(&mut self, b: Block) -> bool {
        let Some(s) = shape(self.world.block(b)) else { return false };
        let k = key(b);
        let mut d = self.diggers.get(&k).copied().unwrap_or_default();
        if self.tick < d.rests {
            return false;
        }
        let mut found = None;
        for _ in 0..LOOKS {
            found = self.dig_cell(b, s, d.next).and_then(|c| self.digs(c, s));
            if found.is_some() {
                d.empty = 0;
                break;
            }
            (d.next, d.empty, d.secs) = ((d.next + 1) % s.cells, d.empty + 1, 0.0);
            if d.empty >= s.cells {
                d = Dig { rests: self.tick + REST_S * TICK_HZ as u64, ..Dig::default() };
                break;
            }
        }
        let rests = d.rests > self.tick;
        self.diggers.insert(k, d);
        match found {
            Some(m) => self.room_for(self.down_chutes(self.behind(b)), drills::mined(m)),
            None => !rests,
        }
    }

    /// What the digger at `b` gives next as it stands (Some(None): it found nothing left and rests); None: it is still looking.
    pub(super) fn dig_ahead(&self, b: Block) -> Option<Option<(u16, u16)>> {
        let (s, d) = (shape(self.world.block(b))?, self.diggers.get(&key(b))?);
        if self.tick < d.rests {
            return Some(None);
        }
        self.dig_cell(b, s, d.next).and_then(|c| self.digs(c, s)).map(|m| Some(drills::mined(m)))
    }

    /// Every digger at work a tick on by its power share: a block dug is this tick's edit.
    pub(super) fn digging(&mut self, changed: &mut Vec<(Block, u16)>) {
        self.diggers.retain(|k, _| is_digger(self.world.block(unkey(*k))));
        let at_work: Vec<PileKey> = self.elec.working().filter(|k| is_digger(self.world.block(unkey(*k)))).collect();
        for k in at_work {
            let b = unkey(k);
            let share = self.elec.share(k);
            let (Some(s), Some(d)) = (shape(self.world.block(b)), self.diggers.get(&k).copied()) else { continue };
            let Some((c, m)) = self.dig_cell(b, s, d.next).and_then(|c| Some((c, self.digs(c, s)?))) else { continue };
            let secs = d.secs + self.dt as f32 * share * self.geared(b);
            let takes = BLOCKS.get(m).map_or(0.0, |d| d.hardness) / s.speed;
            if secs < takes || !self.dig_next(b) {
                self.diggers.insert(k, Dig { secs: secs.min(takes), ..d });
                continue;
            }
            // (what is over goes into the next block, or a tick's length would set its speed)
            self.diggers.insert(k, Dig { next: d.next, secs: secs - takes, ..Dig::default() });
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
            let (item, n) = drills::mined(m);
            // (booked as a hand's dig books what it takes)
            *self.item_made.entry(item).or_default() += n as i64;
            self.factory.note(self.tick, k, self.world.block(unkey(k)), &[(item, n as i64)]);
            self.alarms.made(self.tick, k, &[(item, n as i64)]);
            let behind = self.behind(b);
            let left = self.fill(self.down_chutes(behind), Stack::new(item, n));
            if left > 0 {
                self.lay(behind, vec![Stack::new(item, left)], (0, 0));
            }
        }
    }
}
