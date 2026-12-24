//! The dangers of space (ADR 0610, `server::dangers`): a ship on its crossing, a meteoroid told and striking, the leak and its patches, the
//! storm through the hull; and nothing of it while someone aboard is logged off.
use super::*;
use engine::dangers::{self as dg, Meteoroid, DANGERS};
use engine::ship::Crossing;
use glam::IVec3;

/// The seconds after `crossing` no meteoroid of its own strikes in, and nothing breaks.
const QUIET_S: f64 = 480.0;

pub(super) type L = Link<ToServer, ToClient>;

pub(super) fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ).round() as usize {
        s.tick();
    }
}

pub(super) fn chat(l: &L) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect()
}

/// `ships::built`'s ship with life support and `names` aboard as survival players, out between Terra and Luna with `all` seconds to go.
pub(super) fn crossing(names: &[&str], all: f64) -> (Server, Vec<L>, std::sync::mpsc::Sender<Link<ToClient, ToServer>>) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let l: Vec<L> = names.iter().map(|n| join(&mut s, &tx, n)).collect();
    let helm = super::ships::built(&mut s);
    let unit = Block { pos: helm.pos + IVec3::new(0, -1, 0), ..helm };
    s.world.set_block(unit, BLOCKS.id("ship life support"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1));
    s.chests.insert(key(unit), slots);
    run(&mut s, 1.0);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    // (without the count before a lift-off)
    s.ships[0].launch = Default::default();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 3.0);
    l[0].send(ToServer::Input(Input::default()));
    // out half way, where neither body's field or air shields
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    let off = s.world.to_inertial(p) - s.world.pose(0, s.world.time).centre;
    s.ships[0].to = Some(1);
    // (one on which nothing comes by itself for a while)
    let c = (0..).map(|k| Crossing { from: 0, to: 1, off: off * (1.0 + k as f64 * 1e-9), gone: all * 0.45, all }).find(|c| {
        let quiet = |at: f64| !(c.gone..c.gone + QUIET_S).contains(&at);
        dg::met(s.seed, c).all(|m| quiet(m.at)) && dg::strains(s.seed, c).all(|n| quiet(n.at) || n.roll >= DANGERS.fault.chance)
    });
    s.ships[0].cross = c;
    run(&mut s, 2.0);
    assert!(s.clients.iter().all(|c| c.aired), "{:?}", s.ships[0].cabin);
    s.clients.iter_mut().for_each(|c| c.creative = false);
    l.iter().for_each(|l| drop(drain(l)));
    (s, l, tx)
}

pub(super) fn join(s: &mut Server, tx: &std::sync::mpsc::Sender<Link<ToClient, ToServer>>, name: &str) -> L {
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello(name.into()));
    run(s, 0.2);
    c
}

/// A meteoroid that strikes a block that `wants` it to.
pub(super) fn aimed(s: &Server, wants: impl Fn(IVec3, u16) -> bool) -> Meteoroid {
    let k = &s.ships[0];
    let b = s.world.rigid.get(k.body).unwrap();
    (1..20_000).map(|n| Meteoroid { at: 0.0, seed: n * 0x9e37_79b9 }).find(|m| m.struck(b, m.aim(&k.shell).unwrap()).is_some_and(|(c, _)| wants(c, b.cell(c)))).expect("one strikes there")
}

pub(super) fn cabin_wall(s: &Server) -> impl Fn(IVec3, u16) -> bool {
    let cabin = s.ships[0].cabin.clone();
    move |c, m| m == BLOCKS.id("ship hull") && engine::pipes::FACES.iter().any(|d| cabin.contains(&(c + *d)))
}

pub(super) fn oxygen(s: &Server) -> f64 {
    s.ships[0].chests.iter().map(|c| crate::luna::oxygen(&c.1)).sum()
}

/// Told, then struck: the cabin leaks oxygen and stays fit to breathe while the tank lasts; a patch from the pocket closes the hole, and
/// one with no patch is told what it takes. Nobody dies of the strike.
#[test]
fn a_meteoroid_is_told_leaks_and_is_patched() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 4000.0);
    let m = aimed(&s, cabin_wall(&s));
    s.clients[1].vitals.health = 2;
    let warn = DANGERS.meteoroid.warn_s;
    s.meteoroid_comes(0, (m, warn));
    run(&mut s, warn - 1.0);
    let got = drain(&l[1]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("Meteoroid!") && t.contains("in 30 s"))), "{got:?}");
    let told = got.iter().find_map(|m| if let ToClient::Danger(Some(d)) = m { d.coming } else { None }).expect("on the screen");
    assert!(told.1 > 20.0, "{told:?}");
    assert!(s.ships[0].hurts.holes.is_empty(), "not before its time");
    let full = oxygen(&s);
    run(&mut s, 2.0);
    let hole = IVec3::from_array(*s.ships[0].hurts.holes.first().expect("a hole"));
    assert_eq!(told.2, hole.to_array(), "the place marked is the one struck");
    let got = drain(&l[1]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Danger(Some(d)) if d.struck == Some(hole.to_array()))));
    run(&mut s, 10.0);
    assert!((full - oxygen(&s) - 11.0 * DANGERS.leak.kg_s).abs() <= 2.0 * DANGERS.leak.kg_s, "{} kg gone", full - oxygen(&s));
    assert!(s.clients[1].aired && s.clients[1].vitals.dead.is_none(), "the tank feeds it");
    // bob stands by the hole
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let to = b.to_world(hole.as_dvec3() + 0.5);
    assert!(to.distance(s.clients[1].phys.pos) < items::BENCH_REACH);
    let touch = ToServer::Touch { id: s.ships[0].body, at: hole.to_array() };
    l[1].send(touch.clone());
    run(&mut s, 0.5);
    assert!(chat(&l[1]).iter().any(|t| t.contains("it takes a hull patch")) && s.ships[0].hurts.holes.len() == 1);
    s.clients[1].slots[4] = Some(Stack::new(*dg::PATCH_ID, 2));
    l[1].send(touch);
    run(&mut s, 1.5);
    assert!(s.ships[0].hurts.holes.is_empty() && s.clients[1].slots[4].is_some_and(|p| p.n == 1));
    let got = drain(&l[0]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("bob patched a hole: the hull is whole again"))), "{got:?}");
    assert!(matches!(got.iter().rev().find(|m| matches!(m, ToClient::Danger(_))), Some(ToClient::Danger(None))), "told it is over");
    let left = oxygen(&s);
    run(&mut s, 5.0);
    assert!(left - oxygen(&s) < 0.1, "no leak any more");
}

/// A door with a hole still opens for one with no patch; and who is no longer aboard is told it is theirs no more.
#[test]
fn who_leaves_is_told_and_a_holed_door_works() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 4000.0);
    let m = aimed(&s, cabin_wall(&s));
    let id = s.ships[0].body;
    let (at, _) = m.struck(s.world.rigid.get(id).unwrap(), m.aim(&s.ships[0].shell).unwrap()).unwrap();
    s.world.rigid.get_mut(id).unwrap().set_cell(at, BLOCKS.id("airlock hatch"));
    s.meteoroid_comes(0, (m, 0.1));
    run(&mut s, 1.0);
    assert!(s.ships[0].hurts.holes.contains(&at.to_array()));
    let was = s.world.rigid.get(id).unwrap().cell(at);
    l[1].send(ToServer::Touch { id, at: at.to_array() });
    run(&mut s, 0.5);
    assert_ne!(s.world.rigid.get(id).unwrap().cell(at), was, "{:?}", chat(&l[1]));
    drain(&l[1]);
    s.clients[1].spectator = true;
    run(&mut s, 2.5);
    let last = |l: &L| drain(l).into_iter().filter_map(|m| if let ToClient::Danger(d) = m { Some(d) } else { None }).next_back();
    assert_eq!(last(&l[1]), Some(None));
    assert!(matches!(last(&l[0]), Some(Some(_))));
}

/// Unpatched, the tank runs dry: told in the last minute, then the cabin's air is gone.
#[test]
fn an_unpatched_leak_empties_the_tank() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let m = aimed(&s, cabin_wall(&s));
    s.meteoroid_comes(0, (m, 0.1));
    run(&mut s, 1.0);
    let secs = oxygen(&s) / DANGERS.leak.kg_s;
    assert!((240.0..400.0).contains(&secs), "some five minutes on a tank: {secs}");
    run(&mut s, secs - 70.0);
    let said = chat(&l[0]);
    assert!(s.clients[0].aired && !said.iter().any(|t| t.contains("Oxygen for under a minute")), "{} {:?} {} kg {said:?}", s.clients[0].aired, s.clients[0].vitals, oxygen(&s));
    run(&mut s, 60.0);
    assert!(s.clients[0].aired && chat(&l[0]).iter().filter(|t| t.contains("Oxygen for under a minute")).count() == 1);
    s.clients[0].creative = true;
    run(&mut s, 15.0);
    assert!(!s.clients[0].aired && chat(&l[0]).iter().any(|t| t.contains("life support needs an oxygen tank")));
}

/// Someone aboard logged off: what was coming misses, the crossing's own never come, and a leak waits for them.
#[test]
fn nothing_strikes_while_someone_aboard_is_logged_off() {
    let (mut s, mut l, tx) = crossing(&["ann", "bob"], 4000.0);
    let m = aimed(&s, cabin_wall(&s));
    s.meteoroid_comes(0, (m, 0.1));
    run(&mut s, 1.0);
    s.meteoroid_comes(0, (m, 10.0));
    drop(l.pop());
    run(&mut s, 2.0);
    assert!(s.absent.contains_key("bob") && s.ships[0].riders.contains_key("bob"));
    assert!(chat(&l[0]).iter().any(|t| t.contains("passes by")));
    let c = s.ships[0].cross.unwrap();
    let met: Vec<f64> = dg::met(s.seed, &c).map(|m| m.at).filter(|t| *t > c.gone + 60.0 && *t < c.gone + 1900.0).collect();
    assert!(met.len() >= 2, "{met:?}");
    let left = oxygen(&s);
    run(&mut s, met[0] - c.gone + 5.0);
    assert_eq!(s.ships[0].hurts.holes.len(), 1);
    assert!(left - oxygen(&s) < 1.0, "only ann's breath: {}", left - oxygen(&s));
    assert!(!chat(&l[0]).iter().any(|t| t.contains("Meteoroid!")));
    // everyone gone, nor then
    l.clear();
    let left = oxygen(&s);
    run(&mut s, 60.0);
    assert_eq!((s.ships[0].hurts.holes.len(), oxygen(&s)), (1, left));
    // both back: the leak goes on, and the next one comes, warned
    let l = [join(&mut s, &tx, "ann"), join(&mut s, &tx, "bob")];
    let now = s.ships[0].cross.unwrap().gone;
    let next = met.iter().find(|t| **t - DANGERS.meteoroid.warn_s > now + 1.0).expect("another");
    run(&mut s, next - DANGERS.meteoroid.warn_s - now - 0.5);
    assert!(oxygen(&s) < left);
    assert!(!chat(&l[1]).iter().any(|t| t.contains("Meteoroid!")));
    run(&mut s, 1.0);
    assert!(chat(&l[1]).iter().any(|t| t.contains("Meteoroid!")));
}

/// A builder robot in a station aboard patches with what a chest there holds; without a patch it waits.
#[test]
fn a_builder_robot_aboard_patches() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let id = s.ships[0].body;
    let at = s.ships[0].chests.iter().find(|c| s.world.rigid.get(id).unwrap().cell(c.0) == BLOCKS.id("chest")).unwrap().0;
    s.world.rigid.get_mut(id).unwrap().set_cell(at, BLOCKS.id("robot station"));
    let put = |s: &mut Server, slot: usize, n: &str| s.ships[0].chests.iter_mut().find(|c| c.0 == at).unwrap().1[slot] = Some(Stack::new(ITEMS.named(n).unwrap(), 1));
    put(&mut s, 0, "builder robot");
    let m = aimed(&s, cabin_wall(&s));
    s.meteoroid_comes(0, (m, 0.1));
    run(&mut s, DANGERS.leak.robot_s + 2.0);
    assert_eq!(s.ships[0].hurts.holes.len(), 1, "no patch, no work");
    put(&mut s, 1, "hull patch");
    run(&mut s, DANGERS.leak.robot_s - 1.0);
    assert_eq!(s.ships[0].hurts.holes.len(), 1);
    run(&mut s, 2.0);
    assert!(s.ships[0].hurts.holes.is_empty() && chat(&l[0]).iter().any(|t| t.contains("A builder robot patched a hole")));
    assert_eq!(s.ships[0].chests.iter().map(|c| items::count(&c.1, *dg::PATCH_ID)).sum::<u32>(), 0);
}

/// A shield takes it, and so does a block outside the cabin's walls.
#[test]
fn a_shield_and_an_outer_block_take_it() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let tank = aimed(&s, |_, m| m == BLOCKS.id("fuel tank"));
    s.meteoroid_comes(0, (tank, 0.1));
    run(&mut s, 0.5);
    assert!(s.ships[0].hurts.holes.is_empty() && chat(&l[0]).iter().any(|t| t.contains("the fuel tank outside the cabin")));
    let wall = aimed(&s, cabin_wall(&s));
    let id = s.ships[0].body;
    let (cell, _) = wall.struck(s.world.rigid.get(id).unwrap(), wall.aim(&s.ships[0].shell).unwrap()).unwrap();
    s.world.rigid.get_mut(id).unwrap().set_cell(cell, BLOCKS.id("meteor shield"));
    s.meteoroid_comes(0, (wall, 0.1));
    run(&mut s, 0.5);
    assert!(s.ships[0].hurts.holes.is_empty() && chat(&l[0]).iter().any(|t| t.contains("meteor shield broke")));
}

/// The holes are in the save and in the state's hash; one of a cell with no block is left out.
#[test]
fn the_holes_are_saved() {
    let (mut s, _l, _tx) = crossing(&["ann"], 4000.0);
    let whole = s.hash();
    let m = aimed(&s, cabin_wall(&s));
    let (cell, _) = m.struck(s.world.rigid.get(s.ships[0].body).unwrap(), m.aim(&s.ships[0].shell).unwrap()).unwrap();
    s.ships[0].hurts.holes.insert(cell.to_array());
    assert_ne!(whole, s.hash());
    let mut back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(back.holes, s.holes_file());
    back.holes[0].1.push([-5, 900, 3]);
    let file = back.holes.clone();
    s.ships[0].hurts = Default::default();
    s.load_holes(&file);
    assert_eq!(s.ships[0].hurts.holes.iter().copied().collect::<Vec<_>>(), [cell.to_array()]);
}

/// Out between the bodies a storm comes through the hull, though the cabin has air: told, more behind one wall than among full tanks, and
/// nothing like it in the calm.
#[test]
fn a_storm_comes_through_the_hull() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let calm = s.clients[0].rad_rate;
    let start = engine::radiation::storm_start(s.seed, 0);
    let warn = engine::radiation::RAD.warn_s;
    let clock = |s: &mut Server, t: f64| s.tick0 = ((t * TICK_HZ).round() as u64).wrapping_sub(s.tick);
    assert_eq!(s.storm_ahead("One way.".into(), 300.0), "One way.", "the autopilot has nothing to add in the calm");
    clock(&mut s, start - warn - 1.0);
    run(&mut s, 3.0);
    let said = chat(&l[0]);
    assert!(said.iter().any(|t| t.contains("reaches the ship in") && t.contains("full tanks")), "{said:?} {:?} {:?} {:?}", s.clients[0].sky, s.clients[0].vitals, engine::radiation::storm(s.seed, s.world.time));
    clock(&mut s, start - 0.5);
    run(&mut s, 3.0);
    assert!(chat(&l[0]).iter().any(|t| t.contains("The solar storm is here")));
    assert_eq!(s.storm_ahead("One way.".into(), 300.0), "One way. Solar storm now.");
    assert_eq!(s.storm_ahead(String::new(), 300.0), "Solar storm now.");
    let on = s.clients[0].rad_rate;
    let secs = engine::radiation::RAD.hours * engine::sky::DAY / 24.0;
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let doses: Vec<f64> = s.ships[0].cabin.iter().map(|c| dg::shade(b, c.as_dvec3() + 0.5, 1.0)[1] * on / s.clients[0].shade[1] * secs).collect();
    println!("calm {calm:.4} mSv/s, storm {on:.2}; a whole storm in each cell of the cabin: {doses:.0?} mSv");
    assert!(calm < 0.1 && on > 1.0, "{calm} {on}");
}

/// A door shut inside after the warning changes the list of the hull's cells, not where the meteoroid strikes.
#[test]
fn a_door_shut_after_the_warning_moves_nothing() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let id = s.ships[0].body;
    let me = s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos).floor().as_ivec3();
    let door = *s.ships[0].cabin.iter().filter(|c| c.x != me.x || c.y != me.y).min_by_key(|c| (**c - me).length_squared()).unwrap();
    s.world.rigid.get_mut(id).unwrap().set_cell(door, BLOCKS.id("airlock hatch"));
    let swing = |s: &mut Server| {
        l[0].send(ToServer::Touch { id, at: door.to_array() });
        run(s, 0.5);
        s.ships[0].shell.clone()
    };
    let (open, shut) = (swing(&mut s), swing(&mut s));
    assert_ne!(open, shut, "the door changes the list: {:?}", chat(&l[0]));
    let b = s.world.rigid.get(id).unwrap();
    let cell = |m: &Meteoroid, shell: &[DVec3]| m.struck(b, m.aim(shell).unwrap()).map(|c| c.0);
    let wall = cabin_wall(&s);
    let m = (1..20_000).map(|n| Meteoroid { at: 0.0, seed: n * 0x9e37_79b9 }).find(|m| cell(m, &shut).is_some_and(|c| wall(c, b.cell(c)) && cell(m, &open) != Some(c))).unwrap();
    let told = cell(&m, &shut).unwrap();
    s.meteoroid_comes(0, (m, 3.0));
    swing(&mut s);
    run(&mut s, 3.0);
    assert_eq!(s.ships[0].hurts.holes.iter().copied().collect::<Vec<_>>(), [told.to_array()], "where it was told");
}

/// A ship that still stands on its pad, its pilot in the seat, is no ship in space: no storm through its hull, and no meteoroid sent at it.
#[test]
fn a_ship_on_its_pad_is_not_in_space() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    s.clients[0].creative = true;
    let eye = s.clients[0].phys.pos + phys::up(&s.world, s.clients[0].phys.pos) * phys::EYE;
    assert!(crate::dangers::aboard(&s.ships, &s.world, eye).is_some());
    s.ships[0].launch = crate::liftoff::Launch::held(false);
    assert!(crate::dangers::aboard(&s.ships, &s.world, eye).is_none(), "as the blocks it was: the ground's rules");
    l[0].send(ToServer::Chat("/shiphit".into()));
    s.tick();
    assert!(chat(&l[0]).iter().any(|t| t.contains("you are in no ship in flight")));
}
