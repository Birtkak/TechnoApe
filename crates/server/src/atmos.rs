//! Server: each body's whole air (ADR 0333, `engine::atmos`). What burns books its oxygen to CO2 every tick; once a
//! second the world's air at rest (`World::gases`) and the weather's warming follow it; every `SEND_S` seconds, and
//! on join, everyone is told it with each body's liquids by kind (the map's panels).
use super::*;
use engine::atmos::{sea_m3, smoke_kg, Atmos, Totals, SEND_S, WOOD_SMOKE};
use engine::liquid::Ground;

impl Server {
    /// Body b's whole air, made from its row the first time it is asked: a column of the row's pressure over the
    /// sphere at its datum. None: airless.
    pub(crate) fn atmos_mut(&mut self, b: usize) -> Option<&mut Atmos> {
        let n = self.world.bodies.len();
        if self.atmos.len() < n {
            self.atmos.resize(n, None);
        }
        if self.atmos.get(b)?.is_none() {
            let body = &self.world.bodies[b];
            let row = self.world.rows.get(b)?.gases?;
            let r = body.sea.map_or(body.radius, |s| body.layer_r(s));
            let g = self.world.ground().g(b as u16);
            self.atmos[b] = Some(Atmos::new(&row, 4.0 * std::f64::consts::PI * r * r, g));
        }
        self.atmos[b].as_mut()
    }

    /// `kg` of smoke from the fire at `at` into the planet's air (`Weather::smoke`): smog where there is much. Terra's alone, the one
    /// body whose weather is stepped.
    pub(crate) fn smokes(&mut self, at: Block, kg: f64) {
        if let Some(w) = self.weather.as_mut().filter(|_| at.body == 0 && kg > 0.0) {
            w.smoke(self.world.bodies[0].dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5), kg);
        }
    }

    /// One tick: every burning cell breathes its tick's oxygen (`fire::HRR` by Thornton's rule, near a player or
    /// not); once a second the world's air at rest and the planet's warming are set from the totals, and every
    /// `SEND_S` seconds they go to everyone.
    pub(crate) fn atmos_tick(&mut self) {
        let kg = engine::fire::HRR / engine::fire::J_PER_KG_O2 / TICK_HZ;
        let mut by: BTreeMap<u16, usize> = BTreeMap::new();
        for b in self.burning.cells() {
            *by.entry(b.body).or_default() += 1;
        }
        for (b, n) in by {
            if let Some(a) = self.atmos_mut(b as usize) {
                a.burn(kg * n as f64);
            }
        }
        let hz = TICK_HZ as u64;
        if !self.tick.is_multiple_of(hz) {
            return;
        }
        // (and its second's smoke into the air over it: a wood on fire hangs under its own)
        if let Some(w) = self.weather.as_mut() {
            let (b0, kg) = (&self.world.bodies[0], smoke_kg(engine::fire::HRR, WOOD_SMOKE));
            for b in self.burning.cells().filter(|b| b.body == 0) {
                w.smoke(b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5), kg);
            }
        }
        for b in 0..self.world.bodies.len() {
            self.atmos_mut(b);
        }
        self.world.gases = self.atmos.iter().zip(self.world.bodies.iter()).map(|(a, b)| a.map(|a| a.fouled(b.blaze()).gases())).collect();
        if let (Some(w), Some(a)) = (self.weather.as_mut(), self.atmos.first().copied().flatten()) {
            // (a melted world's own heat and ash on top)
            w.ash = self.world.bodies[0].blaze() as f32;
            w.greenhouse = a.warming() as f32 + engine::weather::BLAZE_K * w.ash;
        }
        if self.tick.is_multiple_of(hz * SEND_S) && !self.clients.is_empty() {
            let t = self.totals();
            for c in &self.clients {
                c.link.send(ToClient::Totals(t.clone()));
            }
        }
    }

    /// Every body's air and liquids now: the water of its map's seas and lakes, the planet's water carried in or out
    /// since the seed (`Liquids::counted`), and every other liquid the stored columns hold, m^3 (a block is `U`).
    /// shortcut: other liquids are counted only where columns are stored (near players and where they were), so a
    /// volcano's lava far from everyone is not in them; water generated in caves is not counted either.
    pub(crate) fn totals(&mut self) -> Vec<Totals> {
        let n = self.world.bodies.len();
        self.sea_m3.resize(n, None);
        let stored = self.world.water.by_body();
        let counted = self.world.water.counted() as f64 / U as f64;
        (0..n)
            .map(|b| {
                let body = self.world.bodies[b].clone();
                if self.sea_m3[b].is_none() && body.sea.is_some() {
                    self.sea_m3[b] = body.map().map(|m| sea_m3(m, body.layer_r(body.sea.unwrap())));
                }
                let mut liquids: BTreeMap<u8, f64> = BTreeMap::new();
                let water = self.sea_m3[b].unwrap_or(0.0) + if b == 0 { counted } else { 0.0 };
                liquids.insert(engine::fluids::WATER, water);
                for (&(_, k), &u) in stored.range((b as u16, 0)..=(b as u16, u8::MAX)).filter(|((_, k), _)| *k != engine::fluids::WATER) {
                    *liquids.entry(k).or_default() += u as f64 / U as f64;
                }
                let air = self.atmos_mut(b).map(|a| a.fouled(body.blaze()));
                Totals { body: b as u16, air, liquids: liquids.into_iter().filter(|l| l.1 > 0.0).collect() }
            })
            .collect()
    }
}
