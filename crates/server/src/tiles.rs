//! Server: the level-0 height tiles round each player kept built, off the tick (2026-11-28). The physics asks a
//! column's height, ground, plants and caves several times a step; from a built tile each is a look-up, else it is
//! worked out from the bake again (`blocked` 3.2 us against 0.8, a walking step 13.3 against 4.4 on the 4 km
//! planet, `phys::tests::baked_step_cost`). A client's mesh jobs build the tiles round its player; nothing did on
//! the server, so 50 players' steps were 6 to 9 ms of every tick. A tile holds what the bake gives to the bit, so
//! the tick's results do not depend on whether it was built yet.
use super::*;
use engine::world::CS;

/// Columns from a player within which a tile is wanted: the tile ahead is built before the box reaches it (a
/// tile takes some 3 ms on a worker; a walker crosses 8 columns in two seconds).
const AHEAD: i32 = 8;
/// Ticks after which a tile asked for and still not there is asked again (it was built and dropped since).
const ASK_AGAIN: u64 = 100;

impl Server {
    /// Asks a worker for each tile within AHEAD columns of a player that is not built and not asked for lately.
    /// shortcut: the player's own face only; a box over a face's edge reads the far face's columns the slow way.
    pub(crate) fn warm_tiles(&mut self) {
        let tick = self.tick;
        self.tiles_asked.retain(|_, t| tick - *t < ASK_AGAIN);
        for c in &self.clients {
            let (bi, face, g) = self.world.grid_at(c.phys.pos);
            let body = &self.world.bodies[bi];
            if body.gas {
                continue;
            }
            let (i, j) = (g.x.floor() as i32, g.y.floor() as i32);
            let span = |a: i32| ((a - AHEAD).max(0).div_euclid(CS))..=((a + AHEAD).min(body.n - 1).div_euclid(CS));
            for x in span(i) {
                for y in span(j) {
                    let key = (bi as u16, face as u8, x, y);
                    if self.tiles_asked.contains_key(&key) || body.tile_if_built(face as u8, 0, x, y).is_some() {
                        continue;
                    }
                    self.tiles_asked.insert(key, tick);
                    let body = body.clone();
                    rayon::spawn(move || {
                        engine::zone!("tile job");
                        body.tile(face as u8, 0, x, y);
                    });
                }
            }
        }
    }
}
