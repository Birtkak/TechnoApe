//! Server: the live air of the bodies that are not the home (Venus's): each a `weather::Weather` of its own from its map's
//! climate, stepped while a player is on the body. The home's stays `Server::weather`, with its rivers and its save.
//!
//! shortcut: another body's air is not saved: after a load it starts from its map's climate, its clock at the world's (so
//! its sun stands where it should). Venus's air is dry and slow, so nothing is lost by it; a body with rain or storms of
//! its own wants its state in the save.
use super::*;
use engine::weather::{Land, Weather};

/// The live airs of a server, by body.
#[derive(Clone, Copy)]
pub(crate) struct Skies<'a> {
    pub home: Option<&'a Weather>,
    pub others: &'a [(usize, Weather)],
}

impl<'a> Skies<'a> {
    /// Body `b`'s live air, if it has one running.
    pub fn of(&self, b: usize) -> Option<&'a Weather> {
        if b == 0 { self.home } else { self.others.iter().find(|o| o.0 == b).map(|o| &o.1) }
    }
}

impl Server {
    pub(crate) fn skies(&self) -> Skies<'_> {
        Skies { home: self.weather.as_ref(), others: &self.airs }
    }
    /// Once a tick: the air of each other body a player is on made when it has none, and stepped; gone with its ground.
    /// Gives the bodies whose air's job landed on this tick (`Ev::AirOf`).
    pub(super) fn skies_tick(&mut self) -> Vec<u16> {
        let mut landed = Vec::new();
        let mut on: Vec<usize> = self.clients.iter().map(|c| self.world.frame_at(c.phys.pos)).filter(|&b| b != 0 && b < self.world.bodies.len()).collect();
        on.sort_unstable();
        on.dedup();
        self.airs.retain(|a| self.world.loaded(a.0));
        for b in on {
            let k = match self.airs.iter().position(|a| a.0 == b) {
                Some(k) => k,
                None => {
                    let body = &self.world.bodies[b];
                    let Some(c) = body.map().and_then(|m| m.climate.as_ref()) else { continue };
                    let mut w = Weather::elsewhere(c, body.period, body.day, self.world.time).expect("a map's climate was checked on load");
                    if self.airs_told {
                        w.landing = Land::Told(Default::default());
                    }
                    self.airs.push((b, w));
                    self.airs.len() - 1
                }
            };
            // (never waited for, as the home's: bugs/2026-12-23_20-08-35-freeze-server-tick, 13 s for one job)
            let w = &mut self.airs[k].1;
            if self.air_ready {
                w.landing = Land::Ready;
            }
            w.tick(self.tick, self.world.time);
            landed.extend(w.landed.drain(..).map(|_| b as u16));
        }
        landed
    }
}
