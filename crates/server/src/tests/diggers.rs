//! [draft] The quarry and the tunnel borer (`server::diggers`).
use super::power::machines_at;
use super::*;

const WHEELS: [(i32, i32, i32, &str); 4] = [(0, 1, 0, "electric flywheel"), (0, 2, 0, "electric flywheel"), (0, 3, 0, "electric flywheel"), (0, 4, 0, "electric flywheel")];

/// Wheels too full to run out while the test looks.
fn charge(s: &mut Server, b: &[Block]) {
    let w: Vec<(Block, f64)> = b.iter().filter(|b| s.world.block(**b) == BLOCKS.id("electric flywheel")).map(|b| (*b, 9.0e7)).collect();
    s.restore_charges(&w);
}

/// A quarry (its turn 2: ahead is -x) digs the layer before it by the layer, into the chest behind, round a chest someone put there and rock past its grade.
#[test]
fn a_quarry_digs_its_square_a_layer_at_a_time() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "quarry 2"), (1, 0, 0, "chest")];
    put.extend(WHEELS);
    for y in [-4, 0, 4] {
        put.extend([(-1, y, 0, "stone"), (-9, y, 0, "stone"), (-5, y, -1, "stone"), (-10, y, 0, "stone")]);
    }
    put.extend([(-3, 0, 0, "chest"), (-3, 1, 0, "bridgmanite"), (-1, 5, 0, "stone")]);
    let b = machines_at(&mut s, &l[0], &put);
    charge(&mut s, &b);
    wait(&mut s, 12.0);
    let at = |x: i32, y: i32, z: i32| s.world.block(b[put.iter().position(|p| (p.0, p.1, p.2) == (x, y, z)).unwrap()]);
    for y in [-4, 0, 4] {
        assert!(at(-1, y, 0) == AIR && at(-9, y, 0) == AIR && at(-5, y, -1) == AIR, "dug at {y}");
        assert_eq!(at(-10, y, 0), BLOCKS.id("stone"), "past its square");
    }
    assert!(at(-1, 5, 0) == BLOCKS.id("stone") && at(-3, 0, 0) == BLOCKS.id("chest") && at(-3, 1, 0) == BLOCKS.id("bridgmanite"));
    let rubble = ITEMS.named("stone rubble").unwrap();
    let got = |s: &Server| s.chests.get(&key(b[1])).map_or(0, |c| c.iter().flatten().filter(|t| t.item == rubble).map(|t| t.n).sum::<u16>());
    assert!(got(&s) >= 9, "into the chest behind: {}", got(&s));
}

/// A quarry its own heat slows says that it runs hot, not that it needs more power: a power plant more would not help it.
#[test]
fn a_hot_quarry_says_it_is_hot() {
    use crate::factory::Does::{Waits, Works};
    use engine::factory::Why;
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "quarry 2"), (1, 0, 0, "chest")];
    put.extend(WHEELS);
    put.extend((-4..=4).flat_map(|y| (-9..=-1).map(move |x| (x, y, 0, "stone"))));
    let b = machines_at(&mut s, &l[0], &put);
    charge(&mut s, &b);
    wait(&mut s, 3.0);
    assert_eq!(s.does(b[0]), Some(Works));
    // (three parts of the way to where it stops)
    s.cool.heat.insert(key(b[0]), (engine::cooling::HOT + engine::cooling::CUT * 3.0) / 4.0);
    wait(&mut s, 2.0);
    assert_eq!(s.does(b[0]), Some(Waits(Why::Hot, 0)));
}

/// The borer takes its three by three; with its chest full it stops and draws nothing.
#[test]
fn a_tunnel_borer_cuts_three_by_three_and_waits_for_room() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "tunnel borer 2"), (1, 0, 0, "chest")];
    put.extend(WHEELS.map(|w| (w.0 + 1, w.1, w.2, w.3)));
    // (a wire to it)
    put.push((0, 1, 0, "bus bar"));
    let rock: Vec<_> = (-1..=1).flat_map(|y| (-1..=1).map(move |z| (-2, y, z, "granite"))).collect();
    put.extend(rock.clone());
    put.push((-2, 2, 0, "stone"));
    let b = machines_at(&mut s, &l[0], &put);
    charge(&mut s, &b);
    let cell = |p: &(i32, i32, i32, &str)| b[put.iter().position(|q| q == p).unwrap()];
    let dirt = ITEMS.named("dirt").unwrap();
    s.chests.insert(key(b[1]), vec![Some(Stack::new(dirt, ITEMS.stack(dirt))); engine::items::CHEST_SLOTS]);
    wait(&mut s, 5.0);
    assert!(rock.iter().all(|p| s.world.block(cell(p)) != AIR), "full: no dig");
    s.chests.insert(key(b[1]), vec![None; engine::items::CHEST_SLOTS]);
    wait(&mut s, 15.0);
    assert!(rock.iter().all(|p| s.world.block(cell(p)) == AIR), "all nine dug");
    assert_eq!(s.world.block(cell(&(-2, 2, 0, "stone"))), BLOCKS.id("stone"), "beside its tunnel");
}

/// Coal gives two lumps a block: with room for one alone in the chest behind it a quarry waits, and nothing piles up beside it.
#[test]
fn a_quarry_waits_for_room_for_all_a_block_gives() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "quarry 2"), (1, 0, 0, "chest"), (-1, 0, 0, "coal"), (-2, 0, 0, "coal")];
    put.extend(WHEELS);
    let b = machines_at(&mut s, &l[0], &put);
    charge(&mut s, &b);
    let lump = ITEMS.named("coal lump").unwrap();
    let mut full = vec![Some(Stack::new(lump, ITEMS.stack(lump))); engine::items::CHEST_SLOTS];
    full[3].as_mut().unwrap().n -= 1;
    s.chests.insert(key(b[1]), full.clone());
    wait(&mut s, 5.0);
    assert!(s.world.block(b[2]) == BLOCKS.id("coal") && s.world.rigid.list.is_empty(), "{} loose", s.world.rigid.list.len());
    full[5].as_mut().unwrap().n -= 1;
    s.chests.insert(key(b[1]), full);
    wait(&mut s, 5.0);
    assert!(s.world.block(b[2]) == AIR && s.world.rigid.list.is_empty(), "one lump in each of two stacks");
}

/// The same of a boiler's fuel slot and of a silo: one lump's room is not enough for two.
#[test]
fn a_furnace_and_a_silo_need_room_for_all_a_block_gives() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "portable boiler"), (3, 0, 0, "silo")]);
    let lump = ITEMS.named("coal lump").unwrap();
    for n in [1, 2] {
        let mut slots = s.furnace_slots(b[0]);
        slots[engine::furnace::FUEL] = Some(Stack::new(lump, ITEMS.stack(lump) - n));
        s.furnaces.entry(key(b[0])).or_default().slots = slots;
        let mut silo = vec![None; engine::items::CHEST_SLOTS];
        silo[0] = Some(Stack::new(lump, crate::goods::SILO - n));
        s.chests.insert(key(b[1]), silo);
        assert_eq!([b[0], b[1]].map(|b| s.room_for(b, (lump, 2))), [n == 2; 2]);
    }
}
