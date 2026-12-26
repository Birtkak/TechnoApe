use super::*;

/// ADR 0231: a death by `/hurt` is a `Died` event, as every other death is: its body falls where it stood.
#[test]
fn a_death_by_command_is_an_event() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    let id = s.clients[0].player.id;
    assert!(s.clients[0].vitals.dead.is_some());
    assert!(events(&drain(l)).contains(&Event::Died { by: id }), "the death is told");
}

/// Death's cost (needs.md, ADR 0047): what a survival ape carried lies where it died, nothing lost or made, even in the
/// air or a buried block; its client is told the pile's cell as its death mark, gone when the pile is emptied.
#[test]
fn a_death_leaves_exactly_what_was_carried_in_a_marked_pile_wherever_it_died() {
    let (mut s, links) = server_with(2);
    let (l, other) = (&links[0], &links[1]);
    l.send(ToServer::hello("ape".into()));
    other.send(ToServer::hello("other".into()));
    l.send(ToServer::Input(Input::default()));
    other.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    // (dry land away from the spawn, where the respawned ape would pick its pile up at once)
    let land = dirs().find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = centre + land * (b.height(land) + 0.1);
    let up = phys::up(&s.world, ground);
    let places = [("ground", ground), ("sea bed", centre + d * (b.height(d) + 0.1)), ("air", ground + up * 200.0), ("buried", ground)];
    let hold = |s: &mut Server, at: DVec3| {
        (s.clients[0].phys.pos, s.clients[0].phys.vel) = (at, DVec3::ZERO);
        s.tick();
    };
    let mut cell = None;
    for (name, at) in places {
        l.send(ToServer::Chat("/give oak_log 5".into()));
        hold(&mut s, at);
        if name == "buried" {
            let stone = BLOCKS.id("stone");
            for h in [0.5, 1.5] {
                let c = s.world.block_at(at + up * h);
                s.world.set_block(c, stone);
            }
        }
        let carried = counted(s.clients[0].slots.iter());
        assert!(!carried.is_empty(), "{name}: it carries something");
        let before = counted(lying(&s).iter());
        let old: Vec<u32> = loose_at(&s).iter().map(|l| l.0).collect();
        l.send(ToServer::Chat("/hurt 40".into()));
        hold(&mut s, at);
        assert!(s.clients[0].vitals.dead.is_some(), "{name}: dead");
        drain(l);
        l.send(ToServer::Respawn);
        s.tick();
        let now = counted(lying(&s).iter());
        let added: std::collections::BTreeMap<u16, u32> = now.iter().map(|(k, n)| (*k, n - before.get(k).copied().unwrap_or(0))).filter(|(_, n)| *n > 0).collect();
        assert_eq!(added, carried, "{name}: the piles hold exactly what it carried");
        assert!(s.clients[0].slots.iter().all(Option::is_none), "{name}: it wakes with empty hands");
        assert!(s.item_ledger().is_empty(), "{name}: {:?}", s.item_ledger());
        let (death, _) = marks_of(&drain(l)).expect("its marks are told");
        let c = death.expect("a death mark");
        // its loose stacks (ADR 0341): the mark is on one of their cells
        let new: Vec<u32> = loose_at(&s).iter().map(|l| l.0).filter(|id| !old.contains(id)).collect();
        assert!(s.cells_of(&new).contains(&c), "{name}: the mark is on its stacks");
        // (let go inside the stone, they are pushed out of it within a second or two)
        if name == "buried" {
            wait(&mut s, 2.0);
        }
        assert!(s.cells_of(&new).iter().all(|c| !BLOCKS.solid(s.world.block(*c))), "{name}: the pile lies in an open cell");
        if name == "sea bed" {
            // its logs float: given time they rise to the sea's surface over where it died
            wait(&mut s, 20.0);
            for id in &new {
                let p = s.world.rigid.get(*id).expect("lying").pos - centre;
                assert!(p.normalize().distance(d) * sea < 3.0 && (p.length() - sea).abs() < 2.0, "{name}: on the surface over it, {} m from the centre", p.length());
            }
        } else {
            assert!(s.cells_of(&new).iter().all(|c| s.world.block_centre(*c).distance(at) < 3.0) || name == "air", "{name}: where it died");
        }
        cell = Some(new);
    }
    // another player empties the last pile: the mark goes
    let new = cell.unwrap();
    for _ in 0..3 * TICK_HZ as usize {
        let Some(at) = new.iter().find_map(|id| s.world.rigid.get(*id)).map(|b| b.pos) else { break };
        // (picked up where it lies: the buried ones lie in the pocket the ape died in, which a player's head does not fit)
        (s.clients[1].phys.pos, s.clients[1].phys.vel) = (at, DVec3::ZERO);
        s.pick_up();
        s.tick();
    }
    assert!(new.iter().all(|id| s.world.rigid.get(*id).is_none()), "taken");
    wait(&mut s, 1.0);
    assert_eq!(marks_of(&drain(l)).map(|m| m.0), Some(None), "the death mark goes with its pile");
}

/// The sleeping place (needs.md): the use button on a bed of leaves beside a fire claims it, a respawn wakes the
/// ape on it while it stands, and at the spawn once it is gone.
#[test]
fn a_respawn_wakes_at_the_claimed_sleeping_place_while_it_stands_else_at_the_spawn() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let spawn = s.spawn();
    let feet = s.world.block_at(spawn + phys::up(&s.world, spawn) * 0.5);
    let at = |d: glam::IVec3| Block { pos: feet.pos + d, ..feet };
    let (bed, torch) = (at(glam::IVec3::new(3, 0, 0)), at(glam::IVec3::new(4, 0, 0)));
    for z in 1..4 {
        s.world.set_block(at(glam::IVec3::new(3, 0, z)), AIR);
    }
    s.world.set_block(bed, BLOCKS.id("oak leaves"));
    s.world.set_block(torch, BLOCKS.id("torch"));
    let joined = drain(l);
    assert!(marks_of(&joined).is_none(), "no empty marks on join");
    let said = |got: &[ToClient], what: &str| got.iter().any(|m| m.told().is_some_and(|t| t.starts_with(what)));
    // the review: through a wall it is no claim
    let wall: Vec<Block> = (-1..=1).flat_map(|j| (0..4).map(move |z| glam::IVec3::new(2, j, z))).map(at).collect();
    let stone = BLOCKS.id("stone");
    for &c in &wall {
        s.world.set_block(c, stone);
    }
    l.send(ToServer::Use(bed));
    s.tick();
    let got = drain(l);
    assert!(said(&got, "You cannot sleep here") && marks_of(&got).is_none() && s.clients[0].marks.home.is_none(), "not through a wall");
    for &c in &wall {
        s.world.set_block(c, AIR);
    }
    let claim = |s: &mut Server| {
        l.send(ToServer::Use(bed));
        s.tick();
        let got = drain(l);
        assert!(said(&got, "This is your home now"), "claimed");
        assert_eq!(marks_of(&got).map(|m| m.1), Some(Some(bed)));
    };
    claim(&mut s);
    let die = |s: &mut Server| {
        l.send(ToServer::Chat("/hurt 40".into()));
        s.tick();
        l.send(ToServer::Respawn);
        s.tick();
        s.clients[0].phys.pos
    };
    let woke = die(&mut s);
    assert!(woke.distance(vitals::wake_at(&s.world, bed)) < 0.01, "on the bed: {woke:?}");
    assert!(!said(&drain(l), "You could not wake"), "nothing to tell there");
    // the review: a block placed on the bed after the claim leaves no room: the spawn, and Home is forgotten
    let top = at(glam::IVec3::new(3, 0, 1));
    s.world.set_block(top, stone);
    drain(l);
    let woke = die(&mut s);
    assert!(woke.distance(s.spawn()) < 0.01, "at the spawn: {woke:?}");
    let got = drain(l);
    assert!(said(&got, "You could not wake at your bed"), "it says why the ape is not at its bed");
    assert_eq!(marks_of(&got).map(|m| m.1), Some(None));
    // room again, claimed again; the fire gone, it is no sleeping place
    s.world.set_block(top, AIR);
    claim(&mut s);
    s.world.set_block(torch, AIR);
    let woke = die(&mut s);
    assert!(woke.distance(s.spawn()) < 0.01, "at the spawn: {woke:?}");
    let got = drain(l);
    assert!(said(&got, "You could not wake at your bed"), "it says why the ape is not at its bed");
    assert_eq!(marks_of(&got).map(|m| m.1), Some(None));
    die(&mut s);
    assert!(!said(&drain(l), "You could not wake"), "told once: it has no home now");
}

/// The review: a bed on a world whose ground is not in yet (after a restart) is not forgotten: that world loads while the ape lies dead, and one
/// that wakes before it is in wakes at the start, told so, its home kept.
#[test]
fn a_bed_on_a_world_not_loaded_yet_stays_home_and_its_world_loads_at_the_death() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let mars = s.world.bodies.iter().position(|b| b.name == "Mars").unwrap();
    assert!(!s.world.loaded(mars), "a stub");
    let bed = Block { body: mars as u16, ..s.world.block_at(s.world.bodies[mars].stand_point(DVec3::Y)) };
    s.clients[0].marks.home = Some(bed);
    // nothing loads (as if the map took long)
    s.loads.replaying = true;
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    drain(&l);
    l.send(ToServer::Respawn);
    s.tick();
    let told: Vec<String> = drain(&l).iter().filter_map(|m| m.told()).collect();
    assert!(told.iter().any(|t| t.contains("Your bed on Mars was still loading")), "{told:?}");
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].marks.home == Some(bed), "awake, its home kept");
    // the next death loads it, and it wakes there
    s.loads.replaying = false;
    l.send(ToServer::Chat("/hurt 40".into()));
    for _ in 0..6000 {
        s.tick();
        if s.world.loaded(mars) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(s.world.loaded(mars), "the dead one's bed loads its world");
    let bed = s.world.block_at(s.world.bodies[mars].stand_point(DVec3::Y));
    s.world.set_block(bed, BLOCKS.id("bed"));
    for z in 1..4 {
        s.world.set_block(Block { pos: bed.pos + glam::IVec3::Z * z, ..bed }, AIR);
    }
    assert!(vitals::sleeping_place(&s.world, bed), "a bed one can lie on");
    // (in a room that keeps air, else none wakes there)
    s.world.rooms.extend((1..4).map(|z| Block { pos: bed.pos + glam::IVec3::Z * z, ..bed }));
    s.clients[0].marks.home = Some(bed);
    l.send(ToServer::Respawn);
    s.tick();
    assert!(s.clients[0].vitals.dead.is_none() && s.world.frame_at(s.clients[0].phys.pos) == mars, "it wakes on Mars");
}

/// The review: the death mark follows its pile. Dug under, the pile falls and the mark is on its new cell; once
/// it is taken, another's item dropped in the old cell does not bring the mark back.
#[test]
fn the_death_mark_follows_its_pile_down_and_goes_when_it_is_taken() {
    let (mut s, links) = server_with(2);
    let (l, other) = (&links[0], &links[1]);
    l.send(ToServer::hello("ape".into()));
    other.send(ToServer::hello("other".into()));
    l.send(ToServer::Input(Input::default()));
    other.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let land = dirs().find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = centre + land * (b.height(land) + 0.1);
    // (it carries five logs only: one pile; the other stands far off, at the spawn)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give oak_log 5".into()));
    s.tick();
    let carried = counted(s.clients[0].slots.iter());
    let log = *carried.keys().next().unwrap();
    l.send(ToServer::Chat("/hurt 40".into()));
    (s.clients[0].phys.pos, s.clients[0].phys.vel) = (ground, DVec3::ZERO);
    s.tick();
    l.send(ToServer::Respawn);
    s.tick();
    // its loose stacks settled where it died (ADR 0341): the mark on their cells
    wait(&mut s, 2.0);
    let ids: Vec<u32> = loose_at(&s).iter().map(|l| l.0).collect();
    assert_eq!(counted(lying(&s).iter()), carried);
    let cells = s.cells_of(&ids);
    let pile = cells[0];
    assert_eq!(s.clients[0].marks.death, cells);
    // dug under (and the bodies woken, as the tick does for a dug cell): two cells down
    for k in 1..=2 {
        for c in &cells {
            for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
                let under = Block { pos: c.pos + glam::IVec3::new(dx, dy, -k), ..*c };
                s.world.set_block(under, AIR);
                let mut r = std::mem::take(&mut s.world.rigid);
                r.wake_near(&s.world, under);
                s.world.rigid = r;
            }
        }
    }
    drain(l);
    wait(&mut s, 3.0);
    let fell = s.cells_of(&ids);
    assert!(fell.iter().all(|c| c.pos.z == pile.pos.z - 2), "the stacks fell two cells: {fell:?} from {pile:?}");
    assert_eq!(marks_of(&drain(l)).map(|m| m.0), Some(Some(fell[0])), "the mark went with it");
    let fell = fell[0];
    // taken by the other, then the other drops a thing in the old and the new cell: no stale mark
    for _ in 0..3 * TICK_HZ as usize {
        let Some(at) = ids.iter().find_map(|id| s.world.rigid.get(*id)).map(|b| b.pos) else { break };
        (s.clients[1].phys.pos, s.clients[1].phys.vel) = (at, DVec3::ZERO);
        s.tick();
    }
    wait(&mut s, 1.0);
    assert!(lying(&s).is_empty() && s.clients[0].marks.death.is_empty(), "taken: the mark goes");
    s.clients[1].phys.pos = s.spawn();
    s.lay(fell, vec![Stack::new(log, 1)], (0, 0));
    s.lay(pile, vec![Stack::new(log, 1)], (0, 0));
    *s.item_made.entry(log).or_default() += 2;
    wait(&mut s, 1.0);
    assert!(s.clients[0].marks.death.is_empty(), "another's pile in its cell does not keep the mark");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The review: what is in a workbench's grid when the ape dies goes into its pile, and an ape that leaves
/// while dead keeps its things until it comes back and respawns: nothing lost, nothing doubled.
#[test]
fn a_death_with_the_grid_full_and_a_leave_while_dead_lose_and_double_nothing() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let join = |s: &mut Server| {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello("ape".into()));
        c.send(ToServer::Input(Input::default()));
        s.tick();
        c
    };
    let l = join(&mut s);
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give oak_log 4".into()));
    s.tick();
    // the logs into a grid cell (as a workbench's window holds them)
    let k = s.clients[0].slots.iter().position(Option::is_some).unwrap();
    s.clients[0].slots[items::CRAFT_AT + 2] = s.clients[0].slots[k].take();
    let all = counted(s.clients[0].slots.iter());
    assert_eq!(all.values().sum::<u32>(), 4);
    // (it dies on land away from the spawn, where the respawned ape would pick its pile up at once)
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let land = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) > sea + 6.0 && (*d - DVec3::Y).length() > 0.2).expect("land");
    let ground = b.centre + land * (b.height(land) + 0.1);
    l.send(ToServer::Chat("/hurt 40".into()));
    (s.clients[0].phys.pos, s.clients[0].phys.vel) = (ground, DVec3::ZERO);
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some() && s.item_ledger().is_empty());
    // gone while dead: kept with its name, still dead, ledger exact
    drop(l);
    s.tick();
    s.tick();
    assert!(s.clients.is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let l = join(&mut s);
    assert!(s.clients[0].vitals.dead.is_some(), "back, still dead");
    // (what it got on joining again, before its name, was laid at its feet: it is in `before`)
    let before = counted(lying(&s).iter());
    l.send(ToServer::Respawn);
    s.tick();
    let after = counted(lying(&s).iter());
    let laid: std::collections::BTreeMap<u16, u32> = after.iter().map(|(k, n)| (*k, n - before.get(k).copied().unwrap_or(0))).filter(|(_, n)| *n > 0).collect();
    assert_eq!(laid, all, "the pile holds all of it, the grid's too");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Creative loses nothing (needs.md): held under the sea it does not drown, so it never leaves a pile.
#[test]
fn creative_never_dies_so_never_leaves_a_pile() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    let b = &s.world.bodies[0];
    let (sea, centre) = (b.layer_r(b.sea.unwrap()), b.centre);
    let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let deep = centre + d * (b.height(d) + 0.1);
    let slots = s.clients[0].slots.clone();
    for _ in 0..(60.0 * TICK_HZ) as u32 {
        (s.clients[0].phys.pos, s.clients[0].phys.vel) = (deep, DVec3::ZERO);
        s.tick();
    }
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].slots == slots && lying(&s).is_empty());
}

/// `ToClient::Marks` keeps its tag on the wire: 24 (21 when it was appended after `Fires`; three variants were
/// since put before it, 2026-11-28: a new variant goes last, or this test moves with it on purpose).
#[test]
fn the_marks_message_keeps_its_tag() {
    let at = Block { body: 0, face: 2, pos: glam::IVec3::new(1, 2, 3) };
    assert_eq!(postcard::to_allocvec(&ToClient::Marks { death: Some(at), home: None }).unwrap(), vec![24, 1, 0, 2, 2, 4, 6, 0]);
}

/// A bed (the developer, 2026-11-28): lying on it, `/sleep <hours>` moves the clock on that many hours once more than
/// half the players say yes, as a time warp over `SLEEP_S` (so the world goes on through the night); one player alone
/// sleeps at once; off a bed, or a second yes, does nothing.
#[test]
fn a_bed_sleeps_the_hours_more_than_half_the_players_vote_for() {
    let (mut s, links) = server_with(3);
    s.admin_all = false;
    let (pole, under) = on_land(&s);
    links.iter().for_each(|l| l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
    s.tick();
    let bed = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
        s.world.set_block(Block { pos: bed.pos + glam::IVec3::new(di, dj, dl), ..bed }, AIR);
    }
    s.world.set_block(bed, BLOCKS.id("bed"));
    let said = |l: &Link<ToServer, ToClient>, what: &str| drain(l).iter().any(|m| m.told().is_some_and(|t| t.contains(what)));
    links[1].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    assert!(said(&links[1], "lie on a bed"), "off a bed");
    let stood = s.clients[0].phys.pos;
    links[0].send(ToServer::Use(bed));
    s.tick();
    assert!(s.clients[0].seat.is_some() && s.clients[0].marks.home == Some(bed), "lying on it, and it wakes there");
    let t0 = s.world.time;
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    assert!(said(&links[2], "/sleep yes"), "the others are asked");
    assert!(s.world.time - t0 < 1.0, "one yes of three is not more than half");
    links[0].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(s.world.time - t0 < 1.0, "a second yes from the same player counts once");
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    // (a sleep is a time warp, not a jump of the clock: the crops, the snow and the air go on through it)
    let hours = 8.0 / 24.0 * sky::DAY;
    assert!(s.warp > 1 && s.world.time - t0 < hours, "two of three: the hours pass warped ({}x), not at once", s.warp);
    wait(&mut s, commands::SLEEP_S as f32 + 1.0);
    let slept = s.world.time - t0;
    // (landed on the hour, then the wait's last real second or so at 1x)
    assert!((0.0..2.0).contains(&(slept - hours)) && s.warp == 1, "eight hours on, the warp back: {slept} s, {}x", s.warp);
    assert!(said(&links[2], "slept 8 hours"));
    assert!(s.clients[0].seat.is_none(), "the hours over, it is up");
    assert!(s.clients[0].phys.pos.distance(stood) < 0.2, "where it stood before it lay down");
    links[0].send(ToServer::Use(bed));
    s.tick();
    links[2].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(said(&links[2], "no sleep to vote on"), "the vote is over");
    // (the review) a /timewarp in a sleep ends it, the warp asked stays; a /time set ends it, the warp before back
    s.admin_all = true;
    for (say, warp) in [("/timewarp 3", 3), ("/time set 10", 3)] {
        links[0].send(ToServer::Chat("/sleep 8".into()));
        s.tick();
        links[1].send(ToServer::Chat("/sleep yes".into()));
        s.tick();
        assert!(s.warp > 3, "sleeping");
        links[0].send(ToServer::Chat(say.into()));
        s.tick();
        wait(&mut s, commands::SLEEP_S as f32 + 1.0);
        assert_eq!(s.warp, warp, "{say} woke the sleep");
    }
    (s.warp, s.admin_all) = (1, false);
    // (bugs/2026-11-30_18-47-46) waking, off the bed before the hours are up, ends the warp at once
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(s.warp > 1, "sleeping");
    let t2 = s.world.time;
    s.clients[0].seat = None;
    s.tick();
    assert!(s.warp == 1 && s.sleeping.is_none() && s.world.time - t2 < hours / 2.0, "woke: {}x", s.warp);
    links[0].send(ToServer::Use(bed));
    s.tick();
    // (a sleep asked, then the asker off the bed: a yes after it sleeps nothing)
    links[0].send(ToServer::Chat("/sleep 8".into()));
    s.tick();
    s.clients[0].seat = None;
    let t1 = s.world.time;
    links[1].send(ToServer::Chat("/sleep yes".into()));
    s.tick();
    assert!(said(&links[1], "no sleep to vote on") && s.world.time - t1 < 1.0, "the asker left the bed");
}

/// Two who want the same chair or bed: the first keeps it, the second is told; both halves of a bed are one bed. Up
/// again, it is free.
#[test]
fn a_chair_or_a_bed_holds_one_player() {
    for name in ["chair", "bed"] {
        let (mut s, links) = server_with(2);
        let (pole, under) = on_land(&s);
        links.iter().for_each(|l| l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
        s.tick();
        let at = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
        for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
            s.world.set_block(Block { pos: at.pos + glam::IVec3::new(di, dj, dl), ..at }, AIR);
        }
        s.world.set_block(at, BLOCKS.id(name));
        links[0].send(ToServer::Use(at));
        s.tick();
        assert!(s.clients[0].seat.is_some(), "{name}: the first sits");
        drain(&links[1]);
        links[1].send(ToServer::Use(at));
        s.tick();
        assert!(s.clients[1].seat.is_none(), "{name}: two in one: {:?}", s.clients.iter().map(|c| c.seat).collect::<Vec<_>>());
        assert!(drain(&links[1]).iter().any(|m| m.told().is_some_and(|t| t.contains("Somebody is in it"))), "{name}: told why");
        // (used again by who sits there: still seated)
        links[0].send(ToServer::Use(at));
        s.tick();
        assert!(s.clients[0].seat.is_some(), "{name}");
        s.clients[0].seat = None;
        links[1].send(ToServer::Use(at));
        s.tick();
        assert!(s.clients[1].seat.is_some(), "{name}: free again");
        // (and once who sat there flies about as a spectator)
        s.admin_all = true;
        links[1].send(ToServer::Chat("/playmode spectator".into()));
        s.tick();
        links[0].send(ToServer::Use(at));
        s.tick();
        assert!(s.clients[0].seat.is_some(), "{name}: a spectator holds none");
    }
}

/// Two friends who both lie down and both pick their hours (nobody types a yes): they agree, and sleep the fewer of the two. The first up
/// again, its yes is gone.
#[test]
fn two_who_both_ask_to_sleep_do() {
    let (mut s, links) = server_with(3);
    s.admin_all = false;
    let (pole, under) = on_land(&s);
    links.iter().for_each(|l| l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
    s.tick();
    let beds = [2, -2].map(|i| Block { pos: under.pos + glam::IVec3::new(i, 0, 1), ..under });
    for bed in beds {
        for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
            s.world.set_block(Block { pos: bed.pos + glam::IVec3::new(di, dj, dl), ..bed }, AIR);
        }
        s.world.set_block(bed, BLOCKS.id("bed"));
    }
    let ask = |s: &mut Server, i: usize, say: &str| {
        links[i].send(ToServer::Chat(say.into()));
        s.tick();
    };
    let lie = |s: &mut Server| {
        (0..2).for_each(|i| links[i].send(ToServer::Use(beds[i])));
        s.tick();
        assert!(s.clients[..2].iter().all(|c| c.seat.is_some()), "both lie down");
    };
    lie(&mut s);
    ask(&mut s, 0, "/sleep 8");
    // (thought better of it: its own new number)
    ask(&mut s, 0, "/sleep 9");
    assert!(s.sleeping.is_none(), "one of three");
    ask(&mut s, 1, "/sleep 6");
    assert_eq!(s.sleeping.map(|v| v.1), Some(6), "two of three want to sleep");
    s.clients[..2].iter_mut().for_each(|c| c.seat = None);
    s.tick();
    lie(&mut s);
    ask(&mut s, 0, "/sleep 8");
    s.clients[0].seat = None;
    ask(&mut s, 1, "/sleep 6");
    assert!(s.sleeping.is_none(), "the first no longer wants to");
    ask(&mut s, 2, "/sleep yes");
    assert_eq!(s.sleeping.map(|v| v.1), Some(6));
}

/// Of six, two lie down and ask. The first gets up: the second's question still stands, with its own hours, and a yes to the first's fewer hours is
/// none to those. The yes of one who left counts for nothing, and the next to ask is heard.
#[test]
fn a_sleep_asked_for_outlives_who_asked_first() {
    let (mut s, links) = server_with(6);
    let (pole, under) = on_land(&s);
    links.iter().for_each(|l| l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
    s.tick();
    let beds = [2, -2].map(|i| Block { pos: under.pos + glam::IVec3::new(i, 0, 1), ..under });
    for bed in beds {
        for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
            s.world.set_block(Block { pos: bed.pos + glam::IVec3::new(di, dj, dl), ..bed }, AIR);
        }
        s.world.set_block(bed, BLOCKS.id("bed"));
    }
    (0..2).for_each(|i| links[i].send(ToServer::Use(beds[i])));
    s.tick();
    let ask = |s: &mut Server, i: usize, say: &str| {
        links.iter().for_each(|l| drop(drain(l)));
        links[i].send(ToServer::Chat(say.into()));
        s.tick();
    };
    ask(&mut s, 0, "/sleep 4");
    ask(&mut s, 2, "/sleep yes");
    ask(&mut s, 1, "/sleep 7");
    // (a slip of the finger ends no vote)
    ask(&mut s, 1, "/sleep 99");
    ask(&mut s, 1, "/sleep");
    s.clients[0].seat = None;
    ask(&mut s, 3, "/sleep yes");
    assert!(drain(&links[3]).iter().any(|m| m.told().is_some_and(|t| t.contains("2 of 6 say yes"))), "the second's stands, without the yes to 4");
    ask(&mut s, 2, "/sleep yes");
    ask(&mut s, 4, "/sleep yes");
    assert_eq!(s.sleeping.map(|v| v.1), Some(7));
    s.sleeping = None;
    // three of six, two of whom leave: two of four are not enough, and it is asked aloud
    ask(&mut s, 1, "/sleep 7");
    ask(&mut s, 4, "/sleep yes");
    ask(&mut s, 5, "/sleep yes");
    s.clients.truncate(4);
    links[0].send(ToServer::Use(beds[0]));
    ask(&mut s, 0, "/sleep 8");
    assert!(s.sleeping.is_none() && drain(&links[3]).iter().any(|m| m.told().is_some_and(|t| t.contains("wants to sleep"))));
}

/// Who watches as a spectator, is dead or still loads has no say in a sleep and holds nobody up; nor does one who leaves or dies while it is asked.
#[test]
fn only_who_plays_counts_in_a_sleep() {
    let (mut s, links) = server_with(5);
    let (pole, under) = on_land(&s);
    // (the fifth's game still loads: no step of it yet)
    links[..4].iter().for_each(|l| l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
    s.tick();
    let bed = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
        s.world.set_block(Block { pos: bed.pos + glam::IVec3::new(di, dj, dl), ..bed }, AIR);
    }
    s.world.set_block(bed, BLOCKS.id("bed"));
    let told = |l: &Link<ToServer, ToClient>, what: &str| drain(l).iter().any(|m| m.told().is_some_and(|t| t.contains(what)));
    let ask = |s: &mut Server, i: usize, say: &str| {
        links.iter().for_each(|l| drop(drain(l)));
        links[i].send(ToServer::Chat(say.into()));
        s.tick();
    };
    ask(&mut s, 1, "/playmode spectator");
    links[0].send(ToServer::Use(bed));
    s.tick();
    ask(&mut s, 0, "/sleep 8");
    assert!(told(&links[0], "1 of 3 say yes"), "the spectator and the one loading are not of them");
    ask(&mut s, 1, "/sleep yes");
    assert!(told(&links[1], "only who is alive"));
    s.tick();
    assert!(s.sleeping.is_none());
    s.clients[2].vitals.dead = Some("fell".into());
    s.tick();
    assert!(s.sleeping.is_none(), "one of two");
    links.iter().for_each(|l| drop(drain(l)));
    s.clients[3].vitals.dead = Some("fell".into());
    // (what is asked in that same tick finds it begun, and opens no second vote)
    assert_eq!(s.order(0, "sleep 6", &mut Vec::new()), "");
    assert_eq!(s.sleeping.map(|v| v.1), Some(8), "the only one left who plays sleeps");
    assert!(s.sleep_vote.is_empty(), "nothing is asked any more");
    s.tick();
    assert!(told(&links[1], "sleeping 8 hours"), "everybody is told");
}

/// A dose of radiation, a cold body and a short breath are there again after leaving and joining, after a takeover and after a load; a save without them
/// (this morning's release) gives everybody a fresh body, and one of nonsense too.
#[test]
fn joining_again_cures_nothing() {
    use engine::{radiation::Dose, vitals::{Breath, Core}};
    let ill = (Breath { left: 7.5, clock: 3 }, Core { c: 33.5, clock: 11 }, Dose { msv: 2400.0, clock: 5 });
    let at = |s: &Server| s.clients.iter().find(|c| c.player.name == "ann").map(|c| (c.breath, c.core, c.dose)).unwrap();
    let join = |tx: &std::sync::mpsc::Sender<Link<ToClient, ToServer>>, s: &mut Server| {
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ann".into()));
        s.tick();
        l
    };
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let l = join(&tx, &mut s);
    let set = |s: &mut Server| (s.clients[0].breath, s.clients[0].core, s.clients[0].dose) = ill;
    set(&mut s);
    // (saved while playing)
    let playing = s.snapshot().to_bytes();
    drop(l);
    s.tick();
    assert!(s.clients.is_empty());
    let away = s.snapshot().to_bytes();
    let _l = join(&tx, &mut s);
    assert_eq!(at(&s), ill, "left and back");
    // (a lost connection, taken over)
    (0..GHOST_TICKS).for_each(|_| s.tick());
    let _l2 = join(&tx, &mut s);
    assert_eq!((s.clients.len(), at(&s)), (1, ill), "taken over");
    for (bytes, what) in [(playing, "saved while playing"), (away, "saved while away")] {
        let (tx, rx) = channel();
        let mut b = Server::from_save(Save::from_bytes(&bytes).unwrap(), rx);
        let _l = join(&tx, &mut b);
        assert_eq!(at(&b), ill, "{what}");
        for taken in [Vec::new(), vec![("ann".to_string(), (ill.0, Core { c: f64::NAN, clock: 0 }, ill.2))]] {
            let (tx, rx) = channel();
            let mut b = Server::from_save(Save { taken, ..Save::from_bytes(&bytes).unwrap() }, rx);
            let _l = join(&tx, &mut b);
            assert_eq!(at(&b), Default::default(), "{what}, without");
        }
    }
}

/// The world's rules (`engine::rules`): an admin's, told to all and saved; by them one keeps its things at a death, never hungers and falls unhurt.
#[test]
fn the_worlds_rules_let_one_keep_its_things_fast_and_fall() {
    use engine::rules::Rule;
    let (mut s, links) = server_with(2);
    links[0].send(ToServer::hello("ape".into()));
    links[1].send(ToServer::hello("other".into()));
    s.tick();
    links[0].send(ToServer::Chat("/playmode survival".into()));
    links[0].send(ToServer::Chat("/give oak_log 5".into()));
    s.tick();
    // an operator's to set
    s.admin_all = false;
    links[0].send(ToServer::Rule(Rule::Keep, true));
    s.tick();
    assert!(!s.rules.has(Rule::Keep));
    s.admin_all = true;
    links.iter().for_each(|l| drop(drain(l)));
    for r in engine::rules::ALL {
        links[0].send(ToServer::Rule(r, true));
    }
    s.tick();
    assert!(drain(&links[1]).into_iter().any(|m| matches!(m, ToClient::Rules(r) if r == s.rules)), "the others hear of it");
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(engine::rules::ALL.iter().all(|r| back.rules.has(*r)));
    // (something still in the crafting grid is kept as well)
    s.clients[0].slots[items::CRAFT_AT] = Some(Stack::new(ITEMS.named("oak log").unwrap(), 1));
    // dead and awake again with all of it, no heap left and none marked
    let had = s.clients[0].slots.clone();
    let lay = lying(&s).len();
    links[0].send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some());
    links[0].send(ToServer::Respawn);
    s.tick();
    assert!(s.clients[0].vitals.dead.is_none());
    assert_eq!((counted(s.clients[0].slots.iter()), lying(&s).len()), (counted(had.iter()), lay));
    assert!(s.clients[0].slots[items::CRAFT_AT].is_none(), "put away where it woke");
    assert!(s.clients[0].marks.death.is_empty());
    // a fall from 40 m and an empty stomach
    let falls = |s: &mut Server| {
        let p = s.clients[0].phys.pos;
        let up = phys::up(&s.world, p);
        (s.clients[0].phys.pos, s.clients[0].phys.vel) = (p + up * 40.0, DVec3::ZERO);
        s.clients[0].vitals.hunger = 1.0;
        links[0].send(ToServer::Input(Input::default()));
        (0..8 * TICK_HZ as u32).for_each(|_| s.tick());
    };
    falls(&mut s);
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health == vitals::MAX, "{:?}", s.clients[0].vitals);
    assert_eq!(s.clients[0].vitals.hunger, vitals::MAX as f64);
    // (without them the same fall kills, and all of it lies there)
    for r in engine::rules::ALL {
        links[0].send(ToServer::Rule(r, false));
    }
    falls(&mut s);
    assert!(s.clients[0].vitals.dead.is_some() && s.clients[0].vitals.hunger <= 1.0);
    links[0].send(ToServer::Respawn);
    s.tick();
    assert_ne!(s.clients[0].slots, had);
}
