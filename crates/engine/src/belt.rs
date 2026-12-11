//! The conveyor (ADR 0402): a belt turned by its shaft line carries who stands on it and the loose stacks that lie on it the way its turn
//! points. The server and its clients go by the same `World::turning`, so a player's own steps ride as the server's do.
//! shortcut: on the belt's own face of the planet; a rigid body is carried by what touches the top only.
use crate::blocks::BLOCKS;
use crate::shaft::{pace, Kind, SHAFTS};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};

/// m/s at most, however fast its line turns: what a stack still stops from before a chest, and rounds a corner at.
pub const MOST: f64 = 2.0;
/// How far along the belt a stack stops, 0..1, when a chest, a machine or a rail is at its end: there the server puts it in, or it waits for a cart.
pub const STOP: f64 = 0.7;

/// The grid step belt `m` runs; None for any other block.
pub fn runs(m: u16) -> Option<IVec3> {
    SHAFTS.of(m).filter(|p| p.kind == Kind::Belt)?;
    let t = crate::edit::TURNS[BLOCKS.get(m)?.turn as usize];
    Some(IVec3::new(t[0], t[1], 0))
}

/// Whether block `m` holds items (a chest, a furnace, a machine's window).
pub fn holder(m: u16) -> bool {
    crate::recipes::RECIPES.furnace(m).is_some() || BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("chest"))
}

/// How far point `p` is along the belt at `b`, and how far off its middle, each 0..1 over the cell (the middle 0.5).
pub fn along(world: &World, b: Block, step: IVec3, p: DVec3) -> (f64, f64) {
    let g = world.grid_at(p).2 - b.pos.as_dvec3() - 0.5;
    (0.5 + g.dot(step.as_dvec3()), 0.5 + g.dot(IVec3::new(-step.y, step.x, 0).as_dvec3()))
}

/// The belt that runs in cell `b`: its grid step and its speed now, m/s.
fn moves(world: &World, b: Block) -> Option<(IVec3, f64)> {
    let l = *world.turning.get(&b)?;
    Some((runs(world.block(b))?, pace(l).min(MOST)))
}

/// The world's way along grid step `d` in cell `b`.
fn way(world: &World, b: Block, d: IVec3) -> DVec3 {
    let (body, c) = (&world.bodies[b.body as usize], b.pos.as_dvec3() + 0.5);
    let (x, y) = (d.x as f64 * 0.5, d.y as f64 * 0.5);
    (body.dir(b.face as usize, c.x + x, c.y + y) - body.dir(b.face as usize, c.x - x, c.y - y)).normalize_or_zero()
}

/// The speed of the belt under feet at `p`, `up` there: zero off one.
pub fn under(world: &World, p: DVec3, up: DVec3) -> DVec3 {
    if world.turning.is_empty() {
        return DVec3::ZERO;
    }
    let b = world.block_at(p - up * 0.1);
    moves(world, b).map_or(DVec3::ZERO, |(d, v)| way(world, b, d) * v)
}

/// The speed of the belt's top where a body touches it at `p`, the ground's normal there `n`: along it, and towards its middle, so what lies on it
/// stays on; still at the end where a holder stands at its level.
pub fn touched(world: &World, p: DVec3, n: DVec3) -> DVec3 {
    if world.turning.is_empty() {
        return DVec3::ZERO;
    }
    let b = world.block_at(p - n * 0.2);
    let Some((d, v)) = moves(world, b) else { return DVec3::ZERO };
    let top = way(world, b, d);
    if n.dot(world.bodies[b.body as usize].dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5)) < 0.9 {
        return DVec3::ZERO;
    }
    let (s, off) = along(world, b, d, p);
    let ahead = world.block(Block { pos: b.pos + d, ..b });
    let v = if s > STOP && (holder(ahead) || crate::rail::ends(ahead).is_some() || BLOCKS.get(ahead).is_some_and(|d| d.name == "chute")) { 0.0 } else { v };
    top * v + way(world, b, IVec3::new(-d.y, d.x, 0)) * (0.5 - off) * v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{Stack, ITEMS};
    use crate::rigid::Loose;
    use crate::shaft::{LEVEL1, LEVELS};

    /// Four belts in a row a few blocks over the ground, running each way in turn: a stack let go on the first is carried along their middle about a
    /// metre a second while they turn and lies still when they do not, and a player who stands on them rides at the same speed.
    #[test]
    fn a_belt_carries_a_stack_and_a_player() {
        for t in 0..4 {
            let mut w = World::new(512, 32, 5);
            let g = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
            let m = BLOCKS.placeable().find(|d| d.turn == t && runs(d.id).is_some()).unwrap().id;
            let step = runs(m).unwrap();
            let at = |k: i32| Block { pos: g.pos + IVec3::Z * 12 + step * k, ..g };
            for k in 0..4 {
                w.set_block(at(k), m);
            }
            let up = crate::phys::up(&w, w.block_centre(at(0)));
            let side = way(&w, at(0), IVec3::new(-step.y, step.x, 0));
            let l = Loose { stack: Stack::new(ITEMS.named("copper ingot").unwrap(), 8), size: DVec3::new(0.3, 0.15, 0.15), kg: 8.0, wait: (0, 0), mark: 0 };
            let start = w.block_centre(at(0)) + up * 0.62 + side * 0.2;
            let turn = crate::rigid::cell_turn(&w, at(0)).0;
            let mut rigid = std::mem::take(&mut w.rigid);
            let id = rigid.spawn_loose(l, start, turn, DVec3::ZERO, DVec3::ZERO);
            let run = |w: &World, r: &mut crate::rigid::Bodies, s: f64| (0..(s * crate::net::TICK_HZ) as usize).for_each(|_| r.tick(w));
            run(&w, &mut rigid, 1.0);
            assert!(rigid.get(id).unwrap().pos.distance(start) < 0.1, "turn {t}: still belts hold it");
            (0..4).for_each(|k| drop(w.turning.insert(at(k), LEVEL1)));
            rigid.wake_near(&w, at(0));
            run(&w, &mut rigid, 2.5);
            let p = rigid.get(id).unwrap().pos;
            let (s, off) = along(&w, at(0), step, p);
            assert!((2.2..3.4).contains(&s) && (off - 0.5).abs() < 0.12, "turn {t}: {s} along, {off} across");
            // the player, on the second belt
            let mut me = crate::phys::Player::at(w.block_centre(at(0)) + up * 0.51, side);
            let from = along(&w, at(0), step, me.pos).0;
            let rest = crate::phys::Input { fwd: me.fwd.as_vec3().to_array(), ..Default::default() };
            (0..(1.0 / crate::phys::DT) as usize).for_each(|_| drop(crate::phys::step(&w, &mut me, &rest, crate::phys::DT)));
            let rode = along(&w, at(0), step, me.pos).0 - from;
            assert!((0.8..1.3).contains(&rode), "turn {t}: rode {rode}");
        }
        let w = World::new(512, 32, 5);
        assert_eq!(under(&w, w.bodies[0].spawn_point(), DVec3::Z), DVec3::ZERO);
        assert!(pace(LEVELS) > MOST);
    }
}
