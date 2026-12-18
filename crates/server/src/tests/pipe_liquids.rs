//! Any liquid in the pipes ([draft], the developer 2026-12-18: "any liquid can go through pipes"): a line holds one liquid at a
//! time, a bucket pours it in and scoops it out, a machine takes its liquid input from a pipe, a copper pipe refuses what is too
//! hot for it, and a save keeps which liquid a line holds.
use super::*;
use engine::furnace::{Furnace, IN};
use engine::items::bucket_payload;
use engine::liquid::U;

fn oil() -> u8 {
    engine::fluids::FLUIDS.now().kind("oil").unwrap()
}

/// The cell `dj` along j from `air`, four blocks up: a level line in the air over land.
fn at(air: Block, dj: i32) -> Block {
    Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air }
}

/// Cells of the pipes set and noted, the network built.
fn laid(s: &mut Server, cells: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = cells.iter().map(|(b, m)| (*b, BLOCKS.id(m))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_pipes(&edits);
    s.pipe_net();
}

/// Three copper pipes at `at(1..=3)` and a pressure tank at `at(4)`.
fn line(s: &mut Server, air: Block) {
    laid(s, &[(at(air, 1), "copper pipe"), (at(air, 2), "copper pipe"), (at(air, 3), "copper pipe"), (at(air, 4), "pressure tank")]);
}

/// Client 0 a survival player standing at `stand` holding `st`; the slot in hand.
fn holding(s: &mut Server, stand: Block, st: Stack) -> usize {
    let c = &mut s.clients[0];
    c.creative = false;
    c.phys.pos = s.world.block_centre(stand);
    c.player.pos = c.phys.pos.to_array();
    let k = c.hand as usize;
    c.slots[k] = Some(st);
    k
}

/// The copper bucket holding `units` of liquid `kind` at `heat` C.
fn bucket_of(kind: u8, units: i64, heat: f32) -> Stack {
    Stack { payload: bucket_payload(kind, units, heat), ..Stack::new(ITEMS.named("bucket").unwrap(), 1) }
}

/// What the line `at(1..=4)` holds, units.
fn in_line(s: &Server, air: Block) -> i64 {
    (1..=4).map(|j| s.pipes.net.units(at(air, j)).unwrap_or(0)).sum()
}

/// A bucket of oil poured beside a pipe fills the line and its tank, the oil runs along it, and not a unit is made or lost.
#[test]
fn a_bucket_of_oil_fills_a_line_and_its_tank() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    line(&mut s, air);
    let k = holding(&mut s, at(air, -1), bucket_of(oil(), U, 20.0));
    assert!(s.bucket(0, at(air, 0), false), "poured into the pipe beside it");
    assert_eq!(s.clients[0].slots[k].map(|t| (t.item, t.payload)), Some((ITEMS.named("bucket").unwrap(), 0)), "the bucket is empty");
    assert_eq!(s.pipes.net.kind(at(air, 4)), Some(oil()), "the whole line holds oil");
    let ledger = s.water_ledger();
    wait(&mut s, 5.0);
    assert!(s.pipes.net.units(at(air, 4)).unwrap() > U / 2, "the tank holds it: {}", s.pipes.net.units(at(air, 4)).unwrap());
    assert_eq!(in_line(&s, air), U, "no unit made or lost");
    assert_eq!(s.water_ledger(), ledger, "oil is no water");
    // a pipe dug pours out its oil, not water
    let removed = s.removed;
    s.world.set_block(at(air, 1), AIR);
    s.note_pipes(&[(at(air, 1), AIR)]);
    assert_eq!((s.water_ledger(), s.removed), (ledger, removed));
}

/// While a line holds oil a bucket of water is refused (never two liquids in one); a bucket scoops the oil out, and the drained line
/// takes water.
#[test]
fn a_line_of_oil_refuses_water_until_it_is_drained() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    line(&mut s, air);
    let k = holding(&mut s, at(air, -1), bucket_of(oil(), U / 2, 20.0));
    assert!(s.bucket(0, at(air, 0), false));
    drain(&l[0]);
    let water = Stack { payload: U as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) };
    s.clients[0].slots[k] = Some(water);
    assert!(!s.bucket(0, at(air, 0), false), "water is refused");
    assert_eq!((s.clients[0].slots[k], in_line(&s, air)), (Some(water), U / 2), "nothing moved");
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("holds oil"))), "told why");
    // scooped out
    s.clients[0].slots[k] = Some(Stack::new(ITEMS.named("bucket").unwrap(), 1));
    assert!(s.bucket(0, at(air, 0), true), "scooped");
    let got = s.clients[0].slots[k].and_then(|t| ITEMS.held_fluid(t)).map(|h| (h.0, h.1));
    assert_eq!(got, Some((oil(), U / 2)), "the bucket holds the oil");
    assert_eq!((in_line(&s, air), s.pipes.net.kind(at(air, 2))), (0, None), "the line is empty and free");
    s.clients[0].slots[k] = Some(water);
    assert!(s.bucket(0, at(air, 0), false), "it takes water now");
    assert_eq!(s.pipes.net.kind(at(air, 2)), Some(engine::fluids::WATER));
}

/// Molten tin (300 C) is too hot for a copper pipe: refused, told why; a steel pressure tank takes it.
#[test]
fn a_copper_pipe_refuses_a_hot_liquid() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let tin = engine::fluids::FLUIDS.now().kind("molten tin").unwrap();
    laid(&mut s, &[(at(air, 1), "copper pipe")]);
    let k = holding(&mut s, at(air, -1), bucket_of(tin, U, 300.0));
    assert!(!s.bucket(0, at(air, 0), false), "refused");
    assert_eq!(s.pipes.net.units(at(air, 1)), Some(0));
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("too hot"))), "told why");
    // a tank alone, further on
    laid(&mut s, &[(at(air, 8), "pressure tank")]);
    s.clients[0].phys.pos = s.world.block_centre(at(air, 6));
    s.clients[0].player.pos = s.clients[0].phys.pos.to_array();
    assert!(s.bucket(0, at(air, 7), false), "a steel tank takes it");
    assert_eq!((s.pipes.net.kind(at(air, 8)), s.pipes.net.temp(at(air, 8))), (Some(tin), Some(300)));
    assert!(s.clients[0].slots[k].is_some_and(|t| ITEMS.held_fluid(t).is_none()));
    // and no copper pipe is laid onto it
    assert!(s.pipe_joins_badly(at(air, 9), BLOCKS.id("copper pipe")));
}

/// A cell that would join a line of oil to a line of water is not laid; one joining two lines of water is.
#[test]
fn no_pipe_joins_two_liquids() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    laid(&mut s, &[(at(air, 1), "copper pipe"), (at(air, 3), "copper pipe"), (at(air, 5), "copper pipe")]);
    s.pipes.net.put(at(air, 1), 10, oil(), 20, i64::MAX / 4);
    s.pipes.net.add(at(air, 3), 10);
    s.pipes.net.add(at(air, 5), 10);
    let pipe = BLOCKS.id("copper pipe");
    assert!(s.pipe_joins_badly(at(air, 2), pipe), "oil and water");
    assert!(!s.pipe_joins_badly(at(air, 4), pipe), "water and water");
}

/// A machine with an empty bucket in its input slot beside a water line fills it from the line, a full bucket at once, when a
/// work of it takes the water bucket; the line goes down by as much and the water ledger holds.
#[test]
fn a_machine_takes_its_liquid_input_from_a_pipe() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    let full = ITEMS.named("water bucket").unwrap();
    let def = engine::recipes::RECIPES.furnaces.iter().find(|d| !d.driven && !d.powered && Furnace::default().takes(d, &engine::recipes::RECIPES, Stack { payload: U as u64, ..Stack::new(full, 1) }) && engine::shaft::SHAFTS.of(d.block).is_none()).expect("a furnace whose work takes a water bucket");
    laid(&mut s, &[(at(air, 1), "pressure tank"), (at(air, 2), "copper pipe")]);
    assert!(s.pipes.net.add(at(air, 1), engine::pipes::TANK));
    let machine = at(air, 3);
    s.world.set_block(machine, def.block);
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("bucket").unwrap(), 1));
    s.furnaces.insert(key(machine), f);
    let ledger = s.water_ledger();
    wait(&mut s, 2.0);
    assert_eq!(s.furnaces[&key(machine)].slots[IN].map(|t| (t.item, t.payload)), Some((full, U as u64)), "a full water bucket in its slot");
    assert_eq!(in_line(&s, air), engine::pipes::TANK - U, "the line went down by a bucket");
    assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
}

/// A save keeps which liquid a line holds; one written without it (an older save) loads its pipes' liquid as water.
#[test]
fn a_save_keeps_the_liquid_in_a_line() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    line(&mut s, air);
    s.pipes.net.put(at(air, 1), U, oil(), 20, i64::MAX / 4);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.pipes.net.kind(at(air, 4)), in_line(&back, air)), (Some(oil()), U));
    assert_eq!(back.water_ledger(), s.water_ledger());
    let mut old = s.snapshot();
    old.pipe_kinds.clear();
    let back = Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.pipes.net.kind(at(air, 4)), in_line(&back, air)), (Some(engine::fluids::WATER), U), "an old save's pipes hold water");
}

/// A drag that lays a row over the gap between a line of oil and a line of water is not laid, though no cell of it alone touches
/// both (the review).
#[test]
fn a_drag_does_not_join_two_liquids() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    laid(&mut s, &[(at(air, 1), "copper pipe"), (at(air, 5), "copper pipe")]);
    s.pipes.net.put(at(air, 1), 10, oil(), 20, i64::MAX / 4);
    s.pipes.net.add(at(air, 5), 10);
    let pipe = BLOCKS.id("copper pipe");
    assert!(s.pipes_join_badly(&[(at(air, 2), pipe), (at(air, 3), pipe), (at(air, 4), pipe)]), "oil and water by a row");
    assert!(!s.pipes_join_badly(&[(at(air, 2), pipe), (at(air, 3), pipe)]), "only the oil");
}

/// Two lines of two liquids joined past the placement's check (two players' cells in one tick, a boiler's port formed between them):
/// the joined line holds one liquid, the other's units pour out where they stood, and the water ledger holds (the review).
#[test]
fn two_liquids_joined_anyway_pour_one_out() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    laid(&mut s, &[(at(air, 1), "copper pipe"), (at(air, 3), "copper pipe")]);
    s.pipes.net.put(at(air, 1), 10, oil(), 20, i64::MAX / 4);
    s.pipes.net.add(at(air, 3), 10);
    let ledger = s.water_ledger();
    laid(&mut s, &[(at(air, 2), "copper pipe")]);
    assert!(s.pipes.net.kind(at(air, 2)).is_some());
    assert_eq!((1..=3).filter_map(|j| s.pipes.net.units(at(air, j))).sum::<i64>(), 10, "one line's units stay in it");
    assert_eq!(s.water_ledger(), ledger, "no water made or lost");
}
