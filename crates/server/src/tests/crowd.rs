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
    let run = || {
        let (mut s, links, at) = spot();
        pour(&mut s, &links, at, 300, 6, false);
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

/// The ground dug from under a crowd's heap lets it down, and nothing goes through the floor.
#[test]
fn a_crowds_heap_falls_when_its_floor_is_dug() {
    let (mut s, links, at) = spot();
    pour(&mut s, &links, at, 400, 300, false);
    let feet = Block { pos: at.pos - glam::IVec3::Z * 3, ..at };
    let low = |s: &Server| s.world.rigid.list.iter().map(|b| (b.pos - s.world.bodies[0].centre).length()).fold(f64::MAX, f64::min);
    let before = low(&s);
    s.world.set_block(feet, engine::blocks::AIR);
    let mut r = std::mem::take(&mut s.world.rigid);
    r.wake_near(&s.world, feet);
    s.world.rigid = r;
    settle(&mut s, 10.0);
    assert!(low(&s) < before - 0.5, "some fell in: {} of {before}", low(&s));
    assert_eq!(s.world.rigid.awake(), 0);
    assert!(loose_at(&s).iter().all(|(_, b, _)| !BLOCKS.solid(s.world.block(*b))));
    assert_eq!(hanging(&s), 0);
    assert_eq!(s.item_ledger(), vec![]);
}

/// How many stacks lie on nothing: no ground and no other stack close under them.
fn hanging(s: &Server) -> usize {
    let list = &s.world.rigid.list;
    let up = |p: DVec3| phys::up(&s.world, p);
    list.iter().filter(|b| !BLOCKS.solid(s.world.block(s.world.block_at(b.pos - up(b.pos) * 0.45))) && !list.iter().any(|o| o.id != b.id && o.pos.distance(b.pos) < 0.7 && (o.pos - b.pos).dot(up(b.pos)) < -0.02)).count()
}

/// A player who takes what it can from a crowd's heap leaves none of it in the air, and the ledger holds.
#[test]
fn a_crowds_heap_comes_down_as_it_is_taken() {
    let (mut s, links, at) = spot();
    pour(&mut s, &links, at, 800, 300, false);
    assert_eq!(hanging(&s), 0, "before");
    let place = s.world.block_centre(Block { pos: at.pos - glam::IVec3::Z * 2, ..at });
    s.clients[0].phys.pos = place;
    s.clients[0].spectator = false;
    s.pick_up();
    let left = s.world.rigid.list.len();
    assert!(left < 780, "taken: {left} left of 800");
    s.clients[0].spectator = true;
    settle(&mut s, 10.0);
    assert_eq!((s.world.rigid.awake(), hanging(&s)), (0, 0));
    assert_eq!(s.item_ledger(), vec![]);
}
