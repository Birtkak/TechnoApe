//! Leaf decay (`leaves.rs`; the developer, 2026-12-09: "leaf decay like mc").
use super::*;

/// Leaves more than `crate::leaves::REACH` steps through leaves from any wood fall within `crate::leaves::WAIT_S` of a change beside
/// them: a branch cut off falls, the crown stays while its trunk stands, and goes once the trunk is cut down.
#[test]
fn leaves_cut_off_from_wood_fall() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = |x: i32, y: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(4 + x, y, z), ..over };
    let (log, leaf) = (BLOCKS.id("oak log"), BLOCKS.id("oak leaves"));
    let trunk: Vec<Block> = (0..4).map(|z| at(0, 0, z)).collect();
    let crown: Vec<Block> = (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))).filter(|&(x, y)| (x, y) != (0, 0)).map(|(x, y)| at(x, y, 3))
        .chain((-1..=1).flat_map(|x| (-1..=1).map(move |y| at(x, y, 4)))).collect();
    let branch: Vec<Block> = (3..=10).map(|x| at(x, 0, 3)).collect();
    trunk.iter().for_each(|b| s.world.set_block(*b, log));
    crown.iter().chain(&branch).for_each(|b| s.world.set_block(*b, leaf));
    let stand = |s: &Server, v: &[Block]| v.iter().filter(|b| s.world.block(**b) == leaf).count();
    wait(&mut s, 1.0);
    assert_eq!((stand(&s, &crown), stand(&s, &branch)), (crown.len(), branch.len()), "nothing changed, nothing falls");
    // the branch cut at its third leaf: the five past it fall, the two before stay
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(branch[2]), material: AIR, put: None });
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 0.5);
    assert_eq!(branch.iter().map(|b| s.world.block(*b) == leaf).collect::<Vec<_>>(), [true, true, false, false, false, false, false, false]);
    assert_eq!(stand(&s, &crown), crown.len(), "the crown stays on its trunk");
    // the trunk cut down: the crown and the rest of the branch fall
    for (k, b) in trunk.iter().enumerate() {
        l.send(ToServer::Edit { seq: 2 + k as u32, shape: Shape::one(*b), material: AIR, put: None });
    }
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 0.5);
    assert_eq!((stand(&s, &crown), stand(&s, &branch)), (0, 0), "all fell");
}
