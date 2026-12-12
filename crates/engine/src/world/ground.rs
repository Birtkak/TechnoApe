//! Ground water in the world (ADR 0190): the map's water table under a column, the caves it floods, and the aquifer a
//! stored gap trades with (`liquid::Ground::aquifer`). Only a map that holds a table (version 10, generation 12 on) has
//! any; every older world is dry as it was.
use super::*;
use crate::bake::ground::DRY;
use crate::liquid::{Aq, K, U};

/// The least depth of the water table under the ground away from open water and wetland, layers (`Body::table_at`,
/// from generation `world::DRY_ZONE`): a hole of three blocks stays dry, a fourth fills.
pub const DRY_ZONE: f64 = 3.0;
/// The same from generation `world::DEEP_TABLE` (ADR 0461).
pub const DEEP_DRY: f64 = 16.0;

impl Body {
    /// The water table under column (i, j) of `face`, layers: the bake's (`map_table`), at least `DRY_ZONE` under the
    /// ground (an unsaturated zone: the bake's table, solved on cells of tens of metres and clamped at their ground,
    /// stood at the ground of every valley floor, and a hole of 1 to 3 blocks filled almost anywhere; the developer,
    /// 2026-11-28), but never under the level of the open water `water_at` gives there (a river's or a lake's in
    /// their cells, else the sea's: a hole dug under it by the shore fills); a wetland keeps the bake's. A world of a
    /// generation before `world::DRY_ZONE` keeps the bake's everywhere. None without one (an older map, tight rock,
    /// a body without a map).
    /// shortcut: one depth everywhere; by the climate's dryness and the soil once the bake keeps a vadose zone of its own.
    pub fn table_at(&self, face: u8, i: i32, j: i32) -> Option<f64> {
        let t = self.map_table(face, i, j)?;
        if self.gen < super::DRY_ZONE {
            return Some(t);
        }
        let zs = self.first_air(self.col_height(face, i, j)) as f64;
        Some(self.dry_zone(face, i, j, t, zs, || self.water_at(face, i, j).map(|w| w.0)))
    }
    /// The dry zone's depth in this world's generation, layers.
    pub fn dry_depth(&self) -> f64 {
        if self.gen >= super::DEEP_TABLE { DEEP_DRY } else { DRY_ZONE }
    }
    /// `table_at`'s table from the bake's `t`, given the ground's first air layer `zs` and the open water's level.
    fn dry_zone(&self, face: u8, i: i32, j: i32, t: f64, zs: f64, open: impl FnOnce() -> Option<f64>) -> f64 {
        let dry = zs - self.dry_depth();
        if t <= dry || self.wetland(face, i, j) {
            return t;
        }
        t.min(dry.max(open().unwrap_or(f64::NEG_INFINITY)))
    }
    /// Whether column (i, j) of `face` lies in a wet biome (the marsh, a bog, a swamp, a mangrove or salt marsh, ADR
    /// 0329: its ground is wet, its table stays at the bake's).
    fn wetland(&self, face: u8, i: i32, j: i32) -> bool {
        use crate::bake::life::{BOG, MANGROVE, SALT_MARSH, SWAMP, WETLAND};
        if self.baked.is_none() {
            return false;
        }
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        matches!(self.biome_at(face as usize, ci, cj, self.dir(face as usize, ci, cj)), Some(WETLAND | BOG | SWAMP | MANGROVE | SALT_MARSH))
    }
    /// The bake's table under column (i, j) of `face`, layers: the map's table between its cells' middles.
    pub fn map_table(&self, face: u8, i: i32, j: i32) -> Option<f64> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (mx, my) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        let t = b.map.table_at(face as usize, mx, my)?;
        Some(self.layer_of(self.radius - SEA_DEPTH + t as f64))
    }

    /// Whether generation's open water (the sea, a river, a lake: the table's fixed heads) stands over column (i, j)'s
    /// ground. (`water_at` gives the sea's level under dry land too.)
    pub fn open_water(&self, face: u8, i: i32, j: i32) -> bool {
        self.water_at(face, i, j).is_some_and(|w| w.0 > self.first_air(self.col_height(face, i, j)) as f64)
    }

    /// The water generation puts in column (i, j)'s caves (ADR 0190, "caves below the table are flooded"): each cave
    /// whose floor lies under the table holds water up to it, a closed one full under it with the pressure share that
    /// gives its head the table's (`liquid::K`), a cave open to the sky up to the table in the open gap (never over the
    /// ground). As `lava_col`: (bottom, top, units held under pressure, kind) in units, bottom-up. None in a column of
    /// generated open water (the sea, a river, a lake: the table's fixed heads) or lava. None from generation
    /// `world::DEEP_TABLE`: caves are made dry, and water comes out of the rock where one digs under the table (`seep`).
    pub fn ground_water_col(&self, face: u8, i: i32, j: i32) -> Vec<(i64, i64, i64, u8)> {
        if self.gen >= super::DEEP_TABLE {
            return Vec::new();
        }
        let caves = self.col_caves(face, i, j);
        if caves.is_empty() {
            return Vec::new();
        }
        if self.open_water(face, i, j) || !self.lava_col(face, i, j).is_empty() {
            return Vec::new();
        }
        let Some(t) = self.table_at(face, i, j) else { return Vec::new() };
        let zs = self.first_air(self.col_height(face, i, j));
        let tu = (t * U as f64) as i64;
        // the caves as the gaps are: overlapping or touching balls are one air run
        let mut runs: Vec<(i32, i32)> = caves.to_vec();
        runs.sort_unstable();
        let mut merged: Vec<(i32, i32)> = Vec::new();
        for (lo, hi) in runs {
            match merged.last_mut() {
                Some(l) if lo <= l.1 => l.1 = l.1.max(hi),
                _ => merged.push((lo, hi)),
            }
        }
        let mut out = Vec::new();
        for (lo, hi) in merged {
            let (lo_u, hi_u) = (lo as i64 * U, hi as i64 * U);
            if lo_u >= tu {
                break;
            }
            if hi >= zs {
                // open to the sky: a pond in it at the table, under the ground
                let top = tu.min(zs as i64 * U);
                if top > lo_u {
                    out.push((lo_u, top, 0, crate::fluids::WATER));
                }
                break;
            }
            out.push((lo_u, tu.min(hi_u), ((tu - hi_u) / K).max(0), crate::fluids::WATER));
        }
        out
    }

    /// The aquifer under column (i, j) of `face` (`liquid::Ground::aquifer`): None where the map has no table, the rock
    /// under the soil is tight, or generation's open water stands (the table's fixed heads).
    pub fn aquifer(&self, face: u8, i: i32, j: i32) -> Option<Aq> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (mx, my) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        let cell = b.map.cell(face as usize, mx, my);
        // (`table_at` and `open_water` in one: the column's height and open water asked once, 3 us each in a column
        // not yet streamed, and seep asks every newly stored column; `aquifer_ref` the two calls)
        let t = self.map_table(face, i, j)?;
        let zs = self.first_air(self.col_height(face, i, j)) as f64;
        let open = self.water_at(face, i, j).map(|w| w.0);
        if open.is_some_and(|w| w > zs) {
            return None;
        }
        let t = if self.gen < super::DRY_ZONE { t } else { self.dry_zone(face, i, j, t, zs, || open) };
        // (never over the generated ground: a gap there is the open air's, not a well)
        Some(Aq { table: t.min(zs), ..self.aquifer_cell(cell as u64)? })
    }
    /// `aquifer` as it was, through `table_at` and `open_water`: its test's reference.
    #[cfg(test)]
    pub fn aquifer_ref(&self, face: u8, i: i32, j: i32) -> Option<Aq> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (mx, my) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        let cell = b.map.cell(face as usize, mx, my);
        let table = self.table_at(face, i, j)?.min(self.first_air(self.col_height(face, i, j)) as f64);
        if self.open_water(face, i, j) {
            return None;
        }
        Some(Aq { table, ..self.aquifer_cell(cell as u64)? })
    }

    /// The aquifer of map cell `cell` at rest (its table its column's: `table` the cell's own head), with its four
    /// neighbouring cells.
    pub fn aquifer_cell(&self, cell: u64) -> Option<Aq> {
        let map = &self.baked.as_ref()?.map;
        let c = cell as usize;
        let t = *map.table.get(c)?;
        if t == DRY {
            return None;
        }
        let bottom = -(DEEP - SEA_DEPTH) as f32;
        let (k, sy, floor) = crate::rock::ROCKS.aquifer(*map.rock.get(c)?, map.h[c], bottom)?;
        let m = map.m as usize;
        let (f, ci, cj) = (c / (m * m), (c % m) as f64 + 0.5, ((c / m) % m) as f64 + 0.5);
        let nb = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)].map(|(di, dj)| map.cell(f, ci + di, cj + dj) as u64);
        let lay = |v: f32| self.layer_of(self.radius - SEA_DEPTH + v as f64);
        let rest = lay(t);
        Some(Aq { cell, nb, rest, table: rest, base: lay(floor), k: k as f64, sy: sy as f64, dx: self.n as f64 / map.m as f64 })
    }
}
