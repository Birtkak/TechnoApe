//! What things cost, down to what is dug (crates/engine/src/costs.rs):
//!   cargo run -p engine --example costs                         every made thing: raw things, machine seconds, worlds
//!   cargo run -p engine --example costs -- path                 the journal's main path in order: each step's cost, the sum so
//!                                                               far, and what it needs that the path only names later
//!   cargo run -p engine --example costs -- "engine core" 4 "tank section" 24     a shopping list, and its sum by thing
use engine::{bodies::BODIES, costs::COSTS, items::ITEMS, recipes::RECIPES};
use std::collections::{BTreeMap, BTreeSet};

fn worlds(i: u16) -> String {
    match COSTS.worlds(i) {
        Some(v) => v.into_iter().map(|b| BODIES[b].name.as_str()).collect::<Vec<_>>().join(" + "),
        None => "CANNOT BE MADE".into(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("{:>9} {:>9}  {:<34} worlds", "raw", "machine s", "thing");
    let row = |i: u16, n: f64| {
        let (raw, secs) = COSTS.raw(i, n);
        println!("{:>9.1} {:>9.0}  {:<34} {}", raw.values().sum::<f64>(), secs, format!("{n} {}", ITEMS.name(i)), worlds(i));
        (raw, secs)
    };
    if args.is_empty() {
        let made: BTreeSet<u16> = RECIPES.rows.iter().map(|r| r.out.0).chain(RECIPES.works.iter().flat_map(|w| w.outputs().map(|o| o.0).collect::<Vec<_>>())).collect();
        for i in made {
            row(i, 1.0);
        }
        return;
    }
    if args == ["path"] {
        return path();
    }
    let (mut sum, mut time): (BTreeMap<u16, f64>, f64) = (BTreeMap::new(), 0.0);
    let mut it = args.iter().peekable();
    while let Some(name) = it.next() {
        let Some(i) = ITEMS.named(name) else { panic!("no item '{name}'") };
        let n = it.next_if(|s| s.parse::<f64>().is_ok()).map_or(1.0, |s| s.parse().unwrap());
        let (raw, secs) = row(i, n);
        time += secs;
        for (i, n) in raw {
            *sum.entry(i).or_default() += n;
        }
    }
    println!("\nin all: {:.0} raw things, {:.1} hours of one machine", sum.values().sum::<f64>(), time / 3600.0);
    let mut v: Vec<_> = sum.into_iter().collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (i, n) in v {
        println!("{n:>9.1}  {}", ITEMS.name(i));
    }
}

/// One of the first thing each main entry asks for, in the file's order.
fn path() {
    use engine::journal::{Trigger, JOURNAL};
    let main: Vec<_> = JOURNAL.entries.iter().filter(|e| e.main).collect();
    let has = |e: &engine::journal::Entry| e.known_by.iter().filter_map(|t| if let Trigger::Have(i) = *t { Some(i) } else { None }).collect::<Vec<_>>();
    let named: Vec<Vec<u16>> = main.iter().map(|e| has(e)).collect();
    println!("{:>9} {:>9} {:>9}  {:<9} {:<22} thing", "raw", "so far", "machine s", "age", "entry");
    let mut far = 0.0;
    for (k, e) in main.iter().enumerate() {
        let Some(&i) = named[k].first() else {
            println!("{:>29}  {:<9} {:<22} {}", "", e.age, e.name, e.place().map_or(String::new(), |p| p.goal()));
            continue;
        };
        let (raw, secs) = COSTS.raw(i, 1.0);
        let n: f64 = raw.values().sum();
        far += n;
        let late: Vec<&str> = COSTS.machines(i).into_iter().filter(|m| !named[..=k].iter().flatten().any(|x| x == m) && named[k + 1..].iter().flatten().any(|x| x == m)).map(|m| ITEMS.name(m)).collect();
        println!("{n:>9.1} {far:>9.0} {secs:>9.0}  {:<9} {:<22} {}{}", e.age, e.name, ITEMS.name(i), if late.is_empty() { String::new() } else { format!("   LATER: {}", late.join(", ")) });
    }
}
