//! Many loose stacks let go at one spot (ADR 0341): the tick holds, nothing is lost, every run is alike.
use super::*;

/// The k-th of a mix of stacks: every block and item by turns, its count its own.
fn mixed(k: usize) -> Stack {
    let ids: Vec<u16> = BLOCKS.placeable().map(|d| d.id).chain((0..ITEMS.defs.len() as u16).map(|i| items::ITEM_BASE + i)).filter(|&id| ITEMS.stack(id) > 0 && !engine::signs::is_text(&Stack::new(id, 1))).collect();
    let id = ids[k * 7 % ids.len()];
    Stack::new(id, 1 + (k as u16 * 5) % ITEMS.stack(id))
}

/// A server whose only player is a spectator (it takes nothing), and the cell to let stacks go in.
fn spot() -> (Server, Vec<Link<ToServer, ToClient>>, Block) {
    let (mut s, links) = server_with(1);
    let (_, under) = on_land(&s);
    s.clients[0].spectator = true;
    (s, links, Block { pos: under.pos + glam::IVec3::Z * 2, ..under })
}

/// `n` mixed stacks let go in `at`, 64 a tick as `/give` does, then `more` ticks: the worst and mean tick (ms), the
/// most contacts a tick, what `each` saw.
fn pour(s: &mut Server, links: &[Link<ToServer, ToClient>], at: Block, n: usize, more: usize, print: bool) -> (f64, f64, u64) {
    let (mut worst, mut sum, mut contacts, mut ticks) = (0.0f64, 0.0, 0, 0);
    s.laps = print.then(Laps::default);
    for t in 0..n.div_ceil(64) + more {
        for k in t * 64..((t + 1) * 64).min(n) {
            let st = mixed(k);
            *s.item_made.entry(st.item).or_default() += st.n as i64;
            s.lay(at, vec![st], (0, 0));
        }
        let t0 = std::time::Instant::now();
        s.tick();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        (worst, sum, contacts, ticks) = (worst.max(ms), sum + ms, contacts.max(s.world.rigid.contacts_made), ticks + 1);
        drain(&links[0]);
        if print && (t < 8 || t % 20 == 0) {
            eprintln!("  tick {t}: {ms:.1} ms, {} bodies, {} awake, {} contacts", s.world.rigid.list.len(), s.world.rigid.awake(), s.world.rigid.contacts_made);
        }
    }
    if let Some(laps) = s.laps.take() {
        eprintln!("{}", laps.line().chars().take(900).collect::<String>());
    }
    (worst, sum / ticks as f64, contacts)
}

/// The cost a tick by the number of stacks, to read: `CROWD=100,500 cargo test -p server -- --ignored --nocapture crowd_cost`.
#[test]
#[ignore = "a measure, not a check"]
fn crowd_cost() {
    for n in std::env::var("CROWD").unwrap_or("100,500,1500,5000".into()).split(',').map(|n| n.parse().unwrap()) {
        let (mut s, links, at) = spot();
        let more = std::env::var("MORE").map_or(200, |m| m.parse().unwrap());
        let (worst, mean, contacts) = pour(&mut s, &links, at, n, more, true);
        eprintln!("{n} stacks: worst tick {worst:.1} ms, mean {mean:.1} ms, at most {contacts} contacts a tick, {} awake at the end", s.world.rigid.awake());
    }
}

/// 1,500 stacks let go in one cell, 64 a tick (found 2026-12-15 with every `/give` there is: ticks of seconds, each
/// stack in each other). The solver's load is bounded, they come to rest as a heap, none is lost and no count changes.
#[test]
fn a_crowd_of_stacks_holds_the_tick_and_loses_nothing() {
    let (mut s, links, at) = spot();
    // (the load first, on few enough that the test ends when it fails)
    let (_, _, contacts) = pour(&mut s, &links, at, 256, 0, false);
    assert!(contacts < 400_000, "{contacts} contacts in one tick, of 256 stacks");
    let (mut s, links, at) = spot();
    let (worst, mean, contacts) = pour(&mut s, &links, at, 1500, 400, false);
    eprintln!("1500 stacks: worst tick {worst:.1} ms, mean {mean:.1} ms, at most {contacts} contacts a tick");
    assert!(contacts < 400_000, "{contacts} contacts in one tick");
    // (the budget is 50 ms; a shared PC and the test build get ten times that)
    assert!(worst < 500.0, "a tick of {worst:.0} ms");
    assert_eq!(s.item_ledger(), vec![], "the items' ledger");
    let want = counted((0..1500).map(|k| Some(mixed(k))).collect::<Vec<_>>().iter());
    assert_eq!(counted(lying(&s).iter()), want);
    assert_eq!(s.world.rigid.awake(), 0, "all at rest");
    // a heap: in no block, not all on one spot, not scattered
    let centre = s.world.bodies[0].centre;
    let place = s.world.block_centre(at);
    let up = (place - centre).normalize();
    let (mut far, mut top) = (0.0f64, 0.0f64);
    let mut cells = std::collections::BTreeMap::new();
    for (id, b, _) in loose_at(&s) {
        assert!(!BLOCKS.solid(s.world.block(b)), "stack {id} lies in a block");
        let d = s.world.rigid.get(id).unwrap().pos - place;
        (far, top) = (far.max((d - up * d.dot(up)).length()), top.max(d.dot(up)));
        *cells.entry(key(b)).or_insert(0) += 1;
    }
    let most = cells.values().max().unwrap();
    eprintln!("a heap {far:.1} m to its edge, its top {top:.1} m over the place, at most {most} in a cell");
    assert!(far < 12.0 && top < 4.0 && *most <= 27 * 4, "{far} {top} {most}");
}

/// A crowd half poured goes on from a save as it does unsaved, and alike on every run.
#[test]
fn a_crowd_goes_on_from_a_save_alike() {
    // (300 are a crowd; 40 at one point are poured for lying in each other, which the save carries)
    for (n, more) in [(300, 6), (40, 4)] {
        let run = || {
            let (mut s, links, at) = spot();
            pour(&mut s, &links, at, n, more, false);
            s
        };
        let (mut a, again) = (run(), run());
        assert_eq!(a.world.rigid.hash(), again.world.rigid.hash(), "two runs alike");
        assert!(a.world.rigid.awake() > 20, "still pouring: {}", a.world.rigid.awake());
        let (_tx, rx) = channel();
        let mut b = Server::from_save(Save::from_bytes(&a.snapshot().to_bytes()).unwrap(), rx);
        assert_eq!(counted(lying(&a).iter()), counted(lying(&b).iter()));
        settle(&mut a, 5.0);
        settle(&mut b, 5.0);
        let at = |s: &Server| s.world.rigid.list.iter().map(|b| (b.id, b.pos, b.rot, b.loose.map(|l| l.stack))).collect::<Vec<_>>();
        assert!(at(&a) == at(&b), "the loaded crowd lies elsewhere");
    }
}

/// A shaft of one cell, its floor at `at`'s layer + 3 and 6 m of walls, 400 stacks let go in it: a column some 4 m tall.
fn shaft(s: &mut Server, links: &[Link<ToServer, ToClient>], at: Block) -> Block {
    let stone = BLOCKS.id("stone");
    let cell = Block { pos: at.pos + glam::IVec3::Z * 4, ..at };
    s.world.set_block(Block { pos: cell.pos - glam::IVec3::Z, ..cell }, stone);
    for (z, (x, y)) in (0..6).flat_map(|z| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|d| (z, d))) {
        s.world.set_block(Block { pos: cell.pos + glam::IVec3::new(x, y, z), ..cell }, stone);
    }
    pour(s, links, cell, 400, 200, false);
    assert_eq!((s.world.rigid.awake(), hanging(s)), (0, 0), "the column lies");
    cell
}

/// The ground dug from under a crowd's heap lets all of it down, not only what the dig wakes, and nothing goes through
/// the floor.
#[test]
fn a_crowds_heap_falls_when_its_floor_is_dug() {
    let (mut s, links, at) = spot();
    let cell = shaft(&mut s, &links, at);
    let feet = Block { pos: cell.pos - glam::IVec3::Z, ..cell };
    s.world.set_block(feet, engine::blocks::AIR);
    let mut r = std::mem::take(&mut s.world.rigid);
    r.wake_near(&s.world, feet);
    s.world.rigid = r;
    settle(&mut s, 10.0);
    assert_eq!((s.world.rigid.awake(), hanging(&s)), (0, 0));
    assert!(loose_at(&s).iter().all(|(_, b, _)| !BLOCKS.solid(s.world.block(*b))));
    assert_eq!(s.item_ledger(), vec![]);
}

/// How many stacks lie on nothing: no ground and no other stack close under them.
fn hanging(s: &Server) -> usize {
    let list = &s.world.rigid.list;
    let up = |p: DVec3| phys::up(&s.world, p);
    let on = |p: DVec3| BLOCKS.solid(s.world.block(s.world.block_at(p))) || list.iter().any(|o| o.loose.is_none() && o.solid(o.to_local(p).floor().as_ivec3()));
    list.iter().filter(|b| b.loose.is_some() && !on(b.pos - up(b.pos) * 0.45) && !list.iter().any(|o| o.id != b.id && o.pos.distance(b.pos) < 0.7 && (o.pos - b.pos).dot(up(b.pos)) < -0.02)).count()
}

/// A player who takes all it can reach of a crowd's heap leaves none of the rest in the air.
#[test]
fn a_crowds_heap_comes_down_as_it_is_taken() {
    let (mut s, links, at) = spot();
    let cell = shaft(&mut s, &links, at);
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: cell.pos - glam::IVec3::Z, ..cell });
    s.clients[0].spectator = false;
    // (its slots emptied as they fill, so it takes all it can reach)
    for _ in 0..40 {
        s.clients[0].slots.iter_mut().for_each(|x| *x = None);
        s.pick_up();
    }
    let left = s.world.rigid.list.len();
    assert!((50..350).contains(&left), "taken: {left} left of 400");
    s.clients[0].spectator = true;
    settle(&mut s, 10.0);
    assert_eq!((s.world.rigid.awake(), hanging(&s)), (0, 0));
}

/// `n` stacks let go over a deck of 9 x 9 m under way at 2 m/s, 8 m up: how many are aboard 6 s later, how many sleep on
/// nothing then, and how many once the deck is gone.
fn under_way(n: usize) -> (usize, usize, usize) {
    let (mut s, links, at) = spot();
    let up = phys::up(&s.world, s.world.block_centre(at));
    let start = s.world.block_centre(at) + up * 8.0;
    let (turn, _) = engine::rigid::cell_turn(&s.world, at);
    let deck = s.world.rigid.spawn(glam::IVec3::new(9, 9, 1), vec![BLOCKS.id("stone"); 81], start, turn, false);
    let all = some(&mut s, n);
    s.let_go(start + up * 2.0, DVec3::ZERO, all, (0, 0), 0);
    let along = turn * DVec3::X * 2.0;
    for t in 0..120 {
        // (held on its course, as thrusters would)
        let b = s.world.rigid.get_mut(deck).unwrap();
        (b.pos, b.rot, b.v, b.w, b.asleep, b.idle) = (start + along * (t as f64 * 0.05), turn, along, DVec3::ZERO, false, 0.0);
        s.tick();
        drain(&links[0]);
    }
    let b = s.world.rigid.get(deck).unwrap();
    let aboard = s.world.rigid.list.iter().filter(|o| o.loose.is_some()).filter(|o| {
        let p = b.to_local(o.pos);
        (0.0..9.0).contains(&p.x) && (0.0..9.0).contains(&p.y) && (0.9..4.0).contains(&p.z)
    }).count();
    let asleep_on_nothing = hanging(&s);
    s.world.rigid.remove(deck);
    settle(&mut s, 12.0);
    assert_eq!(s.item_ledger(), vec![]);
    let r = (aboard, asleep_on_nothing, hanging(&s) + s.world.rigid.awake());
    eprintln!("{n} on a deck under way: {aboard} aboard, {} hang, {} once it is gone", r.1, r.2);
    r
}

/// A deck under way keeps what is let go on it, poured or solved, and nothing sleeps in the air behind it.
#[test]
fn a_deck_under_way_carries_its_stacks() {
    let got: Vec<_> = [10, 30, 40, 48, 60, 200].map(|n| (n, under_way(n))).into();
    assert!(got.iter().all(|&(n, (aboard, a, b))| aboard * 10 >= n * 8 && a == 0 && b == 0), "(stacks, (aboard, hanging, after)): {got:?}");
}

/// A small pile, solved and never poured, asleep when what is under it goes: the ship it lies on sets off, or its lower
/// stacks are taken. None stays in the air.
#[test]
fn a_small_pile_asleep_wakes_when_its_floor_goes() {
    let mut got = Vec::new();
    for ship in [true, false] {
        let (mut s, links, at) = spot();
        // (moored on a quay of stone)
        let quay = Block { pos: at.pos + glam::IVec3::Z * 4, ..at };
        for (x, y) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
            s.world.set_block(Block { pos: quay.pos + glam::IVec3::new(x, y, 0), ..quay }, BLOCKS.id("stone"));
        }
        let up = phys::up(&s.world, s.world.block_centre(quay));
        let (turn, _) = engine::rigid::cell_turn(&s.world, quay);
        let deck = s.world.rigid.spawn(glam::IVec3::new(7, 7, 1), vec![BLOCKS.id("stone"); 49], s.world.block_centre(quay) + up * 1.05, turn, false);
        settle(&mut s, 3.0);
        let all = some(&mut s, 30);
        let deck_at = s.world.rigid.get(deck).unwrap().pos;
        s.let_go(deck_at + up, DVec3::ZERO, all, (0, 0), 0);
        settle(&mut s, 15.0);
        assert_eq!((s.world.rigid.awake(), hanging(&s)), (0, 0), "the pile lies on the deck");
        if ship {
            let (start, v) = (deck_at + up * 0.3, turn * DVec3::X * 2.0);
            for t in 0..200 {
                let b = s.world.rigid.get_mut(deck).unwrap();
                (b.pos, b.rot, b.v, b.w, b.asleep, b.idle) = (start + v * (t as f64 * 0.05), turn, v, DVec3::ZERO, false, 0.0);
                s.tick();
                drain(&links[0]);
            }
            got.push((ship, hanging(&s)));
            s.world.rigid.remove(deck);
        } else {
            // (so few lie side by side: one is laid on another by hand)
            let ids: Vec<u32> = s.world.rigid.list.iter().filter(|b| b.loose.is_some()).map(|b| b.id).collect();
            let (p, rot) = s.world.rigid.get(ids[0]).map(|b| (b.pos + up * 0.26, b.rot)).unwrap();
            let b = s.world.rigid.get_mut(ids[1]).unwrap();
            (b.pos, b.rot) = (p, rot);
            settle(&mut s, 1.0);
            assert!(s.world.rigid.get(ids[1]).unwrap().pos.distance(p) < 0.05, "it lies on the other");
            s.world.rigid.remove(ids[0]);
            settle(&mut s, 2.0);
            let fell = (p - s.world.rigid.get(ids[1]).unwrap().pos).dot(up);
            assert!(fell > 0.2, "what lay on the one taken fell {fell:.2} m");
        }
        settle(&mut s, 12.0);
        got.push((ship, hanging(&s) + s.world.rigid.awake()));
    }
    assert!(got.iter().all(|g| g.1 == 0), "(the ship left, hanging): {got:?}");
}

/// Rubble that goes back into the grid on a heap leaves no stack in its blocks.
#[test]
fn rubble_on_a_heap_leaves_no_stack_in_rock() {
    let (mut s, links, at) = spot();
    pour(&mut s, &links, at, 300, 200, false);
    let (turn, _) = engine::rigid::cell_turn(&s.world, at);
    for k in 0..5 {
        let p = s.world.block_centre(Block { pos: at.pos + glam::IVec3::new(k % 3 - 1, k / 3, 4 + k), ..at });
        s.world.rigid.spawn(glam::IVec3::ONE, vec![BLOCKS.id("stone")], p, turn, true);
    }
    watch(&mut s, &links, 300, "rubble on 300");
    assert_eq!(s.world.rigid.list.len(), 300, "the rubble is ground again");
    let buried = loose_at(&s).iter().filter(|(_, b, _)| BLOCKS.solid(s.world.block(*b))).count();
    assert_eq!((buried, hanging(&s), s.world.rigid.awake()), (0, 0, 0), "(in rock, hanging, awake)");
}

/// Rubble on a small heap, to read (finding 3 of the second review).
#[test]
#[ignore = "a measure, not a check"]
fn rubble_cost() {
    for _ in 0..3 {
        let (mut s, links, at) = spot();
        let all = some(&mut s, 40);
        s.lay(at, all, (0, 0));
        watch(&mut s, &links, 240, "40 let go");
        let (turn, _) = engine::rigid::cell_turn(&s.world, at);
        for k in 0..5 {
            let p = s.world.block_centre(Block { pos: at.pos + glam::IVec3::new(k % 3 - 1, k / 3, 4 + k), ..at });
            s.world.rigid.spawn(glam::IVec3::ONE, vec![BLOCKS.id("stone")], p, turn, true);
        }
        watch(&mut s, &links, 400, "rubble on 40");
    }
}

/// The most contacts a tick the solver may be given for stacks in one place: some 50 ms in the test build.
const LOAD: u64 = 22_000;

/// `ticks` ticks watched: the most contacts a tick, how many are awake at the end.
fn watch(s: &mut Server, links: &[Link<ToServer, ToClient>], ticks: usize, what: &str) -> (u64, usize) {
    let (mut contacts, mut ms) = (0, Vec::new());
    for _ in 0..ticks {
        let t0 = std::time::Instant::now();
        s.tick();
        ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        contacts = contacts.max(s.world.rigid.contacts_made);
        drain(&links[0]);
    }
    let (worst, slow) = (ms.iter().copied().fold(0.0, f64::max), ms.iter().filter(|&&m| m > 50.0).count());
    let awake = s.world.rigid.awake();
    eprintln!("{what}: worst {worst:.1} ms, mean {:.1}, first second {:.1}, {slow} of {ticks} over 50 ms, {contacts} contacts at most, {awake} awake", ms.iter().sum::<f64>() / ticks as f64, ms.iter().take(20).sum::<f64>() / 20.0);
    (contacts, awake)
}

/// `n` stacks of the mix, in the ledger.
fn some(s: &mut Server, n: usize) -> Vec<Stack> {
    let all: Vec<Stack> = (0..n).map(mixed).collect();
    all.iter().for_each(|st| *s.item_made.entry(st.item).or_default() += st.n as i64);
    all
}

/// Let go together (as a death or a broken chest does), or each at the very same point, few enough to be no crowd by
/// their number: the solver's load is held all the same, and they come to rest.
#[test]
fn stacks_just_under_a_crowd_hold_the_tick() {
    let mut bad = Vec::new();
    for (n, one_point) in [(18, true), (36, true), (48, true), (36, false), (48, false)] {
        let (mut s, links, at) = spot();
        let all = some(&mut s, n);
        if one_point {
            all.into_iter().for_each(|st| drop(s.lay(at, vec![st], (0, 0))));
        } else {
            s.lay(at, all, (0, 0));
        }
        let (contacts, awake) = watch(&mut s, &links, 240, &format!("{n} let go {}", if one_point { "at one point" } else { "together" }));
        if contacts >= LOAD || awake > 0 {
            bad.push((n, one_point, contacts, awake));
        }
        assert_eq!(s.item_ledger(), vec![]);
    }
    assert!(bad.is_empty(), "(stacks, at one point, contacts, awake): {bad:?}");
}

/// A solid body falls on a crowd's heap: what it wakes is not solved stack against stack, and all come to rest.
#[test]
fn a_body_dropped_on_a_crowds_heap_holds_the_tick() {
    let mut bad = Vec::new();
    for n in [1, 3] {
        let (mut s, links, at) = spot();
        pour(&mut s, &links, at, 800, 300, false);
        let top = s.world.block_centre(Block { pos: at.pos + glam::IVec3::Z * 4, ..at });
        let (turn, _) = engine::rigid::cell_turn(&s.world, at);
        s.world.rigid.spawn(glam::IVec3::splat(n), vec![BLOCKS.id("stone"); (n * n * n) as usize], top, turn, false);
        let (contacts, awake) = watch(&mut s, &links, 240, &format!("a {n} m body on 800"));
        if contacts >= LOAD || awake > 0 || hanging(&s) > 0 {
            bad.push((n, contacts, awake, hanging(&s)));
        }
        assert_eq!(s.item_ledger(), vec![]);
    }
    assert!(bad.is_empty(), "(body, contacts, awake, hanging): {bad:?}");
}

/// A heap thinned to less than a crowd and woken is still stacks lying in each other.
#[test]
fn a_thinned_heap_holds_the_tick() {
    let (mut s, links, at) = spot();
    pour(&mut s, &links, at, 400, 300, false);
    let mid = s.world.rigid.list.iter().map(|b| b.pos).sum::<DVec3>() / 400.0;
    let mut by: Vec<(f64, u32)> = s.world.rigid.list.iter().map(|b| (b.pos.distance(mid), b.id)).collect();
    by.sort_by(|a, b| a.0.total_cmp(&b.0));
    by[48..].iter().for_each(|x| drop(s.world.rigid.remove(x.1)));
    let mut r = std::mem::take(&mut s.world.rigid);
    let cell = s.world.block_at(mid);
    (-2..=2).for_each(|z| r.wake_near(&s.world, Block { pos: cell.pos + glam::IVec3::Z * z, ..cell }));
    s.world.rigid = r;
    assert!(s.world.rigid.awake() > 40, "woken");
    let (contacts, awake) = watch(&mut s, &links, 240, "400 thinned to 48");
    assert!(contacts < LOAD, "{contacts} contacts");
    assert_eq!((awake, hanging(&s)), (0, 0));
}

/// A room of one cell whose four walls leave the cells diagonally below open: no stack tries for ever to slide there.
#[test]
fn a_crowd_in_a_room_with_open_diagonals_sleeps() {
    for n in [30, 60, 100] {
        let (mut s, links, at) = spot();
        let stone = BLOCKS.id("stone");
        let cell = Block { pos: at.pos + glam::IVec3::Z * 4, ..at };
        s.world.set_block(Block { pos: cell.pos - glam::IVec3::Z, ..cell }, stone);
        for z in 0..3 {
            for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                s.world.set_block(Block { pos: cell.pos + glam::IVec3::new(x, y, z), ..cell }, stone);
            }
        }
        for st in some(&mut s, n) {
            s.lay(cell, vec![st], (0, 0));
        }
        let (contacts, awake) = watch(&mut s, &links, 300, &format!("{n} in a room"));
        assert!(contacts < LOAD, "{contacts} contacts");
        assert_eq!(awake, 0, "{n} in a room");
        assert!(loose_at(&s).iter().all(|(_, b, _)| (b.pos.x, b.pos.y) == (cell.pos.x, cell.pos.y)), "none through a wall");
    }
}

/// A dig in the cellar leaves a small pile on the floor over it asleep, as before there were crowds.
#[test]
fn an_edit_under_a_floor_lets_the_pile_on_it_sleep() {
    let (mut s, links, at) = spot();
    let floor = Block { pos: at.pos + glam::IVec3::Z * 2, ..at };
    for (x, y) in (-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y))) {
        s.world.set_block(Block { pos: floor.pos + glam::IVec3::new(x, y, 0), ..floor }, BLOCKS.id("stone"));
    }
    let all = some(&mut s, 10);
    s.lay(Block { pos: floor.pos + glam::IVec3::Z, ..floor }, all, (0, 0));
    assert_eq!(watch(&mut s, &links, 200, "a small pile").1, 0);
    let mut r = std::mem::take(&mut s.world.rigid);
    r.wake_near(&s.world, Block { pos: at.pos - glam::IVec3::Z * 3, ..at });
    assert_eq!(r.awake(), 0, "the pile upstairs woke");
}

/// Stacks taken from a crowd's heap by whatever takes them (a belt, a command), and a ship that leaves from under one:
/// nothing is left in the air.
#[test]
fn nothing_hangs_when_stacks_or_a_ship_are_taken_from_under() {
    let (mut s, links, at) = spot();
    pour(&mut s, &links, at, 800, 300, false);
    let mid = s.world.rigid.list.iter().map(|b| b.pos).sum::<DVec3>() / 800.0;
    let low: Vec<u32> = s.world.rigid.list.iter().filter(|b| {
        let cell = s.world.block_at(b.pos - phys::up(&s.world, b.pos) * 0.35);
        b.pos.distance(mid) < 2.0 && BLOCKS.solid(s.world.block(cell))
    }).map(|b| b.id).collect();
    assert!(low.len() > 50, "{}", low.len());
    low.iter().for_each(|&id| drop(s.world.rigid.remove(id)));
    assert_eq!(watch(&mut s, &links, 240, "a hole in 800").1, 0);
    assert_eq!(hanging(&s), 0, "after the removal");

    let (mut s, links, at) = spot();
    let deck = s.world.block_centre(Block { pos: at.pos + glam::IVec3::Z * 5, ..at });
    let (turn, _) = engine::rigid::cell_turn(&s.world, at);
    let ship = s.world.rigid.spawn(glam::IVec3::new(7, 7, 1), vec![BLOCKS.id("stone"); 49], deck, turn, false);
    s.world.rigid.get_mut(ship).unwrap().asleep = true;
    for st in some(&mut s, 80) {
        s.lay(Block { pos: at.pos + glam::IVec3::Z * 6, ..at }, vec![st], (0, 0));
    }
    watch(&mut s, &links, 120, "80 on a deck");
    let b = s.world.rigid.get_mut(ship).unwrap();
    (b.asleep, b.pos) = (false, b.pos + turn * DVec3::X * 10.0);
    assert_eq!(watch(&mut s, &links, 240, "80 left by their ship").1, 0);
    assert_eq!(hanging(&s), 0, "after the ship left");
    assert_eq!(s.item_ledger(), vec![]);
}

/// What a step costs with one stack awake and many asleep far apart, to read (finding 6 of the review).
#[test]
#[ignore = "a measure, not a check"]
fn field_cost() {
    let (mut s, _links, at) = spot();
    s.lay(at, (0..5000).map(mixed).collect(), (0, 0));
    let c = s.world.bodies[0].centre;
    for (k, b) in s.world.rigid.list.iter_mut().enumerate() {
        let d = DVec3::new((k % 71) as f64 * 2.0, (k / 71) as f64 * 2.0, 0.0);
        (b.pos, b.v, b.asleep) = (c + DVec3::Z * (c.length() + 5000.0) + d, DVec3::ZERO, true);
    }
    let up = DVec3::Z * 400.0;
    for what in ["5000 asleep", "and a heap of 60"] {
        for _ in 0..3 {
            let b = &mut s.world.rigid.list[0];
            (b.asleep, b.v) = (false, up);
            let t0 = std::time::Instant::now();
            for _ in 0..20 {
                let mut r = std::mem::take(&mut s.world.rigid);
                r.list[0].asleep = false;
                r.tick(&s.world);
                s.world.rigid = r;
            }
            eprintln!("{what}: {:.1} ms a tick", t0.elapsed().as_secs_f64() * 50.0);
        }
        for (k, b) in s.world.rigid.list.iter_mut().rev().take(60).enumerate() {
            b.pos = c + DVec3::Z * (c.length() + 5200.0) + DVec3::new((k % 5) as f64, (k / 5 % 4) as f64, (k / 20) as f64) * 0.3;
        }
    }
}
