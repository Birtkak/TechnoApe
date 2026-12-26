//! Server: the live air of the bodies that are not the home (Venus's): each a `weather::Weather` of its own from its map's
//! climate, stepped while a player is on the body. The home's stays `Server::weather`, with its rivers and its save.
//!
//! shortcut: another body's air is not saved: after a load it starts from its map's climate, its clock at the world's (so
//! its sun stands where it should). Venus's air is dry and slow, so nothing is lost by it; a body with rain or storms of
//! its own wants its state in the save.
use super::*;
use engine::bake::{climate::Climate, grid::Grid};
use engine::weather::{Land, Weather};
use std::sync::Arc;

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

    /// Once a tick: the air of every other planet some player's map shows, stepped and sent as its grid lands a step. One a player
    /// stands under is the live one; any other is worked out here from its map's ground and dropped when nobody looks.
    pub(super) fn show_airs(&mut self) {
        let mut want: Vec<usize> = self.clients.iter().filter_map(|c| c.far_sky).collect();
        want.sort_unstable();
        want.dedup();
        self.shown_airs.airs.retain(|a| want.contains(&a.0) && !self.airs.iter().any(|l| l.0 == a.0));
        for b in want {
            if !self.airs.iter().any(|a| a.0 == b) {
                self.show_air(b);
            }
            let Some(w) = Skies { home: None, others: &self.airs }.of(b).or(Skies { home: None, others: &self.shown_airs.airs }.of(b)) else { continue };
            let t = w.view().t;
            let due = |c: &Client| c.far_sky == Some(b) && c.far_told != Some(t);
            if self.clients.iter().any(due) {
                let air = w.columns();
                for c in self.clients.iter_mut().filter(|c| due(c)) {
                    c.far_told = Some(t);
                    c.link.send(ToClient::FarSky { body: b as u16, t, air: air.clone() });
                }
            }
        }
    }

    /// The air of body `b` for a map alone, stepped: made by a worker (its climate the first time, and its grid each time, 40 to
    /// 95 ms on a full-size world), it starts when that is in.
    fn show_air(&mut self, b: usize) {
        let (world, shown) = (&self.world, &mut self.shown_airs);
        let k = match shown.airs.iter().position(|a| a.0 == b) {
            Some(k) => k,
            None => {
                let (year, day, time) = (world.bodies[b].period, world.bodies[b].day, world.time);
                let made = shown.made.entry(b).or_insert(Found::Not);
                let rx = match made {
                    Found::Asked(rx) => rx,
                    Found::No => return,
                    Found::Not => {
                        match climate_of(world, b) {
                            Some(make) => ask(made, move || make().map(Arc::new), year, day, time),
                            None => *made = Found::No,
                        }
                        return;
                    }
                    Found::Has(c) => {
                        let c = c.clone();
                        ask(made, move || Some(c), year, day, time);
                        return;
                    }
                };
                match rx.try_recv() {
                    Ok(Some((c, mut w))) => {
                        *made = Found::Has(c);
                        // (asked for some time ago, when the map was shut meanwhile)
                        w.start_at(time);
                        shown.airs.push((b, *w));
                        shown.airs.len() - 1
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => return,
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        *made = Found::No;
                        return;
                    }
                }
            }
        };
        let w = &mut shown.airs[k].1;
        if self.air_ready {
            w.landing = Land::Ready;
        }
        w.tick(self.tick, world.time);
        w.landed.clear();
    }
}

/// The airs of planets run for the maps that show them, nobody there: nothing in the world feels them, and they are neither saved nor
/// replayed.
///
/// shortcut: Mars's air is always one of these, so her wind is seen on the map and moves nothing on her ground. At a hundredth of
/// Terra's pressure it hardly would; give her map a climate, as Venus's has, when something there should feel it.
#[derive(Default)]
pub(crate) struct Shown {
    pub airs: Vec<(usize, Weather)>,
    made: BTreeMap<usize, Found>,
}

enum Found {
    /// Not looked for yet.
    Not,
    Asked(Receiver<Option<(Arc<Climate>, Box<Weather>)>>),
    Has(Arc<Climate>),
    /// Airless, or its map cannot be made here.
    No,
}

/// A worker set to make a planet's air from the climate `make` gives; `made` stays as it is when the system gives no thread, so
/// the next tick asks again.
fn ask(made: &mut Found, make: impl FnOnce() -> Option<Arc<Climate>> + Send + 'static, year: f64, day: f64, time: f64) {
    let (tx, rx) = channel();
    let work = move || {
        let _ = tx.send(make().map(|c| {
            let w = Weather::elsewhere(&c, year, day, time).expect("a climate just made, or its map's");
            (c, Box::new(w))
        }));
    };
    if std::thread::Builder::new().name("a planet's air".into()).spawn(work).is_ok() {
        *made = Found::Asked(rx);
    }
}

/// What works out the climate of body `b` off the tick, None for one without air or ground: its map's own, or a thin air's over its ground.
/// The map alone is read when the body is not loaded, which stays so.
fn climate_of(world: &World, b: usize) -> Option<impl FnOnce() -> Option<Climate> + Send + 'static> {
    world.rows.get(b).filter(|r| r.gases.is_some())?;
    let (map, later) = (world.bodies[b].map().cloned(), world.later_map(b));
    if map.is_none() && later.is_none() {
        return None;
    }
    let r = world.bodies[b].radius;
    Some(move || {
        let map = map.or_else(|| later.and_then(|get| get()))?;
        map.climate.clone().or_else(|| Some(Climate::thin(r, &Grid::new(map.m as usize, r), &map.h)))
    })
}
