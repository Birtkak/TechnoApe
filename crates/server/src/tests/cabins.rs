//! Whether a ship's cabin holds air (`engine::leak`): the ready-made ones do however they are stood up, and the checklist names what lets it out.
use super::*;
use engine::leak::{self, Why};
use engine::liftoff::{Check, Go, Told};
use glam::IVec3;

type L = Link<ToServer, ToClient>;

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ).round() as usize {
        s.tick();
    }
}

/// A creative player on dry land, looking along `way` of the grid there.
fn looking(way: IVec3) -> (Server, L) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].creative = true;
    let at = s.world.block_centre(air);
    s.clients[0].phys.pos = at;
    s.clients[0].phys.fwd = (s.world.block_centre(Block { pos: air.pos + way, ..air }) - at).normalize();
    (s, l)
}

fn helm_of(s: &Server) -> Block {
    s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).expect("a cockpit").0
}

/// The player sat down at the cockpit `helm`, and what its checklist says of the cabin once its air was looked at.
fn cabin(s: &mut Server, l: &L, helm: Block) -> Check {
    s.clients[0].phys.pos = s.world.block_centre(helm);
    drain(l);
    l.send(ToServer::Use(helm));
    run(s, 3.0);
    let lists = drain(l).into_iter().filter_map(|m| if let ToClient::LiftOff(Told::List(v)) = m { Some(v) } else { None });
    let list = lists.last().expect("a checklist");
    assert_eq!(s.ships.len(), 1, "{list:?}");
    list.into_iter().find(|c| c.name == "Life support").expect("its line")
}

fn leak_of(s: &Server) -> Option<leak::Leak> {
    leak::find(s.world.rigid.get(s.ships[0].body).unwrap())
}

/// `/structure` stood a ship over whoever asked for it, without the block of pad they stood on; the hull over that gap stayed behind at lift-off
/// (Birre, 2026-12-26, a fusion ship on Venus). Whichever way they look, the ship is whole and holds its air.
#[test]
fn a_ready_made_ship_holds_air_whichever_way_its_player_looks() {
    for kind in ["ship", "trip-ship", "large-ship", "fusion-ship"] {
        for way in [IVec3::X, IVec3::Y, IVec3::NEG_X, IVec3::NEG_Y] {
            let (mut s, l) = looking(way);
            l.send(ToServer::Chat(format!("/structure {kind}")));
            run(&mut s, 0.3);
            let helm = helm_of(&s);
            let says = cabin(&mut s, &l, helm);
            assert_eq!(says.go, Go::Go, "{kind} looking {way}: {}", says.say);
            let left = s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name.contains("ship"))).count();
            assert_eq!(left, 0, "{kind} looking {way}: blocks of it stayed behind");
        }
    }
}

/// One block of the pad gone from under a ship takes nothing of the ship away; a post that comes up through such a gap is still the base's.
#[test]
fn a_gap_of_one_block_in_the_pad_leaves_none_of_the_ship_behind() {
    let (mut s, l) = looking(IVec3::X);
    l.send(ToServer::Chat("/structure ship".into()));
    run(&mut s, 0.3);
    let helm = helm_of(&s);
    // (under the wall beside the seat, and under a landing leg's side: open to the sky down there)
    let pad = |o: IVec3| (1..20).map(|z| Block { pos: helm.pos + o - IVec3::Z * z, ..helm }).find(|b| s.world.block(*b) == *engine::ship::PAD_ID).unwrap();
    let (wall, post, seat) = (pad(IVec3::new(0, 3, 0)), pad(IVec3::new(-3, 3, 0)), pad(IVec3::ZERO));
    s.world.set_block(wall, AIR);
    let whole = s.hull(helm).unwrap().len();
    s.world.set_block(wall, *engine::ship::PAD_ID);
    assert_eq!(whole, s.hull(helm).unwrap().len(), "the wall over the gap goes along");
    let over = s.pad_from(wall);
    s.world.set_block(post, BLOCKS.id("planks"));
    assert_eq!(s.pad_from(wall).len(), over.len() - 1, "what stands in the gap is the base's");
    s.world.set_block(post, BLOCKS.id("granite"));
    assert_eq!(s.pad_from(wall).len(), over.len(), "ground in the gap of a pad laid flush");
    s.world.set_block(Block { pos: post.pos + IVec3::Z, ..post }, BLOCKS.id("planks"));
    assert_eq!(s.pad_from(wall).len(), over.len() - 1, "a post on that ground");
    s.world.set_block(Block { pos: post.pos + IVec3::Z, ..post }, AIR);
    s.world.set_block(post, *engine::ship::PAD_ID);
    s.world.set_block(seat, AIR);
    assert_eq!(whole, s.hull(helm).unwrap().len(), "the gap under the cockpit");
    s.world.set_block(seat, *engine::ship::PAD_ID);
    s.world.set_block(wall, AIR);
    assert_eq!(cabin(&mut s, &l, helm).go, Go::Go);
}

/// The hatch left open, and a block of the wall gone: the checklist says which, and the drawing's marks are there.
#[test]
fn the_checklist_names_what_lets_the_air_out() {
    let hatch = |s: &Server| s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name.starts_with("airlock hatch"))).copied().collect::<Vec<_>>();
    let (mut s, l) = looking(IVec3::X);
    l.send(ToServer::Chat("/structure ship".into()));
    run(&mut s, 0.3);
    for (b, m) in hatch(&s) {
        s.world.set_block(b, BLOCKS.get(m).unwrap().opens.unwrap());
    }
    let helm = helm_of(&s);
    let says = cabin(&mut s, &l, helm);
    assert!(says.go == Go::Care && says.say.contains("airlock hatch") && says.say.contains("is open"), "{says:?}");
    let k = leak_of(&s).unwrap();
    assert!(matches!(k.why, Why::Open { n: 1, .. }) && k.spots.len() == 2, "{k:?}");

    let (mut s, l) = looking(IVec3::X);
    l.send(ToServer::Chat("/structure ship".into()));
    run(&mut s, 0.3);
    let helm = helm_of(&s);
    s.world.set_block(Block { pos: helm.pos + IVec3::new(0, 3, 0), ..helm }, AIR);
    let says = cabin(&mut s, &l, helm);
    assert!(says.go == Go::Care && says.say.contains("hole"), "{says:?}");
    let k = leak_of(&s).unwrap();
    let seat = s.ships[0].helm;
    assert!(k.why == Why::Hole && k.spots.len() == 1 && (k.spots[0] - seat).abs() == IVec3::new(0, 3, 0), "{k:?} from {seat}");
}
