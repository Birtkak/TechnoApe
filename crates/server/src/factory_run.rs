//! The factory run (`technoape-server factory=1`): the huge factory of `engine::megafactory` on flat ground, run as fast as it goes, to compare
//! one build with the next: the same factory, the same world and the same minutes each time. What it prints is one line of JSON.
use crate::{Laps, Server};
use engine::blocks::BLOCKS;
use engine::items::ITEMS;
use engine::megafactory;
use engine::net::{local, Link, Recv, ToClient, ToServer, TICK_HZ};
use engine::world::World;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::mpsc::channel;
use std::time::Instant;

pub struct Run {
    /// So many times the factory's goals.
    pub size: f64,
    /// Minutes it runs before the measuring, and measured.
    pub warm: f64,
    pub minutes: f64,
    pub players: usize,
    pub planet: i32,
    pub seed: i32,
    pub gen: u8,
    /// What to tell of how it stands (`look`).
    pub look: Option<String>,
    /// Whether the ticks in which one block is set down in it and taken away again are measured too (`edits`).
    pub build: bool,
}

/// Bytes sent to the first of `links` as TCP sends them, by kind of message; the others' are taken off alone.
fn sent(links: &[Link<ToServer, ToClient>], by: &mut BTreeMap<String, u64>) {
    for (k, l) in links.iter().enumerate() {
        while let Recv::Msg(m) = l.try_recv() {
            if k == 0 {
                let n = postcard::to_stdvec(&m).map_or(0, |b| b.len() as u64 + 4);
                let name = format!("{m:?}");
                *by.entry(name.split([' ', '(', '{']).next().unwrap_or("").into()).or_default() += n;
            }
        }
    }
}

/// This process's memory, MB (Linux; 0 elsewhere).
fn memory_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0
}

pub fn run(r: &Run) -> String {
    let plan = megafactory::plan(r.size);
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(r.planet, 32, r.seed, None, None, 0.0, r.gen), r.seed, rx);
    let links: Vec<_> = (0..r.players.max(1)).map(|k| {
        let (c, sv) = local();
        tx.send(sv).expect("the server is there");
        c.send(ToServer::hello(format!("ape{k}")));
        c
    }).collect();
    s.tick();
    let before = memory_mb();
    let t = Instant::now();
    links[0].send(ToServer::Chat(format!("/start factory {}", r.size)));
    s.tick();
    let stood_ms = t.elapsed().as_secs_f64() * 1e3;
    let mut by = BTreeMap::new();
    sent(&links, &mut by);
    assert!(!s.bots.stations_none(), "the factory was not stood: no ground for it");
    let joined: u64 = by.values().sum();
    for t in 0..(r.warm * 60.0 * TICK_HZ) as u64 {
        s.tick();
        sent(&links, &mut by);
        if t % (60 * TICK_HZ as u64) == 0 {
            eprintln!("[factory] {} min in, {} robots in the air", t / (60 * TICK_HZ as u64), s.bots.flying());
        }
    }
    if let Some(what) = &r.look {
        look(&mut s, what);
    }
    by.clear();
    s.laps = Some(Laps::default());
    s.worked = Some(Default::default());
    let up = s.space.kept.launched;
    let ticks = (r.minutes * 60.0 * TICK_HZ) as u64;
    let (mut flying, mut most, mut on_belts) = (0u64, 0, 0u64);
    let t = Instant::now();
    for _ in 0..ticks {
        s.tick();
        sent(&links, &mut by);
        let n = s.bots.flying();
        (flying, most) = (flying + n as u64, most.max(n));
        on_belts += s.world.belts.cells.values().flatten().map(|l| l.len() as u64).sum::<u64>();
    }
    let secs = t.elapsed().as_secs_f64();
    let laps = s.laps.take().expect("set above");
    let line = laps.line();
    // (or it prints them again as it goes)
    std::mem::forget(laps);
    let worked = s.worked.take().expect("set above");
    let mut o = format!(
        "{{\"factory\":\"ok\",\"size\":{},\"machines\":{},\"planned_kw\":{:.0},\"minutes\":{},\"secs\":{secs:.1},\"stood_ms\":{stood_ms:.0},\"memory_mb\":{:.0},\"memory_before_mb\":{before:.0},\"joined_kb\":{:.0},\"kb_a_second\":{:.1},\"robots_mean\":{:.0},\"robots_most\":{most},\"on_belts\":{:.0},\"launches_a_minute\":{:.2},\"sent\":{{",
        r.size, plan.machines(), plan.watts() / 1e3, r.minutes, memory_mb(), joined as f64 / 1e3,
        by.values().sum::<u64>() as f64 / 1e3 / (r.minutes * 60.0), flying as f64 / ticks as f64, on_belts as f64 / ticks as f64, (s.space.kept.launched - up) as f64 / r.minutes,
    );
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by_key(|b| std::cmp::Reverse(b.1));
    o += &v.iter().take(6).map(|(k, n)| format!("\"{k}\":{:.1}", *n as f64 / 1e3 / (r.minutes * 60.0))).collect::<Vec<_>>().join(",");
    o += "},\"steps\":{";
    for (k, st) in plan.steps.iter().enumerate() {
        let made = worked.get(&st.makes).copied().unwrap_or(0) as f64 / r.minutes;
        let _ = write!(o, "{}\"{}\":[{made:.1},{:.1}]", if k > 0 { "," } else { "" }, ITEMS.name(st.makes), plan.flow[&st.makes]);
    }
    let _ = write!(o, "}},{}", line.trim_start_matches('{'));
    if r.build {
        edits(&mut s, &links);
    }
    o
}

/// `build=1`: on stderr, what a tick costs in which one block is set down on a part of the factory of its kind and in which it is taken away
/// again, with the systems that took the most of the longest.
fn edits(s: &mut Server, links: &[Link<ToServer, ToClient>]) {
    let all = s.snapshot().edits;
    for name in ["stone", "conveyor", "chest", "electric furnace"] {
        let on = if name == "stone" { "electric furnace" } else { name };
        // (from all over it)
        let free: Vec<_> = all.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name == on || on == "conveyor" && d.name.contains("conveyor"))).map(|e| engine::world::Block { pos: e.0.pos + glam::IVec3::Z, ..e.0 }).filter(|b| s.world.block(*b) == engine::blocks::AIR).collect();
        let mut laps = [Laps::default(), Laps::default()];
        for b in free.iter().step_by((free.len() / 8).max(1)).take(8) {
            for (put, laps) in [name, "air"].into_iter().zip(&mut laps) {
                links[0].send(ToServer::Chat(format!("/place {put} {} {} {} {}", b.face, b.pos.x, b.pos.y, b.pos.z)));
                s.laps = Some(Laps::default());
                s.tick();
                let l = s.laps.take().expect("set above");
                laps.join(&l);
                std::mem::forget(l);
                sent(links, &mut BTreeMap::new());
                assert_eq!(BLOCKS.get(s.world.block(*b)).map_or("", |d| d.name.as_str()), put);
                (0..5).for_each(|_| s.tick());
            }
        }
        for (laps, did) in laps.into_iter().zip(["set down", "taken away"]) {
            eprintln!("[build] {name} {did}, {} places; {}", free.len(), laps.line());
            std::mem::forget(laps);
        }
    }
}

/// `look=1`: on stderr, how the factory stands after the warm-up: the robots, the quarries, what lies loose, and each kind of machine with its
/// power, heat and what is in the first three of them. `look=wiring harness`: all of the machines of that name or that make it, and their chests.
fn look(s: &mut Server, what: &str) {
    let named = |m: u16| BLOCKS.get(m).map_or("", |d| d.name.as_str());
    let holds = |v: Option<&Vec<engine::items::Slot>>| v.into_iter().flatten().flatten().map(|s| format!("{} {}", s.n, ITEMS.name(s.item))).collect::<Vec<_>>().join(", ");
    eprintln!("{}", s.robots_line(""));
    let mut loose: BTreeMap<&str, u32> = BTreeMap::new();
    s.world.rigid.list.iter().filter_map(|r| r.loose.as_ref()).for_each(|l| *loose.entry(ITEMS.name(l.stack.item)).or_default() += l.stack.n as u32);
    eprintln!("loose on the ground: {loose:?}");
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (b, m) in s.snapshot().edits {
        let name = named(m);
        let k = crate::key(b);
        let f = s.furnaces.get(&k);
        let runs = engine::recipes::RECIPES.furnace(m).is_some() || name.starts_with("quarry") || name == "launch gantry" || name.ends_with(" interface");
        let choice = f.and_then(|f| f.choice.as_deref()).unwrap_or("");
        let chosen = what == name || what == choice;
        if !runs || what != "1" && !chosen {
            continue;
        }
        let mut line = format!("{:?} power {:.2}, {:.0} C, casing {:.0} C, doing {:?} {choice}, holds {}", b.pos, s.elec.share(k), f.map_or(0.0, |f| f.heat), s.cool.heat.get(&k).copied().unwrap_or(0.0), f.and_then(|f| f.doing.as_deref()), holds(f.map(|f| &f.slots).or(s.chests.get(&k))));
        for d in (-4..=8).flat_map(|x| (-2..=2).map(move |y| glam::IVec3::new(x, y, 0))).filter(|_| chosen) {
            let c = engine::world::Block { pos: b.pos + d, ..b };
            let n = named(s.world.block(c));
            if n.contains("chest") {
                line += &format!("\n    {n} at {d}: {}", holds(s.chests.get(&crate::key(c))));
            }
        }
        kinds.entry(name.into()).or_default().push(line);
    }
    for (k, v) in kinds {
        eprintln!("{k}: {}", v.len());
        v.iter().take(if what == "1" { 3 } else { usize::MAX }).for_each(|l| eprintln!("  {l}"));
    }
}
