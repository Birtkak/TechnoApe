//! Players and rigid bodies (ADR 0226; bugs/2026-11-26_14-51-04: a player fell through a body and could neither
//! break it nor build on it).
use super::*;

/// A 3 x 3 x 3 stone build resting on the open ground under `pole` (asleep): its id and that ground.
fn build(s: &mut Server, pole: DVec3) -> (u32, DVec3) {
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![BLOCKS.id("stone"); 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    assert!(s.world.rigid.get(id).is_some_and(|b| b.asleep), "the build rests");
    (id, ground)
}

/// A player dropped over a body lands on its top, 3 m over the ground, and stands there.
#[test]
fn a_player_lands_on_a_body() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let (_, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + up * 8.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Input(Input { fwd: t.as_vec3().to_array(), ..Default::default() }));
    wait(&mut s, 3.0);
    let h = (s.clients[0].phys.pos - ground).dot(up);
    assert!((h - 3.0).abs() < 0.3, "on the body's top: {h} m over the ground");
    assert!(s.clients[0].phys.on_ground, "standing");
}

/// A body's block is broken and one placed on it (`ToServer::Body`), aimed at as the client aims (`Bodies::aim`):
/// not where a player stands, the box growing to hold it, every other block staying where it is; survival pays.
#[test]
fn a_body_is_broken_and_built_on() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let (id, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    let top = ground + up * 3.0;
    l.send(ToServer::Move { pos: top.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    drain(l);
    let (hit_id, _, hit, before) = s.world.rigid.aim(top + up * 1.6, -up, 6.0).expect("the body under the eye");
    assert_eq!(hit_id, id);
    let corner = s.world.rigid.get(id).unwrap().to_world(glam::DVec3::ZERO);
    let body = |msg: u32, at: glam::IVec3, m: u16| ToServer::Body { seq: msg, id, at: at.to_array(), material: m };
    // the cell over its top is where the player stands: refused; the top's block breaks
    let stone = BLOCKS.id("stone");
    // and under its bottom is the ground: refused too (the review: the solver would throw it out)
    let under = hit - (before - hit) * 3;
    l.send(body(1, before, stone));
    l.send(body(7, under, stone));
    l.send(body(2, hit, AIR));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 7, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "{got:?}");
    let b = s.world.rigid.get(id).unwrap();
    assert_eq!((b.cell(hit), b.cells.iter().filter(|&&m| m == stone).count()), (AIR, 26));
    assert!(got.iter().any(|m| matches!(m, ToClient::Rigid { full, .. } if full.iter().any(|f| f.id == id && f.cells == b.cells))), "told whole again");
    // away from it, a block over a top block beside the broken one: the box grows, the rest stays put
    let side = [glam::IVec3::X, glam::IVec3::Y, glam::IVec3::Z].into_iter().find(|a| a.dot(before - hit) == 0).unwrap();
    let before = before + side;
    l.send(ToServer::Move { pos: (ground + t * 5.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(body(3, before, stone));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    let b = s.world.rigid.get(id).unwrap();
    let low = before.min(glam::IVec3::ZERO);
    assert!(b.dims.cmpgt(glam::IVec3::splat(3)).any() && b.cells.iter().filter(|&&m| m == stone).count() == 27);
    assert!((b.to_world(-low.as_dvec3()) - corner).length() < 0.01, "the old corner stays (it woke and settled a hair): {} m", (b.to_world(-low.as_dvec3()) - corner).length());
    // survival: a place it cannot pay is refused, one it can takes the block; bare hands break stone into nothing
    l.send(ToServer::Chat("/playmode survival".into()));
    let up_cell = before + (before - side - hit);
    l.send(body(4, up_cell, stone));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 4, ok: false }));
    l.send(ToServer::Chat("/give stone 1".into()));
    l.send(body(5, up_cell, stone));
    l.send(body(6, before, AIR));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 5, ok: true }) && got.contains(&ToClient::Done { seq: 6, ok: true }), "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, stone), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}
