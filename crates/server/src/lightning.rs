//! Server: lightning ([draft], `engine::lightning`). Each tick the strikes of the columns round every player on the planet
//! in the world time since the last tick, from the air as the clients are sent it (`sky`), so they fall as the clients'
//! clouds show and nothing else decides them: the same on a replay of the same ticks. Each meets what stands out near
//! where it comes down: a grounded rod takes it into the earth; else it sets alight what burns there, fuses sand to glass,
//! trips the breakers of a network beside it, or hurts the player it meets.
use super::*;
use engine::fire;
use engine::lightning::{self as lt, Hit};

/// Strikes met a tick at most (a time warp through a storm): the rest of that tick's are passed over.
pub const MOST_A_TICK: usize = 4;
/// A struck player's hurt, of `vitals::MAX`, before armour: most of its health, rarely its death.
pub const HURT: u8 = 14;
/// Metres from the struck cell within which a power network's cells take the surge (`Server::surge`).
pub const SURGE_M: f64 = 2.5;

impl Server {
    /// This tick's strikes: those since the last tick (none on the first, or after a jump of the clock) round each player
    /// on the planet, each met (`bolt_at`) in time order. Kept an hour for the weather stations' counters.
    pub(super) fn lightning(&mut self, changed: &mut Vec<(Block, u16)>) {
        let now = self.world.time;
        let from = std::mem::replace(&mut self.struck, now);
        self.strikes.retain(|s| now - s.0 < engine::instruments::HOUR);
        let Some(w) = &self.weather else { return };
        if self.sky.is_empty() || !(from < now) || now - from > 5.0 {
            return;
        }
        let b0 = &self.world.bodies[0];
        let mut all: Vec<(f64, DVec3)> = Vec::new();
        for c in self.clients.iter().filter(|c| self.world.block_at(c.phys.pos).body == 0) {
            all.extend(lt::strikes(&self.sky, w.m(), self.seed, (c.phys.pos - b0.centre).normalize(), 1.0, from, now, lt::WITHIN));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.to_array().partial_cmp(&b.1.to_array()).unwrap_or(std::cmp::Ordering::Equal)));
        all.dedup();
        for (_, d) in all.into_iter().take(MOST_A_TICK) {
            self.bolt_at(d, changed);
        }
    }

    /// A strike whose leader comes down along unit direction `d` from the planet's centre: what it met (a player by its index
    /// among the clients). Creative players and spectators are never struck.
    pub(crate) fn bolt_at(&mut self, d: DVec3, changed: &mut Vec<(Block, u16)>) -> Option<Hit> {
        let (seed, tick) = (self.seed, self.tick);
        let land = self.world.air_over_ground(0, d);
        let near = self.world.block_centre(land);
        let reach = lt::REACH as f64 + phys::HEIGHT + 2.0;
        let who: Vec<usize> = (0..self.clients.len())
            .filter(|&k| {
                let c = &self.clients[k];
                !c.spectator && !c.creative && c.vitals.dead.is_none() && self.world.block_at(c.phys.pos).body == 0 && c.phys.pos.distance(near) < reach
            })
            .collect();
        let feet: Vec<DVec3> = who.iter().map(|&k| self.clients[k].phys.pos).collect();
        let hit = lt::target(&self.world, land, &feet)?;
        let at = match hit {
            Hit::Rod { top, .. } => top,
            Hit::Cell(b) => b,
            Hit::Player(k) => self.world.block_at(feet[k]),
        };
        match hit {
            // into the ground: nothing near it burns or trips
            Hit::Rod { grounded: true, .. } => {}
            // a rod with no way down: the strike finds its own, through what stands round it and under it
            Hit::Rod { top, grounded: false } => {
                for c in fire::beside(&self.world, top).collect::<Vec<_>>() {
                    self.burning.light(&mut self.world, c, seed, tick);
                }
                self.surge(top, changed);
            }
            Hit::Cell(b) => {
                self.burning.light(&mut self.world, b, seed, tick);
                // a fulgurite: the sand it strikes fused to glass
                let sand = BLOCKS.id("sand");
                if self.world.block(b) == sand {
                    let glass = BLOCKS.id("glass");
                    self.world.set_block(b, glass);
                    changed.push((b, glass));
                    self.events.push(Event::Edit { at: b, was: sand, now: glass, by: None });
                }
                self.surge(b, changed);
            }
            Hit::Player(k) => {
                let c = &mut self.clients[who[k]];
                let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
                if c.vitals.hurt(items::armoured(&c.slots, HURT, &mut c.kept), || format!("{name} was struck by lightning")) {
                    if let Some(line) = c.vitals.dead.clone() {
                        self.died(&line);
                        self.say(line);
                    }
                }
                self.clients[who[k]].inv_dirty = true;
            }
        }
        let b0 = &self.world.bodies[0];
        let cloud = b0.centre + d * (b0.sea.map_or(b0.radius, |s| b0.layer_r(s)) + lt::CLOUD_BASE);
        let mid = self.world.block_centre(at);
        self.events.push(Event::Strike { at, from: (cloud - mid).as_vec3().to_array() });
        self.strikes.push((self.world.time, mid));
        Some(match hit {
            Hit::Player(k) => Hit::Player(who[k]),
            h => h,
        })
    }
}
