//! Blueprints ([draft], `crate::blueprint`): copied and laid out turned, built over, taken back, swapped for better, and filled by hand.
use super::power::machines_at;
use super::robots::{put, until, yard};
use super::*;
use engine::blueprint::{Blueprint, Cell, Order, Sets, CELLS};
use engine::robots;
use glam::IVec3;

type L = Link<ToServer, ToClient>;

fn off(b: Block, x: i32, y: i32, z: i32) -> Block {
    Block { pos: b.pos + IVec3::new(x, y, z), ..b }
}
fn order(s: &mut Server, l: &L, o: Order) -> Vec<String> {
    drain(l);
    l.send(ToServer::Plan(o));
    s.tick();
    let said = chats(&drain(l));
    wait(s, 0.2);
    said
}
fn stamp(s: &mut Server, l: &L, to: Block, turn: u8, force: bool) -> Vec<String> {
    order(s, l, Order::Stamp { to, turn, flip: false, lift: 0, force })
}
fn at(s: &Server, b: Block) -> &'static str {
    BLOCKS.get(s.world.block(b)).map_or("air", |d| &d.name)
}
fn wall(n: &str, many: i16) -> Blueprint {
    Blueprint::of("Wall", (0..many).map(|x| Cell { at: [x, 0, 0], block: BLOCKS.id(n), sets: None }).collect(), Vec::new())
}

/// A small plant: belts into a filtered sorter into a chest with a name, an assembler with its recipe, a sign, two poles with a line. Its cells, the first its low corner.
fn plant(s: &mut Server, l: &L) -> Vec<Block> {
    let b = machines_at(s, l, &[(0, 0, 0, "conveyor"), (1, 0, 0, "conveyor"), (2, 0, 0, "sorter"), (3, 0, 0, "chest"), (0, 2, 0, "assembler"), (2, 2, 0, "wooden sign"), (0, 4, 0, "wooden power pole"), (6, 4, 0, "wooden power pole")]);
    put(s, b[2], 0, "planks", 1);
    put(s, b[3], 0, "iron ingot", 40);
    s.labels.cells.insert(key(b[3]), "Iron, for the works".into());
    s.furnaces.entry(key(b[4])).or_default().choice = Some("chest".into());
    let text = engine::signs::slots(BLOCKS.id("wooden sign"), &engine::signs::lines("Metal|in"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[..text.len()].copy_from_slice(&text);
    s.chests.insert(key(b[5]), slots);
    s.elec.spans.insert((key(b[6]).min(key(b[7])), key(b[6]).max(key(b[7]))));
    s.spans_changed();
    b
}

/// Copied and laid out a quarter turned beside it, for one in creative at once: what stands there, copied, is the blueprint turned, settings, sign and
/// line with it. What lay in the chest is not copied.
#[test]
fn a_copy_stands_turned_with_all_its_settings() {
    let (mut s, l) = server_with(1);
    let b = plant(&mut s, &l[0]);
    drain(&l[0]);
    l[0].send(ToServer::Plan(Order::Copy { a: b[0], b: b[7], cut: false }));
    s.tick();
    let p = drain(&l[0]).into_iter().find_map(|m| if let ToClient::Plan(p) = m { Some(p) } else { None }).expect("the copy is told");
    assert!(p.sound());
    assert_eq!((p.cells.len(), p.lines.len(), p.cells.iter().filter(|c| c.sets.is_some()).count()), (8, 1, 4));
    for (k, flip) in [(1, false), (0, true)] {
        let to = off(b[0], 3, 12 + 10 * flip as i32, 0);
        order(&mut s, &l[0], Order::Stamp { to, turn: k, flip, lift: 0, force: false });
        wait(&mut s, 2.0);
        let want = p.turned(k, flip);
        let (lo, z) = (want.corner(to, 0), want.size());
        let mut got = s.copied(lo, off(lo, z.x - 1, z.y - 1, z.z - 1)).expect("it stands");
        got.name = want.name.clone();
        assert_eq!(got, want);
        assert!(s.bots.plans.is_empty());
        let chest = want.cells.iter().find(|c| c.block == BLOCKS.id("chest")).unwrap();
        assert!(!s.chests.contains_key(&key(Blueprint::place(lo, chest))), "the chest is empty");
    }
}

/// A chest's name is its own: one that stands keeps it, or has none still, whatever is laid out over it, swapped, taken back or pasted; one laid out new gets the
/// blueprint's, and keeps that when it is asked for something.
#[test]
fn a_standing_chest_keeps_its_own_name() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = machines_at(&mut s, l, &[(0, 0, 0, "request chest"), (2, 0, 0, "request chest"), (4, 0, 0, "request chest")]);
    let name = |s: &Server, b: Block| s.labels.cells.get(&key(b)).cloned().unwrap_or_default();
    s.labels.cells.insert(key(b[0]), "Steel".into());
    s.labels.cells.insert(key(b[1]), "Mine".into());
    put(&mut s, b[0], 0, "steel plate", 1);
    drain(l);
    l.send(ToServer::Plan(Order::Copy { a: b[0], b: b[0], cut: false }));
    s.tick();
    let p = drain(l).into_iter().find_map(|m| if let ToClient::Plan(p) = m { Some(p) } else { None }).expect("the copy is told");
    assert_eq!(engine::stores::spelt(&p.cells[0].sets.as_ref().unwrap().text), "Steel");
    // its asks alone go to the others
    order(&mut s, l, Order::Sets { at: b[0], put: false });
    for k in [1, 2] {
        order(&mut s, l, Order::Sets { at: b[k], put: true });
    }
    wait(&mut s, 2.0);
    assert_eq!((name(&s, b[1]).as_str(), name(&s, b[2]).as_str()), ("Mine", ""));
    assert_eq!(s.chests[&key(b[1])][0], s.chests[&key(b[0])][0], "asked for there too");
    // laid out over them
    for k in [1, 2] {
        stamp(&mut s, l, b[k], 0, true);
        wait(&mut s, 1.0);
    }
    assert_eq!((name(&s, b[1]).as_str(), name(&s, b[2]).as_str()), ("Mine", ""));
    // and a new one
    let new = off(b[0], 6, 0, 0);
    stamp(&mut s, l, new, 0, false);
    wait(&mut s, 1.0);
    assert_eq!((at(&s, new), name(&s, new).as_str()), ("request chest", "Steel"));
}

/// A switch goes with what it counts and with its links to what is copied beside it, turned as it is; one to what is not copied is left out. So
/// also as a text for a friend.
#[test]
fn a_copied_switch_keeps_its_links() {
    use engine::signal::Signal;
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "chest"), (1, 0, 0, "automatic switch 2"), (3, 0, 0, "conveyor"), (1, 2, 0, "conveyor")]);
    let planks = BLOCKS.id("planks");
    let set = Signal { starts: true, goods: vec![(planks, 2)], links: vec![IVec3::new(2, 0, 0), IVec3::new(0, 2, 0)] };
    s.chests.insert(key(b[1]), set.slots());
    drain(&l[0]);
    l[0].send(ToServer::Plan(Order::Copy { a: b[0], b: b[2], cut: false }));
    s.tick();
    let p = drain(&l[0]).into_iter().find_map(|m| if let ToClient::Plan(p) = m { Some(p) } else { None }).expect("the copy is told");
    assert!(p.sound() && p.cells.len() == 3);
    let (back, lost) = engine::blueprint::from_text(&engine::blueprint::to_text(&engine::blueprint::Item::One(p.clone()))).unwrap();
    assert_eq!((back.pages(), lost), (&[p.clone()][..], 0));
    for (turn, flip, link) in [(1, false, IVec3::new(0, 2, 0)), (0, true, IVec3::new(-2, 0, 0))] {
        let to = off(b[0], 3, 12 + 10 * flip as i32, 0);
        order(&mut s, &l[0], Order::Stamp { to, turn, flip, lift: 0, force: false });
        wait(&mut s, 2.0);
        let want = p.turned(turn, flip);
        let lo = want.corner(to, 0);
        let c = want.cells.iter().find(|c| engine::signal::of(c.block).is_some()).unwrap();
        let sw = Blueprint::place(lo, c);
        assert_eq!(s.signal_at(sw), Signal { links: vec![link], ..set.clone() }, "{turn} {flip}");
        assert_eq!(at(&s, Block { pos: sw.pos + link, ..sw }).split(' ').next(), Some("conveyor"));
        // (its chest is empty and it waits for a full one: the belt stands)
        assert!(s.told_to_wait(key(Block { pos: sw.pos + link, ..sw })));
    }
}

/// In survival the robots build it out of their chests, the sorter's filter is taken out of them too, and nothing is made or lost.
#[test]
fn robots_build_a_copy_and_set_it() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(8, 0, 0, "supply chest"), (8, 4, 0, "storage chest"), (4, 0, 0, "sorter")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    put(&mut s, b[0], 0, "builder robot", 2);
    put(&mut s, b[2], 0, "sorter", 2);
    put(&mut s, b[2], 1, "tin ingot", 3);
    put(&mut s, b[4], 0, "tin ingot", 1);
    let all = |s: &Server| ["sorter", "tin ingot"].map(|n| s.held_now().get(&ITEMS.named(n).unwrap_or_else(|| BLOCKS.id(n))).copied().unwrap_or(0));
    let had = all(&s);
    order(&mut s, &l[0], Order::Copy { a: b[4], b: b[4], cut: false });
    let to = off(b[4], 0, 5, 0);
    let said = stamp(&mut s, &l[0], to, 0, false);
    assert!(said.is_empty(), "one that robots can bring needs no words: {said:?}");
    let set = |s: &Server| s.chests.get(&key(to)).and_then(|v| v[0]).map(|s| ITEMS.name(s.item).to_string());
    assert!(until(&mut s, 60, |s| set(s).is_some()), "{} {}", at(&s, to), s.robots_line(""));
    assert_eq!((at(&s, to), set(&s).as_deref()), ("sorter", Some("tin ingot")));
    assert_eq!(all(&s), [had[0] - 1, had[1]], "one sorter stands, the ingot lies in it");
    // (more than there is: said, with what is missing)
    order(&mut s, &l[0], Order::Hold(wall("copper cable", 5)));
    let said = stamp(&mut s, &l[0], off(to, 0, 4, 0), 0, false);
    assert!(said[0].starts_with("5 blocks laid out. Missing: 5 copper cable"), "{said:?}");
}

/// Chests swapped for better ones keep what is in them, the old ones come back; taken back, they are plain again, still full.
#[test]
fn an_upgrade_swaps_in_place_and_is_taken_back() {
    let (mut s, l) = server_with(1);
    let b = yard(&mut s, &l[0], &[(8, 0, 0, "supply chest"), (8, 4, 0, "storage chest"), (4, 0, 0, "chest"), (4, 1, 0, "chest"), (4, 2, 0, "stone")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    put(&mut s, b[0], 0, "builder robot", 2);
    put(&mut s, b[2], 0, "copper chest", 4);
    put(&mut s, b[4], 3, "iron ingot", 17);
    let said = order(&mut s, &l[0], Order::Upgrade { a: b[4], b: b[6], down: false });
    assert!(said[0].starts_with("2 blocks to swap"), "{said:?}");
    let is = |s: &Server, n: &str| at(s, b[4]) == n && at(s, b[5]) == n;
    let full = |s: &Server| s.chests.get(&key(b[4])).and_then(|v| v[3]).map(|s| s.n);
    assert!(until(&mut s, 60, |s| is(s, "copper chest")), "{}", s.robots_line(""));
    assert_eq!((full(&s), at(&s, b[6])), (Some(17), "stone"));
    let old = |s: &Server| s.held_now().get(&BLOCKS.id("chest")).copied().unwrap_or(0);
    assert_eq!(old(&s), 2, "the old ones are kept");
    assert!(until(&mut s, 60, |s| s.bots.flying() == 0));
    order(&mut s, &l[0], Order::Undo);
    assert!(until(&mut s, 60, |s| is(s, "chest")), "{}", s.robots_line(""));
    assert_eq!((full(&s), old(&s)), (Some(17), 0));
    order(&mut s, &l[0], Order::Redo);
    assert!(until(&mut s, 60, |s| is(s, "copper chest")), "{}", s.robots_line(""));
    assert!(s.world.rigid.list.is_empty(), "nothing lies about");
}

/// What stands in the way stays, unless told to go; undo brings it back as it was set, and leaves alone what was changed since.
#[test]
fn what_is_in_the_way_stays_until_forced_and_comes_back() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "assembler"), (1, 0, 0, "wooden door"), (1, 0, 1, "wooden door top")]);
    s.furnaces.entry(key(b[0])).or_default().choice = Some("chest".into());
    order(&mut s, &l[0], Order::Hold(wall("planks", 4)));
    let to = off(b[0], 1, 0, 0);
    let row = |s: &Server| (0..4).map(|x| at(s, off(b[0], x, 0, 0))).collect::<Vec<_>>();
    let said = stamp(&mut s, &l[0], to, 0, false);
    assert!(said[0].contains("2 in the way"), "{said:?}");
    assert_eq!(row(&s), ["assembler", "wooden door", "planks", "planks"]);
    stamp(&mut s, &l[0], to, 0, true);
    wait(&mut s, 1.0);
    assert_eq!((row(&s), at(&s, b[2])), (vec!["planks"; 4], "air"));
    // (one changed by hand since: it stays)
    s.world.set_block(off(b[0], 1, 0, 0), BLOCKS.id("stone"));
    order(&mut s, &l[0], Order::Undo);
    wait(&mut s, 1.0);
    assert_eq!(row(&s), ["assembler", "stone", "planks", "planks"]);
    assert_eq!(s.furnaces[&key(b[0])].choice.as_deref(), Some("chest"));
    order(&mut s, &l[0], Order::Undo);
    wait(&mut s, 1.0);
    assert_eq!(row(&s), ["assembler", "stone", "air", "air"]);
    assert_eq!(order(&mut s, &l[0], Order::Undo), ["Nothing to undo"]);
}

/// With no robots the ghosts wait and are filled by hand out of the pack, one let go again; a ghost of a thing nobody has can be laid.
#[test]
fn ghosts_are_filled_by_hand() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "chest"), (0, 1, 0, "stone")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    empty_hands(&mut s, 0);
    let to = off(b[0], 0, 0, 1);
    order(&mut s, &l[0], Order::Hold(wall("conveyor", 3)));
    let said = stamp(&mut s, &l[0], to, 1, false);
    assert!(said[0].contains("Missing: 3 conveyor"), "{said:?}");
    assert_eq!(s.bots.plans.len(), 3);
    let ghosts: Vec<Block> = s.bots.plans.keys().map(|k| unkey(*k)).collect();
    let said = order(&mut s, &l[0], Order::Fill(ghosts[0]));
    assert!(said[0].starts_with("No conveyor with you"), "{said:?}");
    s.clients[0].slots[0] = Some(Stack::new(BLOCKS.id("conveyor"), 2));
    order(&mut s, &l[0], Order::Fill(ghosts[0]));
    assert_eq!((at(&s, ghosts[0]), s.bots.plans.len(), items::count(&s.clients[0].slots, BLOCKS.id("conveyor"))), ("conveyor 1", 2, 1));
    order(&mut s, &l[0], Order::Drop(ghosts[1]));
    assert_eq!((at(&s, ghosts[1]), s.bots.plans.len()), ("air", 1));
    order(&mut s, &l[0], Order::Undo);
    assert_eq!(s.bots.plans.len(), 2, "one let go is taken back too");
    // (over a chest: by hand too, and the chest comes into the pack with what is in it lying there)
    order(&mut s, &l[0], Order::Upgrade { a: b[0], b: b[0], down: false });
    s.clients[0].slots[5] = Some(Stack::new(BLOCKS.id("copper chest"), 1));
    order(&mut s, &l[0], Order::Fill(b[0]));
    assert_eq!((at(&s, b[0]), items::count(&s.clients[0].slots, BLOCKS.id("chest"))), ("copper chest", 1));
}

/// Cut: marked to go, and back with an undo. Ghosts are copied and swapped as well as what is built.
#[test]
fn cut_takes_away_and_ghosts_count() {
    let (mut s, l) = server_with(1);
    let b = plant(&mut s, &l[0]);
    order(&mut s, &l[0], Order::Copy { a: b[0], b: b[7], cut: true });
    wait(&mut s, 1.0);
    assert!(b.iter().all(|b| at(&s, *b) == "air") && s.span_list().is_empty());
    order(&mut s, &l[0], Order::Undo);
    wait(&mut s, 2.0);
    assert_eq!(b.iter().map(|b| at(&s, *b)).collect::<Vec<_>>(), ["conveyor", "conveyor", "sorter", "chest", "assembler", "wooden sign", "wooden power pole", "wooden power pole"]);
    assert_eq!((s.span_list().len(), s.furnaces[&key(b[4])].choice.as_deref()), (1, Some("chest")));
    l[0].send(ToServer::Creative(false));
    s.tick();
    order(&mut s, &l[0], Order::Hold(wall("chest", 2)));
    let to = off(b[0], 0, 8, 0);
    stamp(&mut s, &l[0], to, 0, false);
    order(&mut s, &l[0], Order::Upgrade { a: to, b: off(to, 1, 0, 0), down: false });
    assert!(s.bots.plans.values().all(|w| w.block == BLOCKS.id("copper chest")) && s.bots.plans.len() == 2);
    assert_eq!(s.copied(to, off(to, 1, 0, 0)).unwrap().cells.len(), 2);
}

/// A save on the way keeps the ghosts, what is to be swapped, the settings to come and the lines to string.
#[test]
fn a_save_keeps_what_ghosts_are_to_be() {
    let (mut s, l) = server_with(1);
    let b = plant(&mut s, &l[0]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    order(&mut s, &l[0], Order::Copy { a: b[0], b: b[7], cut: false });
    stamp(&mut s, &l[0], off(b[0], 3, 12, 0), 0, false);
    order(&mut s, &l[0], Order::Upgrade { a: b[3], b: b[3], down: false });
    let save = s.snapshot().to_bytes();
    let back = Server::from_save(Save::from_bytes(&save).unwrap(), channel().1);
    assert_eq!(back.bots.plans, s.bots.plans);
    assert_eq!(back.bots.marks.save(), s.bots.marks.save());
    assert_ne!(s.bots.marks.save(), Default::default());
}

/// Laid across a hillside, what the ground has room for is laid out, and the hill is left alone: rock is not mined by a blueprint.
#[test]
fn on_a_slope_the_rest_is_laid_out() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    let ground = (1..12).map(|z| off(b[0], 0, 0, -z)).find(|g| s.world.edit(*g).is_none() && BLOCKS.solid(s.world.block(*g))).unwrap();
    // (natural rock from a step on)
    order(&mut s, &l[0], Order::Hold(Blueprint::of("Floor", (0..144).map(|k| Cell { at: [k % 12, k / 12, 0], block: BLOCKS.id("planks"), sets: None }).collect(), Vec::new())));
    let to = off(ground, 0, 0, 1);
    let was: Vec<(Block, u16)> = (0..144).map(|k| off(to, k % 12 - 5, k / 12 - 5, 0)).map(|c| (c, s.world.block(c))).collect();
    stamp(&mut s, &l[0], to, 0, false);
    wait(&mut s, 1.0);
    for (c, m) in was {
        let now = s.world.block(c);
        assert!(if BLOCKS.solid(m) { now == m } else { now == BLOCKS.id("planks") }, "{} {}", BLOCKS.get(m).map_or("air", |d| &d.name), BLOCKS.get(now).map_or("air", |d| &d.name));
    }
}

/// Whatever a client sends, nothing comes of what cannot be; nor from one who is dead, watches, or stands too far off.
#[test]
fn bad_orders_do_nothing() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    let none = |s: &Server| s.bots.plans.is_empty() && at(s, b[0]) == "stone";
    let far = Block { pos: b[0].pos + IVec3::new(140, 0, 0), ..b[0] };
    let nowhere = Block { body: 999, face: 9, pos: IVec3::splat(i32::MIN) };
    stamp(&mut s, &l[0], b[0], 0, true);
    let mut odd = wall("planks", 2);
    odd.cells[1].at = [i16::MAX; 3];
    let mut lit = wall("planks", 1);
    lit.cells[0].sets = Some(Box::new(Sets { make: Some("x".into()), ..Default::default() }));
    for o in [Order::Hold(odd), Order::Hold(lit), Order::Stamp { to: b[0], turn: 255, flip: true, lift: i32::MIN, force: true }, Order::Copy { a: nowhere, b: nowhere, cut: true }, Order::Clear { a: b[0], b: far }, Order::Clear { a: Block { face: (b[0].face + 1) % 6, ..b[0] }, b: b[0] }, Order::Fill(nowhere), Order::Drop(nowhere), Order::Redo] {
        order(&mut s, &l[0], o);
        assert!(none(&s));
    }
    order(&mut s, &l[0], Order::Hold(wall("planks", 2)));
    for to in [far, nowhere] {
        stamp(&mut s, &l[0], to, 0, true);
        assert!(none(&s));
    }
    stamp(&mut s, &l[0], b[0], 255, false);
    s.clients[0].spectator = true;
    order(&mut s, &l[0], Order::Clear { a: b[0], b: b[0] });
    assert_eq!(at(&s, b[0]), "stone");
}

/// A machine of many blocks is copied as the blocks it is made of, and forms again where it is laid out.
#[test]
fn a_machine_of_many_blocks_forms_again() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    let m = engine::multiblocks::MULTIBLOCKS.named("steam plant").unwrap();
    let v: Vec<(Block, u16)> = m.cells(0).map(|(d, ps)| (off(b[0], d.x + 6, d.y + 6, d.z + 6), ps[0].placed(0))).collect();
    for (c, p) in &v {
        s.world.set_block(*c, *p);
    }
    let mut changed = v.clone();
    s.boilers(&mut changed);
    let heart = off(b[0], 6, 6, 6);
    let formed = s.world.block(heart);
    assert!(engine::multiblocks::heart(formed).is_some(), "it formed: {}", at(&s, heart));
    let (lo, hi) = v.iter().fold((v[0].0.pos, v[0].0.pos), |a, c| (a.0.min(c.0.pos), a.1.max(c.0.pos)));
    let p = s.copied(Block { pos: lo, ..b[0] }, Block { pos: hi, ..b[0] }).unwrap();
    assert!(p.sound());
    assert_eq!(p.cells.len(), v.iter().filter(|c| c.1 != AIR).count());
    order(&mut s, &l[0], Order::Hold(p.clone()));
    let to = off(b[0], 6, 30, 6);
    stamp(&mut s, &l[0], to, 0, false);
    wait(&mut s, 1.0);
    let o = p.corner(to, 0);
    assert_eq!(s.world.block(Block { pos: o.pos + heart.pos - lo, ..o }), formed);
}

/// What the biggest blueprint costs the server's tick, in each step (`cargo test -p server --lib the_biggest_blueprint -- --nocapture`).
#[test]
fn the_biggest_blueprint_costs_no_long_tick() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    let n = CELLS as i32;
    let cube = Blueprint::of("Cube", (0..n).map(|k| Cell { at: [k % 32, k / 32 % 32, k / 1024].map(|v| v as i16), block: BLOCKS.id("planks"), sets: None }).collect(), Vec::new());
    assert!(cube.sound());
    l[0].send(ToServer::Plan(Order::Hold(cube)));
    s.tick();
    let mut long = |s: &mut Server, what: &str, ticks: usize, o: Order| {
        l[0].send(ToServer::Plan(o));
        let most = (0..ticks).map(|_| { let t = Instant::now(); s.tick(); t.elapsed().as_secs_f64() * 1e3 }).fold(0.0, f64::max);
        drain(&l[0]);
        println!("{what}: the longest tick {most:.0} ms");
        most
    };
    let to = off(b[0], 0, 0, 20);
    let mut most = long(&mut s, "laid out and built", 80, Order::Stamp { to, turn: 1, flip: false, lift: 0, force: false });
    let (lo, hi) = (off(to, -16, -16, 0), off(to, 17, 17, 31));
    most = most.max(long(&mut s, "copied", 2, Order::Copy { a: lo, b: hi, cut: false }));
    most = most.max(long(&mut s, "undone", 80, Order::Undo));
    assert_eq!(s.copied(lo, hi), None);
    assert!(most < if cfg!(debug_assertions) { 3000.0 } else { 100.0 }, "{most:.0} ms");
}

/// What a machine is to be set to comes out of the pack of who laid it out, never out of a neighbour's; and the very same thing, not a full can
/// for an empty one.
#[test]
fn only_who_lays_it_out_pays() {
    let (mut s, l) = server_with(2);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "request chest")]);
    l.iter().for_each(|l| _ = l.send(ToServer::Creative(false)));
    s.tick();
    s.clients[1].phys.pos = s.clients[0].phys.pos;
    empty_hands(&mut s, 0);
    empty_hands(&mut s, 1);
    let iron = ITEMS.named("iron ingot").unwrap();
    s.clients[1].slots[0] = Some(Stack::new(iron, 20));
    let mut p = Blueprint::one(BLOCKS.id("request chest"));
    p.cells[0].sets = Some(Box::new(Sets { items: vec![(0, Stack::new(iron, 1))], ..Default::default() }));
    order(&mut s, &l[0], Order::Hold(p));
    stamp(&mut s, &l[0], b[0], 0, false);
    s.clients[0].slots[0] = Some(Stack { payload: 7, ..Stack::new(iron, 1) });
    wait(&mut s, 1.5);
    let has = |s: &Server, i: usize| items::count(&s.clients[i].slots, iron);
    assert_eq!((has(&s, 0), has(&s, 1)), (1, 20));
    s.clients[0].slots[1] = Some(Stack::new(iron, 3));
    wait(&mut s, 1.5);
    assert_eq!((has(&s, 0), has(&s, 1), s.chests[&key(b[0])][0].map(|s| s.n)), (3, 20, Some(1)));
}

/// With as much laid out as there may be, ghosts can still be taken back; a step refused can be tried again.
#[test]
fn a_full_plan_can_be_taken_back() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    order(&mut s, &l[0], Order::Hold(wall("planks", 5)));
    stamp(&mut s, &l[0], off(b[0], 2, 4, 1), 0, false);
    assert_eq!(s.bots.plans.len(), 5);
    let mut k = 0;
    while s.laid_room(1).is_ok() {
        s.bots.plan((b[0].body, (b[0].face + 1) % 6, k, 0, 0), crate::robots::Want { block: BLOCKS.id("planks"), choice: None });
        k += 1;
    }
    let mine = |s: &Server| s.bots.plans.keys().filter(|k| k.1 == b[0].face).count();
    order(&mut s, &l[0], Order::Undo);
    assert_eq!(mine(&s), 0);
    s.bots.plan((b[0].body, (b[0].face + 1) % 6, k, 0, 0), crate::robots::Want { block: BLOCKS.id("planks"), choice: None });
    let said = order(&mut s, &l[0], Order::Redo);
    assert!(said[0].starts_with("Too much is laid out"), "{said:?}");
    s.bots.plans.retain(|k, _| k.1 == b[0].face);
    order(&mut s, &l[0], Order::Redo);
    assert_eq!(mine(&s), 5);
}

/// Another kind of holder over a full one: what was in it lies there, and is not shut into the new one.
#[test]
fn a_full_chest_is_emptied_before_another_kind_stands_there() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "chest"), (3, 0, 0, "chest")]);
    for c in [b[0], b[1]] {
        put(&mut s, c, 0, "iron ingot", 40);
        put(&mut s, c, 7, "tin ingot", 5);
    }
    for (c, n) in [(b[0], "sorter"), (b[1], "request chest")] {
        order(&mut s, &l[0], Order::Hold(wall(n, 1)));
        stamp(&mut s, &l[0], c, 0, true);
        wait(&mut s, 0.5);
        assert_eq!(at(&s, c), n);
        assert!(s.chests.get(&key(c)).is_none_or(|v| v.iter().all(Option::is_none)), "{n}");
    }
}

/// Gravel is in no blueprint: a cut leaves it, and one marked to go stays when that is taken back.
#[test]
fn gravel_is_left_and_kept_by_an_undo() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "gravel"), (1, 0, 0, "planks")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    order(&mut s, &l[0], Order::Copy { a: b[0], b: b[1], cut: true });
    assert_eq!(s.bots.plans.keys().copied().collect::<Vec<_>>(), [key(b[1])]);
    order(&mut s, &l[0], Order::Undo);
    order(&mut s, &l[0], Order::Clear { a: b[0], b: b[1] });
    assert_eq!(s.bots.plans.len(), 2);
    order(&mut s, &l[0], Order::Undo);
    assert_eq!((s.bots.plans.len(), at(&s, b[0])), (0, "gravel"));
}

/// One that cannot be held leaves nothing in hand; and a flood of large orders is let go, not worked through.
#[test]
fn a_refused_blueprint_and_a_flood_lay_nothing() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")]);
    l[0].send(ToServer::Creative(false));
    s.tick();
    order(&mut s, &l[0], Order::Hold(wall("planks", 3)));
    order(&mut s, &l[0], Order::Hold(wall("cracked stone", 1)));
    stamp(&mut s, &l[0], off(b[0], 0, 0, 1), 0, false);
    assert!(s.bots.plans.is_empty());
    let big = Blueprint::of("Big", (0..CELLS as i32).map(|k| Cell { at: [(k % 100) as i16, (k / 100 % 100) as i16, (k / 10000) as i16], block: BLOCKS.id("planks"), sets: None }).collect(), Vec::new());
    order(&mut s, &l[0], Order::Hold(big));
    for _ in 0..40 {
        l[0].send(ToServer::Plan(Order::Stamp { to: off(b[0], 0, 0, 1), turn: 1, flip: false, lift: 0, force: false }));
    }
    let t = std::time::Instant::now();
    s.tick();
    eprintln!("a flood of 40 of the largest: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    let until = s.tick;
    wait(&mut s, 3.0);
    drain(&l[0]);
    assert!(s.tick > until);
    let said = order(&mut s, &l[0], Order::Undo);
    assert!(said[0].starts_with("Undone"), "worked again after a while: {said:?}");
}

/// A line that does not fit yet, as a wall stands between its poles, is strung once that is gone.
#[test]
fn a_line_waits_until_it_fits() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "wooden power pole"), (6, 0, 0, "wooden power pole")]);
    assert!(s.span_fits(b[0], b[1]).is_ok());
    let p = { s.elec.spans.insert((key(b[0]).min(key(b[1])), key(b[0]).max(key(b[1])))); s.copied(b[0], b[1]).unwrap() };
    assert_eq!(p.lines.len(), 1);
    let to = off(b[0], 0, 12, 0);
    let walled: Vec<Block> = (0..12).flat_map(|z| (-1..2).map(move |y| (y, z))).map(|(y, z)| off(b[0], 3, 12 + y, z)).collect();
    walled.iter().for_each(|c| s.world.set_block(*c, BLOCKS.id("stone")));
    let mid = p.size();
    order(&mut s, &l[0], Order::Hold(p));
    stamp(&mut s, &l[0], off(to, (mid.x - 1) / 2, 0, 0), 0, false);
    wait(&mut s, 2.0);
    assert_eq!((at(&s, to), s.span_list().len()), ("wooden power pole", 1));
    walled.iter().for_each(|c| s.world.set_block(*c, AIR));
    wait(&mut s, 1.0);
    assert_eq!(s.span_list().len(), 2);
}

/// An old line swapped for fast belts while it runs: it keeps what lies on it, runs its way round the corner, and then brings twice as much, the
/// sorter in it too.
#[test]
fn an_old_line_becomes_a_fast_one() {
    let (mut s, l) = server_with(1);
    let mut row: Vec<(i32, i32, i32, &str)> = (1..9).map(|x| (x, 0, 0, if x == 5 { "sorter" } else { "conveyor" })).collect();
    row.extend([(0, 0, 0, "steel chest"), (0, 0, 1, "steel chest"), (9, 0, 0, "conveyor 1"), (9, 1, 0, "conveyor 1"), (9, 2, 0, "steel chest"), (1, 0, 1, "funnel 2"), (9, 1, 1, "funnel in 1"), (2, -1, 0, "dev generator")]);
    let b = machines_at(&mut s, &l[0], &row);
    s.note_chutes(&b.iter().zip(&row).map(|(b, r)| (*b, BLOCKS.id(r.3))).collect::<Vec<_>>());
    let find = |n: usize| b[n];
    let (from, into) = (find(8), find(12));
    for c in [from, find(9)] {
        (0..18).for_each(|k| put(&mut s, c, k, "iron ingot", 64));
    }
    let held = |s: &Server, c: Block| s.chests.get(&key(c)).map_or(0, |v| v.iter().flatten().map(|s| s.n as i32).sum::<i32>());
    let rate = |s: &mut Server| {
        wait(s, 8.0);
        let was = held(s, into);
        wait(s, 5.0);
        (held(s, into) - was) as f64 / 5.0
    };
    let slow = rate(&mut s);
    let all = |s: &Server| held(s, from) + held(s, b[9]) + held(s, into) + s.world.belts.stacks().count() as i32;
    let before = all(&s);
    order(&mut s, &l[0], Order::Upgrade { a: b[0], b: b[11], down: false });
    wait(&mut s, 1.0);
    assert_eq!([b[0], b[4], b[10], b[11]].map(|c| at(&s, c)), ["fast conveyor", "sorter", "fast conveyor 1", "fast conveyor 1"]);
    assert_eq!(all(&s), before, "nothing lost");
    let quick = rate(&mut s);
    eprintln!("a line brings {slow} a second, and fast {quick}");
    assert!(slow > 11.0 && quick > 1.8 * slow, "{slow} then {quick}");
}

/// A machine's settings go on others of its kind: a recipe onto an assembler, with what lay in it for the old one given back; a filter, the
/// old one given back (or, with no room, nothing changed) and the new one paid out of the pack, asked for when there is none; a sign's writing
/// whole; a switch's rule, not its links; onto a ghost over what stands; never onto something else.
#[test]
fn settings_go_from_one_machine_to_another() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = machines_at(&mut s, l, &[(0, 0, 0, "assembler"), (2, 0, 0, "assembler"), (0, 2, 0, "sorter"), (2, 2, 0, "sorter"), (0, 4, 0, "wooden sign"), (2, 4, 0, "wooden sign"), (4, 0, 0, "chest"), (6, 0, 0, "automatic switch 2"), (6, 2, 0, "automatic switch 2")]);
    let id = |n: &str| ITEMS.named(n).unwrap();
    let copy = |s: &mut Server, k: usize| order(s, l, Order::Sets { at: b[k], put: false });
    let paste = |s: &mut Server, k: usize| order(s, l, Order::Sets { at: b[k], put: true });
    s.clients[0].creative = false;
    s.clients[0].slots.fill(None);
    // nothing copied yet, nothing set to copy: nothing happens
    paste(&mut s, 1);
    copy(&mut s, 0);
    assert!(s.furnaces.get(&key(b[1])).is_none_or(|f| f.choice.is_none()));
    // the recipe
    s.furnaces.entry(key(b[0])).or_default().choice = Some("chest".into());
    copy(&mut s, 0);
    let f = s.furnaces.entry(key(b[1])).or_default();
    f.choice = Some("ladder".into());
    f.slots[0] = Some(Stack::new(id("stick"), 7));
    paste(&mut s, 1);
    assert_eq!(items::count(&s.clients[0].slots, id("stick")), 7, "the old recipe's parts come back");
    s.clients[0].slots.fill(None);
    assert_eq!(s.furnaces[&key(b[1])].choice.as_deref(), Some("chest"));
    // not onto a sorter
    paste(&mut s, 2);
    assert!(s.chests.get(&key(b[2])).is_none_or(|v| v.iter().all(|t| t.is_none())));
    // the filter: the old one comes back, the new one is paid
    put(&mut s, b[2], 0, "planks", 1);
    put(&mut s, b[3], 0, "flint", 1);
    s.clients[0].slots[0] = Some(Stack::new(id("planks"), 5));
    copy(&mut s, 2);
    paste(&mut s, 3);
    wait(&mut s, 2.0);
    let n = |s: &Server, i: &str| items::count(&s.clients[0].slots, id(i));
    assert_eq!(s.chests[&key(b[3])][0].map(|t| t.item), Some(id("planks")));
    assert_eq!((n(&s, "planks"), n(&s, "flint")), (4, 1));
    // once more changes nothing
    paste(&mut s, 3);
    wait(&mut s, 2.0);
    assert_eq!((n(&s, "planks"), n(&s, "flint")), (4, 1));
    // the writing, over a longer one
    for (k, t) in [(4, "In"), (5, "Copper|and iron|to the left")] {
        let text = engine::signs::slots(BLOCKS.id("wooden sign"), &engine::signs::lines(t));
        let mut v = vec![None; items::CHEST_SLOTS];
        v[..text.len()].copy_from_slice(&text);
        s.chests.insert(key(b[k]), v);
    }
    copy(&mut s, 4);
    paste(&mut s, 5);
    assert_eq!(s.chests[&key(b[5])], s.chests[&key(b[4])]);
    // a chest without a name is not set to anything: what was copied stays
    copy(&mut s, 6);
    s.chests.remove(&key(b[5]));
    paste(&mut s, 5);
    assert_eq!(s.chests[&key(b[5])], s.chests[&key(b[4])]);
    // no room for the old filter: it stays
    let flint = Some(Stack::new(id("flint"), 1));
    s.chests.get_mut(&key(b[3])).unwrap()[0] = flint;
    copy(&mut s, 2);
    s.clients[0].slots.fill(Some(Stack::new(id("stick"), ITEMS.stack(id("stick")))));
    paste(&mut s, 3);
    assert_eq!(s.chests[&key(b[3])][0], flint);
    // no planks to pay with: said, and copied from there all the same
    s.clients[0].slots.fill(None);
    drain(l);
    l.send(ToServer::Plan(Order::Sets { at: b[3], put: true }));
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.todo == "Missing: 1 planks")));
    copy(&mut s, 3);
    s.clients[0].slots.fill(None);
    let sets = &s.bots.marks.hands[&s.clients[0].player.id].sets.as_ref().unwrap().1;
    assert_eq!(sets.items, vec![(0, Stack::new(id("planks"), 1))]);
    // a switch's rule; what each is linked to stays its own
    use engine::signal::Signal;
    let [mine, other] = [(true, vec![(id("planks"), 2)], IVec3::new(0, 1, 0)), (false, vec![], IVec3::new(1, 0, 0))].map(|(starts, goods, o)| Signal { starts, goods, links: vec![o] });
    s.chests.insert(key(b[7]), mine.slots());
    s.chests.insert(key(b[8]), other.slots());
    copy(&mut s, 7);
    paste(&mut s, 8);
    assert_eq!(s.signal_at(b[8]), Signal { links: other.links, ..mine });
    // a ghost of the better assembler, laid over the plain one
    let better = robots::twin(BLOCKS.id("industrial assembler"), BLOCKS.id("industrial assembler"), 0);
    let mut p = Blueprint::one(better);
    p.cells[0].sets = None;
    order(&mut s, l, Order::Hold(p));
    stamp(&mut s, l, b[1], 0, true);
    assert_eq!(s.bots.plans.get(&key(b[1])).map(|w| w.choice.clone()), Some(None));
    copy(&mut s, 0);
    paste(&mut s, 1);
    assert_eq!(s.bots.plans.get(&key(b[1])).map(|w| w.choice.clone()), Some(Some("chest".into())));
    assert_eq!(at(&s, b[1]), "assembler");
}
