//! Rare finds (`finds`): each kind lies where its mark says, can be reached, and leaves the ground as it was.
use super::*;
use crate::finds::{File, Now};
use engine::finds::{Kind, Told, FINDS};
use engine::journal::{State, JOURNAL};

/// A baked home and a player in creative on a dry, open place of it.
fn home() -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let w = World::baked_lazy(768, engine::bodies::moon_columns(768), 5, 1.0, engine::world::GENERATION, true);
    let mut s = Server::with_world(w, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    c.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    (s, c)
}

fn now(s: &Server) -> Option<&Now> {
    s.finds.file.now.as_ref()
}

fn run(s: &mut Server, c: &Link<ToServer, ToClient>, secs: usize) -> Vec<ToClient> {
    let mut got = Vec::new();
    for _ in 0..secs * TICK_HZ as usize {
        c.send(ToServer::Input(Input::default()));
        s.tick();
        got.extend(drain(c));
    }
    got
}

/// Asks for one and runs until it lies there (a meteorite has to land).
fn ask(s: &mut Server, c: &Link<ToServer, ToClient>, kind: &str) -> Vec<ToClient> {
    c.send(ToServer::Chat(format!("/find {kind}")));
    let mut got = Vec::new();
    for _ in 0..80 {
        got.extend(run(s, c, 1));
        if now(s).is_some_and(|n| n.due == 0) {
            break;
        }
    }
    assert!(now(s).is_some_and(|n| n.due == 0), "no {kind}: {:?}", got.iter().filter_map(|m| m.told()).collect::<Vec<_>>());
    got
}

#[test]
fn each_kind_comes_is_told_and_goes_without_a_trace() {
    let (mut s, c) = home();
    for (word, kind) in [("vein", Kind::Vein), ("hollow", Kind::Hollow), ("meteorite", Kind::Meteorite)] {
        let got = ask(&mut s, &c, word);
        let cards: Vec<_> = got.iter().filter_map(|m| if let ToClient::Notice(n) = m { (n.about == "find").then_some(n) } else { None }).collect();
        assert!(cards.len() == 1 && !got.iter().any(|m| matches!(m, ToClient::Notice(n) if n.about == "meteorite")) && cards[0].title.chars().count() <= engine::notice::TITLE && cards[0].todo.chars().count() <= engine::notice::TODO, "{cards:?}");
        let told: Vec<Told> = got.iter().filter_map(|m| if let ToClient::Find(Some(t)) = m { Some(*t) } else { None }).collect();
        assert!(told.iter().all(|t| t.kind == kind) && !told.is_empty());
        let n = now(&s).unwrap().clone();
        let far = s.world.block_centre(n.told.at).distance(s.clients[0].phys.pos);
        assert!((100.0..FINDS.far_m[1] * 1.3).contains(&far), "{word} {far}");
        assert!(!n.prize.is_empty() && n.prize.iter().all(|(b, m)| s.world.block(*b) == *m && *m != AIR), "{word}");
        // nothing runs into it, no water rises in it
        run(&mut s, &c, 20);
        for (b, m, _) in &n.cells {
            assert!(s.world.block(*b) == *m, "{word}: {:?} was {m}, is {}", b.pos - n.told.at.pos, s.world.block(*b));
            assert!(s.world.fluid_at(s.world.block_centre(*b)).is_none(), "{word} is wet");
        }
        // its time is up, nobody near
        s.finds.file.now.as_mut().unwrap().told.left = 1;
        let got = run(&mut s, &c, 2);
        assert!(now(&s).is_none() && got.iter().any(|m| matches!(m, ToClient::Find(None))), "{word}");
        let iron = BLOCKS.id("meteoric iron");
        for (b, _, was) in &n.cells {
            assert_eq!(s.world.block(*b), if kind == Kind::Meteorite { iron } else { *was }, "{word}");
        }
        run(&mut s, &c, 5);
        assert!(kind == Kind::Meteorite || n.cells.iter().all(|(b, _, was)| s.world.block(*b) == *was), "{word}: what was put back stays put");
    }
}

/// From the open one walks down into a hollow a step a cell, head free, to its floor, on every one of many places.
#[test]
fn a_hollow_can_be_walked_into() {
    let (mut s, c) = home();
    for _ in 0..4 {
        ask(&mut s, &c, "hollow");
        let n = now(&s).unwrap().clone();
        let free = |b: Block| !BLOCKS.solid(s.world.block(b));
        let stand = |b: Block| free(b) && free(Block { pos: b.pos + glam::IVec3::Z, ..b }) && !free(Block { pos: b.pos - glam::IVec3::Z, ..b });
        // out from the floor under its mark, a step up or down at a time
        let low = n.cells.iter().filter(|c| free(c.0)).map(|c| c.0.pos.z).min().unwrap();
        let floor = n.cells.iter().map(|c| c.0).find(|b| b.pos.z == low && stand(*b)).expect("a floor");
        let (mut seen, mut next) = (std::collections::HashSet::from([floor.pos]), vec![floor]);
        let mut out = false;
        while let Some(b) = next.pop() {
            out |= s.world.air_over_ground(0, (s.world.block_centre(b) - s.world.bodies[0].centre).normalize()).pos.z <= b.pos.z && b.pos.z > floor.pos.z + 6;
            for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y] {
                for z in -1..=1 {
                    let q = Block { pos: b.pos + d + glam::IVec3::Z * z, ..b };
                    // (a jump up needs the room over one's head)
                    let room = z < 1 || free(Block { pos: b.pos + glam::IVec3::Z * 2, ..b });
                    if room && (q.pos - floor.pos).abs().max_element() < 30 && stand(q) && seen.insert(q.pos) {
                        next.push(q);
                    }
                }
            }
        }
        assert!(out, "no way out of the hollow at {:?}", n.told.at);
        assert!(n.prize.len() >= 4);
        for (b, _) in &n.prize {
            assert!(seen.iter().any(|p| (*p - b.pos).abs().element_sum() <= 3), "a diamond out of reach");
        }
    }
}

/// Taken whole it is over, and the ground stays as it was left; built at, it stays too.
#[test]
fn a_find_emptied_or_built_at_stays() {
    let (mut s, c) = home();
    ask(&mut s, &c, "vein");
    let n = now(&s).unwrap().clone();
    n.prize.iter().for_each(|(b, _)| s.world.set_block(*b, AIR));
    run(&mut s, &c, 2);
    assert!(now(&s).is_none() && n.cells.iter().all(|(b, ..)| s.world.block(*b) == AIR || !n.prize.iter().any(|p| p.0 == *b)));
    assert!(s.finds.file.wait.unwrap() as f64 >= FINDS.apart[0] * 60.0 - 3.0);
    ask(&mut s, &c, "vein");
    let n = now(&s).unwrap().clone();
    let chest = BLOCKS.id("chest");
    s.world.set_block(n.told.at, chest);
    s.finds.file.now.as_mut().unwrap().told.left = 1;
    run(&mut s, &c, 2);
    assert!(now(&s).is_none() && n.prize.iter().all(|(b, m)| s.world.block(*b) == *m) && s.world.block(n.told.at) == chest);
}

/// A torch set in a hollow keeps it open, as any block built there does.
#[test]
fn a_torch_keeps_a_hollow_open() {
    let (mut s, c) = home();
    ask(&mut s, &c, "hollow");
    let n = now(&s).unwrap().clone();
    let dug = n.cells.iter().find(|c| c.1 == AIR).unwrap().0;
    s.world.set_block(dug, BLOCKS.id("torch"));
    s.finds.file.now.as_mut().unwrap().told.left = 1;
    run(&mut s, &c, 2);
    assert!(now(&s).is_none() && s.finds.file.shut.is_empty());
    assert!(n.cells.iter().all(|(b, m, _)| *b == dug || s.world.block(*b) == *m));
}

/// Who comes to where a meteorite will land, or builds there, while it flies is spared; and it is told in one card.
#[test]
fn a_meteorite_strikes_nobody() {
    for built in [false, true] {
        let (mut s, c) = home();
        c.send(ToServer::Chat("/find meteorite".into()));
        for _ in 0..40 {
            run(&mut s, &c, 1);
            if now(&s).is_some() {
                break;
            }
        }
        let n = now(&s).expect("one coming").clone();
        assert!(n.due > 0);
        let side = Block { pos: n.told.at.pos + glam::IVec3::new(4, 0, 0), ..n.told.at };
        if built {
            s.world.set_block(side, BLOCKS.id("torch"));
        } else {
            s.put(0, s.world.block_centre(side), DVec3::X);
        }
        run(&mut s, &c, 36);
        assert!(now(&s).is_none(), "it broke up");
        assert!(BLOCKS.solid(s.world.block(Block { pos: n.told.at.pos - glam::IVec3::Z, ..n.told.at })), "no crater");
    }
}

/// A crater that opens late, its dig slow on a busy machine, still holds its star iron.
#[test]
fn a_late_crater_still_holds_its_star_iron() {
    let (mut s, c) = home();
    c.send(ToServer::Chat("/find meteorite".into()));
    for _ in 0..40 {
        run(&mut s, &c, 1);
        if now(&s).is_some() {
            break;
        }
    }
    let n = now(&s).expect("one coming").clone();
    s.meteors.clear();
    run(&mut s, &c, 45);
    assert!(now(&s).is_some(), "given up before its crater was open");
    s.world.set_block(Block { pos: n.told.at.pos - glam::IVec3::Z, ..n.told.at }, AIR);
    run(&mut s, &c, 2);
    let n = now(&s).expect("it lies there");
    assert!(n.due == 0 && !n.prize.is_empty());
}

/// One spared says nothing of the next; and one in flight as the server stopped is given up soon after the start.
#[test]
fn a_find_is_not_mistaken_for_the_last() {
    let (mut s, c) = home();
    s.finds.broke = true;
    ask(&mut s, &c, "meteorite");
    let n = now(&s).expect("it landed").clone();
    assert!(!n.prize.is_empty());
    let file = File { now: Some(Now { due: 540_000, ..n }), ..File::default() };
    assert_eq!(file.sound(|_| true).now.unwrap().due, 1, "the ticks begin anew");
}

/// Left behind on another world a find runs out there and the next comes; its ground is put back once that world is in.
#[test]
fn a_find_left_behind_holds_up_no_other() {
    let (mut s, c) = home();
    let start = s.clients[0].phys.pos;
    let i = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    if !s.world.loaded(i) {
        let b = s.world.loader(i).unwrap()().unwrap();
        s.world.put(i, b);
    }
    let at = s.world.air_over_ground(i, DVec3::new(0.3, 0.8, 0.52).normalize());
    s.put(0, s.world.block_centre(at), DVec3::X);
    ask(&mut s, &c, "vein");
    let n = now(&s).unwrap().clone();
    s.put(0, start, DVec3::X);
    s.finds.file.now.as_mut().unwrap().told.left = 3;
    run(&mut s, &c, 5);
    assert!(now(&s).is_none() && s.finds.file.wait.is_some());
    if s.world.loaded(i) {
        assert!(s.finds.file.shut.is_empty() && n.cells.iter().all(|(b, _, was)| s.world.block(*b) == *was));
    } else {
        assert_eq!(s.finds.file.shut.len(), 1);
    }
}

/// Its time is up and a player stands in it: it waits for them to leave.
#[test]
fn a_find_never_shuts_on_a_player() {
    let (mut s, c) = home();
    ask(&mut s, &c, "hollow");
    let n = now(&s).unwrap().clone();
    let start = s.clients[0].phys.pos;
    s.put(0, s.world.block_centre(n.told.at), DVec3::X);
    s.finds.file.now.as_mut().unwrap().told.left = 1;
    run(&mut s, &c, 3);
    assert!(now(&s).is_some_and(|n| n.told.left == 0));
    s.put(0, start, DVec3::X);
    run(&mut s, &c, 2);
    assert!(now(&s).is_none());
}

/// One comes by itself to who has a pick for it, after the wait, and to nobody before; the save keeps it.
#[test]
fn one_comes_by_itself_and_is_saved() {
    let (mut s, c) = home();
    s.finds.file.wait = Some(2);
    run(&mut s, &c, 5);
    assert!(now(&s).is_none() && s.finds.file.wait == Some(2), "no copper pick yet: its wait stands still");
    s.clients[0].journal[JOURNAL.index(&FINDS.after).unwrap()] = State::Known;
    for _ in 0..60 {
        run(&mut s, &c, 1);
        if now(&s).is_some() {
            break;
        }
    }
    let n = now(&s).expect("a find").clone();
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.finds.file, File { wait: s.finds.file.wait, made: 1, last: Some(n.told.kind), now: Some(Now { due: n.due.min(1), ..n.clone() }), shut: Vec::new() });
    // a damaged part names no cell that is not there
    let off = Block { body: 200, ..n.told.at };
    let bad = File { now: Some(Now { cells: vec![(off, 1, 1)], ..n.clone() }), shut: vec![Now { told: Told { at: off, ..n.told }, ..n }], ..File::default() };
    assert_eq!(bad.sound(|b| s.exists(b)), File::default());
}

/// Every world with ground has finds: a vein of its own ore among them.
#[test]
fn other_worlds_have_them_too() {
    let (mut s, c) = home();
    for name in ["Luna", "Mars"] {
        let i = s.world.rows.iter().position(|r| r.name == name).unwrap();
        if !s.world.loaded(i) {
            let b = s.world.loader(i).unwrap()().unwrap();
            s.world.put(i, b);
        }
        let at = s.world.air_over_ground(i, DVec3::new(0.3, 0.8, 0.52).normalize());
        s.put(0, s.world.block_centre(at), DVec3::X);
        for kind in ["vein", "hollow", "meteorite"] {
            ask(&mut s, &c, kind);
            assert_eq!(now(&s).unwrap().told.at.body as usize, i, "{name} {kind}");
        }
    }
}
