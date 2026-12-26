use super::*;

/// A survival player (ADR 0047, 0074): dirt dug falls to the ground as a pile where it was, and walking over
/// it picks it up; a pile left lying falls when its floor is dug. The items' ledger holds throughout.
#[test]
fn a_dug_block_falls_as_a_pile_and_walking_over_it_picks_it_up() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    // two dirt blocks under the first, so the pile has something to fall through later
    let below = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(below, BLOCKS.id("dirt"));
    let one = Shape::one(dirt);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let need = edit::dig_time(&s.world, &one);
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    let d = BLOCKS.id("dirt");
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert_eq!(loose_in(&got), vec![Stack::new(d, 1)], "the dirt is let go as a loose stack");
    wait(&mut s, 1.0);
    assert_eq!(loose_at(&s).iter().map(|l| (l.1, l.2)).collect::<Vec<_>>(), vec![(dirt, Stack::new(d, 1))], "it lies where the block was");
    assert_eq!((items::count(&s.clients[0].slots, d), s.item_ledger()), (0, vec![]), "2 m down: not picked up yet");
    // the floor under it dug (creative, so no second pile): it falls a block
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(below), material: AIR, put: None });
    wait(&mut s, 2.0);
    let id = loose_at(&s)[0].0;
    assert_eq!(loose_at(&s), vec![(id, below, Stack::new(d, 1))], "it fell a block");
    drain(l);
    // the player comes down onto it: taken
    l.send(ToServer::Move { pos: s.world.block_centre(below).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let got = drain(l);
    let gone = got.iter().any(|m| matches!(m, ToClient::Rigid { gone, .. } if gone.contains(&id)));
    assert_eq!((invs(&got).last().cloned(), gone), (Some(vec![(d, 1)]), true), "{got:?}");
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty());
}

/// The move message (ADR 0074): within the slots, onto the ground ahead and back, refused for creative's grid in
/// survival, for a pile out of reach and for a pack taken off while its rows hold things.
#[test]
fn moves_follow_the_rule_and_a_refused_one_changes_nothing() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/give snow 70".into()));
    s.tick();
    let stone = BLOCKS.id("snow");
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, 1), (Holder::Ape, 4), 3));
    l.send(mv(2, (Holder::Ape, 0), (Holder::Grid, 0), 1));
    l.send(mv(3, (Holder::Grid, stone), (Holder::Ape, 5), 1));
    // past every slot (40 was before the crafting grid's cells took 37..45)
    l.send(mv(4, (Holder::Ape, 0), (Holder::Ape, items::SLOTS as u16), 1));
    s.tick();
    let got = drain(l);
    let done: Vec<bool> = got.iter().filter_map(|m| if let ToClient::Done { ok, .. } = m { Some(*ok) } else { None }).collect();
    assert_eq!(done, [true, false, false, false]);
    assert_eq!((s.clients[0].slots[1], s.clients[0].slots[4]), (Some(Stack::new(stone, 3)), Some(Stack::new(stone, 3))));
    // thrown: two metres ahead, not taken back at once, taken once its wait is over and the player is there
    l.send(mv(5, (Holder::Ape, 0), (Holder::Ground, 0), 10));
    s.tick();
    assert_eq!(items::count(&s.clients[0].slots, stone), 60);
    // (only the bodies stepped: the throw's wait does not pass)
    settle(&mut s, 2.0);
    let lie = loose_at(&s);
    let at = s.world.rigid.get(lie[0].0).unwrap().pos;
    // (it rolls on down a slope: only the way across counts, and loosely: a throw's scatter is seeded by the last bits of where it starts)
    let up = phys::up(&s.world, pole);
    let across = (at - pole - up * (at - pole).dot(up)).length();
    assert!(lie.len() == 1 && (1.0..8.0).contains(&across) && lie[0].2 == Stack::new(stone, 10), "{at} from {pole}");
    assert!(s.item_ledger().is_empty());
    // a loose stack is no holder (ADR 0341): a move out of its cell from 6 m off is refused
    l.send(ToServer::Move { pos: (at + (at - s.world.bodies[0].centre).normalize() * 6.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(mv(6, (Holder::Pile(lie[0].1), 0), (Holder::Ape, 8), 10));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 6, ok: false }));
    l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!(items::count(&s.clients[0].slots, stone), 60, "its own throw waits");
    wait(&mut s, 2.0);
    assert_eq!((items::count(&s.clients[0].slots, stone), lying(&s).len()), (70, 0));
    // a basket worn opens nine slots; off again while they hold things: refused
    l.send(ToServer::Chat("/give basket".into()));
    s.tick();
    let b = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named("basket").unwrap())).unwrap() as u16;
    l.send(mv(7, (Holder::Ape, b), (Holder::Ape, items::WORN as u16), 1));
    l.send(ToServer::Chat("/give snow 1000".into()));
    l.send(mv(8, (Holder::Ape, items::WORN as u16), (Holder::Ape, b), 1));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 7, ok: true }) && got.contains(&ToClient::Done { seq: 8, ok: false }));
    assert_eq!(items::count(&s.clients[0].slots, stone), 1070, "nine slots and nine more");
    assert_eq!(s.item_ledger(), vec![], "all given and held");
}

/// A held thing that is no block is put down (bugs/2026-11-26_14-45-48: a loose stone could not be put back): a
/// move from the hand to a pile in an air cell within reach makes that pile, which the player does not take back
/// while standing at it, only once it has stepped away and comes back.
#[test]
fn a_held_thing_is_put_down_as_a_pile() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let pole = phys::open_ground(&s.world, pole).unwrap();
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Chat("/give loose stone 2".into()));
    wait(&mut s, 1.0);
    drain(l);
    let rock = ITEMS.named("loose stone").unwrap();
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == rock)).unwrap() as u16;
    let feet = s.clients[0].phys.pos;
    let at = s.world.block_at(feet + t * 1.0 + up * 0.5);
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, k), to: (Holder::Pile(at), 0), n: 1 });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(items::count(&s.clients[0].slots, rock), 1);
    let lie = loose_at(&s);
    assert_eq!(lie.iter().map(|l| l.2).collect::<Vec<_>>(), vec![Stack::new(rock, 1)]);
    assert!(s.world.rigid.get(lie[0].0).unwrap().pos.distance(feet) < 2.0, "where it was put");
    wait(&mut s, 3.0);
    assert_eq!(items::count(&s.clients[0].slots, rock), 1, "not taken back while standing at it");
    // too far, or into a solid cell: refused
    let far = s.world.block_at(feet + t * 6.0 + up * 0.5);
    let under = s.world.block_at(feet - up * 3.0);
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, k), to: (Holder::Pile(far), 0), n: 1 });
    l.send(ToServer::Items { seq: 3, from: (Holder::Ape, k), to: (Holder::Pile(under), 0), n: 1 });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }) && got.contains(&ToClient::Done { seq: 3, ok: false }), "{got:?}");
    // away and back: taken
    l.send(ToServer::Move { pos: (feet - t * 6.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    l.send(ToServer::Move { pos: feet.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    wait(&mut s, 0.5);
    assert_eq!((items::count(&s.clients[0].slots, rock), lying(&s).len()), (2, 0));
    assert!(s.item_ledger().is_empty());
}

/// Creative's grid (ADR 0075): a click takes a stack of anything, a stack put back is gone; survival has none.
#[test]
fn creative_takes_from_the_grid_and_puts_back_into_nothing() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let lamp = BLOCKS.id("blue lamp");
    let pack = ITEMS.named("frame pack").unwrap();
    l.send(ToServer::Creative(true));
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Grid, lamp), (Holder::Ape, 2), 64));
    l.send(mv(2, (Holder::Grid, pack), (Holder::Ape, 3), 2));
    l.send(mv(3, (Holder::Grid, pack), (Holder::Ape, 3), 1));
    l.send(mv(4, (Holder::Ape, 2), (Holder::Grid, 0), 14));
    l.send(mv(5, (Holder::Grid, 0x7fff), (Holder::Ape, 4), 1));
    s.tick();
    let done: Vec<bool> = drain(l).iter().filter_map(|m| if let ToClient::Done { ok, .. } = m { Some(*ok) } else { None }).collect();
    assert_eq!(done, [true, false, true, true, false], "a pack stacks by one; no item 0x7fff");
    assert_eq!(held(&s.clients[0].slots), vec![(lamp, 50), (pack, 1)]);
    assert!(s.item_ledger().is_empty());
    l.send(ToServer::Creative(false));
    l.send(mv(6, (Holder::Grid, lamp), (Holder::Ape, 5), 1));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 6, ok: false }));
}

/// The crafting grid (ADR 0140): the pattern in its cells is taken as output, as many of n times as the cells and slots
/// allow; another recipe's name, an empty grid, or no room changes nothing. Creative crafts the same way.
#[test]
fn the_grid_makes_its_pattern_from_its_cells_or_nothing_changes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (head, stick, pick, flint) = (id("copper pick head"), id("stick"), id("copper pick"), id("flint"));
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    l.send(ToServer::Chat("/give stick 3".into()));
    s.tick();
    // the head above the sticks, in the 2 x 2's right column
    shift(&mut s, l, 0, items::CRAFT_AT + 1, 1);
    shift(&mut s, l, 1, items::CRAFT_AT + 4, 3);
    assert_eq!((s.clients[0].slots[items::CRAFT_AT + 1], s.clients[0].slots[items::CRAFT_AT + 4]), (Some(Stack::new(head, 1)), Some(Stack::new(stick, 3))));
    let craft = |s: &mut Server, recipe: &str, n: u16| {
        drain(l);
        l.send(ToServer::Craft { recipe: recipe.into(), n });
        s.tick();
        (held(&s.clients[0].slots), engine::recipes::grid(&s.clients[0].slots))
    };
    assert_eq!(craft(&mut s, "copper axe", 1).0, vec![], "the grid holds no axe: nothing");
    assert!(events(&drain(l)).is_empty(), "nothing made, no event");
    // three asked: one made (heads stack 1, ADR 0323), then the head's cell is empty
    let (got, cells) = craft(&mut s, "copper pick", 3);
    assert_eq!((got, cells[1], cells[4]), (vec![(pick, 1)], None, Some(stick)));
    assert_eq!(events(&drain(l)), vec![Event::Craft { recipe: "copper pick".into(), n: 1, by: s.clients[0].player.id }], "a craft is an event (ADR 0149)");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(craft(&mut s, "copper pick", 1).0, vec![(pick, 1)], "no head: nothing");
    // no room: every usable slot full
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == head)).unwrap();
    shift(&mut s, l, k, items::CRAFT_AT + 1, 1);
    for k in items::usable(&s.clients[0].slots.clone()) {
        if s.clients[0].slots[k].is_none() {
            s.clients[0].slots[k] = Some(Stack::new(flint, 16));
            *s.item_made.entry(flint).or_default() += 16;
        }
    }
    let full = s.clients[0].slots.clone();
    craft(&mut s, "copper pick", 1);
    assert_eq!(s.clients[0].slots, full, "no room: nothing");
    // creative alike, once room is made
    s.clients[0].slots[8] = None;
    *s.item_made.entry(flint).or_default() -= 16;
    l.send(ToServer::Creative(true));
    s.tick();
    assert!(craft(&mut s, "copper pick", 1).0.contains(&(pick, 2)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The workbench (ADR 0140): the grid's cells outside the 2 x 2 take nothing until the player uses
/// a workbench within `BENCH_REACH` (a use from too far, or of another block, opens nothing); there a pick is
/// made in the far column. Walking away puts the cells back into the pack and the far column refuses again.
#[test]
fn the_bench_cells_count_only_at_a_workbench() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let bench = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(bench, BLOCKS.id("workbench"));
    l.send(ToServer::Chat("/give copper_pick_head 1".into()));
    l.send(ToServer::Chat("/give stick 1".into()));
    s.tick();
    let far = |s: &Server| (s.clients[0].slots[items::CRAFT_AT + 2], s.clients[0].slots[items::CRAFT_AT + 5]);
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "no bench open: the far column takes nothing");
    // a use of another block, or of the bench from too far, opens nothing
    l.send(ToServer::Use(under));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None));
    let away = pole + DVec3::X * 20.0;
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Use(bench));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "used from 20 m: nothing opened");
    // at the bench: the head over the stick in the far column makes a pick
    l.send(ToServer::Use(bench));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 2, 1);
    shift(&mut s, l, 1, items::CRAFT_AT + 5, 1);
    assert_eq!(far(&s), (Some(Stack::new(id("copper pick head"), 1)), Some(Stack::new(id("stick"), 1))));
    l.send(ToServer::Craft { recipe: "copper pick".into(), n: 1 });
    s.tick();
    assert_eq!(held(&s.clients[0].slots), vec![(id("copper pick"), 1)]);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // walking away: what lies in the cells goes back into the pack, and the far column refuses again
    l.send(ToServer::Chat("/give stick 2".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == id("stick"))).unwrap();
    shift(&mut s, l, k, items::CRAFT_AT + 8, 2);
    assert_eq!(s.clients[0].slots[items::CRAFT_AT + 8], Some(Stack::new(id("stick"), 2)));
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!((engine::recipes::grid(&s.clients[0].slots), items::count(&s.clients[0].slots, id("stick"))), ([None; items::CRAFT], 2));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    shift(&mut s, l, k, items::CRAFT_AT + 2, 1);
    assert_eq!(far(&s), (None, None), "the bench closed when it was left");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// What lies in the grid's cells is never lost (ADR 0140): closing the screen puts it back into
/// the pack, what does not fit at the feet; so does a death and a leave; a save keeps it in the cells and the
/// join after puts it into the pack; a save from before the grid (37 slots) loads with empty cells.
#[test]
fn the_cells_go_back_on_close_death_and_leaving_and_a_save_keeps_them() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (stick, flint, log) = (id("stick"), id("flint"), id("oak log"));
    let (pole, _) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/give stick 5".into()));
    s.tick();
    let cell = |s: &Server, k: usize| s.clients[0].slots[items::CRAFT_AT + k];
    // close: back into the pack
    shift(&mut s, l, 0, items::CRAFT_AT, 5);
    assert_eq!((cell(&s, 0), items::count(&s.clients[0].slots, stick)), (Some(Stack::new(stick, 5)), 0));
    l.send(ToServer::Close);
    s.tick();
    assert_eq!((cell(&s, 0), items::count(&s.clients[0].slots, stick)), (None, 5));
    // close with a full pack: the sticks at the feet, nothing lost
    shift(&mut s, l, 0, items::CRAFT_AT + 3, 5);
    for k in items::usable(&s.clients[0].slots.clone()) {
        s.clients[0].slots[k] = Some(Stack::new(flint, 16));
        *s.item_made.entry(flint).or_default() += 16;
    }
    l.send(ToServer::Close);
    s.tick();
    let lying = |s: &Server, m: u16| lying(s).iter().flatten().filter(|x| x.item == m).map(|x| x.n as u32).sum::<u32>();
    assert_eq!((cell(&s, 3), lying(&s, stick)), (None, 5));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a death: the cells into the pack at once (the pack lies where it fell after the respawn, ADR 0040)
    for k in items::usable(&s.clients[0].slots.clone()) {
        s.clients[0].slots[k] = None;
        *s.item_made.entry(flint).or_default() -= 16;
    }
    l.send(ToServer::Chat("/give oak_log 4".into()));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 4, 4);
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some());
    assert_eq!((cell(&s, 4), items::count(&s.clients[0].slots, log)), (None, 4));
    l.send(ToServer::Respawn);
    s.tick();
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save with logs in a cell keeps them there; the join after puts them into the pack
    l.send(ToServer::Chat("/give oak_log 3".into()));
    s.tick();
    shift(&mut s, l, 0, items::CRAFT_AT + 1, 3);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(save.players[0].slots[items::CRAFT_AT + 1], Some(Stack::new(log, 3)));
    let (tx, rx) = channel();
    let mut back = Server::from_save(save, rx);
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("ape".into()));
    back.tick();
    assert_eq!((back.clients[0].slots[items::CRAFT_AT + 1], items::count(&back.clients[0].slots, log)), (None, 3));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    // a leave: into the pack before the save remembers it
    shift(&mut s, l, 0, items::CRAFT_AT, 3);
    drop(links);
    s.tick();
    assert_eq!((s.absent["ape"].slots[items::CRAFT_AT], items::count(&s.absent["ape"].slots, log)), (None, 3));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save from before the two rows without a pack (bugs/2026-11-28_22-33-58): 46 slots, the grid's cells at 37;
    // its rows and cells keep what they held
    let mut old = s.snapshot();
    let p = &mut old.players[0].slots;
    p.truncate(items::HOTBAR + 1);
    p.resize(46, None);
    (p[0], p[37 + 1]) = (Some(Stack::new(log, 1)), Some(Stack::new(log, 2)));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert_eq!((got.len(), got[0], got[items::CRAFT_AT + 1]), (items::SLOTS, Some(Stack::new(log, 1)), Some(Stack::new(log, 2))));
    // a save from before the grid: 37 slots, the cells empty
    let mut old = s.snapshot();
    old.players[0].slots.truncate(37);
    let back = Server::from_save(old, channel().1);
    assert_eq!((back.absent["ape"].slots.len(), items::count(&back.absent["ape"].slots, log)), (items::SLOTS, 3));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
}

/// Things on the ground aimed at by their own faces (ADR 0144): a take aimed past a pick-up, at the
/// ground beside it, names a cell where nothing lies and the server refuses it; one aimed at it takes it.
#[test]
fn a_take_aimed_at_a_thing_takes_it_and_one_aimed_past_it_does_not() {
    use engine::clutter::{aim_thing, pickup_at, Still, CLUTTER};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let pal = engine::palette::Palette::parse(&std::fs::read_to_string(data.join("palette.toml")).unwrap()).unwrap();
    let still = Still::load(&data.join("models"), &data.join("plants"), &pal).0;
    let w = &s.world;
    let b = &w.bodies[0];
    let (f, si, sj) = b.locate(b.spawn);
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let mut found = None;
    'search: for (i, j) in (-80..=80).flat_map(|a| (-80..=80).map(move |c| (si + a, sj + c))) {
        let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
        let Some((z, _, _)) = engine::clutter::ground(b, &tile, f, i, j) else { continue };
        let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
        let Some(th) = pickup_at(w, at, 0.0).filter(|th| CLUTTER[th.row].gives.is_some()) else { continue };
        let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
        let eye = w.block_centre(at) + up * 1.8 + up.any_orthonormal_vector() * 0.3;
        let mid = engine::clutter::thing_faces(w, &still, at, &th).iter().flatten().sum::<DVec3>() / (engine::clutter::thing_faces(w, &still, at, &th).len() * 3) as f64;
        if aim_thing(w, &still, eye, (mid - eye).normalize(), 8.0, 0.0, 0.0, |_, _| true).map(|a| a.0) != Some(at) {
            continue;
        }
        // past it: the ground of a neighbour column where nothing lies, the block ray's cell before it
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let side = Block { pos: at.pos + glam::IVec3::new(di, dj, 0), ..at };
            let dir = (w.block_centre(side) - up * 0.45 - eye).normalize();
            if pickup_at(w, side, 0.0).is_some() || aim_thing(w, &still, eye, dir, 8.0, 0.0, 0.0, |_, _| true).is_some() {
                continue;
            }
            // (nothing in that cell either: a take there cuts a plant the ray passed beside)
            if let Some((_, before)) = engine::edit::aim(w, eye, dir, 8.0).filter(|(_, b)| engine::clutter::thing_at(w, *b, 0.0, engine::clutter::VEGETATION[engine::clutter::VEGETATION.len() - 1], false, |_, _| true).is_none()) {
                found = Some((at, th, eye - up * engine::phys::EYE, before));
                break 'search;
            }
        }
    }
    let (at, th, feet, past) = found.expect("a pick-up with open ground beside it near the spawn");
    let item = CLUTTER[th.row].item().unwrap().0;
    l.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Take { seq: 1, at: past });
    s.tick();
    assert!(drain(&l).contains(&ToClient::Done { seq: 1, ok: false }), "aimed past it: refused");
    assert_eq!(items::count(&s.clients[0].slots, item), 0);
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: true }), "aimed at it: taken");
    assert_eq!(events(&got), vec![Event::Taken { at, row: th.row as u16, by: s.clients[0].player.id }], "a take is an event (ADR 0149)");
    assert_eq!(items::count(&s.clients[0].slots, item), 1);
}

/// The developer, 2026-12-12: what comes to lie in the world is picked up a second later, by anyone; a thrown stack by its
/// thrower after two.
#[test]
fn a_dropped_stack_lies_a_second_before_it_is_taken() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Input(Input::default()));
    s.tick();
    let id = s.clients[0].player.id;
    let dirt = BLOCKS.id("dirt");
    let at = s.world.block_at(s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    *s.item_made.entry(dirt).or_default() += 1;
    s.lay(at, vec![Stack::new(dirt, 1)], (0, 0));
    let had = items::count(&s.clients[0].slots, dirt);
    let ticks = (1..100).find(|_| { s.tick(); items::count(&s.clients[0].slots, dirt) > had }).expect("picked up in the end");
    assert!((DROP_WAIT as i32 - 1..=DROP_WAIT as i32 + 2).contains(&ticks), "after {ticks} ticks");
    assert!(waits((id, 100), id, 99) && waits((id, 100), id + 1, 79), "its thrower two seconds, another one");
    assert!(!waits((id, 100), id, 100) && !waits((id, 100), id + 1, 80) && !waits((0, 0), id, 0));
}

/// The tick starts at 0 again on a load: a stack dropped late in a session is taken after a reload too, not hours on.
#[test]
fn a_dropped_stack_is_taken_after_a_reload() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let dirt = BLOCKS.id("dirt");
    s.tick = 200_000;
    let at = s.world.block_at(s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    s.lay(at, vec![Stack::new(dirt, 1)], (0, 0));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let waits: Vec<_> = back.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).map(|l| l.wait).collect();
    assert_eq!(waits, [(0, 0)]);
}

/// Every item and block lying loose is there again after a reload: a built elevator's desk was taken for a yard whose rest the
/// save lost (the soak's seed 101).
#[test]
fn whatever_lies_loose_is_there_after_a_reload() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let at = s.world.block_at(s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * 0.5);
    let all: Vec<u16> = ITEMS.all().collect();
    s.lay(at, all.iter().map(|&i| Stack::new(i, 1)).collect(), (0, 0));
    let lying = |s: &Server| s.world.rigid.list.iter().filter_map(|b| Some(b.loose?.stack.item)).collect::<std::collections::BTreeSet<_>>();
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let gone: Vec<&str> = lying(&s).difference(&lying(&back)).map(|&i| ITEMS.name(i)).collect();
    assert!(lying(&s).len() >= all.len() && gone.is_empty(), "{} of {} lie there; gone: {gone:?}", lying(&s).len(), all.len());
}

/// No plant stands on a column holding a pick-up in any season (ADR 0147, `clutter::stands`): the cut's air edit would
/// hide it for good. `c.plant` is the roll before that rule. No plant gives nothing (ADR 0376).
#[test]
fn no_plant_is_cut_where_a_pick_up_lies() {
    use engine::clutter::CLUTTER;
    // (every plant gives, so a column with a plant is one whose plant gives; `parse` holds it)
    assert!(CLUTTER.iter().filter(|r| r.kind == engine::clutter::Kind::Plant).all(|r| r.item().is_some()), "no fake clutter");
    let gives = |c: &Col0| c.plant.is_some_and(|p| CLUTTER[p.row].item().is_some());
    // the stone under the grass: taken, then the grass is refused
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_some() && c.any && gives(c)).expect("a pick-up under a plant that gives").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (true, false), "the pick-up is taken");
    assert_eq!(take_once(&mut s, &l, 2, at), (false, false), "no plant stood over it");
    // a pick-up of another season: the plant is refused now
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_none() && c.any && gives(c)).expect("a plant on a column with a pick-up in another season").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (false, false), "nor where the pick-up is out in another season");
    assert!(s.clients[0].slots.iter().all(|x| x.is_none()), "nothing given");
    // fallen leaves give nothing: they are broken, then the grass over them is cut
    let (mut s, l, at) = beside(|s| columns_near_spawn(s, 80).into_iter().find(|c| c.now.is_some() && !c.any && gives(c)).expect("fallen leaves under a plant").at);
    assert_eq!(take_once(&mut s, &l, 1, at), (true, false), "the leaves are broken");
    assert_eq!(take_once(&mut s, &l, 2, at), (true, true), "the grass over them is cut");
}

/// A shaft goes down as the client drew it, whatever way the server still has the player looking
/// (bugs/2026-12-06_15-04-53: its steps lay 6.6 s behind, and the shaft turned a moment after it was placed); a turn the
/// item cannot have is not taken, and one item is paid.
#[test]
fn a_place_keeps_the_turn_the_client_chose() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    s.tick();
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give wooden shaft 4".into()));
    s.tick();
    let shaft = BLOCKS.id("wooden shaft");
    for (k, put) in [shaft, BLOCKS.id("wooden shaft 1")].into_iter().enumerate() {
        let at = Block { pos: under.pos + glam::IVec3::new(2, k as i32, 2), ..under };
        s.world.set_block(at, AIR);
        l.send(ToServer::Edit { seq: k as u32 + 1, shape: Shape::one(at), material: shaft, put: Some(put) });
        s.tick();
        assert_eq!(s.world.block(at), put);
    }
    let at = Block { pos: under.pos + glam::IVec3::new(2, 2, 2), ..under };
    s.world.set_block(at, AIR);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at), material: shaft, put: Some(BLOCKS.id("stone")) });
    s.tick();
    assert_eq!(engine::edit::turned_of(s.world.block(at)), shaft, "a shaft for a shaft, not stone");
    assert_eq!(items::count(&s.clients[0].slots, shaft), 1);
}

/// The offhand (bugs/2026-11-30_18-41-54): a slot after the clothes that takes any item; a torch moved into it
/// stays the player's; a save of before (its slots ending at the clothes) loads with it empty, the clothes kept.
#[test]
fn the_offhand_takes_any_item_and_an_old_save_gets_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Chat("/give torch 3".into()));
    l.send(ToServer::Chat("/give fibre cap".into()));
    s.tick();
    let at = |s: &Server, n: &str| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named(n).unwrap())).unwrap() as u16;
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, at(&s, "torch")), (Holder::Ape, items::OFFHAND as u16), 3));
    l.send(mv(2, (Holder::Ape, at(&s, "fibre cap")), (Holder::Ape, items::WEAR_AT as u16), 1));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[items::OFFHAND], Some(Stack::new(ITEMS.named("torch").unwrap(), 3)));
    // the others see it in the left hand (and its light): the roster names it
    assert!(got.iter().any(|m| matches!(m, ToClient::Players(v) if v[0].off == ITEMS.named("torch").unwrap())), "the roster's offhand");
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::OFFHAND);
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::OFFHAND].is_none() && got[items::WEAR_AT].is_some(), "{got:?}");
    // a save from before the armour's own slots (ADR 0479): a chest plate worn in the shirt's slot moves to its own
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::ARMOUR_AT);
    old.players[0].slots[items::WEAR_AT + 1] = Some(Stack::new(ITEMS.named("copper chestplate").unwrap(), 1));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::ARMOUR_AT] == Some(Stack::new(ITEMS.named("copper chestplate").unwrap(), 1)) && got[items::WEAR_AT + 1].is_none() && got[items::OFFHAND].is_some(), "{got:?}");
    // and from before the helmet's and boots' own (ADR 0481): a helmet worn in the cap's slot moves to its own
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::ARMOUR_AT + 2);
    old.players[0].slots[items::WEAR_AT] = Some(Stack::new(ITEMS.named("iron helmet").unwrap(), 1));
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::ARMOUR_AT + 2] == Some(Stack::new(ITEMS.named("iron helmet").unwrap(), 1)) && got[items::WEAR_AT].is_none(), "{got:?}");
}

/// The journal's ticks (ADR 0405): a named survival ape is told nothing done (one empty word at the join) while it holds nothing, then the
/// entries about a thing it comes to hold, once; a creative ape's slots tick nothing; the done entries are in its
/// save and told again when it comes back, an old save's noticed entry not one; the journal is in no state hash.
#[test]
fn an_ape_is_told_an_entry_done_once_it_holds_its_thing() {
    use engine::journal::{State::*, JOURNAL};
    let (mut s, links) = server_with(3);
    let (l, friend, late) = (&links[0], &links[1], &links[2]);
    let told = |l: &Link<ToServer, ToClient>| -> Vec<String> { journals(&drain(l)).concat().into_iter().inspect(|(_, t)| assert_eq!(*t, Known)).map(|(n, _)| n).collect() };
    friend.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::hello("ape".into()));
    friend.send(ToServer::hello("friend".into()));
    s.tick();
    assert_eq!(journals(&drain(l)), [Vec::new()], "nothing done: the join's word is empty (the client's mark of a save's ticks, [draft])");
    l.send(ToServer::Chat("/give clay 1".into()));
    friend.send(ToServer::Chat("/give clay 1".into()));
    wait(&mut s, 0.2);
    assert_eq!(told(l), ["clay"]);
    assert!(s.clients[1].slots.iter().flatten().next().is_some() && s.clients[1].journal == JOURNAL.fresh(), "a builder's slots tick nothing");
    assert_eq!(told(friend), ["clay"], "what one did is done for all");
    wait(&mut s, 0.2);
    assert!(told(l).is_empty(), "told once");
    let mut sv = saved(&s.clients[0]);
    assert_eq!(sv.journal, [("clay".to_string(), Known)], "kept in its save");
    // back with empty hands, from a save that also names an entry noticed (before ADR 0302)
    sv.slots = engine::items::ape();
    sv.journal.push(("flint".into(), Noticed));
    s.absent.insert("bob".into(), sv.clone());
    late.send(ToServer::hello("bob".into()));
    s.tick();
    assert_eq!(told(late), ["clay"], "a returning ape's done entries");
    let k = JOURNAL.index("flint").unwrap();
    assert_eq!(s.hash(), { s.clients[0].journal[k] = Known; s.hash() }, "the journal is not in the state hash");
    assert_eq!(crate::state::hashed(&sv), crate::state::hashed(&save::Saved { journal: Vec::new(), ..sv.clone() }), "nor an absent ape's");
}

/// What one of the friends has done is done for all: for who is in the game, who joins later and who comes back, with who did it away or not, after a
/// restart too, and it opens the upgrades; the save keeps each one's own.
#[test]
fn friends_share_the_journal() {
    use engine::boosts::{Kind, BOOSTS};
    use engine::journal::{State::Known, JOURNAL};
    let (mut s, links) = server_with(3);
    let told = |l: &Link<ToServer, ToClient>| -> Vec<String> { journals(&drain(l)).concat().into_iter().map(|(n, _)| n).collect() };
    let step = &BOOSTS[Kind::Hands as usize].steps[0];
    let page = &JOURNAL.entries[step.after].name;
    for (l, n) in links.iter().zip(["ann", "bob"]) {
        l.send(ToServer::hello(n.into()));
    }
    s.tick();
    links.iter().for_each(|l| drop(drain(l)));
    s.clients[0].journal[step.after] = Known;
    wait(&mut s, 0.2);
    assert_eq!((told(&links[0]), told(&links[1])), (vec![page.clone()], vec![page.clone()]));
    // it opens the upgrade for bob, who pays for his own
    for &(item, n) in &step.cost {
        assert_eq!(items::give(&mut s.clients[1].slots, Stack::new(item, n)), 0);
    }
    links[1].send(ToServer::Boost(Kind::Hands, 0));
    s.tick();
    assert_eq!((s.clients[0].own().has(Kind::Hands), s.clients[1].own().has(Kind::Hands)), (0, 1));
    // ann away, cat new; then after a restart
    drop(links.into_iter().take(2).collect::<Vec<_>>());
    wait(&mut s, 0.2);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    let own = |n: &str| save.players.iter().find(|p| p.name == n).unwrap().journal.iter().any(|j| j.0 == *page);
    assert!(own("ann") && !own("bob"), "each one's own is kept");
    let (tx, rx) = channel();
    let mut s = Server::from_save(save, rx);
    let (cat, sv) = local();
    tx.send(sv).unwrap();
    cat.send(ToServer::hello("cat".into()));
    s.tick();
    assert!(told(&cat).contains(page), "who joins later");
}

/// An entry that sends an ape somewhere ([draft]) is done once it is there: above the air, then on Luna's ground; not at home,
/// and not for a creative ape.
#[test]
fn an_ape_is_told_a_landing_done_once_it_is_there() {
    let (mut s, links) = server_with(2);
    links[1].send(ToServer::Chat("/playmode creative".into()));
    for (l, n) in links.iter().zip(["ape", "builder"]) {
        l.send(ToServer::hello(n.into()));
    }
    let told = |l: &Link<ToServer, ToClient>| -> Vec<String> { journals(&drain(l)).concat().into_iter().map(|e| e.0).collect() };
    wait(&mut s, 2.1);
    assert!(told(&links[0]).is_empty(), "home sends nobody");
    let (ground, _) = s.goto("luna").unwrap();
    let up = |w: &engine::world::World, p: DVec3, m: f64| p + (p - w.bodies[w.frame_at(p)].centre).normalize() * m;
    let high = up(&s.world, s.clients[0].phys.pos, engine::world::AIR_TOP_M + 200.0);
    for c in &mut s.clients {
        c.phys.pos = high;
    }
    wait(&mut s, 1.1);
    assert_eq!(told(&links[0]), ["first-flight"]);
    for c in &mut s.clients {
        (c.phys.pos, c.phys.vel) = (up(&s.world, ground, 3.0), DVec3::ZERO);
    }
    wait(&mut s, 1.1);
    assert_eq!(told(&links[0]), ["luna-landing", "falling-rocks"]);
    assert!(s.clients[1].journal == engine::journal::JOURNAL.fresh(), "a builder's flight ticks nothing");
}

/// Lane C: matter is kept. What the items weigh with what fires, wear, knapping and eating took from them
/// (`Server::matter`) is the same after a melt and its fuel burnt, a cast, a grid's craft, knapping and a meal.
#[test]
fn melting_casting_crafting_and_eating_keep_the_matter() {
    use engine::furnace::{FUEL, IN, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "malachite rubble", 1, IN as u16);
    feed(&mut s, l, 0, at, "oak log", 2, FUEL as u16);
    feed(&mut s, l, 0, at, "knife blade mould", 1, MOULD as u16);
    light(&mut s, l, 0, at, true);
    let kept = |s: &Server, m: f64, why: &str| assert!((s.matter() - m).abs() < 1e-6 * m, "{why}: {} kg, was {m} kg ({:?})", s.matter(), s.matter_out);
    let m = s.matter();
    wait(&mut s, 28.0);
    assert_eq!(furnace_of(&s, at).slots[OUT], Some(Stack::new(id("copper ingot"), 1)), "{:?}", furnace_of(&s, at));
    assert!(s.matter_out.get("fire").is_some_and(|x| *x > 0.0), "the rubble's slag and the log's ash left: {:?}", s.matter_out);
    kept(&s, m, "melted");
    // the ingot cast into a knife blade, the blade hafted on a stick at the grid
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 1 });
    wait(&mut s, 30.0);
    kept(&s, m, "cast");
    l.send(ToServer::Chat("/give stick 1".into()));
    l.send(ToServer::Chat("/give flint 1".into()));
    l.send(ToServer::Chat("/give berries 1".into()));
    s.tick();
    let m = s.matter();
    let at_ape = |s: &Server, item: &str| (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == id(item))).unwrap();
    let (fl, st) = (at_ape(&s, "flint"), at_ape(&s, "stick"));
    shift(&mut s, l, fl, items::CRAFT_AT + 1, 1);
    shift(&mut s, l, st, items::CRAFT_AT + 4, 1);
    l.send(ToServer::Craft { recipe: "flint knife".into(), n: 1 });
    s.tick();
    assert!(s.clients[0].slots.iter().flatten().any(|t| t.item == id("flint knife")), "crafted");
    kept(&s, m, "crafted");
    let hand = s.clients[0].hand as usize;
    let b = at_ape(&s, "berries");
    s.clients[0].slots.swap(b, hand);
    s.clients[0].vitals.hunger = 1.0;
    l.send(ToServer::Eat);
    s.tick();
    assert!(s.matter_out.get("eaten").is_some_and(|x| *x > 0.0), "{:?}", s.matter_out);
    kept(&s, m, "eaten");
    // from the pack, with something else in hand (`ToServer::Meal`); full, nothing goes
    l.send(ToServer::Chat("/give berries 2".into()));
    s.tick();
    let (m, held) = (s.matter(), s.clients[0].slots.iter().position(|t| t.is_some_and(|t| t.item == id("berries"))).unwrap());
    let other = (0..items::APE_SLOTS).find(|k| *k != hand && *k != held && s.clients[0].slots[*k].is_none()).unwrap();
    s.clients[0].slots.swap(held, other);
    let berries = |s: &Server| s.clients[0].slots.iter().flatten().filter(|t| t.item == id("berries")).map(|t| t.n).sum::<u16>();
    s.clients[0].vitals.hunger = 1.0;
    l.send(ToServer::Meal);
    s.tick();
    assert!(berries(&s) == 1 && s.clients[0].vitals.hunger > 1.5, "{} left, hunger {}", berries(&s), s.clients[0].vitals.hunger);
    kept(&s, m, "eaten from the pack");
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    l.send(ToServer::Meal);
    s.tick();
    assert_eq!(berries(&s), 1, "full");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Lane C: a wooden chest holds `items::CHEST_SLOTS` stacks. Used, it opens and its player is told what it
/// holds; what goes in stays (the ledger exact), is kept by a save, and lies where it stood when it is broken.
#[test]
fn a_chest_keeps_its_stacks_through_a_save_and_spills_them_broken() {
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("chest"));
    let l = &links[0];
    let stick = ITEMS.named("stick").unwrap();
    drain(l);
    l.send(ToServer::Use(at));
    s.tick();
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Chest { at: b, slots } = m { (b == at).then_some(slots) } else { None }).next_back();
    assert_eq!(told(l), Some(vec![None; items::CHEST_SLOTS]), "opened empty, and told so");
    l.send(ToServer::Chat("/give stick 10".into()));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == stick)).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Chest(at), items::CHEST_SLOTS as u16), n: 10 });
    s.tick();
    assert!(s.clients[0].slots[a].is_some(), "no slot past its last");
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, a as u16), to: (Holder::Chest(at), 17), n: 10 });
    s.tick();
    let mut want = vec![None; items::CHEST_SLOTS];
    want[17] = Some(Stack::new(stick, 10));
    assert_eq!(told(l), Some(want.clone()), "the window told what went in");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.chests.get(&key(at)), Some(&want), "kept by a save");
    s.world.set_block(at, AIR);
    s.tick();
    // (laid where it stood, the pile falls to the floor, or the ape beside it takes it up)
    let lying = lying(&s).contains(&Some(Stack::new(stick, 10))) || items::count(&s.clients[0].slots, stick) == 10;
    assert!(s.chests.is_empty() && lying, "broken, it spills where it stood");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A chest whose stacks are over their size (a smaller `stack` in data/items.toml) is packed again at a load, once: its
/// things are not laid on the ground as a pile's too.
#[test]
fn a_chest_packed_again_at_a_load_is_not_laid_out_as_well() {
    let (mut s, _links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("chest"));
    let snow = BLOCKS.id("snow");
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(snow, 100));
    s.chests.insert(key(at), slots);
    let back = Server::from_save(s.snapshot(), channel().1);
    assert_eq!(items::count(&back.chests[&key(at)], snow), 100);
    let out: u32 = lying(&back).iter().flatten().filter(|t| t.item == snow).map(|t| t.n as u32).sum();
    assert_eq!(out, 0, "laid beside the chest too");
}

/// A creative move that is refused books no water: a full bucket kept is not booked as removed.
#[test]
fn a_refused_creative_move_books_no_water() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    s.tick();
    let full = ITEMS.named("water bucket").unwrap();
    let head = items::wear_slot(0);
    // (a bucket where no bucket may be: whatever is put there is refused by the slot's rule)
    s.clients[0].slots[head] = Some(items::Stack { payload: engine::liquid::U as u64, ..items::Stack::new(full, 1) });
    let removed = s.removed;
    l.send(ToServer::Items { seq: 1, from: (Holder::Grid, BLOCKS.id("stone")), to: (Holder::Ape, head as u16), n: 1 });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: false }));
    assert_eq!(s.removed, removed);
}

/// Who else has a chest open is told to the others, never to oneself, until the last one lets go of it.
#[test]
fn a_friends_open_chest_is_told() {
    let (mut s, links) = server_with(3);
    let (pole, _) = on_land(&s);
    let at = s.world.block_at(pole + pole.normalize() * 0.5);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    s.world.set_block(at, BLOCKS.id("chest"));
    let mut told = |s: &mut Server, who: &[(usize, ToServer)]| -> Vec<Option<Vec<Block>>> {
        who.iter().for_each(|(k, m)| links[*k].send(m.clone()));
        s.tick();
        links.iter().map(|l| drain(l).into_iter().filter_map(|m| if let ToClient::Lids(v) = m { Some(v) } else { None }).last()).collect()
    };
    assert_eq!(told(&mut s, &[]), [None, None, None]);
    assert_eq!(told(&mut s, &[(0, ToServer::Use(at))]), [None, Some(vec![at]), Some(vec![at])]);
    assert_eq!(told(&mut s, &[]), [None, None, None], "once");
    assert_eq!(told(&mut s, &[(1, ToServer::Use(at))]), [Some(vec![at]), None, None]);
    assert_eq!(told(&mut s, &[(0, ToServer::Close)]), [None, Some(vec![]), None], "the third sees the second's still");
    assert_eq!(told(&mut s, &[(1, ToServer::Close)]), [Some(vec![]), None, Some(vec![])]);
}

/// Who eats is heard and seen to by the friend beside them: once a bite of food goes down, and not by one with a full belly.
#[test]
fn a_friend_beside_is_told_who_eats() {
    use engine::events::Event;
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    let berries = ITEMS.named("berries").unwrap();
    let hand = s.clients[0].hand as usize;
    s.clients[0].slots[hand] = Some(Stack::new(berries, 3));
    *s.item_made.entry(berries).or_default() += 3;
    s.clients[0].vitals.hunger = 1.0;
    let (id, swing) = (s.clients[0].player.id, s.clients[0].swing);
    let mut eat = |s: &mut Server| {
        links.iter().for_each(|l| drop(drain(l)));
        links[0].send(ToServer::Eat);
        s.tick();
        drain(&links[1]).into_iter().flat_map(|m| if let ToClient::Events(v) = m { v } else { Vec::new() }).filter(|e| matches!(e, Event::Ate { .. })).collect::<Vec<_>>()
    };
    assert_eq!(eat(&mut s), [Event::Ate { item: berries, by: id }]);
    assert_ne!(s.clients[0].swing, swing, "the hand goes to the mouth");
    s.clients[0].vitals.hunger = vitals::MAX as f64;
    assert_eq!(eat(&mut s), []);
}
