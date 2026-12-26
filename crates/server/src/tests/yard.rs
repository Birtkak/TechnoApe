//! ADR 0616 The yards in orbit (`server::yard`): built on, a ship taken out, flown and set down again.
use super::elevator::{anchor, high, stack};
use super::*;
use engine::rigid::Rigid;
use engine::ship::{self, Dock};
use engine::tether::RULES;
use glam::IVec3;

/// A world with one player in the yard over a first stage elevator: the server, its link, the anchor and the yard's body.
fn in_orbit() -> (Server, Link<ToServer, ToClient>, Block, u32) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let at = high(&s, 0.0);
    anchor(&mut s, at);
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    s.clients[0].creative = true;
    run(&mut s, 1.1);
    let (p, look) = s.yard_stand(at).expect("a yard stands");
    s.put(0, p, look);
    run(&mut s, 0.5);
    let id = s.lifters.yards[&key(at)].body;
    (s, l, at, id)
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

fn chat(l: &Link<ToServer, ToClient>) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| m.told()).collect()
}

fn count(b: &Rigid, n: &str) -> usize {
    b.cells.iter().filter(|m| **m == BLOCKS.id(n)).count()
}

/// A hull `long` m long in the berth of yard `id`, hollow, with walls every 8 m, its fusion engines under its tail: put there as the builder's
/// blocks. Its cockpit's cell in the yard.
fn build(s: &mut Server, id: u32, long: i32, wide: i32, high: i32) -> IVec3 {
    let r = s.world.rigid.get_mut(id).unwrap();
    // (the porch is 7 m, the rail 1; the yard's box is its own yet)
    let o = IVec3::new(7, 2, 4);
    r.set_cell(o + IVec3::new(long - 1, wide - 1, high - 1), BLOCKS.id("ship hull"));
    let put = |r: &mut Rigid, c: IVec3, m: &str| {
        let k = ((c.z * r.dims.y + c.y) * r.dims.x + c.x) as usize;
        r.cells[k] = BLOCKS.id(m);
    };
    for z in 0..high {
        for y in 0..wide {
            for x in 0..long {
                if x % 8 == 0 || x == long - 1 || y == 0 || y == wide - 1 || z == 0 || z == high - 1 {
                    put(r, o + IVec3::new(x, y, z), "ship hull");
                }
            }
        }
    }
    let p = engine::multiblocks::MULTIBLOCKS.named("fusion ship engine").unwrap();
    for x in [1, 5] {
        for (d, _) in p.cells(0) {
            put(r, o + IVec3::new(x + 1, 3, -3) + d, if d == IVec3::ZERO { "fusion ship engine" } else { "fusion ship engine frame" });
        }
    }
    let helm = o + IVec3::new(long / 2 + 1, 2, 1);
    put(r, helm, "cockpit");
    let com = r.shape().com;
    r.shape = None;
    let now = r.shape().com;
    r.pos += r.rot * (now - com);
    s.world.rigid.changed(id);
    helm
}

/// The card the desk of the yard `id` gives client 0.
fn desk_card(s: &mut Server, l: &Link<ToServer, ToClient>, id: u32) -> engine::notice::Notice {
    drain(l);
    s.clients[0].busy_to = 0;
    let r = s.world.rigid.get(id).unwrap();
    let desk = (0..r.dims.z).flat_map(|z| (0..r.dims.y).flat_map(move |y| (0..r.dims.x).map(move |x| IVec3::new(x, y, z)))).find(|c| r.cell(*c) == BLOCKS.id("elevator control desk")).unwrap();
    s.clients[0].phys.pos = r.to_world(desk.as_dvec3() + DVec3::new(0.5, 0.5, 2.0));
    // (with an empty hand: a plan in it would start or stop the cranes)
    let held = s.clients[0].slots[0].take();
    s.touch(0, id, desk);
    s.clients[0].slots[0] = held;
    let n = drain(l).into_iter().find_map(|m| if let ToClient::Notice(n) = m { Some(n) } else { None }).unwrap();
    assert!(n.title.len() <= engine::notice::TITLE && card_lines(&n.todo) <= 4, "{} / {}", n.title, n.todo);
    n
}

/// What the desk says is read whole: a card has four lines of 33 letters, and it was cut off before it came to the cranes.
#[test]
fn the_desk_says_what_to_do_in_a_card() {
    let (mut s, l, _, id) = in_orbit();
    let n = desk_card(&mut s, &l, id);
    assert!(n.todo.contains("starts the cranes"), "{}", n.todo);
}

/// A ship saved off its cockpit with a building plan is built again by the cranes beside it: out of the store, what that lacks brought up by the
/// elevator, no more of it than the plan takes; told whole and then cell by cell; kept in a save; and the copy flies.
#[test]
fn the_cranes_build_a_ship_from_a_plan() {
    use engine::robots;
    let (mut s, l, at, id) = in_orbit();
    let k = key(at);
    let helm = build(&mut s, id, 24, 9, 6);
    let r = s.world.rigid.get(id).unwrap().clone();
    let ship: Vec<u16> = crate::yard::joined(&r, IVec3::ZERO, 64, helm).into_iter().map(|c| r.cell(c)).collect();
    // drawn: all of it, by its cockpit
    let blank = ITEMS.named("building plan").unwrap();
    s.clients[0].creative = false;
    s.clients[0].hand = 0;
    s.clients[0].slots[0] = Some(Stack::new(blank, 1));
    s.clients[0].phys.pos = r.to_world(helm.as_dvec3() + DVec3::new(0.5, 0.5, 2.0));
    drain(&l);
    s.touch(0, id, helm);
    let said = chat(&l);
    assert!(said.iter().any(|t| t.starts_with("Ship saved on the plan")), "{said:?}");
    let plan = s.clients[0].slots[0].unwrap();
    assert_eq!(robots::tool(plan), Some(robots::Tool::Lay));
    assert_eq!(s.bots.drawn[&plan.payload].cells.len(), ship.len());
    // a hole in it is made good where it stands
    let gone: Vec<(IVec3, u16)> = (7..12).map(|x| (IVec3::new(x, 5, 9), AIR)).collect();
    assert!(gone.iter().all(|c| r.cell(c.0) == BLOCKS.id("ship hull")));
    s.world.rigid.set_cells(id, &gone);
    s.clients[0].creative = true;
    s.lay_in_yard(0, k, plan.payload, 0, 20).unwrap();
    run(&mut s, 3.0);
    assert!(s.world.rigid.get(id).unwrap().cells == r.cells && s.cranes_left(k).is_none());
    s.clients[0].creative = false;
    // no room for a second beside it pointed at the same place: it goes where there is
    run(&mut s, 0.3);
    s.clients[0].phys.pos = r.to_world(DVec3::new(20.0, 20.5, 14.0));
    s.clients[0].phys.fwd = r.rot * DVec3::X;
    s.clients[0].busy_to = 0;
    drain(&l);
    let floor = IVec3::new(20, 20, 0);
    s.clients[0].phys.pos = r.to_world(floor.as_dvec3() + DVec3::new(0.5, 0.5, 1.02));
    s.touch(0, id, floor);
    let got = drain(&l);
    let said: Vec<String> = got.iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.starts_with("The cranes build this ship") && t.contains("Put in the elevator's hold")), "{said:?}");
    let told = got.iter().find_map(|m| if let ToClient::Slipway { body, dims, cells, .. } = m { Some((*body, *dims, cells.iter().filter(|m| **m != AIR).count())) } else { None });
    assert_eq!(told, Some((id, [24, 9, 9], ship.len())));
    // nothing in the store: nothing is built, and they say so once
    run(&mut s, 12.0);
    assert_eq!(chat(&l).iter().filter(|t| t.starts_with("The cranes wait")).count(), 1);
    // the desk says what they lack, on a card that shows all of it, however many kinds; with the store full of other things too
    let n = desk_card(&mut s, &l, id);
    assert!(n.title == "The cranes wait" && n.todo.contains("hold has to bring") && n.todo.contains("other kind"), "{n:?}");
    let shelf = key(crate::yard::store(&s.world, at));
    let was = s.chests.insert(shelf, vec![Some(stack("cargo pod", 1)); 18]);
    let n = desk_card(&mut s, &l, id);
    assert!(n.todo.contains("take some out") && n.todo.contains("They need"), "{n:?}");
    match was {
        Some(c) => s.chests.insert(shelf, c),
        None => s.chests.remove(&shelf),
    };
    // what it takes put in the hold comes up unasked, and no more of it
    let mut need: BTreeMap<u16, u16> = BTreeMap::new();
    for m in &ship {
        *need.entry(robots::made_of(robots::planned(*m))).or_default() += 1;
    }
    for (item, n) in &need {
        s.fill(at, Stack::new(*item, 5));
        s.fill(at, Stack::new(*item, *n));
    }
    s.fill(at, stack("cargo pod", 40));
    let before = s.world.rigid.get(id).unwrap().cells.iter().filter(|m| **m != AIR).count();
    // (kept in a save on the way)
    let bytes = s.snapshot().to_bytes();
    let back = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
    assert_eq!(back.cranes_file(), s.cranes_file());
    assert!(back.cranes_left(k) == Some(ship.len()));
    for _ in 0..4000 {
        s.lifters.list.get_mut(&k).unwrap().charge = 1e13;
        run(&mut s, 1.0);
        if s.cranes_left(k).is_none() {
            break;
        }
    }
    let said = chat(&l);
    assert!(said.iter().any(|t| t.starts_with("The ship is built")), "{said:?} {:?} hold {:?} pods {:?} store {:?} need {need:?}", s.cranes_left(k), s.chests[&k].iter().flatten().collect::<Vec<_>>(), s.lifters.pods, s.chests.iter().filter(|c| *c.0 != k).collect::<Vec<_>>());
    let r = s.world.rigid.get(id).unwrap().clone();
    assert_eq!(r.cells.iter().filter(|m| **m != AIR).count(), before + ship.len());
    let store = s.chests[&key(Block { pos: IVec3::new(at.pos.x, at.pos.y, s.world.bodies[0].layers - 1), ..at })].clone();
    assert!(store.iter().flatten().all(|x| x.item == blank || !need.contains_key(&x.item)), "nothing over: {store:?}");
    // and it is a ship: whole engines, one cockpit, off it goes
    let new = (0..r.cells.len() as i32).map(|j| IVec3::new(j % r.dims.x, j / r.dims.x % r.dims.y, j / (r.dims.x * r.dims.y))).find(|c| ship::is_helm(r.cell(*c)) && *c != helm).unwrap();
    s.clients[0].creative = true;
    s.clients[0].slots[0] = None;
    s.clients[0].phys.pos = r.to_world(new.as_dvec3() + DVec3::new(0.5, 0.5, 2.0));
    s.clients[0].helm_used = 0;
    s.touch(0, id, new);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
}

/// A small ship stands on a huge one's docking clamp (ADR 0628): told why not without a clamp, there by itself from its map, down on the clamp nose to nose and no
/// cell in the hull, its tanks filled from the huge ship's, along with it to Luna, saved there, and off it and down to the ground.
#[test]
fn a_huge_ship_carries_a_small_one_to_luna() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let sit = |s: &mut Server, helm: IVec3| {
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
    };
    let helm = build(&mut s, id, 64, 20, 12);
    sit(&mut s, helm);
    let big = s.ships[0].body;
    run(&mut s, 2.0);
    // the huge one casts off and circles by itself
    let jump = |s: &mut Server, seconds: f64| {
        for _ in 0..(seconds * TICK_HZ) as usize {
            s.clients[0].last.jump = true;
            let k = s.ships.iter().position(|x| x.pilot.is_some());
            s.tick();
            if k.is_none() { break; }
        }
        s.clients[0].last.jump = false;
    };
    jump(&mut s, 12.0);
    let at = s.ships[0].helm;
    s.touch(0, big, at);
    assert!(s.ships[0].pilot.is_none() && s.ships[0].dock == Dock::Away, "{:?}", chat(&l));
    // a small one out of the same yard
    let helm = build(&mut s, id, 12, 6, 5);
    sit(&mut s, helm);
    assert_eq!(s.ships.len(), 2, "{:?}", chat(&l));
    let small = s.ships.iter().find(|x| x.body != big).unwrap().body;
    let of = |s: &Server, b: u32| s.ships.iter().find(|x| x.body == b).unwrap().clone();
    assert!(!of(&s, small).craft.orbit);
    let to = ship::Goal::host(big).code();
    chat(&l);
    l.send(ToServer::Bound(Some(to)));
    run(&mut s, 0.2);
    let said = chat(&l);
    assert!(said.iter().any(|t| t.contains("No docking clamp")), "{said:?}");
    let top = {
        let r = s.world.rigid.get_mut(big).unwrap();
        let c = IVec3::new(r.dims.x / 2, r.dims.y / 2, 0);
        let z = (0..r.dims.z).rev().find(|z| r.solid(c + IVec3::Z * *z)).unwrap();
        r.set_cell(c + IVec3::Z * z, *ship::CLAMP_ID);
        c + IVec3::Z * z
    };
    s.ships.iter_mut().find(|x| x.body == big).unwrap().clamps = crate::carried::clamps(s.world.rigid.get(big).unwrap());
    assert_eq!(of(&s, big).clamps, [top]);
    s.ships.iter_mut().find(|x| x.body == small).unwrap().flight.fuel *= 0.8;
    s.clients[0].creative = false;
    let had = of(&s, big).flight.fuel;
    run(&mut s, 0.2);
    l.send(ToServer::Bound(Some(to)));
    let full = |s: &Server| of(s, small).aboard.is_some_and(|a| a.fuel == Dock::Full);
    let mut t = 0.0;
    let t0 = std::time::Instant::now();
    while !full(&s) && t < 400.0 {
        run(&mut s, 1.0);
        t += 1.0;
        assert_eq!(s.ships.len(), 2, "{:?}", chat(&l));
    }
    println!("on the clamp and full after {t} s, {:.2} ms a tick: {:?}", t0.elapsed().as_secs_f64() * 1000.0 / (t * TICK_HZ), chat(&l));
    assert!(full(&s), "{:?}", of(&s, small).aboard);
    assert!(of(&s, big).flight.fuel < had, "filled from the huge ship's tanks");
    let stands = |s: &Server| {
        let (b, h) = (s.world.rigid.get(small).unwrap(), s.world.rigid.get(big).unwrap());
        let (n, m) = (of(s, small), of(s, big));
        let cells: Vec<DVec3> = n.shell.iter().map(|c| h.to_local(b.to_world(*c))).collect();
        let low = cells.iter().map(|c| c.z).fold(f64::MAX, f64::min);
        let line = cells.iter().map(|c| (c.x - 0.5 - (c.x - 0.5).round()).abs()).fold(0.0, f64::max);
        assert!((low - top.z as f64 - 1.5).abs() < 0.06 && line < 0.02, "{low} on {top}, {line} off the cells");
        assert!((b.rot * n.nose).dot(h.rot * m.nose) > 0.999 && !cells.iter().any(|c| h.solid(c.floor().as_ivec3())));
        let c = &s.clients[0];
        assert!(c.phys.pos.distance(b.to_world(n.helm.as_dvec3() + 0.5)) < 1.5, "its pilot with it");
    };
    stands(&s);
    assert!(of(&s, small).dock == Dock::Away, "its yard's berth is behind it");
    // it is let go only once off, and not once they cross: on its way off as the huge ship leaves, it comes down again
    l.send(ToServer::Bound(Some(0)));
    run(&mut s, 1.5);
    assert!(of(&s, small).aboard.is_some_and(|a| a.leaves && a.off.z > 1.0));
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    s.ships.iter_mut().find(|x| x.body == big).unwrap().to = Some(luna as u16);
    let mut t = 0.0;
    while (of(&s, big).cross.is_some() || of(&s, big).to.is_some()) && t < 1200.0 {
        run(&mut s, 1.0);
        t += 1.0;
        if t == 40.0 {
            chat(&l);
            l.send(ToServer::Bound(Some(0)));
            run(&mut s, 0.1);
            let said = chat(&l);
            assert!(said.iter().any(|t| t.contains("under way")), "{said:?}");
        }
        if t > 20.0 {
            stands(&s);
        }
    }
    let p = s.world.rigid.get(small).unwrap().pos;
    println!("over Luna after {t} s, {:.0} m up", s.world.altitude(p));
    assert_eq!(s.world.nearest(p), luna);
    // saved on its clamp, and there after the load
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.carried_file(), s.carried_file());
    run(&mut back, 2.0);
    let (b, h) = (back.world.rigid.get(small).unwrap(), back.world.rigid.get(big).unwrap());
    let (b0, h0) = (s.world.rigid.get(small).unwrap(), s.world.rigid.get(big).unwrap());
    assert!(h.to_local(b.pos).distance(h0.to_local(b0.pos)) < 0.05);
    // one who stands on the small ship, over the huge one's hull too, or on that hull, goes along once, not twice
    let at = of(&s, small).helm;
    s.touch(0, small, at);
    let here = {
        let b = s.world.rigid.get(small).unwrap();
        b.to_local(s.clients[0].phys.pos)
    };
    // (15 m before and behind it too: as far as they fly in a tick)
    let on_hull = [DVec3::Y * 8.0, DVec3::X * 15.0, DVec3::X * -15.0].map(|d| (big, top.as_dvec3() + d + DVec3::new(0.5, 0.5, 1.02)));
    for (id, p) in std::iter::once((small, here)).chain(on_hull) {
        let p = s.world.rigid.get(id).unwrap().to_world(p);
        s.put(0, p, DVec3::X);
        run(&mut s, 0.5);
        let on = |s: &Server| s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
        let was = on(&s);
        run(&mut s, 3.0);
        assert!(on(&s).distance(was) < 0.05 && s.ships.iter().all(|x| x.riders.len() == (x.body == id) as usize), "{was} to {}", on(&s));
    }
    let seat = s.world.rigid.get(small).unwrap().to_world(at.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, seat, DVec3::X);
    s.touch(0, small, at);
    // and off it, down to the ground
    s.clients[0].creative = true;
    run(&mut s, 0.2);
    l.send(ToServer::Bound(Some(luna as u16)));
    let mut t = 0.0;
    while s.ships.len() > 1 && t < 600.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("on Luna's ground after {t} s: {:?}", chat(&l));
    assert!(s.ships.len() == 1 && s.world.altitude(s.clients[0].phys.pos) < 200.0);
    assert!(s.world.rigid.get(big).is_some_and(|b| s.world.altitude(b.pos) > 2000.0), "the huge one still circles");
}

/// Two ships of one plan stand apart, so each is taken out alone; a wrong block in the way is told; a yard full of other things still gets what the
/// plan takes; and a plan or a save that makes no sense builds nothing.
#[test]
fn the_cranes_keep_ships_apart_and_refuse_what_makes_no_ship() {
    use crate::cranes::Slip;
    use crate::robots::{Plan, Want};
    let (mut s, l, at, id) = in_orbit();
    let k = key(at);
    let hull = BLOCKS.id("ship hull");
    let want = |m: u16| Want { block: m, choice: None };
    let bar: Vec<_> = (0..12).map(|x| ([x, 0, 0], want(if x == 5 { BLOCKS.id("cockpit") } else { hull }))).collect();
    s.bots.drawn.insert(1, Plan { cells: bar, look: 0 });
    s.bots.drawn.insert(2, Plan { cells: vec![([0, 0, 0], want(*ship::PAD_ID))], look: 0 });
    assert_eq!(s.lay_in_yard(0, k, 2, 0, 30).unwrap_err(), "There is nothing to build of this plan.");
    for _ in 0..2 {
        s.lay_in_yard(0, k, 1, 0, 30).unwrap();
        run(&mut s, 6.0);
        assert_eq!(s.cranes_left(k), None);
    }
    let r = s.world.rigid.get(id).unwrap().clone();
    let helms: Vec<IVec3> = (0..r.cells.len() as i32).map(|j| IVec3::new(j % r.dims.x, j / r.dims.x % r.dims.y, j / (r.dims.x * r.dims.y))).filter(|c| ship::is_helm(r.cell(*c))).collect();
    assert_eq!(helms.len(), 2);
    assert!(helms.iter().all(|h| crate::yard::joined(&r, IVec3::ZERO, 64, *h).len() == 12));
    // its nose gone and another block there: told, not built over
    let nose = helms[0] + IVec3::new(6, 0, 0);
    s.world.rigid.set_cells(id, &[(nose, BLOCKS.id("steel")), (nose - IVec3::X, AIR)]);
    drain(&l);
    s.lay_in_yard(0, k, 1, 0, helms[0].x).unwrap();
    run(&mut s, 2.0);
    let said = chat(&l);
    assert!(said.iter().any(|t| t.starts_with("The ship is built. 1 of 12 blocks left out")), "{said:?}");
    // the store's slots are the plan's while the cranes build
    let other: Vec<Slot> = (0..items::CHEST_SLOTS).map(|j| (j < 6).then(|| Stack::new(BLOCKS.id("steel") + j as u16, 1))).collect();
    s.clients[0].creative = false;
    s.lay_in_yard(0, k, 1, 0, 60).unwrap();
    let asked = other.iter().flatten().map(|x| (*x, 256)).collect();
    let ask = s.cranes_ask(k, &other, asked);
    assert!(ask.iter().filter(|x| other.iter().flatten().any(|o| o.item == x.0.item)).all(|x| x.1 < ITEMS.stack(x.0.item) as u32));
    assert!(ask.iter().any(|x| x.0.item == hull && x.1 == 11), "{ask:?}");
    s.stop_cranes(k);
    // a damaged save's places are let be
    let slip = Slip { plan: 1, turn: 9, at: IVec3::new(20, 20, 5), free: true, on: true };
    let far = [IVec3::splat(i32::MIN), IVec3::new(60, 39, 30), IVec3::new(20, 20, 0), IVec3::new(500, 20, 5)];
    s.lifters.slips.clear();
    s.load_cranes(&vec![(at, far.map(|at| Slip { at, turn: 0, ..slip }).to_vec())]);
    assert!(s.cranes_left(k).is_none() && s.cranes_file().is_empty());
    s.load_cranes(&vec![(at, vec![Slip { plan: 77, ..slip }, slip])]);
    assert_eq!((s.cranes_left(k), s.cranes_file().len()), (Some(12), 1));
}

/// The plates in the longest berth's floor: all but its two striped edges and the 13 striped lines across it.
const FLOOR_5: usize = 200 * 40 - 2 * 200 - 13 * 38;

/// It hangs at the balance height; whoever is on it stands, breathes and is drawn back when they fall; a block placed is taken from the store, and told alone; the
/// yard's own blocks stay; and the elevator fills the store with what lies in it.
#[test]
fn a_yard_is_built_on_from_its_store() {
    let (mut s, l, at, id) = in_orbit();
    let t = s.stands(at).unwrap();
    let r = s.world.rigid.get(id).unwrap().clone();
    assert!((s.clients[0].phys.pos.distance(s.world.bodies[0].centre) - t.balance).abs() < 5.0);
    assert_eq!((count(&r, "titanium plating"), r.dims.x), (64 * 40 - 2 * 64 - 4 * 38, 71));
    s.clients[0].creative = false;
    let feet = s.clients[0].phys.pos;
    for _ in 0..60 {
        l.send(ToServer::Input(Default::default()));
        s.tick();
    }
    let c = &s.clients[0];
    assert!(c.phys.on_ground && c.aired && c.phys.pos.distance(feet) < 0.2 && c.vitals.dead.is_none(), "{:?} {}", c.phys.on_ground, c.phys.pos.distance(feet));
    // the store opened by its block
    let store = IVec3::new(2, 24, 1);
    assert_eq!(r.cell(store), BLOCKS.id("pod pad"));
    s.clients[0].phys.pos = r.to_world(store.as_dvec3() + DVec3::new(2.0, 0.5, 0.02));
    drain(&l);
    s.touch(0, id, store);
    s.tick();
    let under = s.clients[0].chest.expect("open");
    let got = drain(&l);
    assert!(got.iter().any(|m| matches!(m, ToClient::Opened { at: b, by: p, .. } if *b == under && DVec3::from(*p).distance(s.clients[0].phys.pos) < 3.0)) && got.iter().any(|m| matches!(m, ToClient::Chest { at, .. } if *at == under)));
    // one of a thing asks for more
    let hull = BLOCKS.id("ship hull");
    assert_eq!(s.fill(under, Stack::new(hull, 1)), 0);
    s.fill(at, Stack::new(hull, 64));
    s.fill(at, stack("cargo pod", 2));
    s.lifters.list.get_mut(&key(at)).unwrap().charge = 1e12;
    run(&mut s, (t.balance - t.radius) / engine::tether::CLIMBS + 5.0);
    let held = |s: &Server| s.chests[&key(under)].iter().flatten().filter(|x| x.item == hull).map(|x| x.n).sum::<u16>();
    assert_eq!(held(&s), 65, "{:?}", s.lifters.pods);
    // built from it, nothing in the pack; the last one stays
    let deck = IVec3::new(8, 21, 0);
    s.clients[0].phys.pos = r.to_world(DVec3::new(6.0, 21.5, 1.02));
    drain(&l);
    assert!(s.body_edit(0, id, deck + IVec3::Z, hull), "{:?}", chat(&l));
    assert_eq!(held(&s), 64);
    s.tick();
    let told = drain(&l);
    assert!(told.iter().any(|m| matches!(m, ToClient::Cells(v) if v == &vec![(id, (deck + IVec3::Z).to_array(), hull)])) && !told.iter().any(|m| matches!(m, ToClient::Rigid { full, .. } if full.iter().any(|b| b.id == id))));
    // the client that sets the same cell has the same body
    let mut mine = r.clone();
    mine.set_cell(deck + IVec3::Z, hull);
    let now = s.world.rigid.get(id).unwrap();
    assert!(mine.cells == now.cells && mine.pos == now.pos);
    // nothing is built where its floor is to grow, nor by who has nothing to pay with
    assert!(s.yard_forbids(id, IVec3::new(7 + 64, 20, 0), hull).is_some() && s.yard_forbids(id, IVec3::new(7 + 64, 20, 1), hull).is_none());
    assert!(!s.body_edit(0, id, deck + IVec3::Z * 2, BLOCKS.id("planks")));
    drain(&l);
    // its own floor cannot be dug
    s.clients[0].creative = true;
    assert!(!s.body_edit(0, id, deck, engine::blocks::AIR));
    s.clients[0].creative = false;
    // off it, the line draws back
    let down = r.rot * DVec3::Z;
    s.clients[0].phys.pos = r.to_world(DVec3::new(20.0, 20.0, 0.0)) - down * 30.0;
    run(&mut s, 1.5);
    assert!(s.clients[0].phys.pos.distance(s.yard_stand(at).unwrap().0) < 3.0, "{:?}", chat(&l));
    // and down by the door
    let door = IVec3::new(2, 21, 1);
    s.touch(0, id, door);
    assert_eq!(s.lifters.rides.len(), 1, "{:?}", chat(&l));
}

/// Pieces of a large engine placed one by one aboard form it, and one dug parts it again.
#[test]
fn a_large_engine_forms_in_a_yard() {
    let (mut s, l, _, id) = in_orbit();
    let p = engine::multiblocks::MULTIBLOCKS.named("large ship engine").unwrap();
    let mid = IVec3::new(10, 20, 1);
    let mut cells: Vec<IVec3> = p.cells(0).map(|c| mid + c.0).collect();
    cells.sort_by_key(|c| c.z);
    for c in &cells {
        s.clients[0].phys.pos = s.world.rigid.get(id).unwrap().to_world(DVec3::new(6.0, 20.5, 1.02));
        assert!(s.body_edit(0, id, *c, BLOCKS.id(if *c == mid { "large ship engine interface" } else { "engine frame" })), "{c} {:?}", chat(&l));
    }
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "large ship engine"), count(r, "large ship engine frame")), (1, 26));
    assert!(s.body_edit(0, id, mid + IVec3::new(-1, 0, 0), engine::blocks::AIR));
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "large ship engine"), count(r, "engine frame"), count(r, "elevator control desk")), (0, 25, 1));
}

/// A ship too big for the ground is taken out of the yard, saved in its berth, set down again as the same blocks, and flown to Luna, where it circles; and home into
/// its place again.
#[test]
fn a_huge_ship_flies_to_luna_and_back_to_its_yard() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    let whole = s.world.rigid.get(id).unwrap().clone();
    let seat = |s: &mut Server| {
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
    };
    seat(&mut s);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    let n = s.world.rigid.get(s.ships[0].body).unwrap().cells.iter().filter(|m| **m != engine::blocks::AIR).count();
    println!("{n} blocks, {:.0} t, {:.1} times its weight at home", s.ships[0].craft.dry / 1000.0, s.ships[0].craft.thrust / (s.ships[0].craft.dry * s.world.surface_g(0)));
    assert!(n > ship::MOST && s.ships[0].craft.orbit && count(s.world.rigid.get(id).unwrap(), "ship hull") == 0);
    run(&mut s, 3.0);
    assert_eq!(s.ships[0].dock, Dock::Full, "{:?}", chat(&l));
    // what its screen of worlds offers there
    drain(&l);
    s.ships[0].asked = 0;
    l.send(ToServer::Ways);
    run(&mut s, 0.1);
    let ways = drain(&l).into_iter().find_map(|m| if let ToClient::Ways(w) = m { Some(w) } else { None }).expect("asked for");
    assert_eq!((ways[0].short.as_str(), ways[1].short.as_str(), ways[1].can), ("Set it down", "Too big to land", ship::Can::No), "{ways:?}");
    // saved in its berth
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.yards_file(), s.yards_file());
    run(&mut back, 2.0);
    assert!(back.ships[0].dock != Dock::Away && back.ships[0].craft.orbit);
    // set down and taken out again
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty(), "{:?}", chat(&l));
    let r = s.world.rigid.get(id).unwrap();
    assert!(r.cells == whole.cells && r.pos.distance(whole.pos) < 0.01, "{}", r.pos.distance(whole.pos));
    assert!(s.lifters.yards.values().all(|y| y.laid.len() == 1 && y.laid[0].fuel > 0.0));
    seat(&mut s);
    run(&mut s, 3.0);
    chat(&l);
    // to Luna, and it stays over it
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l.send(ToServer::Bound(Some(luna as u16)));
    let t0 = std::time::Instant::now();
    run(&mut s, 200.0);
    println!("{:.2} ms a tick under way: {:?}", t0.elapsed().as_secs_f64() * 1000.0 / 4000.0, chat(&l));
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    assert!(s.world.nearest(p) == luna && s.ships[0].cross.is_none() && !s.ships[0].landing, "{:?}", chat(&l));
    run(&mut s, 60.0);
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    assert!(s.world.nearest(p) == luna && (2000.0..4000.0).contains(&s.world.altitude(p)), "{} m up", s.world.altitude(p));
    let fuel = s.ships[0].flight.fuel;
    run(&mut s, 60.0);
    assert!(s.ships[0].flight.fuel == fuel && s.ships[0].flight.burn == 0.0, "it goes round with its engines off");
    // home
    l.send(ToServer::Bound(Some(ship::STATION)));
    let mut t = 0.0;
    while s.ships[0].dock == Dock::Away && t < 400.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("home in {t} s: {:?}", chat(&l));
    run(&mut s, 5.0);
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty() && s.clients[0].vitals.dead.is_none(), "{:?}", chat(&l));
    assert!(s.world.rigid.get(id).unwrap().cells == whole.cells);
}

/// Its way ends over the smallest rock in the moon's own frame, and it goes on round it there: from as high as over Luna
/// Phobos let it slide off to Mars.
#[test]
fn a_huge_ship_stays_with_the_smallest_moon() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    run(&mut s, 3.0);
    let to = s.world.find("Phobos").unwrap();
    l.send(ToServer::Bound(Some(to as u16)));
    run(&mut s, 5.0);
    assert!(s.ships[0].cross.is_some() || s.ships[0].to.is_some(), "{:?}", chat(&l));
    let mut t = 0.0;
    while (s.ships[0].cross.is_some() || s.ships[0].to.is_some()) && t < 600.0 {
        run(&mut s, 5.0);
        t += 5.0;
    }
    let at = |s: &Server| {
        let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
        (s.world.frame_at(p), s.world.altitude(p))
    };
    println!("there in {t} s: {:?}, {:?}", at(&s), chat(&l));
    for _ in 0..10 {
        run(&mut s, 30.0);
        let (f, up) = at(&s);
        assert!(f == to && up > 0.0 && up < 1000.0, "{} {up:.0} m up", s.world.bodies[f].name);
    }
}

/// Just over the air it goes round as any ship does, engines off, and nobody holds it up: too slow, it comes down. With nobody at its helm the computer
/// then brings it into an orbit that stays; one that has no propellant left lies on the air's end.
#[test]
fn a_huge_ship_orbits_just_over_the_air() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    run(&mut s, 3.0);
    let ship = s.ships[0].body;
    // `share` of the speed a circle takes, `high` m over the datum, going east
    let throw = |s: &mut Server, high: f64, share: f64| {
        let (c, r) = (s.world.bodies[0].centre, s.world.bodies[0].radius);
        let d = DVec3::new(0.6, 0.8, 0.0);
        let p = c + d * (r + high);
        let own = crate::ships::turning(&s.world, 0).cross(p - c);
        let east = DVec3::Z.cross(d);
        let b = s.world.rigid.get_mut(ship).unwrap();
        (b.pos, b.rot) = (p, glam::DQuat::from_rotation_arc(DVec3::Z, d));
        let g = s.world.gravity(p).length();
        (s.ships[0].dock, s.ships[0].to) = (Dock::Away, None);
        s.ships[0].flight.v = east * (g * (r + high)).sqrt() * share - own;
    };
    let high = |s: &Server| s.world.altitude(s.world.rigid.get(ship).unwrap().pos);
    let round = |s: &Server| s.path(s.world.rigid.get(ship).unwrap().pos, s.ships[0].flight.v).is_some_and(|p| p.stays());
    // a circle at 1.8 km, a quarter of an hour, on no propellant
    throw(&mut s, 1800.0, 1.0);
    let fuel = s.ships[0].flight.fuel;
    run(&mut s, 900.0);
    println!("after a quarter of an hour {:.0} m up: {:?}", high(&s), chat(&l));
    assert!((1700.0..1900.0).contains(&high(&s)) && round(&s) && s.ships[0].flight.fuel == fuel);
    // too slow, its pilot aboard with no key held: it falls as far as the air, and is told
    throw(&mut s, 2200.0, 0.5);
    run(&mut s, 60.0);
    let told = chat(&l);
    println!("too slow: {:.0} m up: {told:?}", high(&s));
    assert!((1450.0..1700.0).contains(&high(&s)) && told.iter().any(|t| t.starts_with("The air starts here")), "{told:?}");
    // nobody at the helm: up and round
    s.ships[0].pilot = None;
    s.clients[0].rides = false;
    let strong = s.ships[0].craft.thrust;
    let heavy = s.ships[0].craft.dry * s.world.surface_g(0);
    println!("its engines push {:.2} times its weight", strong / heavy);
    // (the last with engines that push less than it weighs: a yard in orbit lets such ships go)
    for (h, share, push) in [(high(&s), 0.5, strong), (2500.0, 0.0, strong), (6000.0, 0.7, strong), (2500.0, 0.2, heavy * 0.6)] {
        throw(&mut s, h, share);
        s.ships[0].craft.thrust = push;
        s.ships[0].flight.fuel = s.ships[0].craft.tank;
        let fuel = s.ships[0].flight.fuel;
        run(&mut s, if push < heavy { 400.0 } else { 120.0 });
        println!("from {h:.0} m at {share}: {:.0} m up, {:.1} % of its propellant used", high(&s), (fuel - s.ships[0].flight.fuel) / s.ships[0].craft.tank * 100.0);
        let low = s.path(s.world.rigid.get(ship).unwrap().pos, s.ships[0].flight.v).unwrap().low;
        assert!(round(&s) && s.ships[0].flight.burn == 0.0 && low > 1600.0, "{low} {:?}", chat(&l));
    }
    // a trip begins from where it lies, with those engines too
    throw(&mut s, 1520.0, 0.0);
    // (fewer of the same engines: as weak, and as thrifty)
    s.ships[0].craft.flow *= s.ships[0].craft.thrust / strong;
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    s.ships[0].to = Some(s.world.find("Luna").unwrap() as u16);
    let (mut t, mut rounds) = (0, false);
    while s.ships[0].cross.is_none() && t < 160 {
        run(&mut s, 1.0);
        t += 1;
        let k = &s.ships[0];
        rounds |= k.auto.is_some_and(|a| matches!(a.leg, engine::ship::Leg::Round | engine::ship::Leg::Burn)) && s.path(s.world.rigid.get(ship).unwrap().pos, k.flight.v).is_some_and(|p| p.stays());
    }
    println!("{t} s, {:?}, cross {}", s.ships[0].auto, s.ships[0].cross.is_some());
    assert!(rounds, "it goes round first, by its own engines");
    println!("off after {t} s: {:?}", s.ships[0].flight);
    assert!(s.ships[0].cross.is_some(), "{:?}", chat(&l));
    (s.ships[0].cross, s.ships[0].to, s.ships[0].ends) = (None, None, None);
    s.ships[0].craft.flow *= strong / s.ships[0].craft.thrust;
    s.ships[0].craft.thrust = strong;
    // empty it cannot; with someone aboard who is out of the game it lies on the air's end, slowed for nobody
    s.ships[0].flight.fuel = 0.0;
    s.ships[0].riders.insert("away".into(), DVec3::ONE);
    throw(&mut s, 2500.0, 0.2);
    let whole = s.clients[0].vitals.health;
    for _ in 0..2400 {
        s.ships[0].riders.insert("away".into(), DVec3::ONE);
        s.tick();
    }
    assert!((1400.0..1700.0).contains(&high(&s)) && s.clients[0].vitals.health == whole, "{}", high(&s));
}

/// How high over the datum the land as made is under `p` of body `on`.
fn low_at(w: &World, on: usize, p: DVec3) -> f64 {
    let b = &w.bodies[on];
    b.height((p - b.centre).normalize()) - b.radius
}

/// A huge ship with empty tanks that falls out of its orbit goes on down into the air, where it breaks up ([draft], the developer, 2026-12-24): who is aboard is
/// told in time, stands on the ground clear of it unhurt, and its pieces come down each with its own bang and hole, next to none of its blocks lost. On an airless
/// moon it breaks at the ground.
#[test]
fn a_huge_ship_with_empty_tanks_breaks_up() {
    // (Terra over a deep sea too: its floor lies far under the datum)
    for (body, sea) in [("Terra", false), ("Terra", true), ("Luna", false)] {
        let (mut s, l, _, id) = in_orbit();
        s.clients[0].aired = true;
        let helm = build(&mut s, id, 64, 20, 12);
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
        run(&mut s, 3.0);
        let ship = s.ships[0].body;
        let on = s.world.find(body).unwrap();
        let (c, r) = (s.world.bodies[on].centre, s.world.bodies[on].radius);
        let low = |d: DVec3| s.world.bodies[on].height(d) - r;
        let d = (0..4000).map(|k| DVec3::new((k as f64 * 2.4).cos(), (k as f64 * 2.4).sin(), k as f64 / 2000.0 - 1.0).normalize()).find(|d| sea && low(*d) < -14.0).unwrap_or(DVec3::new(0.6, 0.8, 0.0));
        assert!(!sea || low(d) < -14.0);
        let helm = s.ships[0].helm;
        let top = s.ring(on).0 + 200.0;
        let b = s.world.rigid.get_mut(ship).unwrap();
        (b.pos, b.rot) = (c + d * (r + top), glam::DQuat::from_rotation_arc(DVec3::Z, d));
        let blocks = b.cells.iter().filter(|m| **m != AIR).count();
        let seat = b.to_world(helm.as_dvec3() + DVec3::splat(0.5));
        s.clients[0].phys.pos = seat;
        // (the moon's ground comes in off a worker; until then the ship waits)
        while !s.world.loaded(on) {
            s.tick();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        (s.ships[0].dock, s.ships[0].to, s.ships[0].flight.fuel) = (Dock::Away, None, 0.0);
        // (slower across than keeps a ship up over the small moon)
        s.ships[0].flight.v = DVec3::Z.cross(d) * 5.0 - d * 60.0;
        drain(&l);
        // (built in creative, come down in survival: a fall or a knock would tell)
        s.clients[0].creative = false;
        let whole = s.clients[0].vitals.health;
        let (mut told, mut bangs, mut slow, mut torn) = (Vec::new(), Vec::new(), 0.0f64, None);
        for t in 0..1600 {
            // (the world saved and loaded on its way down: the mark is lost and it hangs; it goes on falling. Over the moon that takes minutes)
            if let (true, Some(b), Some(k)) = (t == 100 && body == "Terra", s.world.rigid.get(ship), s.ships.first_mut()) {
                assert!(k.doomed && s.world.altitude(b.pos) < 1440.0, "{:.0}", s.world.altitude(b.pos));
                (k.doomed, k.flight.v) = (false, DVec3::ZERO);
            }
            let t0 = std::time::Instant::now();
            s.tick();
            if let (true, Some(b)) = (t % 200 == 0, s.world.rigid.get(ship)) {
                println!("{body}: {t}: {:.0} m up, {:?}", s.world.altitude(b.pos), s.ships.first().map(|s| s.flight.v.length()));
            }
            slow = slow.max(t0.elapsed().as_secs_f64() * 1000.0);
            if torn.is_none() && s.ships.is_empty() {
                assert!(t > 110);
                torn = Some(t);
                println!("{body}: broke after {:.0} s, tick {:.0} ms, {} pieces", t as f64 / TICK_HZ, t0.elapsed().as_secs_f64() * 1000.0, s.world.rigid.list.iter().filter(|b| b.debris).count());
            }
            for m in drain(&l) {
                match m {
                    ToClient::Events(e) => bangs.extend(e.into_iter().filter_map(|e| if let engine::events::Event::Crash { at, speed, .. } = e { Some((t, s.world.altitude(s.world.block_centre(at)).round(), speed.round())) } else { None })),
                    m => told.extend(m.told()),
                }
            }
        }
        println!("{body}, sea {sea}: {told:?}\nbangs {bangs:?}, slowest tick {slow:.0} ms");
        assert!(torn.is_some() && told.iter().any(|t| t.contains("falling")), "{told:?}");
        assert!(told.iter().any(|t| t.contains("broke into")), "{told:?}");
        let me = &s.clients[0];
        // (put down as it broke, not dropped from up there)
        let stands = s.world.water_surface(me.phys.pos - phys::up(&s.world, me.phys.pos)).is_some() || s.world.altitude(me.phys.pos) - low_at(&s.world, on, me.phys.pos) < 12.0;
        assert!(stands && me.vitals.health == whole, "{} up, {} of {whole}", s.world.altitude(me.phys.pos), me.vitals.health);
        assert!(me.vitals.dead.is_none() && !phys::blocked(&s.world, me.phys.pos) && s.world.altitude(me.phys.pos) < 420.0, "{:?} {:.0}", me.vitals.dead, s.world.altitude(me.phys.pos));
        assert!(bangs.len() > if body == "Terra" { 4 } else { 0 } && s.shards.is_empty(), "{bangs:?}");
        // (what fell into a hole's rim or on another's edge drops as its item)
        let hull = BLOCKS.id("ship hull");
        let lies = s.world.edits.iter().flat_map(|e| e.1.values()).filter(|m| **m == hull).count() + s.world.rigid.list.iter().filter(|b| b.debris).flat_map(|b| &b.cells).filter(|m| **m == hull).count();
        println!("{body}: {lies} hull blocks of {blocks} blocks lie there");
        assert!(lies * 100 > blocks * 95, "{lies} of {blocks}");
    }
}

/// Each stage makes the berth longer, and what was built there stays where it was.
#[test]
fn a_yard_grows_with_its_elevator() {
    let (mut s, _l, at, id) = in_orbit();
    let helm = build(&mut s, id, 20, 8, 6);
    let was = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3());
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    let t0 = std::time::Instant::now();
    run(&mut s, 1.1);
    println!("{:.0} ms for the second it grew in", t0.elapsed().as_secs_f64() * 1000.0);
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((r.dims.x, count(r, "titanium plating")), (7 + RULES.stages[4].yard, FLOOR_5));
    assert!(r.to_world(helm.as_dvec3()).distance(was) < 0.01 && ship::is_helm(r.cell(helm)));
}

/// `/elevator 2` builds an anchor on dry ground at the equator and stands who asked in its yard; asked again with more it grows.
#[test]
fn a_command_builds_an_elevator_and_its_yard() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::Chat("/elevator 2".into()));
    run(&mut s, 0.2);
    assert!(s.lifters.list.is_empty(), "a survival player builds none");
    s.clients[0].creative = true;
    for (stage, long) in [(2, 96), (5, 200), (1, 200)] {
        l.send(ToServer::Chat(format!("/elevator {stage}")));
        run(&mut s, 1.1);
        assert_eq!(s.lifters.list.len(), 1);
        let y = s.lifters.yards.values().next().expect("a yard");
        assert_eq!(y.long, long, "{:?}", chat(&l));
        assert!(s.yard_stand(y.at).unwrap().0.distance(s.clients[0].phys.pos) < 1.0);
    }
}

/// A ship set down keeps its fuel with its cockpit moved, its unit's oxygen comes out of the yard's store, what a chest of it holds goes there,
/// and who logged out aboard stands in the yard again.
#[test]
fn what_a_ship_held_is_kept_when_it_is_set_down() {
    let (mut s, l, at, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 24, 8, 6);
    let unit = helm + IVec3::new(2, 0, 0);
    let chest = helm + IVec3::new(2, 1, 0);
    s.world.rigid.set_cells(id, &[(unit, BLOCKS.id("ship life support")), (chest, BLOCKS.id("chest"))]);
    let store = s.world.block_at(s.world.block_centre(Block { pos: IVec3::new(at.pos.x, at.pos.y, s.world.bodies[0].layers - 1), ..at }));
    assert!(s.is_store(store));
    s.fill(store, stack("oxygen tank", 1));
    s.fill(store, stack("oxygen tank", 1));
    s.fill(store, stack("fusion cell", 9));
    s.clients[0].creative = false;
    let seat = |s: &mut Server, helm: IVec3| {
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
    };
    seat(&mut s, helm);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    run(&mut s, 4.0);
    let tank = ITEMS.named("oxygen tank").unwrap();
    let tanks = |v: &[Slot]| v.iter().flatten().filter(|t| t.item == tank).map(|t| t.n as u32).sum::<u32>();
    assert_eq!((s.ships[0].chests.iter().map(|c| tanks(&c.1)).sum::<u32>(), tanks(&s.chests[&key(store)])), (1, 1), "{:?}", chat(&l));
    let fuel = s.ships[0].flight.fuel;
    assert!(fuel > 0.0);
    // (its chest is named, up here and in the yard after)
    let named = |s: &Server| {
        let b = s.world.rigid.get(s.ships[0].body).unwrap();
        let v: Vec<_> = s.labels.aboard.iter().filter(|x| x.0 .0 == b.id).map(|(k, n)| (BLOCKS.get(b.cell(IVec3::from_array(k.1))).unwrap().name.clone(), n.clone())).collect();
        v
    };
    let c = chest - helm + s.ships[0].helm;
    s.labels.aboard.insert((s.ships[0].body, c.to_array()), "Food".into());
    run(&mut s, 1.5);
    assert_eq!(named(&s), [("chest".to_string(), "Food".to_string())]);
    // (one who left the server two blocks from the cockpit)
    let aboard = s.ships[0].helm.as_dvec3() + DVec3::new(2.5, 0.5, 0.0);
    s.ships[0].riders.insert("bo".into(), aboard);
    s.clients[0].player.name = "ape".into();
    let mut bo = s.snapshot().players.first().cloned().expect("the one here");
    (bo.name, bo.pos) = ("bo".into(), [0.0; 3]);
    s.absent.insert("bo".into(), bo);
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty(), "{:?}", chat(&l));
    run(&mut s, 1.5);
    assert_eq!((s.labels.yards.len(), s.labels.aboard.len()), (1, 0), "set down with it");
    let r = s.world.rigid.get(id).unwrap();
    assert!(DVec3::from_array(s.absent["bo"].pos).distance(r.to_world(helm.as_dvec3() + DVec3::new(2.5, 0.5, 0.0))) < 0.1);
    // the unit still holds a tank: not to be dug before that is out
    s.clients[0].creative = true;
    s.clients[0].phys.pos = r.to_world(unit.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    assert!(!s.body_edit(0, id, unit, engine::blocks::AIR));
    s.touch(0, id, unit);
    assert_eq!(tanks(&s.chests[&key(store)]), 2, "{:?}", chat(&l));
    assert!(s.body_edit(0, id, unit, engine::blocks::AIR), "{:?}", chat(&l));
    s.clients[0].creative = false;
    // the cockpit one block on: the same fuel
    let to = helm + IVec3::X;
    s.world.rigid.set_cells(id, &[(helm, engine::blocks::AIR), (to, BLOCKS.id("cockpit"))]);
    seat(&mut s, to);
    assert_eq!((s.ships.len(), s.ships[0].flight.fuel), (1, fuel), "{:?}", chat(&l));
    run(&mut s, 1.5);
    assert_eq!((named(&s), s.labels.yards.len()), (vec![("chest".to_string(), "Food".to_string())], 0), "out again with it");
    assert!(s.lifters.yards.values().all(|y| y.laid.is_empty()));
}

/// Half an engine over the berth's edge is no ship's; and nothing is built so far out that the yard could not grow to its longest any more.
#[test]
fn a_yard_refuses_what_would_break_it() {
    let (mut s, l, at, id) = in_orbit();
    let helm = build(&mut s, id, 24, 8, 6);
    let p = engine::multiblocks::MULTIBLOCKS.named("large ship engine").unwrap();
    // (its middle on the berth's last row, one row of it over the rail; joined to the hull by a wall)
    let mid = IVec3::new(12, 1, 2);
    let mut set: Vec<(IVec3, u16)> = p.cells(0).map(|(d, _)| (mid + d, BLOCKS.id(if d == IVec3::ZERO { "large ship engine" } else { "large ship engine frame" }))).collect();
    set.push((mid + IVec3::new(0, 1, 2), BLOCKS.id("ship hull")));
    set.retain(|c| c.0.z > 0);
    s.world.rigid.set_cells(id, &set);
    let r = s.world.rigid.get(id).unwrap();
    s.put(0, r.to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02)), DVec3::X);
    chat(&l);
    s.touch(0, id, helm);
    assert!(s.ships.is_empty() && chat(&l).iter().any(|t| t.contains("not all over the berth")));
    let hull = BLOCKS.id("ship hull");
    assert!(s.yard_forbids(id, IVec3::new(20, 60, 0), hull).is_some() && s.yard_forbids(id, IVec3::new(20, 48, 0), hull).is_none());
    assert!(s.yard_forbids(id, IVec3::new(20, 44, 0), BLOCKS.id("elevator control desk")).is_some());
    // built to every corner that is let, it still grows
    for c in [IVec3::new(-7, -7, -7), IVec3::new(213, 48, 32)] {
        assert!(s.yard_forbids(id, c, hull).is_none(), "{c}");
        let low = -s.world.rigid.get(id).unwrap().dims.min(IVec3::ZERO);
        let c = if c.x > 0 { c + 7 } else { c } + low;
        assert!(s.world.rigid.set_cell(id, c, hull), "{c}");
    }
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    run(&mut s, 1.1);
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "titanium plating"), r.dims), (FLOOR_5, IVec3::new(221, 56, 40)));
}

/// What the largest yard costs with a hull of its whole berth in it: `docs/perf-debt.md` has the numbers.
#[test]
#[ignore = "a measurement"]
fn cost_of_a_yard() {
    let (mut s, l, at, id) = in_orbit();
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    run(&mut s, 1.1);
    let helm = build(&mut s, id, 192, 36, 28);
    let hull = BLOCKS.id("ship hull");
    let r = s.world.rigid.get(id).unwrap();
    println!("{} blocks in {} cells", r.cells.iter().filter(|m| **m != engine::blocks::AIR).count(), r.cells.len());
    s.put(0, r.to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02)), DVec3::X);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    assert!(s.body_edit(0, id, helm + IVec3::new(0, 0, 1), hull), "{:?}", chat(&l));
    println!("a block placed: {:.1} ms", ms(t));
    let t = std::time::Instant::now();
    (0..100).for_each(|_| s.tick());
    println!("a tick with it standing: {:.2} ms", ms(t) / 100.0);
    // (its upper half gone, and the cranes at it)
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("building plan").unwrap(), 1));
    s.clients[0].creative = true;
    s.clients[0].hand = 0;
    let k = key(at);
    let t = std::time::Instant::now();
    println!("{}, drawn in {:.1} ms", s.draw_in_yard(0, 0, k, helm, 0), ms(t));
    let plan = s.clients[0].slots[0].unwrap().payload;
    let whole = s.world.rigid.get(id).unwrap().cells.clone();
    let r = s.world.rigid.get(id).unwrap();
    let off: Vec<(IVec3, u16)> = (0..r.cells.len() as i32).map(|j| IVec3::new(j % r.dims.x, j / r.dims.x % r.dims.y, j / (r.dims.x * r.dims.y))).filter(|c| c.z > 16 && r.cell(*c) != AIR).map(|c| (c, AIR)).collect();
    s.world.rigid.set_cells(id, &off);
    let t = std::time::Instant::now();
    println!("{:?}, laid out in {:.1} ms", s.lay_in_yard(0, k, plan, 0, 100), ms(t));
    let t = std::time::Instant::now();
    (0..100).for_each(|_| s.tick());
    println!("a tick with the cranes at work: {:.2} ms", ms(t) / 100.0);
    s.stop_cranes(k);
    s.world.rigid.get_mut(id).unwrap().cells = whole;
    let t = std::time::Instant::now();
    s.touch(0, id, helm);
    println!("taken out: {:.1} ms", ms(t));
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    let t = std::time::Instant::now();
    s.tick();
    println!("the tick that tells it whole: {:.1} ms", ms(t));
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l.send(ToServer::Bound(Some(luna as u16)));
    let t = std::time::Instant::now();
    (0..400).for_each(|_| s.tick());
    println!("a tick with it under way: {:.2} ms", ms(t) / 400.0);
}

/// The yard's frame is solid (ADR 0659): boots hold to it, the tower beside the porch is climbed from its foot to the deck round its top, an arm
/// is stood on, nobody is drawn back from it, there is air for the suit, and stepping off its edge one falls no further than a part under it holds.
#[test]
fn the_yards_frame_is_walked_and_climbed() {
    use engine::phys::{self, Input, Player};
    use engine::tether;
    let (mut s, l, at, _) = in_orbit();
    let t = tether::Tether::of(&s.world, at.body as usize).unwrap();
    let y = tether::yard(&s.world, at, t.balance);
    let across = y.up.cross(y.along);
    let long = RULES.stages[0].yard as f64;
    assert!(!s.world.frames.is_empty());
    let parts = engine::yardframe::parts(&y, long);
    let tower = parts.iter().find(|p| p.model == "yard tower").unwrap().at;
    let over = |p: DVec3| (p - y.middle).dot(y.up);
    // up the tower's outer side from any lane of it, W held: over its galleries' edges, and round the wide head's (on the berth's side a walk
    // hangs from it: there one steers round)
    for lane in -3..=3 {
        let mut p = Player::at(tower + across * 14.0 + y.up * 3.85 + y.along * lane as f64, -across);
        assert!(!phys::blocked(&s.world, p.pos), "on its walk's roof");
        let mut top = 0.0f64;
        for _ in 0..(60.0 / phys::DT) as usize {
            phys::step(&s.world, &mut p, &Input { mv: [1.0, 0.0], fwd: (-across).as_vec3().to_array(), ..Default::default() }, phys::DT);
            top = top.max(over(p.pos));
        }
        println!("lane {lane}: {top:.1} m up after a minute");
        assert!(top > 38.0, "lane {lane}: {top}");
    }
    // stood on a deck or an arm it stays, a server's player too
    let ribs: Vec<_> = parts.iter().filter(|p| p.model == "yard rib").collect();
    assert_eq!(ribs.len(), 6);
    let mut stood = 0;
    for at in [tower + y.up * 45.0 - across * 6.0, ribs[0].at + ribs[0].way * 36.0 + y.up * 60.0, ribs[1].at + ribs[1].way * 38.0 + y.up * 60.0] {
        // (down to the first part under it)
        let Some(d) = (0..400).map(|k| k as f64 * 0.2).find(|d| phys::blocked(&s.world, at - y.up * *d)) else { continue };
        let feet = at - y.up * (d - 0.25);
        s.put(0, feet, y.along);
        run(&mut s, 2.0);
        let was = s.clients[0].phys.pos;
        run(&mut s, 5.0);
        let c = &s.clients[0];
        assert!(c.phys.pos.distance(was) < 0.02 && was.distance(feet) < 3.0 && c.aired, "{:?}", chat(&l));
        assert!(phys::up(&s.world, was).dot(y.up) > 0.9999);
        stood += 1;
    }
    assert_eq!(stood, 3);
    // one deep in a part (it came where they floated) walks out of it
    let mut p = Player::at(tower + y.up * 12.0, across);
    assert!((0..=16).all(|k| s.world.in_frame(p.pos + y.up * (0.25 * k as f64))));
    for _ in 0..(20.0 / phys::DT) as usize {
        phys::step(&s.world, &mut p, &Input { mv: [0.0, 1.0], fwd: across.as_vec3().to_array(), ..Default::default() }, phys::DT);
    }
    assert!(!phys::blocked(&s.world, p.pos), "{:?}", p.pos - tower);
    // a ship goes through the frame, and so does who stands on it
    let (stone, dims) = (BLOCKS.id("stone"), glam::IVec3::new(9, 9, 1));
    let rot = glam::DQuat::from_mat3(&glam::DMat3::from_cols(y.along, y.up.cross(y.along), y.up));
    let deck = tower + y.up * 12.0;
    let mut cells = vec![stone; 81];
    cells[0] = BLOCKS.id("cockpit");
    // (a ship, not a wreck: debris has no deck)
    let id = s.world.rigid.spawn(dims, cells, deck, rot, false);
    s.world.rigid.get_mut(id).unwrap().shape();
    s.world.rigid.decks.push(id);
    let feet = deck + y.up * 0.51;
    assert!(s.world.frames.hits(feet));
    assert!(s.world.on_ship(feet), "aboard");
    assert!(!phys::blocked(&s.world, feet));
    let mut p = Player::at(feet, across);
    (0..120).for_each(|_| { phys::step(&s.world, &mut p, &Input { fwd: across.as_vec3().to_array(), ..Default::default() }, phys::DT); });
    assert!(p.pos.distance(feet) < 0.1, "{}", p.pos.distance(feet));
    s.world.rigid.decks.retain(|d| *d != id);
    // the berth and what is built round it stay free
    for x in 0..long as i32 {
        for w in [-20.0, 0.0, 20.0] {
            for h in [2.0, 16.0, 30.0] {
                let q = y.middle + y.along * (x as f64 + 7.5) + across * w + y.up * h;
                assert!(!s.world.frames.hits(q), "{x} {w} {h}");
            }
        }
    }
    let t0 = std::time::Instant::now();
    let q = y.middle + y.along * 30.0 + y.up * 1.5;
    let n = (0..10_000).filter(|_| s.world.frames.hits(q) || s.world.frames.holds(q).is_some()).count();
    println!("{:.2} us a look over the berth ({n})", t0.elapsed().as_secs_f64() * 100.0);
}

/// On kerosene a huge ship reaches Jupiter's moons and no small one does (the developer, 2026-12-24): it takes methane tanks for the way there and
/// back in its chests, is told how many it lacks, and burns half of them as it sets out.
#[test]
fn a_huge_ship_reaches_jupiter_on_methane() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    // its fusion engines changed for kerosene ones, its walls for tanks, and chests behind the cockpit
    let (swap, chest) = ([("fusion ship engine", "large ship engine"), ("fusion ship engine frame", "large ship engine frame")].map(|(a, b)| (BLOCKS.id(a), BLOCKS.id(b))), BLOCKS.id("chest"));
    let r = s.world.rigid.get_mut(id).unwrap();
    for m in &mut r.cells {
        *m = swap.iter().find(|w| w.0 == *m).map_or(*m, |w| w.1);
    }
    let o = IVec3::new(7, 2, 4);
    for (x, y, z) in (1..7).flat_map(|w| (1..19).flat_map(move |y| (1..11).map(move |z| (w * 8, y, z)))) {
        r.set_cell(o + IVec3::new(x, y, z), BLOCKS.id("fuel tank"));
    }
    let chests: Vec<IVec3> = (0..8).map(|k| helm + IVec3::new(0, 2 + k, 0)).collect();
    for c in &chests {
        r.set_cell(*c, chest);
    }
    let com = r.shape().com;
    r.shape = None;
    let now = r.shape().com;
    r.pos += r.rot * (now - com);
    s.world.rigid.changed(id);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    run(&mut s, 3.0);
    let far = ship::far("chemical", "Terra", "Ganymede").unwrap();
    let each = far.takes(s.ships[0].craft.dry) as usize;
    println!("{:.0} t dry, {:.0} t of fuel, {each} methane tanks a way", s.ships[0].craft.dry / 1000.0, s.ships[0].craft.tank / 1000.0);
    s.clients[0].creative = false;
    let at = |s: &Server, n: &str| s.world.rows.iter().position(|r| r.name == n).unwrap();
    let (moon, mars) = (at(&s, "Ganymede"), at(&s, "Mars"));
    let plan = |s: &Server, t: usize| s.to_body(&s.ships[0], s.world.rigid.get(s.ships[0].body).unwrap(), t, None, false);
    let why = |p: Result<crate::ships::Plan, crate::ships::Not>| p.map(|p| p.short).map_err(|n| (n.short, n.say));
    assert!(plan(&s, mars).is_ok());
    assert_eq!(why(plan(&s, moon)), Err(("No methane".into(), format!("Bring {} more methane tanks.", each * 2))));
    let tank = ITEMS.named("methane tank").unwrap();
    let slots = |s: &Server, n: &str| s.ships[0].cargo().flatten().flatten().filter(|x| ITEMS.name(x.item) == n).count();
    // (nobody opened its chests, so they hold nothing yet)
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let d = b.dims;
    let at = (0..b.cells.len() as i32).filter(|k| b.cells[*k as usize] == chest).map(|k| IVec3::new(k % d.x, k / d.x % d.y, k / d.x / d.y));
    let mut load: Vec<_> = at.map(|c| (c, vec![None; items::CHEST_SLOTS])).collect();
    load.iter_mut().flat_map(|c| &mut c.1).take(each * 2).for_each(|x| *x = Some(Stack::new(tank, 1)));
    s.ships[0].chests = load;
    *s.item_made.entry(tank).or_default() += each as i64 * 2;
    assert_eq!(slots(&s, "methane tank"), each * 2);
    assert_eq!(why(plan(&s, moon)), Ok("40 min".into()));
    // a small one on the same engines does not
    s.ships[0].craft.orbit = false;
    assert_eq!(why(plan(&s, moon)), Err(("Too far".into(), "Only a huge ship gets there.".into())));
    let saturn = s.world.rows.iter().position(|r| r.name == "Saturn").unwrap();
    assert_eq!(why(plan(&s, saturn)), Err(("Too far".into(), "Needs better engines.".into())));
    s.ships[0].craft.orbit = true;
    l.send(ToServer::Bound(Some(moon as u16)));
    // (round to where it burns first; the methane goes with that burn)
    let mut t = 0;
    while s.ships[0].cross.is_none() && t < 400 {
        assert_eq!(slots(&s, "methane tank"), each * 2);
        run(&mut s, 1.0);
        t += 1;
    }
    assert!(s.ships[0].cross.is_some_and(|c| c.to as usize == moon), "{:?}", chat(&l));
    assert_eq!((slots(&s, "methane tank"), slots(&s, "empty tank")), (each, each));
}

/// A press aboard a huge ship runs off its batteries and does again what was started in it, out of the ship's chests and back into them, until
/// what goes in is taken out by hand; without power it stands; and a cargo catcher aboard takes what the world under it throws up.
#[test]
fn machines_work_aboard_a_huge_ship() {
    use engine::items::Holder;
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 100, 20, 12);
    let [press, pack, chest, catcher] = [IVec3::new(0, 2, 0), IVec3::new(0, 3, 0), IVec3::new(0, 1, 0), IVec3::new(0, 4, 0)].map(|d| helm + d);
    let r = s.world.rigid.get_mut(id).unwrap();
    for (c, m) in [(press, "hydraulic press"), (pack, "battery rack"), (chest, "chest"), (catcher, "cargo catcher")] {
        r.set_cell(c, BLOCKS.id(m));
    }
    s.world.rigid.changed(id);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    run(&mut s, 2.0);
    let ship = s.ships[0].body;
    let r = s.world.rigid.get(ship).unwrap();
    let at = |m: &str| {
        let k = r.cells.iter().position(|x| *x == BLOCKS.id(m)).unwrap() as i32;
        IVec3::new(k % r.dims.x, k / r.dims.x % r.dims.y, k / r.dims.x / r.dims.y)
    };
    let (press, pack, chest) = (at("hydraulic press"), at("battery rack"), at("chest"));
    assert!(press.x > 45, "well along a ship of a hundred metres: {press}");
    let item = |n: &str| ITEMS.named(n).unwrap();
    let (ingot, plate) = (item("copper ingot"), item("copper plate"));
    s.ships[0].chests = vec![(chest, vec![Some(Stack::new(ingot, 40)); 1].into_iter().chain(vec![None; items::CHEST_SLOTS - 1]).collect())];
    *s.item_made.entry(ingot).or_default() += 48;
    s.clients[0].slots[0] = Some(Stack::new(ingot, 8));
    s.clients[0].creative = false;
    let count = |s: &Server, i: u16| s.ships[0].cargo().flatten().flatten().filter(|x| x.item == i).map(|x| x.n).sum::<u16>();
    // its window opens and takes the ingots; with no power nothing comes of them
    s.clients[0].seat = None;
    let feet = s.world.rigid.get(ship).unwrap().to_world(press.as_dvec3() + DVec3::new(-1.0, 0.5, 0.02));
    s.put(0, feet, DVec3::X);
    s.ships[0].charge.clear();
    drain(&l);
    s.touch(0, ship, press);
    let told = drain(&l);
    let name = told.iter().find_map(|m| if let ToClient::Opened { at, aboard: Some((_, m)), .. } = m { (*m == BLOCKS.id("hydraulic press")).then_some(*at) } else { None }).expect("it opens");
    assert!(told.iter().all(|m| engine::net::fits(&s.world, m)));
    assert_eq!(engine::ship::aboard_of(&s.world, ship, name), Some(press));
    assert!(s.items(0, (Holder::Ape, 0), (Holder::Furnace(name), engine::furnace::IN as u16), 8));
    run(&mut s, 6.0);
    assert_eq!(count(&s, plate), 0);
    // with its battery full it presses those and then what the chest holds, but for the last lot, taken out by hand
    s.ships[0].charge = vec![(pack, 1.0e7)];
    run(&mut s, 5.0);
    assert!(count(&s, plate) >= 8 && s.ships[0].chests[0].1.iter().flatten().any(|x| x.item == plate), "{:?}", s.ships[0].chests);
    assert!(s.ships[0].charge[0].1 < 1.0e7 && s.ships[0].charge[0].1 > 9.0e6, "{:?}", s.ships[0].charge);
    let f = s.furnace_held(0, name);
    assert_eq!(f.slots[engine::furnace::IN].map(|x| (x.item, x.n)), Some((ingot, 8)), "fetched by itself: {f:?}");
    assert!(drain(&l).iter().any(|m| matches!(m, ToClient::Furnace { at, .. } if *at == name)) && s.clients[0].furnace == Some(name));
    assert!(s.items(0, (Holder::Furnace(name), engine::furnace::IN as u16), (Holder::Ape, 0), 8));
    let had = count(&s, plate);
    run(&mut s, 6.0);
    assert_eq!((count(&s, plate), count(&s, ingot)), (had, 40 - had), "it stands until it is started again");
    assert!(s.items(0, (Holder::Ape, 0), (Holder::Furnace(name), engine::furnace::IN as u16), 8));
    run(&mut s, 30.0);
    assert_eq!((count(&s, plate), count(&s, ingot)), (48, 0));
    // thrown up from the ground under it, and from another world not
    let here = s.world.nearest(s.world.rigid.get(ship).unwrap().pos);
    let rod = Stack::new(item("steel ingot"), 20);
    assert_eq!((s.caught_aboard(here, rod), s.caught_aboard(here + 1, rod)), (0, 20));
    assert_eq!(count(&s, rod.item), 20);
    // (and seen coming up to the ship)
    assert_eq!(s.events.iter().filter(|e| matches!(e, Event::Aboard { ship: b, .. } if *b == ship)).count(), 1, "{:?}", s.events);
    s.ships[0].charge.clear();
    run(&mut s, 1.0);
    assert_eq!(s.caught_aboard(here, rod), 20, "no power, no catch");
    // a work that leaves its container empty goes on too: the empty one into the chest, a half full one left alone
    s.world.rigid.get_mut(ship).unwrap().set_cell(press, BLOCKS.id("chemical reactor"));
    s.world.rigid.changed(ship);
    s.ships[0].furnaces.clear();
    let (tank, lox, can) = (item("methane tank"), item("oxygen tank"), item("empty canister"));
    let two = |i: u16, n: u16| [Some(Stack::new(i, n)); 2];
    let hold: Vec<Slot> = two(tank, 1).into_iter().chain(two(lox, 1)).chain(two(can, ITEMS.stack(can).min(16))).collect();
    s.ships[0].chests = vec![(chest, hold.into_iter().chain(vec![None; items::CHEST_SLOTS - 6]).collect())];
    let mut f = engine::furnace::Furnace::default();
    f.choice = engine::recipes::RECIPES.works.iter().find(|w| w.input.0 == tank && w.inputs().any(|p| p.0 == can)).map(|w| w.name.clone());
    s.ships[0].furnaces.push((press, f));
    s.ships[0].charge = vec![(pack, 1.0e7)];
    run(&mut s, 60.0);
    assert_eq!((count(&s, item("propellant canister")), count(&s, item("empty tank")), count(&s, tank)), (32, 4, 0), "{:?}", s.ships[0].furnaces);
    s.world.rigid.get_mut(ship).unwrap().set_cell(press, BLOCKS.id("hydraulic press"));
    s.world.rigid.changed(ship);
    s.ships[0].furnaces = vec![(press, { let mut f = engine::furnace::Furnace::default(); f.choice = engine::recipes::RECIPES.works.iter().find(|w| w.input.0 == ingot && w.machine == Some(BLOCKS.id("hydraulic press"))).map(|w| w.name.clone()); f })];
    // a magnet motor beside it drives it half as fast again, as on the ground
    let mut in_ten = |s: &mut Server| {
        s.ships[0].charge = vec![(pack, 1.0e7)];
        s.ships[0].chests[0].1 = vec![Some(Stack::new(ingot, 64)), Some(Stack::new(ingot, 64))].into_iter().chain(vec![None; items::CHEST_SLOTS - 2]).collect();
        run(s, 4.0);
        let had = count(s, plate);
        run(s, 20.0);
        count(s, plate) - had
    };
    let plain = in_ten(&mut s);
    s.world.rigid.get_mut(ship).unwrap().set_cell(press + IVec3::Z, BLOCKS.id("magnet motor"));
    s.world.rigid.changed(ship);
    let geared = in_ten(&mut s);
    assert!((geared as f64 / plain as f64 - 1.5).abs() < 0.3, "{plain} then {geared}");
    // a switch on the chest, linked to the press, stops it at the stack it counts, and it goes on once there is room
    let m = BLOCKS.id("automatic switch");
    assert_eq!(engine::signal::of(m), Some(true));
    let sw = chest - crate::signals::back_step(m);
    assert_eq!(s.world.rigid.get(ship).unwrap().cell(sw), engine::blocks::AIR);
    let mut set = engine::signal::Signal::default();
    assert!(set.count(plate, 1) && set.link(press - sw));
    s.world.rigid.get_mut(ship).unwrap().set_cell(sw, m);
    s.world.rigid.changed(ship);
    s.ships[0].chests.push((sw, set.slots()));
    s.ships[0].charge = vec![(pack, 1.0e7)];
    s.ships[0].chests[0].1 = vec![Some(Stack::new(ingot, 64)); 3].into_iter().chain(vec![None; items::CHEST_SLOTS - 3]).collect();
    run(&mut s, 120.0);
    let full = count(&s, plate);
    assert!((ITEMS.stack(plate)..ITEMS.stack(plate) + 8).contains(&full) && count(&s, ingot) > 0, "{full} plates");
    for x in s.ships[0].chests.iter_mut().find(|x| x.0 == chest).unwrap().1.iter_mut().filter(|x| x.is_some_and(|x| x.item == plate)) {
        *x = None;
    }
    run(&mut s, 20.0);
    assert!(count(&s, plate) > 0, "there is room again");
}

/// What a huge ship's works cost a tick: forty presses with a press's work each.
#[test]
#[ignore = "a measurement: run with --ignored --nocapture"]
fn cost_of_works_aboard() {
    let (mut s, _l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 100, 20, 12);
    let r = s.world.rigid.get_mut(id).unwrap();
    for k in 0..40 {
        r.set_cell(helm + IVec3::new(k + 2, 2, 0), BLOCKS.id("hydraulic press"));
        r.set_cell(helm + IVec3::new(k + 2, 3, 0), BLOCKS.id("battery rack"));
    }
    s.world.rigid.changed(id);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    run(&mut s, 3.0);
    let r = s.world.rigid.get(s.ships[0].body).unwrap();
    let at = |m: &str| r.cells.iter().enumerate().filter(|x| *x.1 == BLOCKS.id(m)).map(|(k, _)| IVec3::new(k as i32 % r.dims.x, k as i32 / r.dims.x % r.dims.y, k as i32 / r.dims.x / r.dims.y)).collect::<Vec<_>>();
    let (presses, packs) = (at("hydraulic press"), at("battery rack"));
    s.ships[0].charge = packs.iter().map(|c| (*c, 1.0e7)).collect();
    let ingot = ITEMS.named("copper ingot").unwrap();
    s.ships[0].furnaces = presses.iter().map(|c| (*c, { let mut f = engine::furnace::Furnace::default(); f.slots[engine::furnace::IN] = Some(Stack::new(ingot, 64)); f })).collect();
    let mut worst = 0.0f64;
    s.tick -= s.tick % 4;
    let t = std::time::Instant::now();
    for _ in 0..200 {
        s.tick += 4;
        let t = std::time::Instant::now();
        s.works_aboard();
        worst = worst.max(t.elapsed().as_secs_f64());
    }
    println!("{} presses: {:.3} ms a step of four ticks, {:.3} at the most", presses.len(), t.elapsed().as_secs_f64() * 5.0, worst * 1000.0);
}

/// Who stands on the yard's floor builds beside themselves, their feet a hair in the floor too, as they rest there; never into themselves.
#[test]
fn a_stander_builds_beside_themselves() {
    let (mut s, l, _, id) = in_orbit();
    let hull = BLOCKS.id("ship hull");
    let r = s.world.rigid.get(id).unwrap().clone();
    let f = r.to_local(s.clients[0].phys.pos).floor();
    drain(&l);
    for (k, sunk) in [0.02, 0.0, -0.001, -0.002, -0.004].into_iter().enumerate() {
        s.clients[0].phys.pos = r.to_world(f + DVec3::new(0.5, 0.5, sunk));
        let own = f.as_ivec3();
        assert!(!s.body_edit(0, id, own, hull), "{sunk}: into the feet");
        assert!(!s.body_edit(0, id, own + IVec3::Z, hull), "{sunk}: into the head");
        assert!(s.body_edit(0, id, own + IVec3::new(2, k as i32 - 2, 0), hull), "{sunk}: {:?}", chat(&l));
    }
    // over an edge, toes 20 cm out: the floor goes on under them (13 m along the yard's side, past its rail)
    let edge = IVec3::new(13, 0, 0);
    s.clients[0].phys.pos = r.to_world(edge.as_dvec3() + DVec3::new(0.5, 0.1, 0.997));
    assert!(s.body_edit(0, id, edge - IVec3::Y, hull), "{:?}", chat(&l));
}

/// What crosses to Jupiter on methane is a ship of `Far::blocks` at least, however heavy (the developer, 2026-12-25: a few tanks on one small engine
/// did); the way home asks nothing of its size, so one that lost a wall out there is not stranded.
#[test]
fn it_takes_a_ship_of_some_size_to_reach_jupiter() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let o = IVec3::new(27, 10, 4);
    let r = s.world.rigid.get_mut(id).unwrap();
    let mut put = |c: IVec3, m: &str| drop(r.set_cell(o + c, BLOCKS.id(m)));
    (0..100).for_each(|k| put(IVec3::new(k % 5, k / 5 % 5, 1 + k / 25), "fuel tank"));
    put(IVec3::new(2, 2, 0), "ship engine");
    (0..25).for_each(|k| put(IVec3::new(k % 5, k / 5, 5), "ship hull"));
    let helm = IVec3::new(2, 2, 6);
    put(helm, "cockpit");
    put(helm + IVec3::Y, "chest");
    let com = r.shape().com;
    r.shape = None;
    let now = r.shape().com;
    r.pos += r.rot * (now - com);
    s.world.rigid.changed(id);
    let p = s.world.rigid.get(id).unwrap().to_world((o + helm).as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, o + helm);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    run(&mut s, 3.0);
    assert!(s.ships[0].craft.orbit, "too heavy to land");
    s.clients[0].creative = false;
    let moon = s.world.rows.iter().position(|r| r.name == "Callisto").unwrap();
    let plan = |s: &Server, t: usize| s.to_body(&s.ships[0], s.world.rigid.get(s.ships[0].body).unwrap(), t, None, false).map(|p| p.short).map_err(|n| n.say);
    let blocks = |s: &Server| s.world.rigid.get(s.ships[0].body).unwrap().cells.iter().filter(|m| **m != AIR).count();
    let (least, had) = (ship::far("chemical", "Terra", "Callisto").unwrap().blocks, blocks(&s));
    assert!(had < least);
    assert_eq!(plan(&s, moon), Err(format!("Takes {least} blocks, this ship has {had}.")));
    let name = |n: &str| s.world.rows.iter().position(|r| r.name == n).unwrap();
    let (cells, mars) = (s.world.rigid.get(s.ships[0].body).unwrap().cells.clone(), name("Mars"));
    let way = |a: usize, b: usize| crate::ships::trip(&s.world, &cells, a, b, true).is_some();
    let on = |t: usize| crate::ships::crossing(&s.world, &cells, 0, t, true);
    assert!(on(moon).unwrap() > on(mars).unwrap(), "one that lost blocks on its way out goes on, in the time it takes");
    assert!(!way(0, moon) && way(moon, 0) && way(moon, name("Io")) && way(0, mars), "home from there it goes");
    // plates on its side make it one
    let id = s.ships[0].body;
    let b = s.world.rigid.get_mut(id).unwrap();
    let side = IVec3::new(o.x + 5, o.y, 0);
    (0..least as i32 - had as i32).for_each(|k| drop(b.set_cell(side + IVec3::new(k / 50, k % 5, o.z + 1 + k / 5 % 10), BLOCKS.id("ship hull"))));
    assert_eq!(blocks(&s), least);
    let said = plan(&s, moon).unwrap_err();
    assert!(said.starts_with("Bring ") && said.ends_with(" more methane tanks."), "{said}");
}
