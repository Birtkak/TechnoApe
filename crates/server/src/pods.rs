//! Server: what the clients are told of the pods and rockets on their way to a pad ([draft], `engine::pods`), once each. What they carry is
//! `elevator`'s and `space`'s, and comes down by theirs whether anyone sees it or not.
use super::*;
use engine::orbit::{self, Does, POD};
use engine::pods::{Away, What, FALL_S, STANDS_S};

/// The fastest time warp in which a rocket's landing is still shown.
const WARP: f64 = 60.0;

#[derive(Default)]
pub(super) struct Sky {
    /// Those under way, and the tick each is down.
    pub(super) list: Vec<(Away, u64)>,
    /// The flights told of: their gantry and when they land.
    told: BTreeSet<(PileKey, u64)>,
}

impl Server {
    /// `a` sets out now: everyone whose world stands is told.
    pub(super) fn set_out(&mut self, a: Away) {
        self.aways.list.push((a, self.tick + (a.left * TICK_HZ) as u64));
        for c in self.clients.iter().filter(|c| c.falls_told) {
            c.link.send(ToClient::Aways(vec![a]));
        }
    }

    /// Client i, its world loaded, is told of all under way: told any sooner, it would see them late by the time it loads.
    pub(super) fn tell_sky(&self, i: usize) {
        let v: Vec<Away> = self.aways.list.iter().filter(|a| a.1 > self.tick).map(|(a, t)| Away { left: (t - self.tick) as f64 / TICK_HZ, ..*a }).collect();
        if !v.is_empty() {
            self.clients[i].link.send(ToClient::Aways(v));
        }
    }

    /// Once a second: a rocket that comes down on a landing pad within its fall's time is told of, and those long down are forgotten.
    pub(super) fn rockets_in(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let gone = self.tick.saturating_sub((STANDS_S * TICK_HZ) as u64);
        self.aways.list.retain(|a| a.1 > gone);
        let now = self.world.time;
        let flights = &self.space.kept.flights;
        self.aways.told.retain(|t| flights.iter().any(|f| (key(f.gantry), f.lands.to_bits()) == *t));
        let mut out = Vec::new();
        // (its fall is seen in real seconds: under a time warp, where the world's run faster, it is told of later, and in a sleep not at all)
        let warp = self.warp as f64;
        for f in flights.iter().filter(|f| warp <= WARP && f.lands > now && (f.lands - now) / warp <= FALL_S + 1.0 && self.world.loaded(f.to as usize)) {
            let id = (key(f.gantry), f.lands.to_bits());
            if self.aways.told.contains(&id) {
                continue;
            }
            // (the pad it would take if it landed now: as good as always the one it takes)
            let (pad, what) = match f.kind {
                Does::Supply => (self.pad_lands(f.gantry, f.to, space::pad_slots(f)), if f.cargo.iter().any(space::is_flown) { What::Methane } else { What::Rocket }),
                Does::Fuel => (self.pad_on(f.to, POD + 2), What::Rocket),
                _ => continue,
            };
            let Some(pad) = pad else { continue };
            let secs = orbit::of(f.kind).trip.max(FALL_S) / warp;
            out.push((id, Away { what, from: None, pad, secs, left: (f.lands - now) / warp }));
        }
        for (id, a) in out {
            self.aways.told.insert(id);
            self.set_out(a);
        }
    }
}
