//! Server: what the dials show ([draft], `engine::dials`): four times a second the numbers of everything in flight that has one aboard, once a second each
//! dial's on a wall; told to everyone when they change.
use super::*;
use engine::dials::{self, Kind as Dial, Reading};
use engine::liquid::Ground;
use engine::power::{Kind, MACHINES};
use engine::vitals::{self, Level};

/// Every dial that stands, and what everyone was last told of them (not saved: read anew).
#[derive(Default)]
pub(super) struct Dials {
    at: BTreeMap<PileKey, Dial>,
    walls: BTreeMap<PileKey, f32>,
    ships: BTreeMap<u32, Reading>,
}

/// `v` to two figures: a needle does not show more, and a reading is sent only as it changes.
fn round(v: f64) -> f32 {
    if v.abs() < 1.0 { return ((v * 100.0).round() / 100.0) as f32 }
    let e = 10f64.powf(v.abs().log10().floor() - 2.0);
    ((v / e).round() * e) as f32
}

impl Server {
    /// The dials this tick's edits (or a save's) set or took.
    pub(super) fn note_dials(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            match dials::of(m).filter(|k| *k != Dial::Level) {
                Some(k) => self.dials.at.insert(key(b), k),
                None => self.dials.at.remove(&key(b)),
            };
        }
    }

    /// Everything the dials show now, for one who joins.
    pub(super) fn dials_told(&self) -> Option<ToClient> {
        let d = &self.dials;
        (!d.walls.is_empty() || !d.ships.is_empty()).then(|| ToClient::Dials { ships: d.ships.iter().map(|(b, r)| (*b, Some(*r))).collect(), walls: d.walls.iter().map(|(k, v)| (unkey(*k), Some(*v))).collect() })
    }

    /// The dials read, and what changed told to everyone.
    pub(super) fn read_dials(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64 / 4) {
            return;
        }
        let now: BTreeMap<u32, Reading> = self.ships.iter().filter_map(|s| Some((s.body, self.reading(s)?))).collect();
        let mut ships: Vec<(u32, Option<Reading>)> = now.iter().filter(|(b, r)| self.dials.ships.get(b) != Some(r)).map(|(b, r)| (*b, Some(*r))).collect();
        ships.extend(self.dials.ships.keys().filter(|b| !now.contains_key(b)).map(|b| (*b, None)));
        self.dials.ships = now;
        let mut walls = Vec::new();
        if self.tick.is_multiple_of(TICK_HZ as u64) {
            let now: BTreeMap<PileKey, f32> = self.dials.at.iter().filter(|(k, _)| self.world.loaded(k.0 as usize)).map(|(k, d)| (*k, self.wall_dial(unkey(*k), *d))).collect();
            walls.extend(now.iter().filter(|(k, v)| self.dials.walls.get(k) != Some(v)).map(|(k, v)| (unkey(*k), Some(*v))));
            walls.extend(self.dials.walls.keys().filter(|k| !now.contains_key(k)).map(|k| (unkey(*k), None)));
            self.dials.walls = now;
        }
        if !ships.is_empty() || !walls.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Dials { ships: ships.clone(), walls: walls.clone() });
            }
        }
    }

    /// What the dials aboard `s` read; None: it has none.
    fn reading(&self, s: &ships::Ship) -> Option<Reading> {
        let b = self.world.rigid.get(s.body)?;
        b.cells.iter().any(|m| dials::of(*m).is_some()).then(|| Reading {
            high: round(self.world.altitude(b.pos)),
            speed: round(s.flight.v.length()),
            fuel: (s.craft.tank > 0.0).then(|| round(s.flight.fuel / s.craft.tank)),
            air: Some(match s.airs {
                // (life support that keeps the cabin: what is left in its tanks)
                Some(ships::Airs::Good) => luna::oxygen(s.cargo_of(|c| engine::ship::is_air(b.cell(c)))),
                _ => self.fit_air(b.pos),
            }),
            to: Some(s.to.unwrap_or(self.world.nearest(b.pos) as u16)),
        })
    }

    /// What dial `d` on the wall at `b` reads: the height it hangs at, the wind there, how full the thing it hangs on is, the air.
    fn wall_dial(&self, b: Block, d: Dial) -> f32 {
        match d {
            Dial::Height => round(self.world.altitude(self.world.block_centre(b))),
            Dial::Speed => round(self.wind_on(b).0.length()),
            Dial::Fuel => self.full(b),
            Dial::Air => match self.rooms.iter().find(|r| r.1.contains(&b)) {
                Some((unit, _)) => luna::oxygen(self.chests.get(unit).into_iter()),
                None => self.fit_air(self.world.block_centre(b)),
            },
            Dial::Globe | Dial::Level => b.body as f32,
        }
    }

    /// How full what the gauge at `b` hangs on is, 0 to 1: a ship's tanks, a pipe or tank of a liquid, a battery, or a chest by its slots.
    fn full(&self, b: Block) -> f32 {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        let Some(on) = ships::step(&self.world, b, glam::IVec3::new(t[0], t[1], 0)) else { return 0.0 };
        let share = |has: f64, most: f64| if most > 0.0 { round((has / most).clamp(0.0, 1.0)) } else { 0.0 };
        if let Some((has, most)) = self.tank_level(on) {
            return share(has, most);
        }
        if let Some(units) = self.pipes.net.units(on) {
            return share(units as f64, self.pipes.net.full(on).unwrap_or(engine::pipes::FULL) as f64);
        }
        if let Some(Kind::Store { capacity, .. }) = MACHINES.of(self.world.block(on)).map(|m| m.kind) {
            return share(self.elec.stored.get(&key(on)).copied().unwrap_or(0.0), capacity);
        }
        let on = engine::multiblocks::of(&self.world, on).unwrap_or(on);
        self.chests.get(&key(on)).map_or(0.0, |s| share(s.iter().map(|s| s.map_or(0.0, |s| s.n as f64 / engine::items::ITEMS.stack(s.item).max(1) as f64)).sum(), s.len() as f64))
    }

    /// How fit the open air at `p` is to breathe: 1 fine, 0 deadly or none.
    fn fit_air(&self, p: DVec3) -> f32 {
        if self.world.over_air(p) > engine::world::AIR_TOP_M {
            return 0.0;
        }
        let at = self.world.block_at(p);
        let (col, z) = (World::col(at), at.pos.z as f64 + 0.5);
        let g = self.world.ground();
        let rest = || (g.air(col, z).1, g.gases(col.body()).map_or([0.0; 4], |g| g.mix), 0.0);
        let (pa, mix, smoke) = self.gas.breath_at(col, at.pos.z).unwrap_or_else(rest);
        match vitals::harms(pa, mix, smoke, true).iter().map(|h| h.1).max() {
            None | Some(Level::Fine) => 1.0,
            Some(Level::Hard) => dials::LOW,
            Some(Level::Deadly) => 0.0,
        }
    }
}
