//! The rivers' waterfalls near the eye (`engine::bake::rivers` `falls`): generated water, so no message brings them. Their tiles are
//! drawn by the water mesh, as stored water is, with its sheets and spray; the chunks leave them out (`Streamer::falls`). What
//! generation puts there is looked up on a thread: a tile and its ring cost some milliseconds of terrain noise.
use crate::water::{Surfaces, WaterMesh};
use engine::liquid::Col;
use engine::stream::Streamer;
use engine::world::{FallSite, World};
use glam::DVec3;
use std::collections::BTreeMap;
use std::sync::mpsc;

/// Falls are drawn from this near the eye, m, and until this far: farther off the chunks' coarse water slopes down them.
const NEAR: f64 = 320.0;
const FAR: f64 = 400.0;

#[derive(Default)]
pub struct Falls {
    /// Every fall of the home's rivers; None until its ground is in.
    sites: Option<Vec<FallSite>>,
    finding: Option<mpsc::Receiver<Vec<FallSite>>>,
    /// The tiles drawn, or asked for (false).
    tiles: BTreeMap<Col, bool>,
    asked: Option<mpsc::Receiver<Vec<(Col, Surfaces)>>>,
    /// Its ground changed (`ground_changed`).
    stale: bool,
    /// The nearest fall: how far off, m, and how high.
    pub near: Option<(f64, f64)>,
}

impl Falls {
    /// The home's ground changed under a scar or a melt: every fall is looked for again.
    pub fn ground_changed(&mut self) {
        self.stale = true;
    }

    fn hide(&self, world: &World, t: Col, water: &mut WaterMesh, streamer: &mut Streamer, now: f32) {
        streamer.falls.remove(&t);
        water.hide_fall(world, t, now);
        streamer.touch_tile(world, t);
    }

    /// Once a frame, `eye` in the home body's frame (None: elsewhere, nothing new is asked for).
    pub fn step(&mut self, world: &World, eye: Option<DVec3>, water: &mut WaterMesh, streamer: &mut Streamer, now: f32) {
        if self.stale {
            // one of its tiles a frame would leave water hanging in a new crater
            for t in std::mem::take(&mut self.tiles).into_iter().filter(|t| t.1).map(|t| t.0) {
                self.hide(world, t, water, streamer, now);
            }
            *self = Falls::default();
        }
        if self.sites.is_none() {
            if self.finding.is_none() && world.loaded(0) {
                let (tx, rx) = mpsc::channel();
                let b = world.bodies[0].clone();
                std::thread::spawn(move || drop(tx.send(b.fall_sites(0))));
                self.finding = Some(rx);
            }
            self.sites = self.finding.as_ref().and_then(|rx| rx.try_recv().ok());
            if self.sites.is_some() {
                self.finding = None;
            }
        }
        let Some(sites) = &self.sites else { return };
        self.near = eye.and_then(|e| sites.iter().map(|s| ((s.at - e).length(), s.high)).min_by(|a, b| a.0.total_cmp(&b.0)));
        // a tile a frame: its mesh and its neighbours' are the frame thread's
        if let Some((t, s)) = self.asked.as_ref().and_then(|rx| rx.try_recv().ok()).and_then(|mut v| v.pop()) {
            self.asked = None;
            if self.tiles.contains_key(&t) {
                self.tiles.insert(t, true);
                streamer.falls.insert(t);
                water.show_fall(world, t, s, now);
                streamer.touch_tile(world, t);
            }
        }
        let Some(e) = eye else { return };
        let within = |m: f64| sites.iter().filter(move |s| (s.at - e).length() < m);
        let keep: std::collections::BTreeSet<Col> = within(FAR).flat_map(|s| s.tiles.iter().copied()).collect();
        if let Some(t) = self.tiles.keys().copied().find(|t| !keep.contains(t)) {
            if self.tiles.remove(&t) == Some(true) {
                self.hide(world, t, water, streamer, now);
            }
        }
        if self.asked.is_none() {
            let next = within(NEAR).flat_map(|s| s.tiles.iter().map(move |&t| ((s.at - e).length(), t))).filter(|x| self.tiles.get(&x.1) != Some(&true)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, t)) = next {
                self.tiles.insert(t, false);
                let (tx, rx) = mpsc::channel();
                let bodies = world.bodies.clone();
                let time = world.time;
                std::thread::spawn(move || drop(tx.send(vec![(t, crate::water::surfaces_round(&bodies, time, t))])));
                self.asked = Some(rx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Beside a fall its tiles come one by one, meshed and taken from the chunks, and go again far off; what a frame pays is
    /// printed (docs/perf-debt.md).
    #[test]
    fn a_falls_tiles_come_near_it_and_go_far_off() {
        let map = std::sync::Arc::new(engine::bake::Map::bake(5, 1536));
        let world = World::with_grid(1536, 32, 5, Some(map), None, 0.0, engine::world::GENERATION);
        let mut s = Streamer::new(&world, 1 << 20, engine::stream::Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 8 });
        let (mut f, mut water) = (Falls::default(), WaterMesh::default());
        f.sites = Some(world.bodies[0].fall_sites(0));
        let site = f.sites.as_ref().unwrap().iter().max_by(|a, b| a.high.total_cmp(&b.high)).unwrap();
        let (at, high, tiles) = (site.at, site.high, site.tiles.clone());
        let (mut worst, mut n) = (0.0f64, 0);
        while f.tiles.is_empty() || f.asked.is_some() {
            let t0 = std::time::Instant::now();
            f.step(&world, Some(at), &mut water, &mut s, 0.0);
            worst = worst.max(t0.elapsed().as_secs_f64() * 1e3);
            n += 1;
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(n < 20_000);
        }
        println!("{} tiles, {} quads; {n} frames, the longest {worst:.2} ms", f.tiles.len(), water.all.len());
        assert_eq!(f.near.map(|n| n.1), Some(high));
        assert!(tiles.iter().all(|t| s.falls.contains(t)) && !water.all.is_empty());
        // (a sheet hangs from the lip to the pool)
        let away = at * ((at.length() + 1000.0) / at.length());
        for _ in 0..f.tiles.len() + 1 {
            let t0 = std::time::Instant::now();
            f.step(&world, Some(away), &mut water, &mut s, 1.0);
            worst = worst.max(t0.elapsed().as_secs_f64() * 1e3);
        }
        println!("gone again, the longest frame {worst:.2} ms");
        assert!(f.tiles.is_empty() && s.falls.is_empty() && water.all.is_empty());
    }
}
