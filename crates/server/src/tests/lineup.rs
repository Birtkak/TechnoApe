//! A step of a plan laid out (`engine::lineup`): set down in creative, its chests filled and a generator put to it, it makes what it says.
use super::power::machines_at;
use super::*;
use engine::blueprint::{Blueprint, Order};
use engine::lineup;
use engine::needs::{needs, work, Need};
use glam::IVec3;
use std::collections::{HashMap, HashSet};

/// Of `item`'s plan where the machines `stands` are used: the row of `of` as a line of `n`, turned `turn` quarters, run for `secs`; what its chests at the end hold, and how many there should
/// be at full work.
fn run(item: &str, stands: &str, n: u32, secs: f32, turn: u8) -> (u32, f32) {
    let id = ITEMS.named(item).unwrap();
    let plan: Vec<Need> = needs(id, &HashMap::new(), &HashSet::from([BLOCKS.id(stands)]));
    assert_eq!(BLOCKS.get(plan[0].machine).unwrap().name, stands, "{item}");
    let (w, f) = work(&plan[0]).unwrap();
    let (n, p) = (lineup::holds(&plan[0], n), lineup::lay(&plan[0], n).unwrap());
    let (mut s, l) = server_with(1);
    let to = machines_at(&mut s, &l[0], &[(0, 0, 0, "stone")])[0];
    let to = Block { pos: to.pos + IVec3::Z * 3, ..to };
    l[0].send(ToServer::Plan(Order::Hold(p.clone())));
    l[0].send(ToServer::Plan(Order::Stamp { to, turn, flip: false, lift: 0, force: false }));
    let p = p.turned(turn, false);
    wait(&mut s, 2.0);
    let lo = p.corner(to, 0);
    let all: Vec<(Block, u16)> = p.cells.iter().map(|c| (Blueprint::place(lo, c), c.block)).collect();
    for &(b, m) in &all {
        assert_eq!(engine::robots::planned(s.world.block(b)), m, "{item}: it stands at {:?}", b.pos);
    }
    // (on any machine or belt nothing stands on)
    let at = all.iter().map(|x| x.0).filter(|b| engine::power::MACHINES.of(s.world.block(*b)).is_some()).map(|b| Block { pos: b.pos + IVec3::Z, ..b }).find(|b| s.world.block(*b) == AIR).unwrap();
    let e = [(at, BLOCKS.id("dev generator"))];
    s.world.set_block(at, e[0].1);
    s.note_power(&e);
    s.clients.clear();
    // each chest a belt starts at gets what its line takes: one thing each in a row of two, all of them else
    let ins: Vec<(u16, u16)> = w.inputs().collect();
    let chest = BLOCKS.id("chest");
    let starts = |s: &Server, c: Block| [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].into_iter().any(|d| engine::belt::runs(s.world.block(Block { pos: c.pos + d, ..c })) == Some(d));
    let (from, ends): (Vec<Block>, Vec<Block>) = all.iter().filter(|x| x.1 == chest).map(|x| x.0).partition(|c| starts(&s, *c));
    let mut fed = f32::MAX;
    for (k, c) in from.iter().enumerate() {
        let of = if ins.len() == 2 { &ins[k..k + 1] } else { &ins[..] };
        let each = items::CHEST_SLOTS / of.len();
        let runs = |i: &(u16, u16)| (each * ITEMS.stack(i.0) as usize / i.1 as usize) as f32 * if ins.len() > 2 { n as f32 } else { 1.0 };
        fed = of.iter().map(runs).fold(fed, f32::min);
        let slots = of.iter().flat_map(|i| vec![Some(Stack::new(i.0, ITEMS.stack(i.0))); each]).chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect();
        s.chests.insert(key(*c), slots);
    }
    wait(&mut s, secs);
    let got = ends.iter().filter_map(|c| s.chests.get(&key(*c))).flat_map(|c| c.iter().flatten()).filter(|x| x.item == id).map(|x| x.n as u32).sum();
    let room = (ends.len() * items::CHEST_SLOTS * ITEMS.stack(id) as usize) as f32;
    let times = (w.a_minute(f.speed) * n as f32 * secs / 60.0).min(fed);
    (got, (w.outputs().find(|o| o.0 == id).unwrap().1 as f32 * times).min(room))
}

/// One thing, two and more on a belt, small machines and those of many blocks: each line makes most of what its machines could, the time to warm up and
/// to fill the belts off.
#[test]
fn a_line_laid_out_makes_what_it_says() {
    let mut bad = 0;
    let lines = [
        ("iron ingot", "electric furnace", 4),
        ("steel ingot", "induction furnace", 3),
        ("copper wire", "extruder", 3),
        ("solder", "induction furnace", 2),
        ("sorter", "assembler", 3),
        ("electric motor", "industrial assembler", 3),
        ("crushed hematite", "crusher", 3),
        ("titanium ingot", "electrolyser", 2),
        ("plastic", "chemical reactor", 2),
        ("propellant canister", "chemical reactor", 2),
        ("silicon wafer", "sawmill", 2),
    ];
    for (turn, (item, machine, n)) in lines.into_iter().enumerate() {
        let (got, most) = run(item, machine, n, 400.0, turn as u8 % 4);
        bad += (got as f32 <= 0.5 * most) as u32;
        eprintln!("{item} by {machine}: {got} of {most:.0}");
    }
    assert_eq!(bad, 0, "a line makes less than half");
}
