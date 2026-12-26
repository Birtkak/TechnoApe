//! A step of a plan laid out (`engine::lineup`): set down in creative, its chests filled and a generator put to it, it makes what it says.
use super::power::machines_at;
use super::*;
use engine::blueprint::{Blueprint, Order};
use engine::lineup;
use engine::needs::{needs, work, Need};
use glam::IVec3;
use std::collections::{HashMap, HashSet};

/// A server with `p` set down as it is held, turned `turn` quarters, and a generator on it: where its blocks stand.
fn stood(p: &Blueprint, turn: u8, who: &str) -> (Server, Vec<(Block, u16)>) {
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
        assert_eq!(engine::robots::planned(s.world.block(b)), m, "{who}: it stands at {:?}", b.pos);
    }
    // (on any machine or belt nothing stands on)
    let at = all.iter().map(|x| x.0).filter(|b| engine::power::MACHINES.of(s.world.block(*b)).is_some()).map(|b| Block { pos: b.pos + IVec3::Z, ..b }).find(|b| s.world.block(*b) == AIR).unwrap();
    let e = [(at, BLOCKS.id("dev generator"))];
    s.world.set_block(at, e[0].1);
    s.note_power(&e);
    s.clients.clear();
    (s, all)
}

/// Of `item`'s plan where the machines `stands` are used: the row of `of` as a line of `n`, turned `turn` quarters, run for `secs`; what its chests at the end hold, and how many there should
/// be at full work.
fn run(item: &str, stands: &str, n: u32, secs: f32, turn: u8) -> (u32, f32) {
    let id = ITEMS.named(item).unwrap();
    let plan: Vec<Need> = needs(id, &HashMap::new(), &HashSet::from([BLOCKS.id(stands)]));
    assert_eq!(BLOCKS.get(plan[0].machine).unwrap().name, stands, "{item}");
    let (w, f) = work(&plan[0]).unwrap();
    let (n, p) = (lineup::holds(&plan[0], n), lineup::lay(&plan[0], n).unwrap());
    let (mut s, all) = stood(&p, turn, item);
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

/// A tree's lines, "3 copper cable (5 copper wire, 2 rubber)".
fn said(t: &lineup::Tree) -> String {
    let from: Vec<String> = t.from.iter().map(said).collect();
    format!("{} {}{}", t.n, ITEMS.name(t.of.item), if from.is_empty() { String::new() } else { format!(" ({})", from.join(", ")) })
}

/// A plan's steps in one, also where two made things meet: only the chests of what no line makes are filled, each with what it is named for, and the last
/// chest holds the finished thing, and nothing else.
#[test]
fn a_chain_laid_out_runs_from_ore_to_the_end() {
    for (turn, (item, rate, fewest)) in [("steel ingot", 20.0, 2), ("copper wire", 60.0, 4), ("iron plate", 60.0, 4), ("boiler casing", 10.0, 6), ("copper cable", 20.0, 5), ("circuit board", 10.0, 5), ("turbine wheel", 2.0, 5), ("pressure tank", 2.0, 8)].into_iter().enumerate() {
        let id = ITEMS.named(item).unwrap();
        let plan = needs(id, &HashMap::new(), &HashSet::from(["electric furnace", "induction furnace", "hydraulic press"].map(|n| BLOCKS.id(n))));
        let (tree, print) = lineup::tree(&plan, 0, |r| r.count(rate)).unwrap();
        let who = said(&tree);
        assert!(tree.lines() >= fewest, "{who}");
        let (mut s, all) = stood(&print, turn as u8 % 4, item);
        let chest = BLOCKS.id("chest");
        let starts = |s: &Server, c: Block| [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].into_iter().any(|d| engine::belt::runs(s.world.block(Block { pos: c.pos + d, ..c })) == Some(d));
        let (from, end): (Vec<Block>, Vec<Block>) = all.iter().filter(|x| x.1 == chest).map(|x| x.0).partition(|c| starts(&s, *c));
        let brought = tree.brought();
        let named = |s: &Server, c: &Block| s.labels.cells.get(&key(*c)).cloned().unwrap_or_default();
        let label = |i: u16| engine::stores::name(ITEMS.name(i));
        assert_eq!((from.len(), end.len(), named(&s, &end[0])), (brought.len(), 1, label(id)), "{who}");
        let of: Vec<u16> = from.iter().map(|c| *brought.iter().find(|i| label(**i) == named(&s, c)).unwrap_or_else(|| panic!("{:?}, {who}", named(&s, c)))).collect();
        let sorted = |v: &[u16]| { let mut v = v.to_vec(); v.sort_unstable(); v };
        assert_eq!(sorted(&of), sorted(&brought), "{who}");
        let fill = |s: &mut Server| {
            for (c, i) in from.iter().zip(&of) {
                s.chests.insert(key(*c), vec![Some(Stack::new(*i, ITEMS.stack(*i))); items::CHEST_SLOTS]);
            }
        };
        fill(&mut s);
        let held = |s: &Server| s.chests.get(&key(end[0])).into_iter().flat_map(|c| c.iter().flatten().copied()).collect::<Vec<Stack>>();
        let count = |v: &[Stack]| v.iter().map(|x| x.n as u32).sum::<u32>();
        // (once every line is warm; a chest of ore is gone in some minutes)
        for _ in 0..3 {
            wait(&mut s, 300.0);
            fill(&mut s);
        }
        let before = count(&held(&s));
        wait(&mut s, 300.0);
        let got = held(&s);
        let n = (count(&got) - before) / 5;
        eprintln!("{who} of {:?}: {n} a minute", brought.iter().map(|i| ITEMS.name(*i)).collect::<Vec<_>>());
        assert!(got.iter().all(|x| x.item == id) && n as f32 >= 0.8 * rate, "{item}: {n}, {who}");
    }
}
