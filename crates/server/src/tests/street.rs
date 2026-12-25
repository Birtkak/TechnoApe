use super::*;
use engine::people::{self, Doing};
use engine::world::{City, CITY, MENDED};

fn city() -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let n = 1536;
    let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 1, Some(engine::bake::get_at(1, n, CITY)), None, 0.0, CITY), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    l.send(ToServer::Creative(true));
    s.tick();
    (s, l)
}

fn cards(got: &[ToClient]) -> Vec<engine::notice::Notice> {
    got.iter().filter_map(|m| if let ToClient::Notice(n) = m { Some(n.clone()) } else { None }).collect()
}

/// One arrives on the avenue, sees the people near, and one spoken to stops, turns and answers by name; far off or in another world nobody does.
#[test]
fn the_people_of_the_street_are_seen_and_speak() {
    let (mut s, l) = city();
    let at = s.clients[0].phys.pos;
    assert!(at.distance(s.world.bodies[0].in_city(258.0, 24.0)) < 2.0, "on the avenue");
    let hall = s.world.bodies[0].in_city(24.0, 24.0);
    assert!(s.clients[0].phys.fwd.dot((hall - at).normalize()) > 0.95, "looking at the hall");
    let kinds: Vec<String> = s.herds.kinds.iter().map(|k| k.name.clone()).collect();
    let mut seen: BTreeMap<u32, engine::net::Animal> = BTreeMap::new();
    for m in drain(&l) {
        if let ToClient::Animals { seen: v, .. } = m {
            seen.extend(v.into_iter().map(|a| (a.id, a)));
        }
    }
    assert!(seen.len() >= 8 && seen.values().all(|a| people::of(a.id).is_some() && kinds[a.kind as usize].starts_with(people::KIND)), "{} seen", seen.len());
    // (one who walks)
    let k = (0..people::all().len()).find(|&k| (0..40).all(|t| people::all()[k].at(s.clock() + t as f64 * 0.5).doing == Doing::Walk)).expect("somebody on their way");
    let id = people::FIRST + k as u32;
    l.send(ToServer::Talk(id));
    s.tick();
    assert!(cards(&drain(&l)).iter().all(|c| c.about != "talk"), "too far off to be heard");
    let by = s.person_at(k).0;
    s.clients[0].phys.pos = by + (at - by).normalize() * 1.5;
    l.send(ToServer::Talk(id));
    s.tick();
    let said = cards(&drain(&l)).into_iter().find(|c| c.about == "talk").expect("an answer");
    assert!(said.title.starts_with(people::all()[k].name) && !said.todo.is_empty(), "{said:?}");
    let (p, fwd, _) = s.person_at(k);
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.person_at(k).0.distance(p) < 0.05, "they stand while they talk");
    assert!(fwd.dot((s.clients[0].phys.pos - p).normalize()) > 0.8, "and look at whom they talk to");
    // and then go on, and are back in their day a while later
    for _ in 0..20 * 30 {
        s.tick();
    }
    assert!(s.person_at(k).0.distance(p) > 1.0);
    assert!(!s.street.who.contains_key(&(k as u32)), "caught up");
}

/// `/deliver` lights the street, runs the works and mends the houses as edits; what a player built in the way stays; a load goes on where it was;
/// and `/deliver back` leaves the city as made.
#[test]
fn a_delivery_mends_the_street_and_goes_back() {
    let (mut s, l) = city();
    let c = City { n: s.world.bodies[0].n };
    let (steps, ends) = c.mending();
    l.send(ToServer::Chat("/deliver".into()));
    // (a chest where a house's new wall comes)
    let (p, _) = *steps[ends[1]..].iter().find(|(p, m)| BLOCKS.solid(*m) && !BLOCKS.solid(c.cell(City::FACE, p.x, p.y, p.z, false).block())).unwrap();
    let own = s.street_cell(p);
    s.world.set_block(own, BLOCKS.id("chest"));
    for _ in 0..30 * 20 {
        s.tick();
    }
    assert!(s.street.done > ends[0] / 3 && s.street.done < ends[0], "half the light: {} of {}", s.street.done, ends[0]);
    let half = s.street.done;
    // saved and loaded, it goes on
    let (_tx, rx) = channel();
    let mut s = Server::from_save(s.snapshot(), rx);
    s.tick();
    assert_eq!((s.street.done, s.street.goes), (half, Some(true)));
    for _ in 0..(20.0 * 260.0) as usize {
        s.tick();
    }
    assert_eq!((s.street.done, s.street.goes), (steps.len(), None));
    for (a, b) in MENDED {
        let (i, j) = c.column(a * 48 + 24, b * 48 + 24);
        for k in 0..12 {
            let at = s.street_cell(glam::IVec3::new(i, j, k));
            assert!(at == own || s.world.block(at) == c.cell(City::FACE, i, j, k, true).block());
        }
    }
    assert_eq!(s.world.block(own), BLOCKS.id("chest"), "a player's own stays");
    // the works' line runs, scrap in and gears out
    let on: BTreeSet<u16> = s.world.belts.stacks().map(|i| i.item).collect();
    for n in ["crushed hematite", "iron ingot", "iron plate", "cut gear"] {
        assert!(on.contains(&ITEMS.named(n).unwrap()), "no {n} on the line: {on:?}");
    }
    // (a hole a player dug is no reason to mend it all again after a load)
    let dug = steps.iter().map(|(p, _)| s.street_cell(*p)).find(|b| BLOCKS.solid(s.world.block(*b)) && *b != own).unwrap();
    s.world.set_block(dug, AIR);
    let (_tx, rx) = channel();
    let mut s = Server::from_save(s.snapshot(), rx);
    for _ in 0..110 {
        s.tick();
    }
    assert_eq!((s.street.done, s.street.goes, s.world.block(dug)), (steps.len(), None, AIR));
    s.deliver(Some("back"));
    for _ in 0..20 * 6 {
        s.tick();
    }
    // saved half way back, it goes on back
    assert!(s.street.done > 0 && s.street.done < steps.len());
    let (_tx, rx) = channel();
    let mut s = Server::from_save(s.snapshot(), rx);
    for _ in 0..20 * 14 {
        s.tick();
    }
    assert!(s.piles.is_empty() && s.world.belts.cells.is_empty(), "nothing of the line lies about");
    assert_eq!((s.street.done, s.street.goes), (0, None));
    let left = steps.iter().filter(|(p, _)| s.street_cell(*p) != own && s.street_cell(*p) != dug && s.world.block(s.street_cell(*p)) != c.cell(City::FACE, p.x, p.y, p.z, false).block()).count();
    assert_eq!(left, 0, "as it was made");
}

/// Anywhere else nobody waits for a delivery.
#[test]
fn only_the_city_takes_a_delivery() {
    let (mut s, l) = server_with(1);
    l[0].send(ToServer::Chat("/deliver".into()));
    l[0].send(ToServer::Talk(people::FIRST));
    s.tick();
    let got = drain(&l[0]);
    assert!(got.iter().filter_map(|m| m.told()).any(|t| t.contains("New world")), "{:?}", got.iter().filter_map(|m| m.told()).collect::<Vec<_>>());
    assert!(s.street.goes.is_none());
}
