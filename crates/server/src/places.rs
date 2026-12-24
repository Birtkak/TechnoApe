//! What the map lists wherever it is (ADR 0608, docs/design/navigation.md, "One map"): the ships, standing, flying or docked, the space
//! station and the camera drones. Told to everyone, as the ground they are on may not be loaded for them.
use super::*;
use engine::ship::{Dock, Place, What};

impl Server {
    /// The ships, the station and the drones now, in an order that stays.
    pub(super) fn places(&self) -> Vec<Place> {
        let place = |id: u64, what: What, p: DVec3, pilot: String| {
            let (body, rel) = self.world.whereabouts(p);
            Place { id, what, body: body as u16, at: rel.round().as_ivec3().to_array(), pilot }
        };
        let mut v = Vec::new();
        if let Some(b) = self.space.kept.station.as_ref().and_then(|s| self.world.rigid.get(s.id)) {
            v.push(place(0, What::Station, b.pos, String::new()));
        }
        for s in &self.ships {
            let Some(b) = self.world.rigid.get(s.body) else { continue };
            // (one that landed where it cannot settle into blocks stands there too)
            let down = s.launch.stands() || s.still > 0.0 && s.to.is_none() && s.cross.is_none();
            let what = if s.dock != Dock::Away || s.aboard.is_some() { What::Docked } else if down { What::Stands } else { What::Flies };
            let pilot = s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)).map_or(String::new(), |c| c.player.name.clone());
            v.push(place(1 << 40 | s.body as u64, what, b.pos, pilot));
        }
        for k in &self.flown {
            let b = Block { body: k.0, face: k.1, pos: glam::IVec3::new(k.2, k.3, k.4) };
            // (a cell is one of a face's columns and a layer: its hash is its number)
            let id = engine::world::fnv(engine::world::FNV0, &postcard::to_allocvec(k).unwrap()) | 1 << 63;
            v.push(place(id, What::Stands, self.world.block_centre(b), String::new()));
        }
        for (k, d) in &self.drones.docks {
            let battery = ((d.battery / engine::drone::BATTERY_S * 20.0).ceil() * 5.0).clamp(0.0, 100.0) as u8;
            let pilot = d.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)).map_or(String::new(), |c| c.player.name.clone());
            v.push(place(Self::drone_id(k), What::Drone { battery, home: d.at.is_none() }, self.craft_at(*k).0, pilot));
        }
        for (k, pilot) in &self.avatars {
            let pilot = pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)).map_or(String::new(), |c| c.player.name.clone());
            let (at, away) = self.avatar_at(*k);
            v.push(place(Self::drone_id(k), What::Avatar { home: !away, covered: self.pad_covered(*k) }, at, pilot));
        }
        v
    }

    /// Everyone told of the places once a second, when any of them changed.
    pub(super) fn places_step(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let now = self.places();
        if now != self.places_sent {
            self.clients.iter().for_each(|c| c.link.send(ToClient::Places(now.clone())));
            self.places_sent = now;
        }
    }
}
