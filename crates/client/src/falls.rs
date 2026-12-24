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
    /// The nearest fall: how far off, m, and how high.
    pub near: Option<(f64, f64)>,
}

impl Falls {
    /// Once a frame, `eye` in the home body's frame (None: elsewhere, nothing new is asked for).
    pub fn step(&mut self, world: &World, eye: Option<DVec3>, water: &mut WaterMesh, streamer: &mut Streamer, now: f32) {
        if self.sites.is_none() {
            if self.finding.is_none() && world.loaded(0) {
                let (tx, rx) = mpsc::channel();
                let b = world.bodies[0].clone();
                std::thread::spawn(move || drop(tx.send(b.fall_sites(0))));
                self.finding = Some(rx);
            }
            self.sites = self.finding.as_ref().and_then(|rx| rx.try_recv().ok());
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
                streamer.falls.remove(&t);
                water.hide_fall(world, t, now);
                streamer.touch_tile(world, t);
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
