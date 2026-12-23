//! [draft] Server: the geyser turbine, which stands in a geyser's mouth (`engine::geysers`) and turns by its gas. Its casing keeps enough
//! of it to turn through the geyser's rests, so its power is steady.
use super::*;

pub(super) fn is_turbine(m: u16) -> bool {
    m == BLOCKS.id("geyser turbine")
}

impl Server {
    /// What the machine `m` at `b` gets of the jet it stands on among the others of its kind there.
    pub(super) fn catch_share(&self, b: Block, m: u16) -> f32 {
        let body = &self.world.bodies[b.body as usize];
        let on = |c: Block| {
            let r = self.world.block_centre(c) - body.centre;
            body.jets.iter().position(|j| j.under(r))
        };
        let Some(jet) = on(b) else { return 1.0 };
        let near = |c: &Block| c.body == b.body && c.face == b.face && (c.pos - b.pos).abs().max_element() < 16;
        let n = self.furnaces.keys().map(|k| unkey(*k)).filter(near).filter(|c| self.world.block(*c) == m && on(*c) == Some(jet)).count();
        1.0 / n.max(1) as f32
    }

    /// The share of its full power the geyser turbine at `b` gets: its part of the geyser it stands on, none off one.
    pub(super) fn geyser_share(&self, b: Block) -> f64 {
        let body = &self.world.bodies[b.body as usize];
        let on = |c: Block| {
            let r = self.world.block_centre(c) - body.centre;
            body.jets.iter().position(|j| j.under(r))
        };
        let Some(jet) = on(b) else { return 0.0 };
        // (a mouth's cells are all within a few of one another; a mouth on a face's edge would count each face's turbines alone)
        let near = |c: &Block| c.body == b.body && c.face == b.face && (c.pos - b.pos).abs().max_element() < 16;
        let n = self.elec.machines.iter().filter(|x| is_turbine(*x.1)).map(|x| unkey(*x.0)).filter(near).filter(|c| on(*c) == Some(jet)).count();
        1.0 / n.max(1) as f64
    }
}
