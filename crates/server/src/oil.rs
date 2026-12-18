//! Server: the oil derrick ([draft]). By wire it bores a cased well straight down as a drill head does, until the cell under its bore is
//! oil-bearing limestone (an oil field, `engine::ore`); then it pumps the field's crude up into its tank, draining the field's rock nearest
//! the bore first (each cell drained turns to plain limestone; the one under the bore to casing, the well's foot). It pumps at its full
//! rate while `FULL_CELLS` or more of the field lie within `REACH` of the foot, and slower in step with what is left as the field empties.
//! The blocks are the field's state; the tank is kept with the works (the liquefiers' tanks, `<save>.works`), its first tank.
use super::*;
use glam::IVec3;

/// How far from the well's foot the derrick draws, m.
const REACH: i32 = 16;
/// Crude in a cell of oil-bearing rock, units: a quarter of its volume, a reservoir's porosity.
pub(super) const CELL_UNITS: f64 = U as f64 / 4.0;
/// Its full rate, units a second at full power: a bucket in 30 s, what the refinery column distils in the same time.
pub(super) const PUMP: f64 = U as f64 / 30.0;
/// The cells within reach it pumps at full rate from: fewer, it pumps that share (the field's pressure falling as it drains).
pub(super) const FULL_CELLS: f64 = 256.0;
/// Its tank, units: 16 buckets.
pub(super) const TANK: f64 = 16.0 * U as f64;
/// How deep it bores at most, m: an oil field lies 40 to 150 m down (data/minerals.toml).
const DEEPEST: i32 = 200;

/// Whether `m` is an oil derrick.
pub(super) fn is_derrick(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("oil derrick"));
    m == *ID
}

fn oil() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("oil-bearing limestone"));
    *ID
}

/// What the derrick at a cell knows of its field (not saved: found again from the blocks).
#[derive(Default)]
pub(super) struct Derricks {
    /// Each derrick's oil cells within reach of its well's foot, the farthest first (the next popped is the nearest), once looked for.
    pub(super) field: BTreeMap<PileKey, Vec<Block>>,
    /// The crude drawn out of its nearest cell so far, units.
    drawn: BTreeMap<PileKey, f64>,
    /// Its rate at the last second, units a second.
    pub(super) rate: BTreeMap<PileKey, f64>,
}

impl Server {
    /// The crude in the derrick at `k`'s tank, units.
    pub(super) fn crude(&self, k: PileKey) -> f64 {
        self.ins.tanks.get(&k).map_or(0.0, |t| t[0])
    }

    /// The cell under the derrick at `b`'s bore: its well's foot.
    fn foot(&self, b: Block) -> Block {
        Block { pos: b.pos - IVec3::Z * (self.bore(b) + 1), ..b }
    }

    /// Whether the derrick at `b` has work, so draws its power: room in its tank, and a field to pump or rock to bore.
    pub(super) fn derrick_works(&self, b: Block) -> bool {
        let k = key(b);
        if self.crude(k) > TANK - 1.0 {
            return false;
        }
        match self.oil.field.get(&k) {
            Some(f) if !f.is_empty() => true,
            // (not looked for yet since a load: its next step looks)
            None if self.bore(b) > 0 => true,
            _ => self.world.block(self.foot(b)) == oil() || self.bores_now(b) && self.bore(b) < DEEPEST,
        }
    }

    /// Every oil cell within `REACH` of `foot`, the farthest first.
    fn field_round(&self, foot: Block) -> Vec<Block> {
        let n = self.world.bodies[foot.body as usize].n;
        let mut out: Vec<(i32, Block)> = Vec::new();
        for z in -REACH..=REACH {
            for y in -REACH..=REACH {
                for x in -REACH..=REACH {
                    let d = x * x + y * y + z * z;
                    let c = Block { pos: foot.pos + IVec3::new(x, y, z), ..foot };
                    if d <= REACH * REACH && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y) && c.pos.z >= 0 && self.world.block(c) == oil() {
                        out.push((d, c));
                    }
                }
            }
        }
        // (the nearest last, ties by cell: the same field gives the same order)
        out.sort_by(|a, b| b.0.cmp(&a.0).then((b.1.pos.x, b.1.pos.y, b.1.pos.z).cmp(&(a.1.pos.x, a.1.pos.y, a.1.pos.z))));
        out.into_iter().map(|c| c.1).collect()
    }

    /// A second (`work_s` of machines' work) of the derrick at `b`: at its network's share, it bores on, or pumps its field.
    pub(super) fn derrick(&mut self, b: Block, work_s: f64, changed: &mut Vec<(Block, u16)>) {
        let k = key(b);
        let share = self.elec.share(k) as f64;
        self.oil.rate.insert(k, 0.0);
        if share <= 0.0 || self.crude(k) > TANK - 1.0 {
            return;
        }
        let foot = self.foot(b);
        // the field round the foot: looked for once it is reached (or after a load), and again when it is drained
        if !self.oil.field.get(&k).is_some_and(|f| !f.is_empty()) && (self.world.block(foot) == oil() || !self.oil.field.contains_key(&k) && self.bore(b) > 0) {
            let f = self.field_round(foot);
            self.oil.field.insert(k, f);
        }
        if self.oil.field.get(&k).is_none_or(|f| f.is_empty()) {
            // no oil in reach: bore on
            if self.bore(b) >= DEEPEST || !self.bores_now(b) {
                return;
            }
            let secs = self.ins.secs.entry(k).or_default();
            *secs += (share * work_s) as f32;
            if *secs >= super::instruments::BORE_S {
                *secs = 0.0;
                let casing = BLOCKS.id("well casing");
                self.world.set_block(foot, casing);
                changed.push((foot, casing));
                // (looked at: no field round it; the next cell down is looked at as it is bored into)
                self.oil.field.insert(k, Vec::new());
            }
            return;
        }
        let cells = self.oil.field[&k].len() as f64;
        let rate = PUMP * (cells / FULL_CELLS).min(1.0) * share;
        let drawn = self.oil.drawn.get(&k).copied().unwrap_or(0.0);
        let pumped = (rate * work_s).min(TANK - self.crude(k)).min(cells * CELL_UNITS - drawn).max(0.0);
        self.oil.rate.insert(k, pumped / work_s);
        self.ins.tanks.entry(k).or_default()[0] += pumped;
        let mut drawn = drawn + pumped;
        let casing = BLOCKS.id("well casing");
        while drawn >= CELL_UNITS {
            let Some(c) = self.oil.field.get_mut(&k).and_then(|f| f.pop()) else { break };
            // (a cell dug or built over since is no longer the field's: it gave nothing)
            if self.world.block(c) != oil() {
                continue;
            }
            drawn -= CELL_UNITS;
            let to = if c == foot { casing } else { BLOCKS.id("limestone") };
            self.world.set_block(c, to);
            changed.push((c, to));
        }
        self.oil.drawn.insert(k, drawn);
    }

    /// The derrick at `b`'s panel: a line of text (shortcut: said as the panel's message, as a dark station's; a panel of its own when the
    /// screens draw more than numbers).
    pub(super) fn derrick_panel(&self, b: Block) -> String {
        let k = key(b);
        let (depth, crude) = (self.bore(b), self.crude(k) / U as f64);
        let rate = self.oil.rate.get(&k).copied().unwrap_or(0.0) * 3600.0 / U as f64;
        let cells = self.oil.field.get(&k).map_or(0, |f| f.len());
        let doing = if crude > (TANK - 1.0) / U as f64 {
            "its tank is full".to_string()
        } else if self.elec.share(k) <= 0.0 {
            "no power by wire".to_string()
        } else if cells > 0 {
            format!("pumping {rate:.0} buckets an hour, {cells} m3 of oil rock in reach")
        } else {
            "boring".to_string()
        };
        format!("Oil derrick: its well {depth} m deep, {doing}. {crude:.1} buckets of crude in its tank of 16.")
    }

    /// Client i uses the derrick at `at` with an empty bucket in hand: a whole bucket of crude from its tank. Whether it was.
    pub(super) fn fill_from_derrick(&mut self, i: usize, at: Block) -> bool {
        if !is_derrick(self.world.block(at)) || self.crude(key(at)) < U as f64 {
            return false;
        }
        let hand = self.clients[i].hand as usize;
        let Some(st) = self.clients[i].slots[hand] else { return false };
        let Some(d) = ITEMS.get(st.item) else { return false };
        if d.melts.is_none() || ITEMS.held_fluid(st).is_some() || st.n != 1 {
            return false;
        }
        let Some(kind) = engine::fluids::FLUIDS.now().kind("oil") else { return false };
        self.ins.tanks.entry(key(at)).or_default()[0] -= U as f64;
        // the copper bucket's crude is the crude oil bucket's row (the column's); another bucket holds it as its payload
        self.clients[i].slots[hand] = Some(match ITEMS.filled(st.item, "oil") {
            Some(full) => Stack { item: full, n: 1, payload: U as u64 },
            None => Stack { payload: engine::items::bucket_payload(kind, U, 15.0), ..st },
        });
        self.clients[i].inv_dirty = true;
        true
    }
}
