//! [draft] The bucket elevator, the silo and the automatic switch (`server::goods`).
use super::power::machines_at;
use super::*;
use engine::items::CHEST_SLOTS;

fn stack(n: &str, k: u16) -> Option<Stack> {
    Some(Stack::new(ITEMS.named(n).unwrap(), k))
}

fn chest(v: &[Option<Stack>]) -> Vec<Slot> {
    v.iter().copied().chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()
}

fn count(s: &Server, b: Block) -> u32 {
    s.chests.get(&key(b)).map_or(0, |v| v.iter().flatten().map(|t| t.n as u32).sum())
}

/// Two kinds in a chest under a shaft of elevators, a silo over it: the silo takes its one kind, at some ten a second, and the other stays; the shaft then
/// draws nothing.
#[test]
fn an_elevator_lifts_into_a_silo_what_the_silo_takes() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "chest"), (0, 0, 1, "bucket elevator"), (0, 0, 2, "bucket elevator"), (0, 0, 3, "bucket elevator"), (0, 0, 4, "silo"), (1, 0, 1, "electric flywheel")];
    let b = machines_at(&mut s, &l[0], &put);
    s.chests.insert(key(b[0]), chest(&[stack("copper plate", 60), stack("iron plate", 5)]));
    // (its power counts it from its next step on)
    wait(&mut s, 2.0);
    let was = count(&s, b[4]);
    wait(&mut s, 2.0);
    let up = count(&s, b[4]) - was;
    assert!((18..=22).contains(&up), "ten a second: {up}");
    wait(&mut s, 5.0);
    assert_eq!((count(&s, b[4]), count(&s, b[0])), (60, 5));
    let used = s.power_ledger().used;
    wait(&mut s, 3.0);
    assert_eq!(s.power_ledger().used, used, "nothing to lift, nothing drawn");
    // dug, the silo lays what it held by the stack
    s.chests.insert(key(b[4]), chest(&[stack("copper plate", 200)]));
    s.world.set_block(b[4], AIR);
    s.tick();
    let lie: Vec<u16> = s.world.rigid.list.iter().filter_map(|r| r.loose.as_ref()).map(|l| l.stack.n).collect();
    let full = ITEMS.stack(ITEMS.named("copper plate").unwrap());
    assert!(lie.iter().map(|n| *n as u32).sum::<u32>() == 200 && lie.iter().all(|n| *n <= full), "{lie:?}");
}

/// An automatic switch (turn 2: its back to -x) between a wheel and a lamp, on a chest: open once the chest is full, closed again at half.
#[test]
fn an_automatic_switch_opens_on_a_full_chest_and_closes_at_half() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "chest"), (1, 0, 0, "automatic switch 2"), (1, 1, 0, "electric flywheel"), (1, -1, 0, "electric lamp")];
    let b = machines_at(&mut s, &l[0], &put);
    s.note_chutes(&[(b[1], s.world.block(b[1]))]);
    let lit = |s: &Server| s.world.block(b[3]) == BLOCKS.id("electric lamp lit");
    wait(&mut s, 2.0);
    assert!(lit(&s));
    s.chests.insert(key(b[0]), vec![stack("dirt", 1); CHEST_SLOTS]);
    wait(&mut s, 3.0);
    assert!(!lit(&s) && s.world.block(b[1]) == BLOCKS.id("automatic switch off 2"), "full: open, its turn kept");
    s.chests.get_mut(&key(b[0])).unwrap()[..4].fill(None);
    wait(&mut s, 3.0);
    assert!(!lit(&s), "not yet half");
    s.chests.get_mut(&key(b[0])).unwrap()[..9].fill(None);
    wait(&mut s, 3.0);
    assert!(lit(&s), "half: closed");
    // set to two stacks of dirt, it counts that alone
    s.chests.insert(key(b[1]), chest(&[stack("dirt", 2)]));
    let full = ITEMS.stack(ITEMS.named("dirt").unwrap());
    s.chests.insert(key(b[0]), chest(&[stack("dirt", full), stack("copper plate", 64)]));
    wait(&mut s, 3.0);
    assert!(lit(&s), "one stack of the two");
    s.chests.insert(key(b[0]), chest(&[stack("dirt", full), stack("dirt", full)]));
    wait(&mut s, 3.0);
    assert!(!lit(&s), "both there");
}

/// On a battery it joins the backup when that runs low and parts from it when it is nearly full.
#[test]
fn an_automatic_switch_on_a_battery_calls_the_backup() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "lead-acid battery"), (1, 0, 0, "automatic switch 2"), (2, 0, 0, "electric flywheel")];
    let b = machines_at(&mut s, &l[0], &put);
    s.note_chutes(&[(b[1], s.world.block(b[1]))]);
    s.restore_charges(&[(b[0], 1.0e12)]);
    wait(&mut s, 2.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("automatic switch off 2"), "full: open");
    s.restore_charges(&[(b[0], 1.0)]);
    wait(&mut s, 2.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("automatic switch 2"), "empty: closed");
}

/// Two station rails pointing at each other, an electric rail beside each: an ore cart is filled at one, waits while things go in, runs to the other, is
/// emptied there and comes back, by itself; with the power off it stays where it stands.
#[test]
fn an_ore_cart_runs_between_two_stations_by_itself() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "station rail"), (1, 0, 0, "electric rail"), (7, 0, 0, "electric rail 2"), (8, 0, 0, "station rail 2")];
    put.extend([(0, 0, 2, "chest"), (0, 0, 1, "chute"), (8, 0, -1, "chute"), (8, 0, -2, "chest"), (0, 1, 0, "electric flywheel"), (8, 1, 0, "electric flywheel")]);
    let b = machines_at(&mut s, &l[0], &put);
    for x in 2..7 {
        let c = Block { pos: b[0].pos + glam::IVec3::new(x, 0, 0), ..b[0] };
        s.world.set_block(c, BLOCKS.id("rail"));
        s.rails(&mut vec![(c, BLOCKS.id("rail"))]);
    }
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_chutes(&edits);
    s.chests.insert(key(b[4]), chest(&[stack("copper plate", 20)]));
    s.carts.push(engine::rail::Cart { id: 1, ore: true, at: b[0], s: 0.5, v: 0.0, rider: None });
    let (mut there, mut back) = (None, None);
    for k in 0..(120.0 * TICK_HZ) as u32 {
        s.tick();
        let at = s.carts[0].at;
        if there.is_none() && at == b[3] && s.carts[0].v == 0.0 {
            assert_eq!(count(&s, b[4]), 0, "it waited while things came");
            there = Some(k);
        } else if there.is_some() && at == b[0] && s.carts[0].v == 0.0 {
            back = Some(k);
            break;
        }
    }
    assert!(there.is_some() && back.is_some(), "{there:?} {back:?} {:?}", s.carts);
    assert_eq!(count(&s, b[7]), 20, "all of it brought");
    // its power gone, it stays
    s.world.set_block(b[8], AIR);
    s.note_power(&[(b[8], AIR)]);
    wait(&mut s, 12.0);
    assert_eq!((s.carts[0].at, s.carts[0].v), (b[0], 0.0));
}
