//! Water's phases (liquids.md "Phases" and step 5; ADR 0183, 0187; the spike `prototypes/water-phases`): ice, water
//! and vapour on one ledger, moved by heat.
//!
//! Stored water at rest where its rest is liquid carries nothing (`Liquids::heat` holds no entry for it). A stored
//! node is given a heat (`Therm`) when it is off that rest: open to air under its freeze point, on rock over its
//! boiling point, or under air too thin for a liquid (`wake_water`). Then, once a second on the server
//! (`water_heat`), heat flows by real laws: to the air over an open surface (convection and radiation), up through
//! the ice over it to cold air (Stefan's law with the air's resistance), from the sea under it (the heat that makes
//! the bake's sea ice the rest state), from hot rock under and beside it (held at its heat: steady). Heat runs on the
//! world's two constants (`interior::HEAT_PACE` on every flow, `interior::LIGHT` under every stored heat), so what a
//! block's heat holds back runs 300 times real and every steady temperature is the real one. What the cold takes past
//! the freeze point is progress (`Therm::frac`) while the water stays liquid; each whole block frozen leaves the node,
//! booked to
//! `Liquids::froze`, as a block of the row's `freeze` block (ice) at the water's top, through the edits as lava's
//! basalt does. Over the boiling point at the place's pressure, where hot rock drives it, units leave for
//! `Liquids::vapour`. Stored sea is left to the formula (the bake's sheet) in this step.
//!
//! Ice blocks a player placed, the water froze, or an edit touched are followed (`Liquids::ice`, `thaw`): air over the
//! freeze point and a hot fluid beside them melt them at the same laws, and a block that melts through is its U units
//! of water poured where it stood (under the triple point's pressure it sublimates: its units go to `vapour`, no water).
//!
//! One ledger: `froze[water]` is the units turned to ice blocks less those melted back, so `counted + vapour + froze` of
//! water changes only by water carried in or out (a bucket, creative), never by a change of phase.
use super::*;

/// One standard atmosphere, Pa.
pub const ATM: f64 = 101_325.0;
pub(crate) const R_GAS: f64 = 8.314_462_618;
const T0K: f64 = 273.15;
/// Earth's air's heat capacity, J/(kg K), the Lewis analogy's (`flux`; its 0.622 is water's molar mass over Earth air's).
/// shortcut: the analogy breathes Earth's air on every body (a body's own is `bodies::Gases`); pass the body's gases
/// through `Ground::air` once a body other than Terra keeps ice in an air it would change (Mars's 610 Pa is kinetic).
const CP_AIR: f64 = 1005.0;
/// The rock's conductivity, W/(m K) (`ROCK_EFFUSIVITY`'s rock, Turcotte and Schubert table 4.1), and the boundary layer
/// of it a held rock warms a hollow's water through, m: steady conduction from a field held at its heat far off into
/// a sphere of radius r is k dT / r at its face (Carslaw and Jaeger), r half the block (4 W/(m^2 K) of rock).
const ROCK_K: f64 = 2.0;
const ROCK_LAYER: f64 = 0.5;

/// Heat transfer between a surface at about `t` C and the air and sky, W/(m^2 K): free convection (`H_AIR`, none in
/// no air) and radiation at emissivity `e`, linearised (4 e sigma T^3: about 5 at 15 C).
pub fn h_air(t: f64, e: f64, air: bool) -> f64 {
    4.0 * e * SIGMA * (t + T0K).max(0.0).powi(3) + if air { H_AIR } else { 0.0 }
}

/// A body's air's pressure `over` m over its datum at `t` C under a pull of `g`, Pa: its row's at the datum and the
/// isothermal scale height R T / (M g) of its own mix (4.2 km on Terra at 19.62 m/s^2; ADR 0244).
pub fn pressure(air: &crate::bodies::Gases, over: f64, t: f64, g: f64) -> f64 {
    air.pa * (-over.max(0.0) * air.molar * g / (R_GAS * (t + T0K).max(1.0))).exp()
}

/// A substance's numbers for its phases, from its row (`data/fluids.toml`), per unit (`U` a block).
pub struct Phases {
    /// Its freeze point, C, and its triple point's pressure, Pa (taken at the freeze point: 0.01 K off for water).
    pub tf: f64,
    pub pt: f64,
    tt: f64,
    /// The slopes of its two vapour pressure curves, L M / R, K: over the liquid fitted so the curve passes the
    /// triple point and `boil` at one atmosphere (one L at every temperature: within 4 % of water's real curve, the
    /// spike), over the solid that plus the freeze's latent heat.
    lv_r: f64,
    ls_r: f64,
    /// J a unit: to freeze, to boil (the row's `vaporise`), and a kelvin of the liquid, as the world stores them (a
    /// `LIGHT`th of the real).
    pub lf: f64,
    pub lv: f64,
    pub c: f64,
    /// kg a unit and kg/mol.
    mu: f64,
    molar: f64,
    /// W/(m K), the world's (at `HEAT_PACE`): the liquid's and its solid's; the open surface's emissivity.
    k: f64,
    pub ki: f64,
    e: f64,
    /// The heat the sea gives its ice from below, W/m^2: what makes the bake's sheet (one block where the year's mean
    /// is `t_sea_ice`, `bake::life`) the rest state, `(tf - t_sea_ice) / (1 m / ki + 1 / h)`: 15.4 for water. The
    /// real Arctic's ocean gives 2 to 10, and summer melt does the rest of the real balance, which a year's mean
    /// cannot see (the spike).
    pub sea: f64,
}

impl Phases {
    /// None for a row with no phases (no `freeze`, `boil`, or the heat's `solid_conduct`, `molar`, `triple`).
    pub fn of(row: &crate::fluids::Fluid) -> Option<Phases> {
        let h = row.heat.as_ref()?;
        let (f, b) = (row.freeze.as_ref()?, row.boil.as_ref()?);
        if !(h.solid_conduct > 0.0 && h.molar > 0.0 && h.triple > 0.0 && h.vaporise > 0.0) {
            return None;
        }
        let mu = row.density as f64 / U as f64;
        let (tf, tt, pt, molar) = (f.at as f64, f.at as f64 + T0K, h.triple as f64, h.molar as f64);
        let lv_r = (ATM / pt).ln() / (1.0 / tt - 1.0 / (b.at as f64 + T0K));
        // the world's heat (`interior::HEAT_PACE`, `LIGHT`): conductivities and the air's terms paced, the heats stored a
        // `LIGHT`th; the vapour curves keep the real latent heat (where it boils is the real place's)
        let (ki, e) = (h.solid_conduct as f64 * HEAT_PACE, h.emissivity as f64);
        let ts = crate::bake::life::LifeParams::default().t_sea_ice as f64;
        Some(Phases {
            tf,
            pt,
            tt,
            lv_r,
            ls_r: lv_r + h.latent as f64 * molar / R_GAS,
            lf: h.latent as f64 * mu / LIGHT,
            lv: h.vaporise as f64 * mu / LIGHT,
            c: h.capacity as f64 * mu / LIGHT,
            mu,
            molar,
            k: h.conduct as f64 * HEAT_PACE,
            ki,
            e,
            sea: (tf - ts) / (1.0 / ki + 1.0 / (h_air(ts, e, true) * HEAT_PACE)),
        })
    }
    /// Water's (`data/fluids.toml` row 0).
    pub fn water() -> Phases {
        Phases::of(crate::fluids::FLUIDS.now().get(crate::fluids::WATER)).expect("water's row has its phases")
    }
    /// Its vapour's saturation pressure at `t` C over its liquid or its solid, Pa (Clausius-Clapeyron).
    pub fn p_sat(&self, t: f64, solid: bool) -> f64 {
        self.pt * (-(if solid { self.ls_r } else { self.lv_r }) * (1.0 / (t + T0K) - 1.0 / self.tt)).exp()
    }
    /// Where it leaves for its gas at pressure `p` Pa, C: its boiling point over the triple point's pressure, its
    /// sublimation point under it (no liquid there), absolute zero in no air.
    pub fn boils_at(&self, p: f64) -> f64 {
        if p <= 0.0 {
            return -T0K;
        }
        let a = if p >= self.pt { self.lv_r } else { self.ls_r };
        1.0 / (1.0 / self.tt - (p / self.pt).ln() / a) - T0K
    }
    /// `h_air` of its surface, the world's (at `HEAT_PACE`).
    pub fn h(&self, t: f64, p: f64) -> f64 {
        h_air(t, self.e, p > 0.0) * HEAT_PACE
    }
    /// The formula for untouched sea (the state stored sea settles to): its ice's thickness at rest under air at `t`
    /// C, m, where the heat up through the ice, (tf - t) / (d / ki + 1 / h), is the sea's from below.
    pub fn rest_ice(&self, t: f64) -> f64 {
        (self.ki * ((self.tf - t) / self.sea - 1.0 / self.h(t, ATM))).max(0.0)
    }
    /// The vapour leaving its solid's surface at `ts` C into air at `p` Pa holding `pv` Pa of it, kg/(m^2 s): at the
    /// kinetic limit (Hertz-Knudsen) where its vapour pressure is at or over the air's (always in no air), else
    /// diffusing through the air (the Lewis analogy from the free convection); none where the air holds as much as
    /// the surface would give (frost growing is not followed).
    fn flux(&self, ts: f64, p: f64, pv: f64) -> f64 {
        self.flux_over(ts, p, pv, true)
    }
    /// `flux` from its solid's surface (`solid`) or its liquid's.
    fn flux_over(&self, ts: f64, p: f64, pv: f64, solid: bool) -> f64 {
        let ps = self.p_sat(ts, solid);
        let drive = (ps - pv).max(0.0);
        if ps >= p {
            drive * (self.molar / (2.0 * std::f64::consts::PI * R_GAS * (ts + T0K))).sqrt()
        } else {
            0.622 * H_AIR / (CP_AIR * p) * drive
        }
    }
    /// Units a second its liquid evaporates from `area` m^2 of surface at `t` C into air at `p` Pa at `rh` of its
    /// saturation over the liquid: `flux` over the liquid, paced as `sublimation` (HEAT_PACE x LIGHT times the real
    /// mass flux). shortcut: the surface at the air's heat (a film's, `Liquids::dry_films`: its latent cooling and the
    /// sun are not followed); a pond's own heat balance once open water evaporates.
    pub fn evaporation(&self, area: f64, t: f64, p: f64, rh: f64) -> f64 {
        let pv = if p > 0.0 { rh.clamp(0.0, 1.0) * self.p_sat(t, false) } else { 0.0 };
        self.flux_over(t, p, pv, false) * area * HEAT_PACE * LIGHT / self.mu
    }
    /// Units a second its solid sublimates from `area` m^2 of surface in air at `ta` C and `p` Pa, at `rh` of its
    /// saturation over the liquid (the air grid's humidity; 0 dry, as no air always is), taking `ha` W/(m^2 K) from the
    /// air and `src` W from a hot fluid beside it: what carries the real
    /// latent heat away at the pace, paid for from the block's stored (a `LIGHT`th), so HEAT_PACE x LIGHT times the real
    /// mass flux; the surface where it balances the heat coming in is the real one. (An ice block's, `thaw`; snow's.)
    pub fn sublimation(&self, ha: f64, area: f64, ta: f64, p: f64, src: f64, rh: f64) -> f64 {
        // no air holds no vapour
        let pv = if p > 0.0 { rh.clamp(0.0, 1.0) * self.p_sat(ta, false) } else { 0.0 };
        let vap = |ts: f64| self.flux(ts, p, pv) * area * HEAT_PACE * LIGHT / self.mu;
        let (mut lo, mut hi) = (1.0 - T0K, self.tf);
        // (32 halvings of the 273 K span: 6e-8 K, past what a unit of vapour tells; 48 were a third more of `thaw`)
        for _ in 0..32 {
            let ts = 0.5 * (lo + hi);
            if ha * area * (ta - ts) + src > vap(ts) * (self.lf + self.lv) {
                lo = ts;
            } else {
                hi = ts;
            }
        }
        vap(0.5 * (lo + hi))
    }
}

/// The Bond albedo of the ice dug from Luna's cold traps: dusty water ice, between clean ice's 0.6 to 0.9 and the
/// dust's 0.12 (LCROSS found Cabeus's ice mixed through the regolith).
pub const ICE_ALBEDO: f64 = 0.5;

/// The world's heat (W at `HEAT_PACE`) that sunlight of `sun` W/m2 gives `area` m2 of ice facing it.
pub fn sunlit(sun: f64, area: f64) -> f64 {
    (1.0 - ICE_ALBEDO) * sun.max(0.0) * area * HEAT_PACE
}

/// Units a second a block of ice carried in the sun sublimates in no air at `ta` C: one face of a block taking the
/// sun (shortcut: a stack shows the sun one face, however many it holds), its heat from the dust round it besides.
pub fn carried_sublimation(ph: &Phases, sun: f64, ta: f64) -> f64 {
    ph.sublimation(ph.h(ta, 0.0), 1.0, ta, 0.0, sunlit(sun, 1.0), 0.0)
}

/// Stored columns `wake_water` looks at a second on the server (a round of 25,000 columns takes 20 s; the developer's
/// call of 2026-12-04: half the old 2,500, as a look costs about 120 us with the live air and the tick's s_cool was
/// 15-21 ms of its 50 ms. Water that starts to freeze or boil takes heat up to a round later, 20 s at 25,000).
pub const WAKE_COLS: usize = 1250;

/// Followed ice blocks `thaw` steps a second at most (L1 of the bug hunt, 2026-12-03: every one was, each second).
pub const ICE_SECOND: usize = 5000;

impl Liquids {
    /// Ice block `z` of column `c` is followed from now on (placed, frozen, or an edit beside it): its heat is
    /// stepped by `cool` until it melts or is dug.
    pub fn watch_ice(&mut self, c: Col, z: i32) {
        self.ice.entry((c, z)).or_insert((0.0, 0.0));
    }
    /// Ice block `z` of column `c` melted, but its water had no place (the gap at its most layers): it is ice again,
    /// booked, and followed melted through, so it tries again the next second.
    pub fn refreeze(&mut self, c: Col, z: i32, units: i64) {
        *self.froze.entry(crate::fluids::WATER).or_default() += units;
        // all of it gone, the part not poured already booked to vapour
        self.ice.insert((c, z), (U as f64, -((U - units) as f64)));
    }
    /// Ice short of a block on stored water (ADR 0189, "Snow and ice in eighths"): every node of water whose frozen
    /// progress (`Therm::frac`) makes at least an eighth of a block, as (column, its water's top in units, eighths
    /// frozen, 1 to 7), sorted. Its units stay in the node, liquid and counted (the enthalpy method): only how much of it
    /// is ice is shown, so it freezes and melts back to exactly its water; a whole block is the ice block, as before.
    pub fn ice_layers(&self) -> Vec<(Col, i64, u8)> {
        let mut v: Vec<(Col, i64, u8)> = self
            .heat
            .iter()
            .map(|(&a, h)| (&self.nodes[a as usize], h))
            .filter(|(n, _)| n.kind == crate::fluids::WATER && n.water > 0)
            .filter_map(|(n, h)| {
                let e = (h.frac.max(0.0) / (U / 8) as f64).floor().min(7.0) as u8;
                (e > 0).then(|| (n.col, n.surface(), e))
            })
            .collect();
        v.sort_unstable();
        v
    }
    /// How many ice blocks are followed.
    pub fn watched_ice(&self) -> usize {
        self.ice.len()
    }
    /// The units of ice block `z` of column `c` melted so far, if it is followed (tests, F3).
    pub fn ice_melted(&self, c: Col, z: i32) -> Option<f64> {
        self.ice.get(&(c, z)).map(|m| m.0)
    }

    /// Stored water off its rest is given a heat: water alone in its gap, open to the air (or under ice) where the
    /// air is under its freeze point or too thin for a liquid, or on rock over its boiling point. Liquid at rest it
    /// carries none and costs a look at its air a second.
    /// `WAKE_COLS` stored columns are looked at a second, in column order on from the last call's (about 120 us a
    /// column with the live air: 143 ms a second, and a round of 25,000 columns takes 20 s), so water that starts to
    /// freeze or boil takes heat up to a round later.
    /// (`take` columns a call: `WAKE_COLS` a second, spread over the calls of `cool_turn`; the columns listed in order on
    /// the round's first call, `fresh`, and kept for the round: one stored during it waits for the next.)
    pub(super) fn wake_water(&mut self, g: &impl Ground, ph: &Phases, take: usize, fresh: bool) {
        if fresh || self.wake_order.is_empty() {
            self.wake_order = self.cols.keys().copied().collect();
            self.wake_order.sort_unstable();
        }
        let cols = &self.wake_order;
        let from = self.wake_at.map_or(0, |at| cols.partition_point(|&c| c <= at));
        let turn: Vec<Col> = cols[from..].iter().chain(&cols[..from]).take(take).copied().collect();
        self.wake_at = turn.last().copied();
        let mut wake = Vec::new();
        for &a in turn.iter().filter_map(|c| self.cols.get(c)).flatten() {
            let n = &self.nodes[a as usize];
            if n.kind != crate::fluids::WATER || n.water == 0 || n.stack != 1 || self.heat.contains_key(&a) {
                continue;
            }
            // (before the air: it keeps the column's height, which the air asks, 26 us made in a crater)
            let [hf, hs] = g.heats(n.col, [n.floor as f64, n.surface() as f64 / U as f64]);
            let (ta, p) = g.air(n.col, n.surface() as f64 / U as f64);
            let tb = ph.boils_at(p);
            // shortcut: stored sea does not freeze, until ice by physics (roadmap step 7) gives the sea's sheet a rule
            // that returns to generation
            let (lo, hi) = super::gen_of(&mut self.gen_at, g, n.col);
            let aired = lo >= hi && (n.ceil == OPEN || g.ice(n.col, n.ceil));
            // its held rock is looked at only where it could matter: rock under or at it over its boiling point, or
            // freezing air over it. shortcut: the walls' rock is taken as near the column's own as that tells
            let near = (hf as f64).max(hs as f64);
            let freezing = aired && (ta < ph.tf || p < ph.pt);
            if near < tb + REST_K && !freezing {
                continue;
            }
            let open = lo >= hi && n.ceil == OPEN;
            let (boils, ts, ..) = self.drive(g, a, ph, open, ta, p, tb);
            let settles = if open { ta.max(ts) } else { ta };
            if boils || (freezing && (settles < ph.tf || p < ph.pt)) {
                // it comes at what its place held it at (the rock's, or the air's on a hot place), liquid
                let t = if boils { ta } else { self.rest_of(g, a) };
                wake.push((a, t.clamp(ph.tf, tb.max(ph.tf))));
            }
        }
        for (a, t) in wake {
            self.heat.insert(a, Therm { t, age: 0.0, frac: 0.0, solid: 0 });
        }
    }

    /// Water too thin to spread (under `MIN`: what the friction stop leaves on a ledge or a slope, an impact's splash)
    /// alone in an open gap, in liquid air whose humidity is followed (`Ground::humidity`), evaporates into it
    /// (`Phases::evaporation`, a column's square metre), booked to `vapour`; what is short of a unit waits in `films`.
    /// A film in a well (its floor under the column's table, `seep` feeds it) or on generated water is left.
    /// **Sharded by column**: each call looks at its share of the stored columns (every `of`th) and every node of
    /// each, so every node is seen once a second and no tick carries the whole sweep (perf-debt: 42-45 ms on the k=0
    /// tick; the columns sort in a millisecond where the node list's sort took a hundred).
    pub(super) fn dry_films(&mut self, g: &impl Ground, dt: f64, ph: &Phases, k: u32, of: u32) {
        let water = crate::fluids::WATER;
        let of = of.max(1) as usize;
        debug_assert!((k as usize) < of, "a call k of the second's of");
        // (the columns `wake_water` listed on the round's first call, taken as a stride: one list for both)
        let cols: Vec<Col> = self.wake_order.iter().copied().skip(k as usize).step_by(of).collect();
        // (the progress map persists: this call's share updates its own entries, the other shards' stay)
        let mut left = std::mem::take(&mut self.films);
        for c in cols {
            let Some(len) = self.cols.get(&c).map(Vec::len) else { continue };
            for j in 0..len {
                let a = self.cols[&c][j];
                let n = &self.nodes[a as usize];
                let film = n.kind == water && n.water > 0 && n.water < MIN && n.stack == 1 && n.ceil == OPEN && !self.heat.contains_key(&a);
                if !film {
                    left.remove(&a);
                    continue;
                }
                let z = n.surface() as f64 / U as f64;
                let (lo, hi) = g.generated(c);
                // (seep's own lookup where it has one)
                let aq = match self.aq_of.get(&c) {
                    Some(a) => *a,
                    None => g.aquifer(c),
                };
                if lo < hi || aq.is_some_and(|aq| (n.floor as f64) < aq.table) {
                    left.remove(&a);
                    continue;
                }
                let (ta, p) = g.air(c, z);
                let Some(rh) = g.humidity(c, z) else {
                    left.remove(&a);
                    continue;
                };
                if ta <= ph.tf || p < ph.pt {
                    left.remove(&a);
                    continue;
                }
                let gone = left.get(&a).copied().unwrap_or(0.0) + ph.evaporation(1.0, ta, p, rh) * dt;
                let whole = (gone.floor() as i64).min(n.water);
                // (what is left of a film that dried through keeps no progress: its node id may be reused)
                if whole < n.water {
                    left.insert(a, gone - whole as f64);
                } else {
                    left.remove(&a);
                }
                if whole > 0 {
                    let n = &mut self.nodes[a as usize];
                    n.water -= whole;
                    if n.water == 0 {
                        n.kind = 0;
                    }
                    *self.vapour.entry(water).or_default() += whole;
                    self.wake(a);
                    self.dirty.insert(c, ());
                }
            }
        }
        self.films = left;
    }

    /// What drives node a's heat: its held rock (`Ground::held`), steady through `ROCK_LAYER` of rock and through half
    /// its own depth (the floor) or half a block (each wall cell, by the share of the water's depth beside it), and
    /// the open air over it, `open` (all at `HEAT_PACE`, which cancels in T*). Every flow is linear in the water's
    /// heat, so they settle it at
    /// T* = (sum G T) / (sum G); it boils where T* passes its boiling point by `REST_K` with held rock among them.
    /// Returns (it boils, T*, the hottest held rock's heat, the held rock's (sum G, sum G T)).
    #[allow(clippy::too_many_arguments)]
    fn drive(&self, g: &impl Ground, a: u32, ph: &Phases, open: bool, ta: f64, p: f64, tb: f64) -> (bool, f64, f64, (f64, f64)) {
        let n = &self.nodes[a as usize];
        let (c, lo, hi) = (n.col, n.bottom(), n.surface());
        let deep = n.water.min(n.cap()) as f64 / U as f64;
        let r = ROCK_LAYER / (ROCK_K * HEAT_PACE);
        let (mut gs, mut gt, mut top) = (0.0, 0.0, f64::MIN);
        let mut add = |k: f64, t: f64| {
            gs += k;
            gt += k * t;
            top = top.max(t);
        };
        if lo == n.floor as i64 * U && g.held(c, n.floor - 1) {
            add(1.0 / (r + deep * 0.5 / ph.k), g.heat(c, n.floor as f64) as f64);
        }
        if hi > lo {
            for d in g.neighbours(c).into_iter().flatten() {
                let gaps = g.gaps(d);
                for z in lo.div_euclid(U) as i32..=(hi - 1).div_euclid(U) as i32 {
                    if !gaps.iter().any(|&(f, t)| f <= z && z < t) && g.held(d, z) {
                        let part = (hi.min((z as i64 + 1) * U) - lo.max(z as i64 * U)) as f64 / U as f64;
                        add(part / (r + 0.5 / ph.k), g.heat(d, z as f64 + 0.5) as f64);
                    }
                }
            }
        }
        let ga = if open { ph.h(ta, p) } else { 0.0 };
        let ts = if gs + ga > 0.0 { (gt + ga * ta) / (gs + ga) } else { ta };
        (gs > 0.0 && ts > tb + REST_K, ts, top, (gs, gt))
    }

    /// One heat step of `dt` s for stored water node a holding heat `h`: None when it is back at rest (liquid, short of
    /// freezing, in air over its freeze point, on rock under its boiling point), out of the air's reach, or gone.
    /// What it froze is progress (`Therm::frac`, units' worth of latent heat taken) and stays liquid water until a whole
    /// block has frozen: then the block's U units leave the node, are booked to `froze`, and the block of ice goes to
    /// `out` (column, layer, water's kind) at the node's top cell, as `cool`'s basalt; a step that freezes several sets
    /// every one, downward from there. While a block waits for its cell (`waiting`, a player in it) the node freezes no
    /// further. Short of a block, what froze is shown as ice in eighths on its top (`ice_layers`), its units still the
    /// node's (ADR 0189).
    pub(super) fn water_heat(&mut self, g: &impl Ground, a: u32, mut h: Therm, dt: f64, ph: &Phases, out: &mut Vec<(Col, i32, u8)>) -> Option<Therm> {
        let water = crate::fluids::WATER;
        let n = &self.nodes[a as usize];
        let (c, ceil, w, top, layered) = (n.col, n.ceil, n.water, n.surface(), n.stack > 1);
        let on_top = n.layer + 1 == n.stack;
        let (ta, p) = g.air(c, top as f64 / U as f64);
        let tb = ph.boils_at(p);
        // ice over it: blocks over its gap's ceiling
        let iced = if ceil == OPEN { 0 } else { (0..16).take_while(|&k| g.ice(c, ceil + k)).count() };
        // the air reaches it over its open surface, or through an ice lid; not under another block or another layer,
        // nor in a column of generated sea (shortcut: stored sea does not freeze, until ice by physics (roadmap step 7)
        // gives the sea's sheet a rule that returns to generation)
        let (lo, hi) = g.generated(c);
        let (open, lid) = if on_top && lo >= hi { (ceil == OPEN, iced > 0) } else { (false, false) };
        let aired = open || lid;
        // (a part-block handed on by an edit is progress too)
        h.frac += std::mem::take(&mut h.solid) as f64;
        let ice = h.frac.max(0.0);
        // at rest where its held rock and air cannot bring it to its boiling point and it is not freezing: it settles
        // at T*, liquid, and carries no heat
        // (under an ice lid the cold air still takes it through the ice: there the air's heat decides, as before)
        let (boils, ts, hottest, rock) = self.drive(g, a, ph, open, ta, p, tb);
        let settles = if open { ta.max(ts) } else { ta };
        if !boils && (!aired || (ice == 0.0 && settles >= ph.tf && p >= ph.pt)) {
            return None;
        }
        // a block waiting for its cell holds the freeze where it is
        let waits = out.iter().any(|o| o.0 == c && o.2 == water);
        let blocks;
        let mut boiled = 0i64;
        if p < ph.pt && aired {
            if waits {
                return Some(h);
            }
            // no liquid under the triple point's pressure: its heat over the freeze point and the latent heat of what
            // freezes boil a share off at once, (c dT + Lf) / (Lv + Lf) (13 % from 0 C), every whole block of the rest
            // freezes, and what is short of a block boils with the share. shortcut: short of a block boils at once (it
            // would freeze and sublimate), until partial layers (ADR 0189)
            let x = (ph.c * (h.t - ph.tf).max(0.0) + ph.lf) / (ph.lv + ph.lf);
            blocks = (w - (w as f64 * x).ceil() as i64).max(0) / U;
            boiled = w - blocks * U;
            (h.t, h.frac) = (ph.tf, 0.0);
        } else {
            // (every conductance here is the world's, at `HEAT_PACE`; the rock's as the air's)
            let ha = ph.h(ta, p);
            let d = iced as f64 + ice / U as f64;
            let mut q = 0.0;
            if boils {
                // the held rock under it and beside it (`drive`), sum G (T_rock - T)
                q += rock.1 - rock.0 * h.t;
            }
            if aired && d > 0.0 {
                if ta < ph.tf {
                    // up through the ice (its bottom at the freeze point) and the air's own resistance: Stefan's law
                    q -= (ph.tf - ta) / (d / ph.ki + 1.0 / ha);
                } else if open {
                    // warm air melts its skin; a lid gives it nothing (its own melt is `thaw`'s)
                    q += ha * (ta - ph.tf);
                }
            } else if open {
                q -= ha * (h.t - ta);
            }
            let mut e = q * dt;
            if e < 0.0 {
                // (a boil paid for short of a unit gives its heat back first)
                if h.frac < 0.0 {
                    let used = (-h.frac * ph.lv).min(-e);
                    e += used;
                    h.frac += used / ph.lv;
                }
                // it cools to the air, not past it; under its freeze point the loss freezes it
                let cap = w as f64 * ph.c;
                let s = ((h.t - ph.tf.max(ta)).max(0.0) * cap).min(-e);
                h.t -= s / cap;
                e += s;
                if ta < ph.tf && aired {
                    h.frac -= e / ph.lf;
                }
            } else {
                // its skin melts first, then it warms; never hotter than what heats it (the air, the rock), and what
                // is left boils only where the rock drives it over its boiling point
                if ice > 0.0 {
                    let m = (e / ph.lf).min(ice);
                    e -= m * ph.lf;
                    h.frac -= m;
                }
                let cap = w as f64 * ph.c;
                let s = ((tb.min(ta.max(hottest)) - h.t).max(0.0) * cap).min(e);
                h.t += s / cap;
                e -= s;
                // at its boiling point the rest boils it: `frac` under 0 is the next unit's boil paid for so far
                if e > 0.0 && boils {
                    h.frac -= e / ph.lv;
                    boiled = ((-h.frac).floor() as i64).min(w);
                    h.frac += boiled as f64;
                }
            }
            // every whole block frozen leaves the node, none while one waits; progress never past what is left, nor past
            // a block
            blocks = if waits { 0 } else { ((h.frac.max(0.0) / U as f64).floor() as i64).min((w - boiled) / U) };
            h.frac -= (blocks * U) as f64;
            h.frac = h.frac.min((w - boiled - blocks * U).min(U) as f64);
        }
        let cell = ((top - 1).div_euclid(U)) as i32;
        if blocks > 0 {
            *self.froze.entry(water).or_default() += blocks * U;
            out.extend((0..blocks as i32).map(|k| (c, cell - k, water)));
        }
        if boiled > 0 {
            *self.vapour.entry(water).or_default() += boiled;
            self.boils.push((c, cell, water, boiled));
        }
        let left = w - boiled - blocks * U;
        if left != w {
            let n = &mut self.nodes[a as usize];
            n.water = left;
            if n.quiet == u16::MAX {
                self.wake(a);
            }
            self.dirty.insert(c, ());
            if layered {
                // a layer emptied goes, as every emptied layer does (`layers_after`)
                if left == 0 {
                    self.heat.remove(&a);
                    self.drop_layer(a);
                    self.awake.retain(|&i| i != a);
                    self.free.push(a);
                }
                self.restack(c);
            }
        }
        if left == 0 {
            return None;
        }
        h.age += dt;
        Some(h)
    }

    /// One heat step of `dt` s for every ice block followed: its open faces (air beside, over or under it) take heat
    /// from the air, a hot fluid beside it (lava) gives it through half a block of itself, both at `HEAT_PACE`.
    /// Over the triple point's pressure what it takes melts it at the latent heat; under it, or under freezing air
    /// holding less vapour than the ice gives (`Ground::humidity`, ADR 0249), it sublimates, its surface where the heat
    /// it takes pays for the vapour leaving (its own cold). What went is held in the block (its area shrinking as a
    /// cube's, the last half unit at that cube's) until all of it went: the block is then the units that melted
    /// poured where it stood and those that sublimated in `vapour` (`thawed` for the caller). A block dug is forgotten.
    /// shortcut: water beside a block gives it no heat; frost growing on ice in air past its saturation is not
    /// followed.
    /// A call is one of `of` a `dt` (`cool_turn`): it steps its share of the blocks, at most ICE_SECOND a second (L1
    /// of the bug hunt: every block was, each second), in order on from the last call's, each by the time a sweep of
    /// them takes, so each still takes its `dt` a `dt` (exactly while their number holds; a sweep later at worst).
    /// The blocks are listed in order on the round's first call (`fresh`) and kept for the round: one placed during it
    /// waits for the next, one gone is passed over.
    pub(super) fn thaw(&mut self, g: &impl Ground, dt: f64, of: u32, fresh: bool, ph: &Phases) {
        if self.ice.is_empty() {
            return;
        }
        let water = crate::fluids::WATER;
        let rows = crate::fluids::FLUIDS.now();
        if fresh || self.ice_order.is_empty() {
            self.ice_order = self.ice.keys().copied().collect();
            self.ice_order.sort_unstable();
        }
        let cells = &self.ice_order;
        let of = of.max(1) as usize;
        let take = cells.len().div_ceil(of).min(ICE_SECOND.div_ceil(of));
        // (all of them in order, as once a second, when the call takes them all)
        let from = if take < cells.len() { self.ice_at.map_or(0, |at| cells.partition_point(|&c| c <= at)) } else { 0 };
        let dt = dt / of as f64 * cells.len() as f64 / take as f64;
        let turn: Vec<(Col, i32)> = cells[from..].iter().chain(&cells[..from]).take(take).copied().collect();
        self.ice_at = turn.last().copied();
        for (c, z) in turn {
            if !self.ice.contains_key(&(c, z)) {
                continue;
            }
            if !g.ice(c, z) {
                self.ice.remove(&(c, z));
                continue;
            }
            let (ta, p) = g.air(c, z as f64 + 0.5);
            let (mut open, mut src) = (0u32, 0.0f64);
            let beside: Vec<(Col, i32)> = g.neighbours(c).into_iter().flatten().map(|d| (d, z)).chain([(c, z - 1), (c, z + 1)]).collect();
            for (d, y) in beside {
                if !g.gaps(d).iter().any(|&(f, t)| f <= y && y < t) {
                    continue;
                }
                match self.fluid_heat(g, d, y) {
                    None => open += 1,
                    Some((k, t)) if k != water => {
                        if let Some(hr) = rows.get(k).heat.as_ref() {
                            // shortcut: over ICE_SECOND blocks the lava books `ice_given` every second but a block takes
                            // it once a sweep, at the face's heat then; the two ledgers drift apart until the sweep
                            // integrates the lava's heat over the time since its last turn, when a lava-on-ice test needs it
                            src += super::ice_face(t, ph.tf, hr.conduct);
                        }
                    }
                    Some(_) => {}
                }
            }
            let (m, v) = self.ice[&(c, z)];
            let s = ((U as f64 - m).max(0.5) / U as f64).cbrt();
            let area = open as f64 * s * s;
            // the sun on its top where its top is open (Luna's ice dug out into her day)
            if g.gaps(c).iter().any(|&(f, t)| f <= z + 1 && z + 1 < t) {
                src += sunlit(g.sun(c, z), s * s);
            }
            let ha = ph.h(ta, p);
            let melt = (ha * area * (ta - ph.tf) + src).max(0.0) * dt / ph.lf;
            let rh = g.humidity(c, z as f64 + 0.5);
            // a block all gone already (refrozen, its part booked: `refreeze`) only finishes
            let (m, v) = if m >= U as f64 {
                (m, v)
            } else if p >= ph.pt && (melt > 0.0 || rh.is_none()) {
                (m + melt, v)
            } else {
                let gone = ph.sublimation(ha, area, ta, p, src, rh.unwrap_or(0.0)) * dt;
                (m + gone, v + gone)
            };
            if m < U as f64 {
                self.ice.insert((c, z), (m, v));
                continue;
            }
            self.ice.remove(&(c, z));
            // the vapour booked now (none for a block refrozen after its vapour went, `refreeze`), the rest poured
            let (vu, left) = (v.max(0.0).round().min(U as f64) as i64, U - v.abs().round().min(U as f64) as i64);
            *self.froze.entry(water).or_default() -= vu + left;
            *self.vapour.entry(water).or_default() += vu;
            self.thawed.push((c, z, left));
        }
    }

    /// The fluid in cell z of column c and its heat, C: stored (its node's), else as generation gives it (at its
    /// place's rest heat).
    fn fluid_heat(&self, g: &impl Ground, c: Col, z: i32) -> Option<(u8, f64)> {
        let u = z as i64 * U + U / 2;
        if let Some(ids) = self.cols.get(&c) {
            let a = ids.iter().copied().find(|&i| {
                let n = &self.nodes[i as usize];
                n.water > 0 && n.bottom() <= u && u < n.surface()
            })?;
            return Some((self.nodes[a as usize].kind, self.temp_of(g, a)));
        }
        self.kind_at(g, c, z as f64 + 0.5).map(|k| (k, g.heat(c, z as f64 + 0.5) as f64))
    }
}

#[cfg(test)]
#[path = "phase_tests.rs"]
mod tests;
