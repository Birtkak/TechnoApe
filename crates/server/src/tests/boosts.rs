//! The small upgrades a player makes for itself (`server::boosts`).
use super::*;
use engine::boosts::{Kind, BOOSTS, KINDS};
use engine::journal::State;

/// A survival player called Anna on the ground, and its link.
fn anna() -> (Server, Link<ToServer, ToClient>) {
    let (mut s, mut links) = server_with(1);
    s.clients[0].player.name = "Anna".into();
    let l = links.remove(0);
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    wait(&mut s, 1.0);
    empty_hands(&mut s, 0);
    (s, l)
}

/// Its next step of `k` paid for in the pack, and the page that opens it done.
fn ready(s: &mut Server, k: Kind) {
    let step = s.clients[0].own().next(k).unwrap();
    s.clients[0].journal[step.after] = State::Known;
    for &(i, n) in &step.cost {
        assert_eq!(items::give(&mut s.clients[0].slots, Stack::new(i, n)), 0);
    }
}

fn told(got: &[ToClient]) -> Vec<Boosts> {
    got.iter().filter_map(|m| if let ToClient::Boosts(b) = m { Some(*b) } else { None }).collect()
}

/// `k` at `n` steps, without paying.
fn grant(s: &mut Server, k: Kind, n: usize) {
    let mut b = s.clients[0].boosts.unwrap_or_default();
    (0..n).for_each(|_| b.add(k));
    s.clients[0].boosts = Some(b);
    s.boosts.insert("Anna".into(), b);
}

/// A step takes its things and its page of the journal, once; it stays through death, a save and a later visit.
#[test]
fn a_step_costs_its_things_and_is_kept_for_good() {
    let (mut s, l) = anna();
    assert_eq!(told(&drain(&l)), [Boosts::default()], "told once, on joining");
    let make = |s: &mut Server, k: Kind| {
        l.send(ToServer::Boost(k));
        s.tick();
        told(&drain(&l))
    };
    let step = &BOOSTS[Kind::Hands as usize].steps[0];
    assert!(make(&mut s, Kind::Hands).is_empty(), "nothing in the pack");
    ready(&mut s, Kind::Hands);
    s.clients[0].journal[step.after] = State::Unknown;
    assert!(make(&mut s, Kind::Hands).is_empty(), "its page is not done");
    s.clients[0].journal[step.after] = State::Known;
    let one = make(&mut s, Kind::Hands);
    assert_eq!(one.iter().map(|b| (b.has(Kind::Hands), b.count().0)).collect::<Vec<_>>(), [(1, 1)]);
    assert!(step.cost.iter().all(|c| items::count(&s.clients[0].slots, c.0) == 0), "paid");
    assert!(make(&mut s, Kind::Hands).is_empty(), "the second step has a price of its own");
    // (its card says what it does now)
    ready(&mut s, Kind::Pickup);
    l.send(ToServer::Boost(Kind::Pickup));
    s.tick();
    let got = drain(&l);
    assert!(got.iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "Wider pick-up" && n.todo.contains("2 blocks"))), "{got:?}");
    let has = s.clients[0].boosts.unwrap();
    // dead it makes nothing, and loses nothing
    ready(&mut s, Kind::Legs);
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some() && make(&mut s, Kind::Legs).is_empty());
    l.send(ToServer::Respawn);
    wait(&mut s, 0.5);
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].boosts == Some(has));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.boosts["Anna"], has);
    // in creative a step costs nothing
    l.send(ToServer::Creative(true));
    s.tick();
    assert_eq!(make(&mut s, Kind::Breath)[0].has(Kind::Breath), 1);
}

/// Quicker hands break a block in as much less time as they say, and no sooner; its tool lasts longer.
#[test]
fn quicker_hands_dig_in_less_time() {
    let (mut s, l) = anna();
    let under = s.world.block_at(s.clients[0].phys.pos - phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    let cell = Block { pos: under.pos + glam::IVec3::new(2, 0, 0), ..under };
    let one = Shape::one(cell);
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("flint pick").unwrap(), 1));
    let mut seq = 0;
    let mut dig = |s: &mut Server, secs: f32| {
        s.world.set_block(cell, BLOCKS.id("granite"));
        seq += 1;
        l.send(ToServer::Hand(0));
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        let ok = drain(&l).contains(&ToClient::Done { seq, ok: true });
        wait(s, edit::DIG_KEEP_S + 1.0);
        ok
    };
    s.world.set_block(cell, BLOCKS.id("granite"));
    let need = edit::dig_time_with(&s.world, &one, s.clients[0].tool());
    let quick = need / 1.9 * 1.1;
    assert!(!dig(&mut s, quick), "too soon for hands as they are");
    grant(&mut s, Kind::Hands, 6);
    assert!(!dig(&mut s, quick * 0.5), "and there is a limit to quick ones");
    assert!(dig(&mut s, quick));
    let used = s.clients[0].slots[0].unwrap().payload;
    grant(&mut s, Kind::Care, 4);
    (0..4).for_each(|_| assert!(dig(&mut s, quick)));
    assert_eq!(s.clients[0].slots[0].unwrap().payload, used + 2, "twice as long: half the uses");
}

/// Quicker legs carry it further in the server's step, by as much as they say.
#[test]
fn quicker_legs_walk_further() {
    let (s, _l) = anna();
    let mut far = |haste: f32| {
        let mut p = s.clients[0].phys;
        let from = p.pos;
        let inp = Input { mv: [0.0, 1.0], fwd: [1.0, 0.0, 0.0], haste, ..Default::default() };
        (0..12).for_each(|_| drop(phys::step(&s.world, &mut p, &inp, phys::DT)));
        p.pos.distance(from)
    };
    let (slow, quick) = (far(0.0), far(0.25));
    assert!(quick > slow * 1.15, "{slow} m, {quick} m");
}

/// A wide pick-up takes what lies further off; what it threw down itself stays till it stands on it.
#[test]
fn a_wide_pick_up_leaves_what_it_threw_itself() {
    let (mut s, _l) = anna();
    let feet = s.clients[0].phys.pos;
    let up = phys::up(&s.world, feet);
    let off = phys::tangent(DVec3::X, up, DVec3::Y) * 2.6 + up * 0.4;
    let (own, other) = (ITEMS.named("flint").unwrap(), ITEMS.named("stick").unwrap());
    let me = s.clients[0].player.id;
    let lay = |s: &mut Server, item: u16, wait: (u32, u64)| s.let_go(feet + off, DVec3::ZERO, vec![Stack::new(item, 1)], wait, 0);
    let had = |s: &Server, i: u16| items::count(&s.clients[0].slots, i);
    lay(&mut s, other, (0, 0));
    wait(&mut s, 1.0);
    assert_eq!(had(&s, other), 0, "out of reach of hands as they are");
    grant(&mut s, Kind::Pickup, 4);
    lay(&mut s, own, (me, 0));
    wait(&mut s, 1.0);
    assert_eq!((had(&s, other), had(&s, own)), (1, 0));
    // (a pile of loose things in a cell too)
    s.clients[0].phys.pos = s.world.rigid.list.iter().find(|b| b.loose.is_some_and(|l| l.stack.item == own)).unwrap().pos;
    wait(&mut s, 0.5);
    assert_eq!(had(&s, own), 1, "stood on, it comes along");
}

/// The body's own: a fall that hurt does not, health comes back sooner, hunger later, breath lasts.
#[test]
fn a_better_body_falls_breathes_eats_and_heals_better() {
    let after = |b: bool| {
        let (mut s, l) = anna();
        if b {
            KINDS.iter().for_each(|k| grant(&mut s, *k, 2));
        }
        s.clients[0].vitals.hunger = 20.0;
        let left = drop_from(&mut s, &l, 6.0);
        s.clients[0].vitals.health = 10;
        s.clients[0].vitals.hunger = 20.0;
        wait(&mut s, 50.0);
        let v = &s.clients[0].vitals;
        (left, v.health, 20.0 - v.hunger)
    };
    let (plain, better) = (after(false), after(true));
    assert!(plain.0 < 20 && better.0 == 20, "the fall: {plain:?} {better:?}");
    assert!(better.1 > plain.1, "health: {plain:?} {better:?}");
    assert!((better.2 / plain.2 - 0.8).abs() < 0.02, "hunger: {plain:?} {better:?}");
}

/// Working through a drone it has the drone's body, not its own; and makes nothing for itself.
#[test]
fn a_drone_has_none_of_them() {
    let (mut s, _l) = anna();
    grant(&mut s, Kind::Hands, 3);
    assert_eq!(s.clients[0].own().has(Kind::Hands), 3);
    let pad = on_land(&s).1;
    s.clients[0].avatar = Some(crate::avatars::Worn::at(pad));
    assert_eq!(s.clients[0].own(), Boosts::default());
}

/// `/start` gives what one on the way there has made, but the last few.
#[test]
fn a_start_in_a_later_age_has_the_upgrades_up_to_it() {
    let (mut s, l) = anna();
    drain(&l);
    l.send(ToServer::Chat("/start iron".into()));
    wait(&mut s, 1.0);
    let b = *told(&drain(&l)).last().expect("told");
    assert!(b.count().0 > 0 && b.goal(|k| s.clients[0].journal[k] == State::Known, &[]).is_some(), "{b:?}");
    assert_eq!(s.boosts["Anna"], b);
}
