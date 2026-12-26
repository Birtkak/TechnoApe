//! Playtest starts ([draft], `server::starts`).
use super::*;
use engine::furnace::{FUEL, IN};
use engine::journal::JOURNAL;
use engine::starts::STARTS;

/// A player on dry land in survival who is told `/start <name>`, and what the server answered.
fn started(name: &str) -> (Server, Vec<Link<ToServer, ToClient>>, String) {
    let (mut s, l) = server_with(1);
    let (pole, _) = on_land(&s);
    s.put(0, pole, DVec3::X);
    s.clients[0].creative = false;
    s.tick();
    drain(&l[0]);
    let said = say(&mut s, &l[0], &format!("/start {name}"));
    (s, l, said)
}

fn say(s: &mut Server, l: &Link<ToServer, ToClient>, text: &str) -> String {
    l.send(ToServer::Chat(text.into()));
    s.tick();
    drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
}

fn cells(s: &Server, name: &str) -> Vec<Block> {
    s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name == name)).map(|e| e.0).collect()
}

/// The most of its power each cell of `of` got in `secs`, looked at once a second: a small job is soon done, and draws no more.
fn best(s: &mut Server, of: &[Block], secs: u32) -> Vec<f32> {
    let mut v = vec![0.0f32; of.len()];
    for _ in 0..secs {
        wait(s, 1.0);
        of.iter().zip(&mut v).for_each(|(b, m)| *m = m.max(s.elec.share(key(*b))));
    }
    v
}

/// Every start is told, puts the gear in the slots, ticks the journal up to where it begins and no further, and leaves the player on their
/// feet before the chests; a second one keeps what the first gave in chests of its own.
#[test]
fn every_start_gives_its_gear_ticks_the_journal_and_stands_the_player_in_its_camp() {
    for st in STARTS.iter() {
        if st.factory.is_some() {
            // (no room for it on this small world: the next test)
            continue;
        }
        let (mut s, l, said) = started(&st.name);
        assert!(said.contains(&st.title), "{}: {said}", st.name);
        let c = &s.clients[0];
        assert_eq!(c.slots, st.slots, "{}", st.name);
        assert!(!c.creative && !phys::blocked(&s.world, c.phys.pos), "{}: stands free", st.name);
        let main = |k: &usize| JOURNAL.entries[*k].main && JOURNAL.entries[*k].age != "recipes";
        let known: Vec<usize> = (0..JOURNAL.entries.len()).filter(main).filter(|k| c.journal[*k] == engine::journal::State::Known).collect();
        assert!(st.done.iter().filter(|k| main(k)).all(|k| known.contains(k)), "{}: all before it is done", st.name);
        let more: Vec<&str> = known.iter().filter(|k| !st.done.contains(k)).map(|k| JOURNAL.entries[*k].name.as_str()).collect();
        println!("{}: {} done; its gear ticks {more:?}", st.name, st.done.len());
        assert!(more.len() <= 2, "{}: the gear gives the next steps away: {more:?}", st.name);
        let was = s.clients[0].phys.pos;
        wait(&mut s, 3.0);
        assert!(s.clients[0].phys.pos.distance(was) < 1.0 && s.clients[0].vitals.dead.is_none(), "{}: it stays there", st.name);
        if st.name == "electric" {
            let again = say(&mut s, &l[0], "/start iron");
            assert!(again.contains("What you had"), "{again}");
            let pick = ITEMS.named("steel pick").unwrap();
            assert!(s.chests.values().flatten().flatten().any(|x| x.item == pick), "the steel pick lies in a chest");
            assert_eq!(s.clients[0].journal[JOURNAL.index("circuit").unwrap()], engine::journal::State::Unknown, "and the Electric age is ahead again");
            assert_eq!(cells(&s, "steel boiler").len(), 1, "the first camp still stands");
        }
    }
}

/// A size that is none is answered, and changes nothing.
#[test]
fn a_wrong_size_is_said() {
    let (mut s, l) = server_with(1);
    for word in ["factory nan", "factory big", "factory 9", "iron 2"] {
        let said = say(&mut s, &l[0], &format!("/start {word}"));
        assert!(said.contains("from 0.1 to 3"), "{word}: {said}");
    }
}

/// What someone built far under the ground, where the factory's pits would come, keeps it off that place.
#[test]
fn a_camp_with_pits_keeps_off_what_lies_deep() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(1536, 32, 1, None, None, 0.0, engine::world::FLAT), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let camp = engine::megafactory::build(0.2, &[]);
    let near = s.world.block_at(s.clients[0].phys.pos);
    let at = s.camp_site(near, &camp, 0).unwrap();
    let deep = Block { pos: at.pos + glam::IVec3::new(camp.size[0] / 2, camp.size[1] / 2, -40), ..at };
    s.world.set_block(deep, BLOCKS.id("chest"));
    let to = s.camp_site(near, &camp, 0).unwrap();
    let d = deep.pos - to.pos;
    assert!(!((0..camp.size[0]).contains(&d.x) && (0..camp.size[1]).contains(&d.y)), "{at:?} {to:?}");
}

/// Where the land near by has no place for the factory it is looked for further off; a camp of an age stays near.
#[test]
fn a_factory_with_no_place_near_by_goes_further() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(6144, 32, 1, None, None, 0.0, engine::world::FLAT), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let near = s.world.block_at(s.clients[0].phys.pos);
    let camp = engine::megafactory::build(0.2, &[]);
    assert!(s.camp_site(near, &camp, 0).is_some());
    // (somebody's posts all over the land for 600 m)
    let post = BLOCKS.id("steel");
    for (x, y) in (-10..=10).flat_map(|x| (-10..=10).map(move |y| (x * 60, y * 60))) {
        s.world.set_block(Block { pos: near.pos + glam::IVec3::new(x, y, 1), ..near }, post);
    }
    let to = s.camp_site(near, &camp, 0).expect("further off");
    let d = to.pos + glam::IVec3::new(camp.size[0] / 2, camp.size[1] / 2, 0) - near.pos;
    assert!(d.x.abs().max(d.y.abs()) > 500, "{d}");
    assert!(s.camp_site(near, &engine::starts::Camp { size: [70, 70], ..Default::default() }, 0).is_none(), "a small camp is not sought so far");
}

/// The huge factory, a small one here, works from the first minute: every multiblock forms, robots fly, a rocket goes up, and nothing falls beside a
/// full chest or station.
#[test]
fn the_factory_flies_robots_and_launches_a_rocket() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(1536, 32, 1, None, None, 0.0, engine::world::FLAT), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let said = say(&mut s, &l, "/start factory 0.2");
    assert!(!s.bots.stations_none(), "{said}");
    let mut most = 0;
    for _ in 0..30 {
        wait(&mut s, 1.0);
        most = most.max(s.bots.flying());
    }
    let unformed = s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name.ends_with(" interface"))).count();
    let loose = s.world.rigid.list.iter().filter(|b| b.loose.is_some()).count();
    println!("{most} robots at the most, {} launched", s.space.kept.launched);
    assert!(unformed == 0 && loose == 0 && most > 20 && s.space.kept.launched >= 1, "{unformed} unformed, {loose} loose, {most} robots, {} launched", s.space.kept.launched);
    // its quarries dig at full speed: something takes their heat
    let quarries = cells(&s, "quarry 2");
    wait(&mut s, 180.0);
    let hot: Vec<f64> = quarries.iter().map(|b| s.cool.heat.get(&key(*b)).copied().unwrap_or(0.0)).collect();
    println!("the quarries' casings after 3 minutes more: {hot:.0?} C");
    assert!(!hot.is_empty() && hot.iter().all(|t| *t > 30.0 && *t < engine::cooling::HOT), "{hot:?}");
}

/// Every multiblock of a camp forms, and machines from each of its rows given work get their power from its generators, which light themselves.
#[test]
fn a_camps_multiblocks_form_and_its_generators_feed_every_machine() {
    for name in ["compute", "space"] {
        let (mut s, _l, said) = started(name);
        wait(&mut s, 2.0);
        for (b, m) in s.snapshot().edits {
            let d = BLOCKS.get(m).unwrap();
            assert!(!d.name.ends_with(" interface"), "{name}: {} at {b:?} did not form: {said}", d.name);
        }
        // every lathe, press and multiblock given work it can do draws at its full share
        let work = [("lathe", "steel ingot", 2), ("hydraulic press", "steel ingot", 8), ("crusher", "chalcopyrite rubble", 4), ("machine works", "", 0), ("aluminium smelter", "alumina", 8), ("refinery column", "", 0), ("mission control", "", 0)];
        for (m, item, n) in work {
            for b in cells(&s, m) {
                if n > 0 {
                    s.furnaces.entry(key(b)).or_default().slots[IN] = Some(Stack::new(ITEMS.named(item).unwrap(), n));
                }
            }
        }
        for b in cells(&s, "aluminium smelter") {
            let f = s.furnaces.get_mut(&key(b)).unwrap();
            f.slots[engine::furnace::IN2] = Some(Stack::new(ITEMS.named("coke").unwrap(), 8));
            f.slots[engine::furnace::IN3] = Some(Stack::new(ITEMS.named("cryolite").unwrap(), 1));
        }
        for b in cells(&s, "machine works") {
            let f = s.furnaces.entry(key(b)).or_default();
            for (k, (item, n)) in [IN, engine::furnace::IN2, engine::furnace::IN3].into_iter().zip([("reduction gear", 4), ("electric motor", 8), ("steel plate", 64)]) {
                f.slots[k] = Some(Stack::new(ITEMS.named(item).unwrap(), n));
            }
        }
        let of: Vec<Block> = work.iter().flat_map(|w| cells(&s, w.0)).collect();
        for (b, share) in of.iter().zip(best(&mut s, &of, 30)) {
            let m = &BLOCKS.get(s.world.block(*b)).unwrap().name;
            println!("{name}: {m} {share:.2}");
            assert!(share > 0.9, "{name}: the {m} gets {share} of its power");
        }
        assert!(cells(&s, "diesel generator").iter().any(|b| s.furnaces[&key(*b)].burning()));
    }
}

/// The Electric camp runs its machines by its own diesel generator, and its steel boiler, lit, boils the water its intakes were given.
#[test]
fn the_electric_camp_has_power_and_a_boiler_ready_to_light() {
    let (mut s, _l, _) = started("electric");
    let b = cells(&s, "steel boiler")[0];
    let inlets = cells(&s, "boiler inlet");
    assert_eq!((inlets.len(), cells(&s, "boiler generator").len()), (3, 1));
    assert!(inlets.iter().all(|c| s.pipes.net.water(*c) == Some(U)), "a bucket in each");
    let crusher = cells(&s, "crusher")[0];
    s.furnaces.entry(key(crusher)).or_default().slots[IN] = Some(Stack::new(ITEMS.named("chalcopyrite rubble").unwrap(), 32));
    let share = best(&mut s, &[crusher], 15)[0];
    assert!(share > 0.9, "the crusher gets {share}");
    let f = s.furnaces.get_mut(&key(b)).unwrap();
    assert!(f.slots[FUEL].is_some());
    (f.burn, f.flame, f.heat) = (600.0, 1540.0, 150.0);
    wait(&mut s, 10.0);
    let left: i64 = inlets.iter().map(|c| s.pipes.net.water(*c).unwrap()).sum();
    println!("{:.0} C, {left} of {} units", s.furnaces[&key(b)].heat, 3 * U);
    assert!(left < 3 * U - 500, "it boils: {left}");
}

/// A build in the way is left alone, a list answers a wrong name, and a ship's start sends a probe on its way and stands a whole ship.
#[test]
fn a_start_leaves_builds_alone_and_a_ship_start_sends_its_probe() {
    let (mut s, l, said) = started("cheese");
    assert!(STARTS.iter().all(|st| said.contains(&st.name)), "{said}");
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let mut built: Vec<Block> = (0..6).map(|k| Block { pos: feet.pos + glam::IVec3::new(k, 3, 2), ..feet }).collect();
    // a bridge high over the ground, and a chest in the ground
    for d in [glam::IVec3::new(3, 2, 25), glam::IVec3::new(5, -4, -6)] {
        built.push(Block { pos: feet.pos + d, ..feet });
    }
    for b in &built {
        s.world.set_block(*b, BLOCKS.id("planks"));
    }
    let said = say(&mut s, &l[0], "/start liftoff");
    assert!(built.iter().all(|b| s.world.block(*b) == BLOCKS.id("planks")), "{said}");
    assert_eq!(cells(&s, "cockpit").len(), 1);
    assert_eq!(s.space.kept.flights.len() + s.space.kept.probe.iter().count(), 1, "a probe on its way");
}

/// Bare hands from spectating inside a hill or from creative flight: on the ground, in survival, and unhurt.
#[test]
fn a_start_without_a_camp_brings_a_flyer_down_to_the_ground() {
    for (up, ghost) in [(-20.0, true), (60.0, false)] {
        let (mut s, l) = server_with(1);
        let (pole, _) = on_land(&s);
        let p = pole + phys::up(&s.world, pole) * up;
        s.put(0, p, DVec3::X);
        s.clients[0].slots.fill(None);
        (s.clients[0].creative, s.clients[0].spectator) = (true, ghost);
        say(&mut s, &l[0], "/start steam");
        wait(&mut s, 3.0);
        let c = &s.clients[0];
        assert!(!c.creative && !c.spectator && !phys::blocked(&s.world, c.phys.pos) && c.vitals.dead.is_none());
        let ground = phys::open_ground(&s.world, c.phys.pos).unwrap();
        assert!(c.phys.pos.distance(ground) < 1.0, "from {up}: {:.1} m off the ground", c.phys.pos.distance(ground));
    }
}

/// The water a start hands out is on the server's books: in the buckets and in the boiler.
#[test]
fn a_camps_water_is_counted() {
    let (mut s, _l) = server_with(1);
    let was = s.water_ledger();
    let mut changed = Vec::new();
    s.start_at(0, "electric", &mut changed);
    assert!(s.in_buckets("water") >= 8 * U, "{} units in buckets", s.in_buckets("water"));
    assert_eq!(s.water_ledger(), was);
}

/// Before lift-off the pad's loader fills the standing ship to the brim, with canisters of its own.
#[test]
fn the_liftoff_camps_loader_fills_its_ship() {
    let (mut s, l) = server_with(1);
    s.tick();
    let was = s.item_ledger();
    say(&mut s, &l[0], "/start liftoff");
    assert_eq!(s.item_ledger(), was, "all it hands out is booked");
    wait(&mut s, 60.0);
    assert_eq!(s.item_ledger(), was, "and what the loader pours");
    let unit = cells(&s, "ship life support")[0];
    assert!(crate::luna::has_oxygen(&s.chests[&key(unit)]), "and its cabin has air on the way");
    let loaders = cells(&s, "fuel loader");
    let line = s.loader_line(loaders[0]);
    assert!(line.contains("full"), "{line}");
    let left: u32 = loaders.iter().flat_map(|b| s.chests[&key(*b)].iter().flatten()).filter(|x| ITEMS.name(x.item) == "propellant canister").map(|x| x.n as u32).sum();
    assert!(left > 0, "with some to spare: {line}");
}

/// [draft] Every work of those machines runs by belt alone, three times over: what a belt from one mixed chest may bring goes in one by one, what a belt may
/// take comes out, and nothing is left over that stops the next. (Not what wants a vacuum pump at its side: the fab as above.)
#[test]
#[ignore = "3 minutes"]
fn the_camps_machines_do_every_work_by_belt() {
    use engine::recipes::{Work, RECIPES};
    const TIMES: u16 = 3;
    struct Job {
        at: Block,
        m: u16,
        own: Vec<&'static Work>,
        chest: Vec<Stack>,
        out: std::collections::BTreeMap<u16, u32>,
        since: f32,
    }
    let (mut bad, mut done) = (Vec::new(), std::collections::HashSet::new());
    for name in ["electric", "compute", "space"] {
        let (mut s, _l, _) = started(name);
        wait(&mut s, 2.0);
        let mut seen = std::collections::HashSet::new();
        let (mut jobs, mut gens): (Vec<Job>, Vec<(Block, u16)>) = Default::default();
        for (at, m) in s.snapshot().edits {
            let own: Vec<_> = RECIPES.works.iter().filter(|w| w.machine == Some(m) && (engine::cooling::pressure(m).is_none() || m == BLOCKS.id("vacuum pump")) && !done.contains(&w.name)).collect();
            if !own.is_empty() && RECIPES.furnace(m).is_some_and(|f| !f.assembles && !f.generates && (f.driven || f.powered)) && seen.insert(m) {
                // (all of them at once are more than the camp's own generators bear)
                let body = [vec![at], engine::multiblocks::cells_of(&s.world, at)].concat();
                let by = body.iter().flat_map(|b| engine::pipes::FACES.map(|d| Block { pos: b.pos + d, ..*b })).find(|b| s.world.block(*b) == AIR);
                gens.extend(by.map(|b| (b, BLOCKS.id("dev generator"))));
                jobs.push(Job { at, m, own, chest: Vec::new(), out: Default::default(), since: -1.0 });
            }
        }
        gens.iter().for_each(|g| drop(s.world.set_block(g.0, g.1)));
        s.note_power(&gens);
        for _ in 0..12000 {
            for j in &mut jobs {
                let Some(&w) = j.own.last() else { continue };
                let (def, who) = (RECIPES.furnace(j.m).unwrap(), &BLOCKS.get(j.m).unwrap().name);
                if j.since < 0.0 {
                    j.chest = w.inputs().map(|(i, n)| Stack::new(i, n * TIMES)).collect();
                    (j.since, j.out) = (0.0, Default::default());
                    s.furnaces.insert(key(j.at), engine::furnace::Furnace { heat: s.furnaces.get(&key(j.at)).map_or(0.0, |f| f.heat), ..Default::default() });
                }
                for _ in 0..8 {
                    let may = s.furnaces.get(&key(j.at)).and_then(|f| f.wants_brought(def, &RECIPES, &[], &j.chest));
                    let Some(k) = j.chest.iter().position(|c| may.as_ref().is_none_or(|m| m.iter().any(|p| p.0 == c.item && p.1 > 0)) && s.takes_one(j.at, *c)) else { break };
                    let left = s.fill(j.at, Stack { n: 1, ..j.chest[k] });
                    assert_eq!(left, 0);
                    j.chest[k].n -= 1;
                    j.chest.retain(|c| c.n > 0);
                }
                while let Some(o) = s.draw(j.at, 64, None) {
                    *j.out.entry(o.item).or_default() += o.n as u32;
                }
                j.since += 1.0;
                if w.outputs().all(|(i, n)| j.out.get(&i).is_some_and(|got| *got >= (n * TIMES) as u32)) {
                    let rest: Vec<_> = s.furnaces.get(&key(j.at)).into_iter().flat_map(|f| f.slots.iter().flatten()).map(|x| ITEMS.name(x.item).to_string()).collect();
                    if !rest.is_empty() || !j.chest.is_empty() {
                        bad.push(format!("{name}: the {who} keeps {rest:?} after '{}'", w.name));
                    }
                    done.insert(w.name.clone());
                } else if j.since > 120.0 + 5.0 * TIMES as f32 * w.secs {
                    let f = s.furnaces.get(&key(j.at)).cloned().unwrap_or_default();
                    let holds: Vec<_> = f.slots.iter().flatten().map(|x| format!("{} {}", x.n, ITEMS.name(x.item))).collect();
                    let left: Vec<_> = j.chest.iter().map(|x| format!("{} {}", x.n, ITEMS.name(x.item))).collect();
                    let out: Vec<_> = j.out.iter().map(|(i, n)| format!("{n} {}", ITEMS.name(*i))).collect();
                    bad.push(format!("{name}: the {who} stops at '{}': holds {holds:?}, the chest {left:?}, made {out:?}, {:.0} C, power {:.2}, {:?}", w.name, f.heat, s.elec.share(key(j.at)), f.stuck(def, &RECIPES)));
                } else {
                    continue;
                }
                j.own.pop();
                j.since = -1.0;
            }
            if jobs.iter().all(|j| j.own.is_empty()) {
                break;
            }
            // (hours of work in minutes, with no radiators: cooling has tests of its own)
            s.cool.heat.clear();
            wait(&mut s, 1.0);
        }
    }
    println!("{} works done", done.len());
    assert!(bad.is_empty() && done.len() > 60, "{} done\n{}", done.len(), bad.join("\n"));
}

/// The stretch from the first circuit to the first rocket, played by its machines: in the camps that stand ready with them, each machine is given
/// what each of its works takes, by the rules a player's hand is held to (`furnace::fits`), and makes it, fed by the camp's own generators. Not
/// the chip fab, which wants a vacuum pump and a room of filtered air the player builds round it (`tests::cooling`).
#[test]
fn the_camps_machines_do_every_work_of_theirs() {
    use engine::furnace::{fits, Furnace, INS, OUTS};
    use engine::recipes::RECIPES;
    let mut bad = Vec::new();
    let mut done = std::collections::HashSet::new();
    for name in ["electric", "compute", "space"] {
        let (mut s, _l, _) = started(name);
        wait(&mut s, 2.0);
        // each machine once, with its works to do; what it holds for the next and since when
        let mut seen = std::collections::HashSet::new();
        let mut jobs: Vec<(Block, u16, Vec<&engine::recipes::Work>, f32)> = Vec::new();
        for (b, m) in s.snapshot().edits {
            let own: Vec<_> = RECIPES.works.iter().filter(|w| w.machine == Some(m) && m != BLOCKS.id("chip fab") && !done.contains(&w.name)).collect();
            if !own.is_empty() && RECIPES.furnace(m).is_some_and(|f| !f.assembles && !f.generates && f.driven) && seen.insert(m) {
                jobs.push((b, m, own, -1.0));
            }
        }
        for _ in 0..4000 {
            for (b, m, own, since) in &mut jobs {
                let Some(&w) = own.last() else { continue };
                let (f, who) = (RECIPES.furnace(*m).unwrap(), &BLOCKS.get(*m).unwrap().name);
                let share = s.elec.share(key(*b));
                let at = s.furnaces.entry(key(*b)).or_default();
                if *since < 0.0 {
                    let empty = Furnace::default().slots;
                    let mut slots = empty.clone();
                    w.inputs().zip(INS).for_each(|((i, n), k)| slots[k] = Some(Stack::new(i, n)));
                    if !fits(&slots, &empty, &RECIPES, f, &None) {
                        bad.push(format!("{name}: the {who} refuses what '{}' takes", w.name));
                        own.pop();
                        continue;
                    }
                    (at.slots, *since) = (slots, 0.0);
                } else if w.outputs().all(|(i, n)| OUTS.iter().filter_map(|&k| at.slots[k]).filter(|o| o.item == i).map(|o| o.n).sum::<u16>() >= n) {
                    done.insert(w.name.clone());
                    own.pop();
                    *since = -1.0;
                } else if *since > 120.0 + 6.0 * w.secs {
                    bad.push(format!("{name}: the {who} never makes '{}': {:.0} C, power {share:.2}, {:.1} of {} s, {:?}", w.name, at.heat, at.work, w.secs, at.stuck(f, &RECIPES)));
                    own.pop();
                    *since = -1.0;
                } else {
                    *since += 1.0;
                }
            }
            if jobs.iter().all(|j| j.2.is_empty()) {
                break;
            }
            wait(&mut s, 1.0);
        }
    }
    println!("{} works done", done.len());
    assert!(bad.is_empty() && done.len() > 60, "{} done\n{}", done.len(), bad.join("\n"));
}
