//! Server: lightning ([draft], `engine::lightning`). Each tick the strikes of the columns round every player on the planet
//! in the world time since the last tick, from the air as the clients are sent it (`sky`), so they fall as the clients'
//! clouds show and nothing else decides them: the same on a replay of the same ticks. Each meets what stands out near
//! where it comes down: a grounded rod takes it into the earth; else it sets alight what burns there, fuses sand to glass,
//! trips the breakers of a network beside it, or hurts the player it meets.
use super::*;
use engine::fire;
use engine::lightning::{self as lt, Hit};

/// Strikes met a tick at most: the rest of that tick's are passed over. One, as a strike's search costs up to 7 ms on
/// ground no player has near (docs/perf-debt.md); strikes fall at random through their 2 s slots, so two players' rarely
/// share a tick of 50 ms, but a time warp through a storm loses most.
pub const MOST_A_TICK: usize = 1;
/// A struck player's hurt, of `vitals::MAX`, before armour: most of its health, rarely its death.
pub const HURT: u8 = 14;
/// Metres from the struck cell within which a power network's cells take the surge (`Server::surge`).
pub const SURGE_M: f64 = 2.5;
/// Metres from a strike on water within which a swimmer is hurt (`HURT`, as struck).
pub const WATER_M: f64 = 4.0;
/// The longest span of world time a tick strikes over, s: its last `SPAN` (a time warp over 100 strikes only that share
/// of each tick's span; a jump of the clock strikes the `SPAN` before its end).
pub const SPAN: f64 = 5.0;

/// The strikes of a tick's span [from, to) round each of `dirs` (unit directions of players on the planet) over the air as
/// the clients are sent it (`sky`, `m` columns a face edge): one each where the players' columns overlap, in time order,
/// `MOST_A_TICK` at most. The directions their leaders come down along.
pub(super) fn schedule(sky: &[engine::weather::Cell], m: usize, seed: i32, dirs: &[DVec3], from: f64, to: f64) -> Vec<DVec3> {
    let mut all: Vec<(f64, DVec3)> = dirs.iter().flat_map(|&d| lt::strikes(sky, m, seed, d, 1.0, from, to, lt::WITHIN)).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.to_array().partial_cmp(&b.1.to_array()).unwrap_or(std::cmp::Ordering::Equal)));
    all.dedup();
    all.into_iter().take(MOST_A_TICK).map(|s| s.1).collect()
}

impl Server {
    /// This tick's strikes: those since the last tick (none on the first, or after a jump of the clock) round each player
    /// on the planet, each met (`bolt_at`) in time order. Kept an hour for the weather stations' counters.
    pub(super) fn lightning(&mut self, changed: &mut Vec<(Block, u16)>) {
        let now = self.world.time;
        let from = std::mem::replace(&mut self.struck, now);
        self.strikes.retain(|s| now - s.0 < engine::instruments::HOUR);
        // (the air as the clients have it: none on a planet without an air grid)
        let m = ((self.sky.len() / 6) as f64).sqrt().round() as usize;
        if m == 0 || !(from < now) {
            return;
        }
        let b0 = &self.world.bodies[0];
        let dirs: Vec<DVec3> = self.clients.iter().filter(|c| self.world.block_at(c.phys.pos).body == 0).map(|c| (c.phys.pos - b0.centre).normalize()).collect();
        for d in schedule(&self.sky, m, self.seed, &dirs, from.max(now - SPAN), now) {
            self.bolt_at(d, changed);
        }
    }

    /// A strike whose leader comes down along unit direction `d` from the planet's centre: what it met (a player by its index
    /// among the clients). Creative players and spectators are never struck.
    pub(crate) fn bolt_at(&mut self, d: DVec3, changed: &mut Vec<(Block, u16)>) -> Option<Hit> {
        let (seed, tick) = (self.seed, self.tick);
        let land = self.world.air_over_ground(0, d);
        let near = self.world.block_centre(land);
        // (a swimmer over a deep seabed is far over the leader's cell)
        let reach = 3.0 * lt::REACH as f64;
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
            Hit::Water(b) => b,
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
            // on water: nothing under it; a swimmer near is hurt as struck
            Hit::Water(b) => {
                let p = self.world.block_centre(b);
                for &k in &who {
                    if self.clients[k].phys.pos.distance(p) <= WATER_M {
                        self.hurt_by_lightning(k);
                    }
                }
            }
            Hit::Player(k) => self.hurt_by_lightning(who[k]),
        }
        let b0 = &self.world.bodies[0];
        let mid = self.world.block_centre(at);
        // (the bolt starts at the clouds' base over the sea, or over the struck cell where a peak stands above it)
        let r = (b0.sea.map_or(b0.radius, |s| b0.layer_r(s)) + lt::CLOUD_BASE).max((mid - b0.centre).length() + lt::CLOUD_BASE / 2.0);
        let cloud = b0.centre + d * r;
        self.events.push(Event::Strike { at, from: (cloud - mid).as_vec3().to_array() });
        self.strikes.push((self.world.time, mid));
        Some(match hit {
            Hit::Player(k) => Hit::Player(who[k]),
            h => h,
        })
    }

    /// Client k struck by lightning: `HURT`, less its armour.
    fn hurt_by_lightning(&mut self, k: usize) {
        let c = &mut self.clients[k];
        let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
        c.inv_dirty = true;
        if c.vitals.hurt(items::armoured(&c.slots, HURT, &mut c.kept), || format!("{name} was struck by lightning")) {
            if let Some(line) = c.vitals.dead.clone() {
                self.died(&line);
                self.say(line);
            }
        }
    }
}
