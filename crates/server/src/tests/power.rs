//! Electricity in the world (research features 7 and 8): a panel, an electric flywheel and a lamp put down as one
//! network.
use super::*;
use engine::power::to_sun;

/// A tracker in the sun over an electric flywheel over a lamp, on body 0's sunward land (water over a panel takes the
/// sun: the point under the sun may be sea), noted as edits.
fn panel_wheel_lamp(s: &mut Server) -> (Block, Block, Block, glam::DVec3) {
    let sun = to_sun(&s.world, 0);
    let body = &s.world.bodies[0];
    let sea = body.layer_r(body.sea.unwrap());
    let land = spread(4000)
        .filter(|d| d.dot(sun) > 0.9 && body.height(*d) > sea + 2.0)
        .max_by(|a, b| a.dot(sun).total_cmp(&b.dot(sun)))
        .expect("land under the sun");
    let panel = s.world.air_over_ground(0, land);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let (wheel, lamp) = (down(panel, 1), down(panel, 2));
    let edits = [(panel, BLOCKS.id("solar tracker")), (wheel, BLOCKS.id("electric flywheel")), (lamp, BLOCKS.id("electric lamp"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    (panel, wheel, lamp, sun)
}

/// A tracker under the sun charges the flywheel under it and lights the lamp under that; roofed over (its night),
/// the flywheel keeps the lamp lit and runs down by the lamp's 60 W; the charge API takes from it; the ledger holds.
#[test]
fn a_panel_charges_a_flywheel_that_keeps_a_lamp_lit_in_the_dark() {
    let (mut s, _l) = server_with(0);
    let (panel, wheel, lamp, sun) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by day");
    let day = s.stored_energy();
    assert!(day > 0.0, "the flywheel charged");
    // a roof between the panel and the sun: the lamp runs on the flywheel (the panel looks again within a second)
    let roof = s.world.block_at(s.world.block_centre(panel) + sun * 3.0);
    s.world.set_block(roof, BLOCKS.id("stone"));
    wait(&mut s, 1.0);
    let (day, t0, used0) = (s.stored_energy(), s.world.time, s.power_ledger().used);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp lit"), "lit by the flywheel");
    let (dark, used) = (s.stored_energy(), s.power_ledger().used - used0);
    assert!(dark < day && (day - dark - used).abs() < 1e-6 && used > 0.0 && used <= 60.0 * (s.world.time - t0 + 1.0), "{day} -> {dark} J, {used} J used");
    // the charge API (a suit later): what the store holds, at most its 10 kW for a second
    let held = s.stored_energy();
    assert!(held > 10.0 && held < 1000.0, "{held}");
    let (a, b) = (s.draw_power(wheel, 10.0), s.draw_power(wheel, 1000.0));
    assert!((a - 10.0).abs() < 1e-9 && (b - (held - 10.0)).abs() < 1e-6 && s.stored_energy().abs() < 1e-6, "{a} {b} {}", s.stored_energy());
    assert_eq!(s.draw_power(Block { pos: panel.pos + glam::IVec3::Z * 5, ..panel }, 1000.0), 0.0, "no machine there");
    let l = s.power_ledger();
    assert!((l.made + l.drawn - l.used - l.lost - l.charged - l.spilled).abs() < 1e-6, "{l:?}");
    assert!((s.stored_energy() - (l.charged - l.drawn)).abs() < 1e-6, "{l:?}");
    // the flywheel dug by no edit this server saw: the lamp has nothing and goes out
    s.world.set_block(wheel, AIR);
    wait(&mut s, 2.0);
    assert_eq!(s.world.block(lamp), BLOCKS.id("electric lamp"), "out");
}

/// The first step after a start or a load (its body loaded, its machines found among the save's edits) only sets
/// the clock: no hour of sunlight is credited for the time before it.
#[test]
fn a_load_credits_no_time_from_before_it() {
    let (mut s, _l) = server_with(0);
    panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let before = s.stored_energy();
    let made = s.power_ledger().made;
    assert!(before > 0.0 && before < 2000.0, "{before}");
    // a load: the server's electricity as a new one finds it (the machines among the edits), the world loaded
    s.elec = Default::default();
    // (the panel's 3 s made `made`: a second and a half after the load makes no more than that)
    wait(&mut s, 1.5);
    assert!(s.stored_energy() <= made + 1e-6, "{} J a second and a half after a load; {made} J made in 3 s before", s.stored_energy());
}

/// A store taken away or built over by another machine loses its charge (spilled), so the next one put there
/// starts empty.
#[test]
fn a_store_removed_or_replaced_keeps_no_charge() {
    let (mut s, _l) = server_with(0);
    let (_, wheel, _, _) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let held = s.stored_energy();
    assert!(held > 0.0);
    let lamp = BLOCKS.id("electric lamp");
    s.world.set_block(wheel, lamp);
    s.note_power(&[(wheel, lamp)]);
    assert_eq!(s.stored_energy(), 0.0, "a lamp holds no charge");
    let spilled = s.power_ledger().spilled;
    assert!(spilled >= held - 1e-6, "{spilled} of {held} spilled");
    let fw = BLOCKS.id("electric flywheel");
    s.world.set_block(wheel, fw);
    s.note_power(&[(wheel, fw)]);
    assert_eq!(s.stored_energy(), 0.0, "a new flywheel starts empty");
    wait(&mut s, 2.0);
    assert!(s.stored_energy() > 0.0);
    s.world.set_block(wheel, AIR);
    s.note_power(&[(wheel, AIR)]);
    assert_eq!(s.stored_energy(), 0.0, "dug: no charge left behind");
}

/// Bug hunt S12: a step under a time warp (a sleep) covers hours; the panel's sun is looked at through it, and the
/// whole of it is credited: three of Terra's days in one step make what the sun gives over them, by the second.
#[test]
fn a_warped_step_credits_the_sun_through_all_of_it() {
    let (mut s, _l) = server_with(0);
    // (later than three days into the world: the step reaches back over them)
    s.world.time += 4.0 * engine::sky::DAY;
    let (panel, ..) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let span = 3.0 * engine::sky::DAY;
    let made0 = s.power_ledger().made;
    let t1 = s.elec.t;
    s.elec.t -= span;
    wait(&mut s, 1.0);
    let made = s.power_ledger().made - made0;
    let row = engine::power::MACHINES.of(s.world.block(panel)).unwrap();
    let want: f64 = (0..(s.elec.t - t1 + span).round() as usize)
        .map(|k| {
            let (f, c, seen) = engine::power::sunlight_at(&s.world, panel, t1 - span + k as f64 + 0.5);
            row.watts(f, c, seen)
        })
        .sum();
    assert!(want > 0.0 && (made / want - 1.0).abs() < 0.05, "{made:.0} J credited, the sun gave {want:.0} J");
}

/// Review of S12: a warped step stays cheap. 200 trackers at a warp of 1800 (a step of 1800 s, 30 sub-steps) are
/// stepped in under 5 ms: the sun's direction is worked out once a sub-step for the body, each panel's shade is its
/// last look's, and no panel marches its ray in the step.
#[test]
fn a_warped_step_of_200_panels_is_cheap() {
    // (the same check on a fresh server, up to ten times: a step too dear is so every time, one that shared its core is
    // not; beside every other test it took 7.5 ms against 1.9, 2026-12-15)
    let mut took = (0.0, 0.0);
    for _ in 0..10 {
        took = plain_and_warped();
        if took.1 - took.0 < 0.005 {
            break;
        }
    }
    let (plain, warped) = took;
    assert!(warped - plain < 0.005, "the warped step took {:.1} ms, a plain one {:.1} ms", warped * 1e3, plain * 1e3);
}

/// The seconds a plain step of 200 trackers takes and a warped one, the best of five each.
fn plain_and_warped() -> (f64, f64) {
    let (mut s, _l) = server_with(0);
    s.world.time += 4.0 * engine::sky::DAY;
    let (panel, ..) = panel_wheel_lamp(&mut s);
    let tracker = BLOCKS.id("solar tracker");
    let edits: Vec<(Block, u16)> = (0..20).flat_map(|i| (0..10).map(move |j| (i, j))).map(|(i, j)| (Block { pos: panel.pos + glam::IVec3::new(i, j + 1, 0), ..panel }, tracker)).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    wait(&mut s, 2.0);
    // a step of a second, then one of 1800 s, at the same tick of the second (the same twentieth of the panels look
    // at the sun in both, a march each): the warp adds under 5 ms
    let hz = TICK_HZ as u64;
    let step = |s: &mut Server, dt: f64| {
        s.tick = (s.tick / hz + 1) * hz;
        s.elec.t = s.world.time - dt;
        let t = std::time::Instant::now();
        s.power(&mut Vec::new());
        t.elapsed().as_secs_f64()
    };
    // (the best of five each: one timing beside the full gate's soak, views and benchmarks took 25 ms against 13)
    let plain = (0..5).map(|_| step(&mut s, 1.0)).fold(f64::MAX, f64::min);
    let made0 = s.power_ledger().made;
    let warped = (0..5).map(|_| step(&mut s, 1800.0)).fold(f64::MAX, f64::min);
    assert!(s.power_ledger().made > made0, "the step credited the sun");
    (plain, warped)
}

/// ADR 0438: a tracker in the sun over 20 m of cable down to a lamp: the run carries the lamp's 60 W and loses copper's
/// (60 / 240)^2 x 20 m of thin cable; the loss is booked, so made + drawn = used + lost + charged + spilled exactly, and
/// the lamp still has its full power. A cable cell reads its run's flow, limit and loss; a machine's cell reads none.
#[test]
fn a_cable_run_carries_and_loses_and_the_ledger_holds() {
    let (mut s, _l) = server_with(0);
    let (panel, wheel, lamp, _) = panel_wheel_lamp(&mut s);
    let down = |k: i32| Block { pos: panel.pos - glam::IVec3::Z * k, ..panel };
    // the flywheel and the lamp moved down past 20 m of cable
    let mut edits: Vec<(Block, u16)> = vec![(wheel, AIR), (lamp, AIR)];
    edits.extend((1..=20).map(|k| (down(k), BLOCKS.id("copper cable"))));
    edits.push((down(21), BLOCKS.id("electric lamp")));
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    wait(&mut s, 4.0);
    assert_eq!(s.world.block(down(21)), BLOCKS.id("electric lamp lit"), "lit through the cable");
    let ohm = match engine::power::MACHINES.of(BLOCKS.id("copper cable")).unwrap().kind {
        engine::power::Kind::Wire { ohm, .. } => ohm,
        k => panic!("{k:?}"),
    };
    let (flow, carries, loss, _) = s.cable_flow(down(10)).expect("a run cell");
    let want = (60.0f64 / 240.0).powi(2) * 20.0 * ohm;
    eprintln!("the run: {flow} W of {carries} W, {loss} W lost (want {want})");
    assert!((flow - 60.0).abs() < 1e-6 && carries == 3600.0 && (loss - want).abs() < 1e-9, "{flow} {carries} {loss}");
    assert!(s.cable_flow(panel).is_none() && s.cable_flow(down(21)).is_none(), "a machine is no run");
    // two more seconds book the run's loss for each
    let lost0 = s.power_ledger().lost;
    wait(&mut s, 2.0);
    let l = s.power_ledger();
    assert!((l.lost - lost0 - 2.0 * want).abs() < 1e-3 * want, "{} J lost in 2 s, want {} J", l.lost - lost0, 2.0 * want);
    assert!((l.made + l.drawn - l.used - l.lost - l.charged - l.spilled).abs() < 1e-9 * l.made.max(1.0), "{l:?}");
    // the review: built again (an edit elsewhere), a run reads nothing until its network is solved again
    let far = Block { pos: panel.pos + glam::IVec3::new(9, 0, 0), ..panel };
    s.world.set_block(far, BLOCKS.id("electric lamp"));
    s.note_power(&[(far, BLOCKS.id("electric lamp"))]);
    s.draw_power(panel, 0.0);
    assert_eq!(s.cable_flow(down(10)), None, "not solved since it was built");
    wait(&mut s, 1.0);
    assert!(s.cable_flow(down(10)).is_some_and(|f| (f.0 - 60.0).abs() < 1e-6), "solved again");
}

/// ADR 0438: a flywheel's charge is kept by a save and found again by its load; a charge in a cell that is no store on
/// loading is dropped, booked nowhere (the ledger counts from the load, and holds after it); a save without the charge's
/// tail (an older one) loads with every store empty.
#[test]
fn a_stores_charge_is_saved() {
    let (mut s, _l) = server_with(0);
    let (_, wheel, ..) = panel_wheel_lamp(&mut s);
    wait(&mut s, 3.0);
    let held = s.stored_energy();
    assert!(held > 0.0);
    let save = s.snapshot();
    assert_eq!(save.charge, vec![(wheel, held)]);
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.stored_energy(), held, "the same charge after a load");
    // the charge of a cell that is no store on loading: dropped
    let mut odd = save.clone();
    odd.charge.push((Block { pos: wheel.pos + glam::IVec3::Z * 9, ..wheel }, 5.0));
    let mut back = Server::from_save(Save::from_bytes(&odd.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.stored_energy(), back.power_ledger().spilled), (held, 0.0));
    wait(&mut back, 3.0);
    let l = back.power_ledger();
    assert!(l.made > 0.0 && (l.made + l.drawn - l.used - l.lost - l.charged - l.spilled).abs() < 1e-6, "{l:?}");
    assert!((back.stored_energy() - held - (l.charged - l.drawn)).abs() < 1e-6, "from the charge held at the load: {l:?}");
    // an older save: no tail, no bit
    let mut old = save;
    old.charge.clear();
    let back = Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.stored_energy(), 0.0, "every store empty");
    assert_eq!(back.world.block(wheel), BLOCKS.id("electric flywheel"));
}

/// A charged flywheel, one cell of cable `wire` and `n` lamps beyond it (60 W each), in the air over land beside client
/// `l` (in creative, so it stays near): the flywheel, the cable cell and the lamps. A store gives up to its 10 kW, so
/// 100 lamps' 6 kW is 1.67 times a thin cable's limit.
fn wheel_cable_lamps(s: &mut Server, l: &Link<ToServer, ToClient>, wire: &str, n: usize) -> (Block, Block, Vec<Block>) {
    let mut put = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, wire)];
    put.extend((0..n as i32).map(|k| (2 + k / 10, k % 10, 0, "electric lamp")));
    let b = machines_at(s, l, &put);
    (b[0], b[1], b[2..].to_vec())
}

/// Machines put down at (x, y, z) from a corner in the air over land beside client `l` (in creative, so it stays near),
/// every flywheel charged: their cells, in order.
pub(super) fn machines_at(s: &mut Server, l: &Link<ToServer, ToClient>, put: &[(i32, i32, i32, &str)]) -> Vec<Block> {
    let (pole, under) = on_land(s);
    let edits: Vec<(Block, u16)> = put.iter().map(|&(x, y, z, n)| (Block { pos: under.pos + glam::IVec3::new(x + 3, y, z + 5), ..under }, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    let wheels: Vec<(Block, f64)> = edits.iter().filter(|e| e.1 == BLOCKS.id("electric flywheel")).map(|e| (e.0, 9.0e6)).collect();
    s.restore_charges(&wheels);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    edits.into_iter().map(|e| e.0).collect()
}

/// ADR 0440, the review: a row of thin cable with a lamp beside every cell is all nodes (no run cell); 6 kW into its first
/// cell still smokes and then melts it.
#[test]
fn a_row_of_cable_cells_that_are_all_nodes_still_heats() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=3).flat_map(|x| [(x, 0, 0, "copper cable"), (x, 1, 0, "electric lamp")]));
    put.extend((0..97).map(|k| (4 + k / 10, 1 + k % 10, 0, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    let first = b[1];
    let (mut smoked, mut melted) = (None, None);
    for k in 1..=12 {
        wait(&mut s, 1.0);
        let got = cable_events(&l[0]);
        if smoked.is_none() && got.contains(&(first, false)) {
            smoked = Some(k);
        }
        if got.contains(&(first, true)) {
            melted = Some(k);
            break;
        }
    }
    eprintln!("all nodes: smoked from second {smoked:?}, melted in second {melted:?}");
    assert!(smoked.is_some_and(|a| melted.is_some_and(|b| a < b)), "smoked {smoked:?}, melted {melted:?}");
    assert_eq!(s.world.block(first), AIR);
}

/// ADR 0440, the review: a thin junction's three edges share it as their weak cell; it heats at its worst edge's rate (the
/// feed's 6 kW, x = 1.67: 0.178 a second), not the sum of its edges' nor the last's (an arm of 4.8 kW heats, one of 1.2 kW
/// cools), and smokes once a second.
#[test]
fn a_junction_heats_at_its_worst_arm() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "copper cable")];
    put.extend((0..80).map(|k| (2 + k / 10, k % 10, 0, "electric lamp")));
    put.extend((1..=20).map(|z| (1, 0, z, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    let j = b[1];
    // (the first step only sets the clock: three overloaded steps)
    wait(&mut s, 4.0);
    let h = s.elec.heat.get(&key(j)).copied();
    let want = 3.0 * ((6000.0f64 / 3600.0).powi(2) - 1.0) / 10.0;
    assert!(h.is_some_and(|h| (h - want).abs() < 0.01) && s.elec.heat.len() == 1, "{h:?}, want {want}");
    assert_eq!(cable_events(&l[0]), vec![(j, false)], "one smoke a second");
}

/// The cable events among what `l` was sent: (at, melted).
fn cable_events(l: &Link<ToServer, ToClient>) -> Vec<(Block, bool)> {
    events(&drain(l)).into_iter().filter_map(|e| if let Event::Cable { at, melted } = e { Some((at, melted)) } else { None }).collect()
}

/// ADR 0440: a thin cable carrying 1.67 times its limit heats by (x^2 - 1) / 10 s a second: it smokes from half
/// hot, about three seconds in, and melts about six seconds in. Its cell is air, the cable is destroyed (ADR 0441: nothing
/// lies there, nothing is booked to the items), and the lamps past it go out.
#[test]
fn an_overloaded_cable_smokes_then_melts() {
    let (mut s, l) = server_with(1);
    let (_, cable, lamps) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 100);
    let made = s.item_made.clone();
    let (mut smoked, mut melted) = (None, None);
    for k in 1..=20 {
        wait(&mut s, 1.0);
        let got = cable_events(&l[0]);
        assert!(got.iter().all(|e| e.0 == cable), "{got:?}");
        if smoked.is_none() && got.contains(&(cable, false)) {
            smoked = Some(k);
        }
        if got.contains(&(cable, true)) {
            melted = Some(k);
            break;
        }
    }
    eprintln!("smoked from second {smoked:?}, melted in second {melted:?}");
    let (smoked, melted) = (smoked.expect("it smoked"), melted.expect("it melted"));
    assert!(smoked + 2 <= melted && (6..=8).contains(&melted), "smoked {smoked}, melted {melted}");
    assert_eq!(s.world.block(cable), AIR, "melted");
    assert!(s.elec.heat.is_empty(), "its heat forgotten");
    assert_eq!(loose_at(&s).iter().filter(|x| x.2.item == BLOCKS.id("copper cable")).map(|x| x.2.n as u32).sum::<u32>(), 0, "nothing lies there");
    assert_eq!(s.item_made, made, "no item made");
    wait(&mut s, 2.0);
    assert!(lamps.iter().all(|b| s.world.block(*b) == BLOCKS.id("electric lamp")), "the lamps past it are dark");
}

/// ADR 0440: the same 6 kW through a thick cable (18 kW) for a minute: no smoke, no edit, no heat kept.
#[test]
fn a_thick_cable_carries_the_same_load_cool() {
    let (mut s, l) = server_with(1);
    let (_, cable, lamps) = wheel_cable_lamps(&mut s, &l[0], "thick cable", 100);
    for _ in 0..60 {
        wait(&mut s, 1.0);
        assert_eq!(cable_events(&l[0]), vec![]);
        assert!(s.elec.heat.is_empty());
    }
    assert_eq!(s.world.block(cable), BLOCKS.id("thick cable"));
    assert!(lamps.iter().all(|b| s.world.block(*b) == BLOCKS.id("electric lamp lit")), "lit");
}

/// ADR 0440: a hot cable cools: three seconds over its limit, ten with the load taken away (all lamps but the one
/// beside it: the run is built again, its weak cell the same), three over again and it stands; three more without a
/// pause melt it.
#[test]
fn a_cable_cools_when_its_load_is_taken_away() {
    let (mut s, l) = server_with(1);
    let (_, cable, lamps) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 100);
    let set = |s: &mut Server, m: u16| {
        let edits: Vec<(Block, u16)> = lamps[1..].iter().map(|&b| (b, m)).collect();
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        s.note_power(&edits);
    };
    // (the first step only sets the clock: three overloaded steps)
    wait(&mut s, 4.0);
    let hot = s.elec.heat.values().copied().fold(0.0, f64::max);
    assert!(hot > 0.4 && hot < 0.8, "{hot}");
    set(&mut s, AIR);
    wait(&mut s, 10.0);
    assert!(s.elec.heat.is_empty(), "cooled and forgotten: {:?}", s.elec.heat);
    set(&mut s, BLOCKS.id("electric lamp"));
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(cable), BLOCKS.id("copper cable"), "three seconds again: it stands");
    assert!(!cable_events(&l[0]).contains(&(cable, true)));
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(cable), AIR, "six without a pause melt it");
}

/// ADR 0440: a machine put down elsewhere builds the networks again while a run is half hot: it keeps its heat and
/// melts on time, in the seventh second as an untouched one does.
#[test]
fn a_rebuild_keeps_a_runs_heat() {
    let (mut s, l) = server_with(1);
    let (wheel, cable, _) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 100);
    wait(&mut s, 4.0);
    let hot = s.elec.heat.clone();
    assert_eq!(hot.len(), 1);
    let far = Block { pos: wheel.pos - glam::IVec3::X * 3, ..wheel };
    s.world.set_block(far, BLOCKS.id("electric lamp"));
    s.note_power(&[(far, BLOCKS.id("electric lamp"))]);
    // the rebuilt networks' first step: the heat went on from where it was
    wait(&mut s, 1.0);
    let (h0, h1) = (hot.values().next().copied().unwrap(), s.elec.heat.values().next().copied().unwrap_or(0.0));
    assert!(s.elec.heat.keys().eq(hot.keys()) && h1 > h0 + 0.1, "built again: {h0} went to {h1}");
    wait(&mut s, 1.0);
    assert_eq!(s.world.block(cable), BLOCKS.id("copper cable"));
    wait(&mut s, 1.0);
    assert_eq!(s.world.block(cable), AIR, "melted on time");
}

/// ADR 0441: a half-hot cable's heat is kept by a save and found again by its load, kept through the load's first step (which
/// only sets the clock) and melts it after as many heated steps as without the save; a heat in a cell that is no cable on
/// loading is dropped; a save without the heat's tail (an older one) loads with every cable cool.
#[test]
fn a_cables_heat_is_saved() {
    let (mut s, l) = server_with(1);
    let (_, cable, _) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 100);
    // (three overloaded steps: about 0.53, three more melt it)
    wait(&mut s, 4.0);
    let hot = s.elec.heat.clone();
    assert_eq!(hot.len(), 1);
    let save = s.snapshot();
    assert_eq!(save.cable_heat, hot.iter().map(|(k, h)| (unkey(*k), *h)).collect::<Vec<_>>());
    let mut back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.elec.heat, hot, "the same heat after a load");
    wait(&mut back, 1.0);
    assert_eq!(back.elec.heat, hot, "kept through the step that sets the clock");
    wait(&mut back, 2.0);
    assert_eq!(back.world.block(cable), BLOCKS.id("copper cable"), "two heated steps: it stands");
    wait(&mut back, 1.0);
    assert_eq!(back.world.block(cable), AIR, "the third melts it, on time");
    // the heat of a cell that is no cable on loading: dropped
    let mut odd = save.clone();
    odd.cable_heat.push((Block { pos: cable.pos + glam::IVec3::Z * 9, ..cable }, 0.5));
    let back = Server::from_save(Save::from_bytes(&odd.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.elec.heat, hot);
    // an older save: no tail, no bit
    let mut old = save;
    old.cable_heat.clear();
    let back = Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1);
    assert!(back.elec.heat.is_empty(), "every cable cool");
    assert_eq!(back.world.block(cable), BLOCKS.id("copper cable"));
}

/// ADR 0440: a cable at 1.05 times its limit (63 lamps) smokes most of a minute, then melts, lighting a log beside it;
/// granite beside it burns nothing. The roll is by seed, tick and cell: ten seconds at this seed.
#[test]
fn a_smoking_cable_sets_a_log_beside_it_alight() {
    for (beside, burns) in [("log", true), ("granite", false)] {
        let (mut s, l) = server_with(1);
        let (_, cable, _) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 63);
        let by = Block { pos: cable.pos + glam::IVec3::Z, ..cable };
        s.world.set_block(by, BLOCKS.id(beside));
        let (mut smoked, mut lit) = (None, None);
        for k in 1..=150 {
            wait(&mut s, 1.0);
            let got = cable_events(&l[0]);
            if smoked.is_none() && got.contains(&(cable, false)) {
                smoked = Some(k);
            }
            if s.burning.get(by).is_some() || s.world.block(by) != BLOCKS.id(beside) {
                lit = Some(k);
                break;
            }
            if got.contains(&(cable, true)) {
                break;
            }
        }
        eprintln!("{beside}: smoked from second {smoked:?}, alight in second {lit:?}");
        let smoked = smoked.expect("it smoked");
        if burns {
            let lit = lit.expect("the log caught");
            assert!(lit > smoked && lit - smoked <= 60, "smoked {smoked}, alight {lit}");
        } else {
            assert_eq!((lit, s.burning.len()), (None, 0), "nothing burns");
            assert_eq!(s.world.block(cable), AIR, "it melted in the end");
        }
    }
}

/// Flywheel (10 kW) with `n` lamps (60 W, rows of ten) and `pumps` vacuum pumps (100 W), beside client `l`.
fn wheel_lamps(s: &mut Server, l: &Link<ToServer, ToClient>, n: usize, pumps: bool) -> (Vec<Block>, Vec<Block>) {
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((0..n as i32).map(|k| (1 + k / 10, k % 10, 0, "electric lamp")));
    if pumps {
        put.extend([(0, 0, 1, "vacuum pump"), (0, 1, 1, "vacuum pump")]);
    }
    let b = machines_at(s, l, &put);
    let pumps = b[1 + n..].to_vec();
    for p in &pumps {
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("open tube").unwrap(), 8));
        s.furnaces.insert(key(*p), f);
    }
    (b[1..1 + n].to_vec(), pumps)
}

/// ADR 0442: short of power, lamps light by the network's share: at 60 % of want (278 lamps on a flywheel's 10 kW) all
/// dim, 0.6 of want booked used; full (160 lamps) all lit; under 20 % (900 lamps) dark.
#[test]
fn lamps_dim_on_short_supply() {
    for (n, block) in [(278, "electric lamp dim"), (160, "electric lamp lit"), (900, "electric lamp")] {
        let (mut s, l) = server_with(1);
        let (lamps, _) = wheel_lamps(&mut s, &l[0], n, false);
        wait(&mut s, 3.0);
        assert!(lamps.iter().all(|b| s.world.block(*b) == BLOCKS.id(block)), "{n} lamps: not all {block}");
        let used0 = s.power_ledger().used;
        wait(&mut s, 1.0);
        let (used, want) = (s.power_ledger().used - used0, n as f64 * 60.0);
        eprintln!("{n} lamps: {used} J used of {want} J wanted in a second");
        assert!((used - want.min(1.0e4)).abs() < 1e-3 * want, "{used} of {want}");
        if n == 278 {
            assert!((used / want - 0.6).abs() < 0.01, "{}", used / want);
        }
    }
}

/// ADR 0442 review: 176 lamps dim at 0.947 on a 10 kW flywheel come full at supply 0.992 (168 lamps), not only at 1.
#[test]
fn dim_lamps_light_again_short_of_a_full_share() {
    let (mut s, l) = server_with(1);
    let (lamps, _) = wheel_lamps(&mut s, &l[0], 176, false);
    wait(&mut s, 3.0);
    assert!(lamps.iter().all(|b| s.world.block(*b) == BLOCKS.id("electric lamp dim")), "176 lamps at 0.947 are dim");
    let edits: Vec<(Block, u16)> = lamps[168..].iter().map(|&b| (b, AIR)).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    wait(&mut s, 2.0);
    assert!(lamps[..168].iter().all(|b| s.world.block(*b) == BLOCKS.id("electric lamp lit")), "168 lamps at 0.992 are lit");
}

/// ADR 0442: a 0.01 wobble near 0.97 (171 lamps at 0.975, 173 at 0.963) changes no lamp; 0.947 (176 lamps) dims all.
#[test]
fn a_share_wobbling_round_a_border_changes_no_lamp() {
    let (mut s, l) = server_with(1);
    let (lamps, _) = wheel_lamps(&mut s, &l[0], 176, false);
    let (base, more) = lamps.split_at(171);
    let set = |s: &mut Server, k: usize| {
        let edits: Vec<(Block, u16)> = more.iter().enumerate().map(|(i, &b)| (b, if i < k { BLOCKS.id("electric lamp") } else { AIR })).collect();
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        s.note_power(&edits);
    };
    set(&mut s, 0);
    wait(&mut s, 3.0);
    let lit = BLOCKS.id("electric lamp lit");
    assert!(base.iter().all(|b| s.world.block(*b) == lit), "171 lamps at 0.975 are lit");
    // each second, how many of the 171 changed their block
    let wobble = |s: &mut Server| {
        let mut edits = 0;
        for k in [2, 0, 2, 0, 2, 0] {
            set(s, k);
            for _ in 0..2 {
                let before: Vec<u16> = base.iter().map(|b| s.world.block(*b)).collect();
                wait(s, 1.0);
                edits += base.iter().zip(&before).filter(|(b, m)| s.world.block(**b) != **m).count();
            }
        }
        edits
    };
    assert_eq!(wobble(&mut s), 0, "lit: no edit");
    set(&mut s, 5);
    wait(&mut s, 2.0);
    let dim = BLOCKS.id("electric lamp dim");
    assert!(base.iter().all(|b| s.world.block(*b) == dim), "176 lamps at 0.947 are dim");
    assert_eq!(wobble(&mut s), 0, "dim: no edit");
    assert!(base.iter().all(|b| s.world.block(*b) == dim));
}

/// ADR 0442: short of power, every machine slows alike: two vacuum pumps and 300 lamps on a 10 kW flywheel (18.2 kW
/// wanted) get one share, 0.55; the lamps dim (the only wired machine with works, so two).
#[test]
fn machines_short_of_power_slow_alike() {
    let (mut s, l) = server_with(1);
    let (lamps, pumps) = wheel_lamps(&mut s, &l[0], 300, true);
    wait(&mut s, 3.0);
    let want = 300.0 * 60.0 + 2.0 * 100.0;
    // (what each draws: a pump works its tubes only once it has pumped down, [draft])
    let (a, b) = (s.cool.drawn[&key(pumps[0])] as f32, s.cool.drawn[&key(pumps[1])] as f32);
    eprintln!("the pumps' shares {a} {b}, want {}", 1.0e4 / want);
    assert!(a == b && (a as f64 - 1.0e4 / want).abs() < 1e-3, "{a} {b}");
    assert!(lamps.iter().all(|b| s.world.block(*b) == BLOCKS.id("electric lamp dim")), "the lamps at the same share");
}

/// The cable readings among what `l` was sent (`ToClient::Cable`, ADR 0443): (at, flow, limit, loss, heat).
fn cables(l: &Link<ToServer, ToClient>) -> Vec<(Block, f32, f32, f32, u8)> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Cable { at, flow, limit, loss, heat, .. } = m { Some((at, flow, limit, loss, heat)) } else { None }).collect()
}

/// Client `l` stands `d` m beside cell `c` (in the air, creative) and looks at `c`; a tick passes.
fn look_at(s: &mut Server, l: &Link<ToServer, ToClient>, c: Block, d: i32) {
    let feet = s.world.block_centre(Block { pos: c.pos - glam::IVec3::Y * d, ..c });
    l.send(ToServer::Move { pos: feet.to_array(), fwd: [0.0, 1.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Look(Some(c)));
    s.tick();
}

/// ADR 0443: a client that looks at a cell of a loaded run is sent its flow, limit and loss as `cable_flow` gives them, at
/// once; nothing more while nothing changes; a new reading when the load changes. A look from out of range reads nothing.
#[test]
fn a_looked_at_cable_is_read_to_that_client() {
    let (mut s, l) = server_with(1);
    let l = &l[0];
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=5).map(|x| (x, 0, 0, "copper cable")));
    put.extend((0..30).map(|k| (6 + k / 10, k % 10, 0, "electric lamp")));
    let b = machines_at(&mut s, l, &put);
    let cell = b[3];
    wait(&mut s, 3.0);
    drain(l);
    look_at(&mut s, l, cell, 2);
    let (flow, limit, loss, heat) = s.cable_flow(cell).expect("a reading");
    assert!((flow - 1800.0).abs() < 1e-6 && heat == 0.0, "{flow} {heat}");
    assert_eq!(cables(l), vec![(cell, flow as f32, limit as f32, loss as f32, 0)], "read at once");
    wait(&mut s, 3.0);
    assert_eq!(cables(l), vec![], "nothing while nothing changes");
    // twenty lamps more: 3 kW
    let more: Vec<(Block, u16)> = (0..20).map(|k| (Block { pos: b[6].pos + glam::IVec3::new(3 + k / 10, k % 10, 0), ..cell }, BLOCKS.id("electric lamp"))).collect();
    for &(c, m) in &more {
        s.world.set_block(c, m);
    }
    s.note_power(&more);
    wait(&mut s, 2.0);
    let got = cables(l);
    assert!(got.last().is_some_and(|r| r.0 == cell && (r.1 - 3000.0).abs() < 1e-3), "{got:?}");
    // looked at from 20 m: out of range, nothing read
    l.send(ToServer::Look(None));
    look_at(&mut s, l, cell, 20);
    s.world.set_block(more[0].0, AIR);
    s.note_power(&[(more[0].0, AIR)]);
    wait(&mut s, 2.0);
    assert_eq!(cables(l), vec![], "out of reach");
}

/// ADR 0443 review: a look reads only within `net::REACH` of the feet, checked each send: from 20 m nothing, within a
/// second of moving up it does; out of range, changes are not sent. Ten same looks read once.
#[test]
fn a_look_is_read_only_within_the_aims_range() {
    let (mut s, l) = server_with(1);
    let l = &l[0];
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=5).map(|x| (x, 0, 0, "copper cable")));
    put.extend((0..30).map(|k| (6 + k / 10, k % 10, 0, "electric lamp")));
    let b = machines_at(&mut s, l, &put);
    let cell = b[3];
    wait(&mut s, 3.0);
    drain(l);
    look_at(&mut s, l, cell, 20);
    wait(&mut s, 1.0);
    assert_eq!(cables(l), vec![], "set from 20 m");
    let near = s.world.block_centre(Block { pos: cell.pos - glam::IVec3::Y * 2, ..cell });
    l.send(ToServer::Move { pos: near.to_array(), fwd: [0.0, 1.0, 0.0], pitch: 0.0 });
    wait(&mut s, 1.0);
    assert_eq!(cables(l).len(), 1, "moved into range");
    for _ in 0..10 {
        l.send(ToServer::Look(Some(cell)));
    }
    wait(&mut s, 1.0);
    assert_eq!(cables(l), vec![], "the same look again reads nothing new");
    let far = s.world.block_centre(Block { pos: cell.pos - glam::IVec3::Y * 20, ..cell });
    l.send(ToServer::Move { pos: far.to_array(), fwd: [0.0, 1.0, 0.0], pitch: 0.0 });
    s.tick();
    s.world.set_block(b[6], AIR);
    s.note_power(&[(b[6], AIR)]);
    wait(&mut s, 2.0);
    assert_eq!(cables(l), vec![], "out of range");
}

/// ADR 0443, the review: a heat over 0 reads at least 1 % (a heat of 0.004 is warm, not cool).
#[test]
fn any_heat_reads_at_least_one_percent() {
    let (mut s, l) = server_with(1);
    let (_, cable, _) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 10);
    wait(&mut s, 3.0);
    s.elec.heat.insert(key(cable), 0.004);
    drain(&l[0]);
    look_at(&mut s, &l[0], cable, 2);
    let got = cables(&l[0]);
    assert!(got.first().is_some_and(|r| r.4 == 1), "{got:?}");
}

/// ADR 0443: a junction reads its worst arm (the feed's 6 kW over a thin cable) and the heat of its weak cell; a dead end
/// beside it carries nothing and reads 0 W at its limit.
#[test]
fn a_junction_reads_its_worst_arm_and_its_heat() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "copper cable"), (1, 0, -1, "copper cable")];
    put.extend((0..80).map(|k| (2 + k / 10, k % 10, 0, "electric lamp")));
    put.extend((1..=20).map(|z| (1, 0, z, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    let (j, end) = (b[1], b[2]);
    wait(&mut s, 4.0);
    let (flow, limit, _, heat) = s.cable_flow(j).expect("a junction reads");
    let h = s.elec.heat.get(&key(j)).copied().unwrap_or(0.0);
    assert!((flow - 6000.0).abs() < 50.0 && limit == 3600.0 && h > 0.4 && heat == h, "{flow} {limit} {heat} {h}");
    let (flow, limit, loss, _) = s.cable_flow(end).expect("a dead end reads");
    assert_eq!((flow, limit, loss), (0.0, 3600.0, 0.0));
    drain(&l[0]);
    look_at(&mut s, &l[0], j, 2);
    let got = cables(&l[0]);
    assert!(got.first().is_some_and(|r| r.0 == j && r.4 == (h * 100.0).ceil() as u8), "{got:?}, heat {h}");
}

/// ADR 0443: a run half hot reads its heat: its one cable cell, 6 kW over its 3.6 kW for three steps.
#[test]
fn a_half_hot_run_reads_its_heat() {
    let (mut s, l) = server_with(1);
    let (_, cable, _) = wheel_cable_lamps(&mut s, &l[0], "copper cable", 100);
    wait(&mut s, 4.0);
    let (flow, _, _, heat) = s.cable_flow(cable).expect("a reading");
    assert!(flow > 5900.0 && (0.5..0.6).contains(&heat), "{flow} {heat}");
    look_at(&mut s, &l[0], cable, 2);
    let got = cables(&l[0]);
    assert!(got.first().is_some_and(|r| r.4 == (heat * 100.0).ceil() as u8 && r.4 >= 50), "{got:?}");
}

/// [draft] Electric furnace on a charged flywheel smelts bog iron, no fuel; off network, air heat.
#[test]
fn an_electric_furnace_on_a_network_melts_and_one_off_it_stays_cold() {
    use engine::furnace::{Furnace, AIR_C, IN, OUT};
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace"), (6, 0, 0, "electric furnace")]);
    let (on, off) = (b[1], b[2]);
    for at in [on, off] {
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 1));
        s.furnaces.insert(key(at), f);
    }
    let drawn = s.power_ledger().used;
    wait(&mut s, 60.0);
    let (f, g) = (s.furnaces.get(&key(on)).cloned().unwrap_or_default(), s.furnaces[&key(off)].clone());
    assert_eq!(f.slots[OUT], Some(Stack::new(ITEMS.named("iron ingot").unwrap(), 1)), "{f:?}");
    assert!(s.power_ledger().used - drawn > 0.0, "it drew power");
    assert!(g.heat == AIR_C && g.slots[IN].is_some() && g.slots[OUT].is_none(), "off the network: {g:?}");
}

/// Electric motor (ADR 0484) on a charged flywheel: idle, draws nothing; with rubble it crushes at full rate.
#[test]
fn an_electric_motor_turns_a_crusher_by_wire() {
    // (Along i; turned along j as the portable boiler's; stood up under a shaft, gearbox atop: ADR 0488)
    for way in 0..3 {
        motor_turns_a_crusher(way);
    }
}

fn motor_turns_a_crusher(way: u8) {
    use engine::furnace::{Furnace, IN, OUT};
    let (mut s, l) = server_with(1);
    let put = match way {
        0 => vec![(0, 1, 0, "electric flywheel"), (0, 0, 0, "electric motor"), (1, 0, 0, "wooden shaft"), (2, 0, 0, "crusher")],
        1 => vec![(1, 0, 0, "electric flywheel"), (0, 0, 0, "electric motor 1"), (0, 1, 0, "wooden shaft 1"), (0, 2, 0, "crusher")],
        _ => vec![(0, 1, 0, "electric flywheel"), (0, 0, 0, "electric motor upright"), (0, 0, 1, "upright shaft"), (0, 0, 2, "gearbox"), (1, 0, 2, "crusher")],
    };
    let b = machines_at(&mut s, &l[0], &put);
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_shafts(&edits);
    let crusher = *b.last().unwrap();
    // (the review: with no work on its line it draws nothing and stands)
    let used = s.power_ledger().used;
    wait(&mut s, 5.0);
    assert!(s.power_ledger().used == used && !s.world.turning.contains_key(&b[1]), "idle: {} J drawn", s.power_ledger().used - used);
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("chalcopyrite rubble").unwrap(), 3));
    s.furnaces.insert(key(crusher), f);
    wait(&mut s, 3.0);
    assert!(s.shaft_speed(b[1]) > 0.5, "the motor turns: {}", s.shaft_speed(b[1]));
    wait(&mut s, 27.0);
    let f = s.furnaces.get(&key(crusher)).cloned().unwrap_or_default();
    assert_eq!(f.slots[OUT], Some(Stack::new(ITEMS.named("crushed chalcopyrite").unwrap(), 4)), "{f:?}");
    s.world.set_block(b[0], AIR);
    s.note_power(&[(b[0], AIR)]);
    wait(&mut s, 60.0);
    assert_eq!(s.shaft_speed(b[1]), 0.0, "no power, the line stands");
}

/// ADR 0484 review: a crusher turning on a wheel's shaft draws no cable power; shaft gone, it runs by wire.
#[test]
fn a_shaft_machine_at_full_rate_draws_no_power_by_wire() {
    use engine::furnace::{Furnace, IN};
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "crusher"), (2, 0, 0, "wooden shaft"), (3, 0, 0, "water wheel")]);
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("chalcopyrite rubble").unwrap(), 64));
    s.furnaces.insert(key(b[1]), f);
    wait(&mut s, 10.0);
    let used = s.power_ledger().used;
    wait(&mut s, 5.0);
    assert!(s.shafts.drive(key(b[1])) == 1.0, "the wheel turns it at its full rate: {}", s.shafts.drive(key(b[1])));
    assert_eq!(s.power_ledger().used, used, "nothing drawn by wire");
    s.world.set_block(b[3], AIR);
    s.note_shafts(&[(b[3], AIR)]);
    wait(&mut s, 30.0);
    let used = s.power_ledger().used;
    wait(&mut s, 5.0);
    assert!(s.power_ledger().used > used, "by wire once the wheel is gone");
}

/// [draft] Mining drill on a charged flywheel, headed -i: digs the three stones ahead into the chest behind (as a
/// pick's dig gives rubble), stopping at a chest in its line; unpowered, or before grade 4 rock, digs nothing.
#[test]
fn a_mining_drill_digs_the_stone_ahead_into_the_chest_behind() {
    let (stone, rubble) = (BLOCKS.id("stone"), BLOCKS.get(BLOCKS.id("stone")).unwrap().rubble.unwrap());
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 1, 0, "electric flywheel"), (0, 0, 0, "mining drill 2"), (1, 0, 0, "chest"), (-4, 0, 0, "chest")];
    put.extend([-1, -2, -3, -5].map(|x| (x, 0, 0, "stone")));
    // (no power: a drill alone, stone ahead; and one on the wheel before rock past its grade)
    put.extend([(0, 6, 0, "mining drill 2"), (-1, 6, 0, "stone"), (0, 2, 0, "mining drill 2"), (-1, 2, 0, "bridgmanite")]);
    let b = machines_at(&mut s, &l[0], &put);
    let cell = |x: i32, y: i32| b[put.iter().position(|p| p.0 == x && p.1 == y).unwrap()];
    wait(&mut s, 30.0);
    for x in [-1, -2, -3] {
        assert_eq!(s.world.block(cell(x, 0)), AIR, "dug {x}");
    }
    assert_eq!(s.world.block(cell(-4, 0)), BLOCKS.id("chest"), "a chest in its line stops it");
    assert_eq!(s.world.block(cell(-5, 0)), stone, "past it");
    assert_eq!(s.chests.get(&key(cell(1, 0))).map(|c| c.iter().flatten().filter(|t| t.item == rubble).map(|t| t.n).sum::<u16>()), Some(3), "into the chest behind");
    assert_eq!(s.world.block(cell(-1, 6)), stone, "no power, no dig");
    assert_eq!(s.world.block(cell(-1, 2)), BLOCKS.id("bridgmanite"), "past its grade");
}

/// The developer, 2026-12-23: a mining drill cuts a tunnel three by three, round what is built beside its line, and stops at the end of its reach.
#[test]
fn a_mining_drill_cuts_a_tunnel_three_wide() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 1, 0, "electric flywheel"), (0, 0, 0, "mining drill 2"), (1, 0, 0, "chest"), (-2, 1, 0, "chest"), (-1, 1, 0, "solar panel"), (-1, -1, 0, "bus casing"), (0, 2, 0, "electric flywheel"), (1, 1, 0, "electric flywheel")];
    for x in [-1, -2] {
        put.extend((-1..=1).flat_map(|y| (0..=1).map(move |z| (x, y, z, "stone"))).filter(|c| ![(-2, 1, 0), (-1, 1, 0), (-1, -1, 0)].contains(&(c.0, c.1, c.2))));
    }
    let b = machines_at(&mut s, &l[0], &put);
    wait(&mut s, 60.0);
    for (p, b) in put.iter().zip(&b).filter(|(p, _)| p.0 < 0) {
        assert_eq!(s.world.block(*b), if p.3 == "stone" { AIR } else { BLOCKS.id(p.3) }, "{p:?}");
    }
}

/// Drill review: seconds on one cell don't carry to another block; at a face's edge it digs into its own cell.
#[test]
fn a_mining_drill_starts_a_changed_cell_again_and_keeps_its_output_on_the_face() {
    let (mut s, l) = server_with(1);
    let put = [(0, 1, 0, "electric flywheel"), (0, 0, 0, "mining drill 2"), (-1, 0, 0, "stone")];
    let b = machines_at(&mut s, &l[0], &put);
    // (2 of the stone's 2.5 s, then granite's 3 s: carried, a second more would dig it)
    for _ in 0..100 {
        if s.mining.get(&key(b[1])).is_some_and(|m| m.2 >= 2.0) {
            break;
        }
        wait(&mut s, 0.1);
    }
    assert_eq!(s.world.block(b[2]), BLOCKS.id("stone"), "not dug yet");
    s.world.set_block(b[2], BLOCKS.id("granite"));
    wait(&mut s, 1.1);
    assert_eq!(s.world.block(b[2]), BLOCKS.id("granite"), "its own 3 s, not the stone's seconds and one more");
    let n = s.world.bodies[b[1].body as usize].n;
    let edge = Block { pos: glam::IVec3::new(n - 1, b[1].pos.y, b[1].pos.z), ..b[1] };
    s.world.set_block(edge, BLOCKS.id("mining drill 2"));
    assert_eq!(s.mine_out(edge), edge, "its back off the face: its own cell");
    assert_eq!(s.mine_out(b[1]), Block { pos: b[1].pos + glam::IVec3::X, ..b[1] }, "else the cell behind it");
}

/// Mining drill, the developer's call (ADR 0488): with the chest behind it full it digs nothing and draws nothing; given room it goes on.
#[test]
fn a_mining_drill_with_its_chest_full_stops_and_draws_nothing() {
    let dirt = BLOCKS.id("dirt");
    let (mut s, l) = server_with(1);
    let put = [(0, 1, 0, "electric flywheel"), (0, 0, 0, "mining drill 2"), (1, 0, 0, "chest"), (-1, 0, 0, "stone")];
    let b = machines_at(&mut s, &l[0], &put);
    s.chests.insert(key(b[2]), vec![Some(Stack::new(dirt, ITEMS.stack(dirt))); engine::items::CHEST_SLOTS]);
    wait(&mut s, 1.0);
    let used = s.power_ledger().used;
    wait(&mut s, 10.0);
    assert_eq!(s.world.block(b[3]), BLOCKS.id("stone"), "full: no dig");
    assert_eq!(s.power_ledger().used, used, "full: no power");
    s.chests.get_mut(&key(b[2])).unwrap()[5] = None;
    wait(&mut s, 10.0);
    assert_eq!(s.world.block(b[3]), AIR, "room again: dug");
}

/// [draft] Switch: closed, a cable; opened (`switch off`), the lamps past it go dark.
#[test]
fn a_switch_parts_the_network_when_open() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "switch")];
    put.extend((0..10).map(|k| (2, k, 0, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    let (sw, lamps) = (b[1], b[2..].to_vec());
    let lit = |s: &Server| lamps.iter().all(|x| s.world.block(*x) == BLOCKS.id("electric lamp lit"));
    wait(&mut s, 3.0);
    assert!(lit(&s), "closed: lit");
    let flip = |s: &mut Server| {
        let to = BLOCKS.get(s.world.block(sw)).unwrap().opens.expect("a switch is used to flip it");
        s.world.set_block(sw, to);
        s.note_power(&[(sw, to)]);
    };
    flip(&mut s);
    assert_eq!(s.world.block(sw), BLOCKS.id("switch off"));
    wait(&mut s, 3.0);
    assert!(lamps.iter().all(|x| s.world.block(*x) == BLOCKS.id("electric lamp")), "open: dark");
    flip(&mut s);
    wait(&mut s, 3.0);
    assert!(lit(&s), "closed again: lit");
}

/// [draft] Breaker: 30 kW through 400 lamps (24 kW) trips it (`circuit breaker tripped`); 100 lamps (6 kW) do not.
#[test]
fn a_breaker_trips_past_its_rating_and_parts_the_network() {
    for (n, trips) in [(400, true), (100, false)] {
        let (mut s, l) = server_with(1);
        let mut put = vec![(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric flywheel"), (0, 2, 0, "electric flywheel"), (1, 0, 0, "circuit breaker"), (2, 0, 0, "bus bar")];
        put.extend((0..n).map(|k| (3 + k / 20, k % 20, 0, "electric lamp")));
        let b = machines_at(&mut s, &l[0], &put);
        let brk = b[3];
        wait(&mut s, 5.0);
        let now = s.world.block(brk);
        if trips {
            assert_eq!(now, BLOCKS.id("circuit breaker tripped"), "{n} lamps: tripped");
            wait(&mut s, 2.0);
            assert!(b[5..].iter().all(|x| s.world.block(*x) == BLOCKS.id("electric lamp")), "the lamps past it dark");
            let to = BLOCKS.get(now).unwrap().opens.expect("reset by a use");
            assert_eq!(to, BLOCKS.id("circuit breaker"));
        } else {
            assert_eq!(now, BLOCKS.id("circuit breaker"), "{n} lamps: holds");
        }
    }
}

/// [draft] A breaker turned to face its wall trips into the tripped breaker turned the same way, and resets into its own turn.
#[test]
fn a_turned_breaker_trips_and_resets_facing_its_wall() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric flywheel"), (0, 2, 0, "electric flywheel"), (1, 0, 0, "circuit breaker 2"), (2, 0, 0, "bus bar")];
    put.extend((0..400).map(|k| (3 + k / 20, k % 20, 0, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    wait(&mut s, 5.0);
    let now = s.world.block(b[3]);
    assert_eq!(now, BLOCKS.id("circuit breaker tripped 2"), "tripped, still facing its wall: {}", BLOCKS.get(now).unwrap().name);
    assert_eq!(BLOCKS.get(now).unwrap().opens, Some(BLOCKS.id("circuit breaker 2")), "reset by a use, the same way");
    // Review: a tripped breaker conducts nothing, even when its cell is noted as a load again.
    s.note_power(&[(b[3], now)]);
    let drawn = s.power_ledger().drawn;
    wait(&mut s, 3.0);
    assert!(b[5..].iter().all(|x| s.world.block(*x) == BLOCKS.id("electric lamp")), "the lamps past it dark");
    assert!(s.power_ledger().drawn - drawn < 1.0, "parted: {} J drawn past a tripped breaker", s.power_ledger().drawn - drawn);
}

/// [draft] A switch turned to its wall and open parts the circuit like the open switch: its lamps stay dark and draw nothing.
#[test]
fn a_turned_open_switch_parts_the_circuit() {
    for (sw, lit) in [("switch off 1", false), ("switch 1", true)] {
        let (mut s, l) = server_with(1);
        let put = [(0, 0, 0, "electric flywheel"), (1, 0, 0, sw), (2, 0, 0, "electric lamp")];
        let b = machines_at(&mut s, &l[0], &put);
        wait(&mut s, 3.0);
        let on = s.world.block(b[2]) != BLOCKS.id("electric lamp");
        assert_eq!((on, s.power_ledger().drawn > 1.0), (lit, lit), "{sw}");
    }
}

/// [draft] Electric heater: on a flywheel draws 2 kW, warms the air beside, is told working; unpowered, nothing.
#[test]
fn an_electric_heater_warms_the_air_beside_it_on_a_network() {
    for powered in [true, false] {
        let (mut s, l) = server_with(1);
        let put: Vec<(i32, i32, i32, &str)> = if powered { vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric heater")] } else { vec![(1, 0, 0, "electric heater")] };
        let b = machines_at(&mut s, &l[0], &put);
        let heater = *b.last().unwrap();
        let used0 = s.power_ledger().used;
        wait(&mut s, 10.0);
        let warm = s.gas.warm(1.0).len();
        if powered {
            assert!(s.power_ledger().used - used0 > 2000.0 * 7.0, "it draws its 2 kW");
            assert!(warm > 0, "the air beside it warmed");
            assert!(s.elec.share(key(heater)) > 0.0, "told working");
        } else {
            assert_eq!((warm, s.elec.share(key(heater))), (0, 0.0), "no power: no heat");
        }
    }
}

/// [draft] Electric vent fan: pushes smoke out its front while powered; unpowered it lingers.
#[test]
fn a_vent_fan_by_wire_pushes_the_smoke_behind_it_out() {
    let mut left = Vec::new();
    for powered in [true, false] {
        let (mut s, l) = server_with(1);
        let put: Vec<(i32, i32, i32, &str)> = if powered { vec![(0, 1, 0, "electric flywheel"), (0, 0, 0, "vent fan")] } else { vec![(0, 0, 0, "vent fan")] };
        let b = machines_at(&mut s, &l[0], &put);
        let fan = *b.last().unwrap();
        let back = engine::edit::TURNS[BLOCKS.get(s.world.block(fan)).unwrap().turn as usize];
        let behind = Block { pos: fan.pos - glam::IVec3::new(back[0], back[1], 0), ..fan };
        let g = s.world.ground();
        assert!(s.gas.release(&g, World::col(behind), behind.pos.z, engine::gas::SMOKE, 0.05, 293.0), "smoke let in behind it");
        wait(&mut s, 3.0);
        let smoke = s.gas.breath_at(World::col(behind), behind.pos.z).map_or(0.0, |b| b.2);
        left.push(smoke);
    }
    eprintln!("smoke left behind the fan: powered {}, not {}", left[0], left[1]);
    assert!(left[0] < 0.5 * left[1], "powered {} against {}", left[0], left[1]);
}

/// [draft] A junction breaker counts all flow into it: two 12 kW feeds into two 12 kW loads are 24 kW, past its 20 kW.
#[test]
fn a_breaker_at_a_junction_trips_on_what_passes_through_it() {
    for (n, trips) in [(200, true), (130, false)] {
        let (mut s, l) = server_with(1);
        let mut put = vec![(5, 5, 0, "circuit breaker"), (4, 5, 0, "bus bar"), (3, 5, 0, "electric flywheel"), (2, 5, 0, "electric flywheel"), (5, 4, 0, "bus bar"), (5, 3, 0, "electric flywheel"), (5, 2, 0, "electric flywheel"), (6, 5, 0, "bus bar"), (5, 6, 0, "bus bar")];
        put.extend((0..n).map(|k| (7 + k / 20, 5 - k % 20, 0, "electric lamp")));
        put.extend((0..n).map(|k| (5 - k / 20, 7 + k % 20, 0, "electric lamp")));
        let b = machines_at(&mut s, &l[0], &put);
        wait(&mut s, 5.0);
        let want = if trips { "circuit breaker tripped" } else { "circuit breaker" };
        assert_eq!(s.world.block(b[0]), BLOCKS.id(want), "{n} lamps a side");
    }
}

/// [draft] Screen on a tracker: reads what the network made (its one source) and drew (heater 2 kW, lamp 60 W, screen
/// 50 W, box 30 W, biggest first), the flywheel's charge falling by the difference; history every 5 s. No Compute Box:
/// says so; unpowered: dark.
#[test]
fn a_screen_on_a_compute_box_reads_its_network() {
    let (mut s, _l) = server_with(1);
    let (panel, wheel, lamp, _) = panel_wheel_lamp(&mut s);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let (cbox, screen, heater) = (down(lamp, 1), down(lamp, 2), down(lamp, 3));
    let edits = [(cbox, BLOCKS.id("compute box")), (screen, BLOCKS.id("screen")), (heater, BLOCKS.id("electric heater"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.restore_charges(&[(wheel, 9.0e6)]);
    wait(&mut s, 11.0);
    assert_eq!(s.world.block(screen), BLOCKS.id("screen lit"));
    let r = s.screen_reading(screen).expect("a reading");
    let names: Vec<(&str, u16, f32)> = r.users.iter().map(|(n, k, w)| (n.as_str(), *k, *w)).collect();
    assert_eq!(names, [("electric heater", 1, 2000.0), ("electric lamp", 1, 60.0), ("screen", 1, 50.0), ("compute box", 1, 30.0)]);
    assert!((r.drawn - 2140.0).abs() < 1.0, "drawn {}", r.drawn);
    assert_eq!(r.sources.len(), 1, "{:?}", r.sources);
    assert_eq!(r.sources[0].0, "solar tracker");
    assert!(r.made > 50.0 && (r.made - r.sources[0].2).abs() < 1.0, "made {} by {:?}", r.made, r.sources);
    assert!((r.charging - (r.made - r.drawn)).abs() < 1.0, "the flywheel gives the rest: {} against {}", r.charging, r.made - r.drawn);
    assert!(r.stored > 8.9e6 && r.stored < 9.0e6 && r.capacity == 9.0e6, "{} of {}", r.stored, r.capacity);
    assert!((2..=3).contains(&r.history.len()) && r.history.iter().all(|h| (h.1 - 2140.0).abs() < 1.0), "{:?}", r.history);
    let _ = panel;
    // the Compute Box taken: the screen says so
    s.world.set_block(cbox, BLOCKS.id("copper cable"));
    s.note_power(&[(cbox, BLOCKS.id("copper cable"))]);
    wait(&mut s, 2.0);
    assert!(s.screen_reading(screen).unwrap_err().contains("Compute Box"));
    // the network cut under the lamp: the screen goes dark
    s.world.set_block(cbox, 0);
    s.note_power(&[(cbox, 0)]);
    s.world.set_block(screen, BLOCKS.id("screen lit"));
    wait(&mut s, 3.0);
    assert!(s.screen_reading(screen).unwrap_err().contains("dark"), "{:?}", s.screen_reading(screen));
}

/// [draft] A heater past the near gas's reach draws 2 kW and is told working; it makes no gas cells.
#[test]
fn a_far_heater_draws_and_works_but_makes_no_far_air() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric heater")]);
    let heater = b[1];
    let up = phys::up(&s.world, s.world.block_centre(heater));
    let east = up.cross(glam::DVec3::Z).try_normalize().unwrap_or(glam::DVec3::X);
    let far = s.world.block_centre(heater) + east * 200.0 + up * 50.0;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (far, far.to_array());
    let used0 = s.power_ledger().used;
    wait(&mut s, 5.0);
    assert!(s.power_ledger().used - used0 > 2000.0 * 3.0, "it draws its 2 kW far off");
    assert!(s.elec.share(key(heater)) > 0.0, "told working");
    let near = |p: (engine::liquid::Col, i32)| (p.0.i() - World::col(heater).i()).abs() <= 2 && (p.0.j() - World::col(heater).j()).abs() <= 2;
    assert!(!s.gas.cells().any(|(p, _)| near(p)), "no far gas cells by it");
}

/// [draft] A screen placed turned (its twins, `turns`): a turned `screen lit` twin is the screen's own 50 W row, and a turned screen
/// touching a Compute Box lights as the same turn of `screen lit`, reads its network, and goes dark still turned.
#[test]
fn a_turned_screen_keeps_its_turn_lit_and_reads_its_network() {
    let screen_row = engine::power::MACHINES.of(BLOCKS.id("screen")).expect("the screen's row");
    for k in 1..=3 {
        let row = engine::power::MACHINES.of(BLOCKS.id(&format!("screen lit {k}"))).expect("a turned lit screen is a machine");
        assert_eq!((row.block, row.kind), (screen_row.block, screen_row.kind), "screen lit {k}");
    }
    let (mut s, _l) = server_with(1);
    let (_, wheel, lamp, _) = panel_wheel_lamp(&mut s);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let (cbox, screen) = (down(lamp, 1), down(lamp, 2));
    let edits = [(cbox, BLOCKS.id("compute box")), (screen, BLOCKS.id("screen 2"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.restore_charges(&[(wheel, 9.0e6)]);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(screen), BLOCKS.id("screen lit 2"), "lit, still turned");
    let r = s.screen_reading(screen).expect("a reading");
    assert!(r.users.iter().any(|u| u.0 == "screen" && u.2 == 50.0), "{:?}", r.users);
    // the network cut over it: dark, still turned
    s.world.set_block(cbox, 0);
    s.note_power(&[(cbox, 0)]);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(screen), BLOCKS.id("screen 2"), "dark, still turned");
}

/// [draft] Review: a Compute Box on a network the screen is not on is no box for it; the screen says so.
#[test]
fn a_screen_reads_only_with_a_compute_box_on_its_network() {
    let (mut s, _l) = server_with(1);
    let (_, wheel, lamp, _) = panel_wheel_lamp(&mut s);
    let down = |b: Block, k: i32| Block { pos: b.pos - glam::IVec3::Z * k, ..b };
    let screen = down(lamp, 1);
    s.world.set_block(screen, BLOCKS.id("screen"));
    s.note_power(&[(screen, BLOCKS.id("screen"))]);
    s.restore_charges(&[(wheel, 9.0e6)]);
    wait(&mut s, 3.0);
    // (set, never noted: in no network)
    s.world.set_block(down(lamp, 2), BLOCKS.id("compute box"));
    assert_eq!(s.world.block(screen), BLOCKS.id("screen lit"));
    let r = s.screen_reading(screen);
    assert!(r.as_ref().is_err_and(|e| e.contains("no Compute Box on this network")), "{r:?}");
}

/// [draft] ADR 0506: the aluminium smelter, a multiblock, draws its 100 kW through any of its walls: with 16 charged flywheels (160 kW) on
/// its sides it splits alumina on coke into aluminium; with two (20 kW) it stands warm and makes nothing. The arc furnace, built the same
/// way, makes silicon from quartz on coke with three (30 kW of its 20).
#[test]
fn a_great_current_multiblock_works_by_its_walls_only_with_enough_power() {
    use engine::furnace::{Furnace, INS, OUT};
    let run = |name: &str, wall: &str, wheels: usize, ins: &[(&str, u16)], secs: f32| {
        let (mut s, l) = server_with(1);
        let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
        // (the pattern at turn 0 from (2, 2, 0), so flywheels fit along both its sides at j 0 and 4)
        let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, if d == glam::IVec3::ZERO { name } else { wall })).collect();
        let deep = p.cells(0).map(|c| c.0.x).max().unwrap() + 1;
        put.extend((0..wheels as i32).map(|k| (k % deep, if k / deep % 2 == 0 { 0 } else { 4 }, k / (2 * deep), "electric flywheel")));
        let b = machines_at(&mut s, &l[0], &put);
        let mut f = Furnace::default();
        for (&k, &(item, n)) in INS.iter().zip(ins) {
            f.slots[k] = Some(Stack::new(ITEMS.named(item).unwrap(), n));
        }
        s.furnaces.insert(key(b[0]), f);
        wait(&mut s, secs);
        s.furnaces.get(&key(b[0])).cloned().unwrap_or_default()
    };
    // (ADR 0521: a batch is 8 alumina and 8 coke in a bath of cryolite)
    let al = |wheels| run("aluminium smelter", "smelter wall", wheels, &[("alumina", 8), ("coke", 8), ("cryolite", 1)], 400.0);
    let (on, off) = (al(16), al(2));
    assert!(on.slots[OUT].is_some_and(|o| o.item == ITEMS.named("aluminium ingot").unwrap()), "{on:?}");
    assert!(off.slots[OUT].is_none() && off.heat < 960.0, "short of power: {off:?}");
    let si = run("arc furnace", "arc furnace wall", 3, &[("quartz", 25), ("coke", 16)], 120.0);
    assert_eq!(si.slots[OUT], Some(Stack::new(ITEMS.named("silicon").unwrap(), 1)), "{si:?}");
}

/// ADR 0506 review: smelter draws when formed, parts when a wall is dug (`boilers`, `note_power`).
#[test]
fn forming_and_parting_a_smelter_rebuilds_its_power() {
    use engine::furnace::{Furnace, IN, IN2, IN3};
    let (mut s, l) = server_with(1);
    let p = engine::multiblocks::MULTIBLOCKS.named("aluminium smelter").unwrap();
    let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, if d == glam::IVec3::ZERO { "aluminium smelter interface" } else { "bus casing" })).collect();
    put.extend((0..16).map(|k| (k % 4, if k / 4 % 2 == 0 { 0 } else { 4 }, k / 8, "electric flywheel")));
    let b = machines_at(&mut s, &l[0], &put);
    let settle = |s: &mut Server, edits: Vec<(Block, u16)>| {
        let mut changed = edits;
        for &(c, m) in &changed {
            s.world.set_block(c, m);
        }
        s.boilers(&mut changed);
        s.note_power(&changed);
    };
    let work = |s: &mut Server| {
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack::new(ITEMS.named("alumina").unwrap(), 64));
        f.slots[IN2] = Some(Stack::new(ITEMS.named("coke").unwrap(), 64));
        f.slots[IN3] = Some(Stack::new(ITEMS.named("cryolite").unwrap(), 8));
        s.furnaces.insert(key(b[0]), f);
    };
    let used = |s: &mut Server| {
        let was = s.power_ledger().used;
        wait(s, 5.0);
        s.power_ledger().used - was
    };
    let wall = b[1];
    settle(&mut s, vec![(b[0], BLOCKS.id("aluminium smelter interface"))]);
    assert_eq!(s.world.block(b[0]), BLOCKS.id("aluminium smelter"), "formed");
    work(&mut s);
    assert!(used(&mut s) > 100_000.0, "formed, it draws by its walls");
    settle(&mut s, vec![(wall, AIR)]);
    assert_eq!(s.world.block(b[0]), BLOCKS.id("aluminium smelter interface"), "parted");
    wait(&mut s, 2.0);
    assert_eq!(used(&mut s), 0.0, "parted, it draws nothing");
    settle(&mut s, vec![(wall, BLOCKS.id("bus casing"))]);
    assert_eq!(s.world.block(b[0]), BLOCKS.id("aluminium smelter"), "formed again");
    work(&mut s);
    assert!(used(&mut s) > 100_000.0, "formed again, it draws again");
}

/// ADR 0506, the review: the old formed arc furnace (block 843) put down alone, with no walls, is its interface again and draws nothing.
#[test]
fn a_lone_formed_heart_is_its_interface() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "arc furnace"), (1, 0, 0, "electric flywheel")]);
    let mut changed = vec![(b[0], BLOCKS.id("arc furnace"))];
    s.boilers(&mut changed);
    s.note_power(&changed);
    assert_eq!(s.world.block(b[0]), BLOCKS.id("arc furnace interface"));
}

/// Water trough one cell under the cells `cs` (a row along x), walled in stone: touches each one's bottom face.
fn water_under(s: &mut Server, cs: &[Block]) {
    let pools: Vec<Block> = cs.iter().map(|c| Block { pos: c.pos - glam::IVec3::Z, ..*c }).collect();
    for p in &pools {
        for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z] {
            let w = Block { pos: p.pos + d, ..*p };
            if !pools.contains(&w) {
                s.world.set_block(w, BLOCKS.id("stone"));
            }
        }
    }
    let World { bodies, edits, water, time, .. } = &mut s.world;
    let g = engine::world::Solid::at(bodies, edits, *time);
    for p in &pools {
        assert!(water.pour_kind(&g, World::col(*p), p.pos.z, engine::liquid::U, engine::fluids::WATER));
    }
}

/// Electric step 2 ([draft]): a bare wire touching water shorts to ground through it, about 960 W a cell, drawn from its network as a
/// loss and read on the cell (`leak_at`); it fizzes (a cable event a second). The same run in coated copper cable leaks nothing.
#[test]
fn a_bare_wire_touching_water_shorts() {
    for (wire, leaks) in [("bare wire", true), ("copper cable", false)] {
        let (mut s, l) = server_with(1);
        let mut put = vec![(0, 0, 0, "electric flywheel")];
        put.extend((1..=5).map(|x| (x, 0, 0, wire)));
        put.push((6, 0, 0, "electric lamp"));
        let b = machines_at(&mut s, &l[0], &put);
        water_under(&mut s, &[b[3]]);
        wait(&mut s, 4.0);
        let leak = s.leak_at(b[3]);
        let lost0 = s.power_ledger().lost;
        wait(&mut s, 2.0);
        let lost = (s.power_ledger().lost - lost0) / 2.0;
        eprintln!("{wire}: {leak} W at the wet cell, {lost} W lost on the network");
        assert_eq!(s.world.block(b[6]), BLOCKS.id("electric lamp lit"), "{wire}: the flywheel's 10 kW still lights the lamp");
        if leaks {
            assert_eq!(leak, engine::power::SHORT_W);
            assert!(lost >= engine::power::SHORT_W, "{lost}");
            assert!(cable_events(&l[0]).contains(&(b[3], false)), "it fizzes");
            assert_eq!(s.leak_at(b[1]), 0.0, "a dry cell leaks nothing");
        } else {
            assert!(leak == 0.0 && lost < 1.0, "{leak} {lost}");
        }
    }
}

/// Electric step 2 ([draft]): six metres of bare wire in water short more than it carries: the metre from the flywheel
/// carries every leak beyond it, over its limit, and heats.
#[test]
fn bare_wire_lying_in_water_overloads_and_heats() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=7).map(|x| (x, 0, 0, "bare wire")));
    let b = machines_at(&mut s, &l[0], &put);
    water_under(&mut s, &b[2..=7]);
    wait(&mut s, 5.0);
    let (flow, carries, ..) = s.cable_flow(b[1]).expect("a reading");
    eprintln!("the first metre: {flow} W of {carries} W");
    assert!(flow > carries && (flow - 6.0 * engine::power::SHORT_W).abs() < 0.05 * flow, "{flow} {carries}");
    assert!(s.elec.heat.values().any(|h| *h > 0.0), "it heats");
}

/// Step 2 [draft]: in rain, bare wire open to sky leaks about 58 W a metre; under a roof, or coated, none.
#[test]
fn a_bare_wire_leaks_in_rain_open_to_the_sky_and_not_under_a_roof() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=4).map(|x| (x, 0, 0, "bare wire")));
    put.push((5, 0, 0, "copper cable"));
    put.push((6, 0, 0, "electric lamp"));
    let b = machines_at(&mut s, &l[0], &put);
    s.world.set_block(Block { pos: b[4].pos + glam::IVec3::Z * 2, ..b[4] }, BLOCKS.id("stone"));
    wait(&mut s, 2.0);
    assert_eq!(s.leak_at(b[2]), 0.0, "no rain, no leak");
    s.force = Some(engine::weather::Force { cover: 1.0, rain: 5.0, wind: 0.0, temp: None, snow: None, fog: 0.0 });
    wait(&mut s, 3.0);
    let got: Vec<f64> = b[1..=5].iter().map(|c| s.leak_at(*c)).collect();
    eprintln!("in rain: {got:?} W");
    assert_eq!(got, vec![engine::power::LEAK_W, engine::power::LEAK_W, engine::power::LEAK_W, 0.0, 0.0], "the roofed cell and the coated cable keep dry");
}

/// Electric step 2 ([draft]): the meter's reading of a machine looked at: what it draws or gives now against its rating, sent as a
/// cable's reading is (`ToClient::Cable`, its flow the machine's watts now, its limit its rating); a wet bare cell's reading carries its leak.
#[test]
fn a_looked_at_machine_reads_its_watts_and_a_wet_cell_its_leak() {
    let (mut s, l) = server_with(1);
    let l = &l[0];
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=3).map(|x| (x, 0, 0, "bare wire")));
    put.extend((0..5).map(|k| (4, k, 0, "electric lamp")));
    let b = machines_at(&mut s, l, &put);
    water_under(&mut s, &[b[2]]);
    wait(&mut s, 4.0);
    drain(l);
    look_at(&mut s, l, b[4], 2);
    let got = cables(l);
    assert!(got.len() == 1 && got[0].0 == b[4] && (got[0].1 - 60.0).abs() < 1e-3 && got[0].2 == 60.0, "a lamp: {got:?}");
    look_at(&mut s, l, b[0], 2);
    let got = cables(l);
    let want = 5.0 * 60.0 + engine::power::SHORT_W;
    assert!(got.len() == 1 && (got[0].1 as f64 - want).abs() < 0.05 * want && got[0].2 == 10000.0, "the flywheel gives the lamps and the short: {got:?}");
    look_at(&mut s, l, b[2], 2);
    let leak = drain(l).into_iter().find_map(|m| if let ToClient::Cable { leak, .. } = m { Some(leak) } else { None });
    assert_eq!(leak, Some(engine::power::SHORT_W as f32));
}

/// [draft] Review: a bare cell turning wet is drawn from at the step that finds it, its graph made again once; later
/// rain builds no graph (the cell stays node `DRY_S`); leak flows only while raining.
#[test]
fn wetness_coming_and_going_builds_the_graph_once() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((1..=6).map(|x| (x, 0, 0, "bare wire")));
    put.push((7, 0, 0, "electric lamp"));
    let b = machines_at(&mut s, &l[0], &put);
    wait(&mut s, 2.0);
    let rain = Some(engine::weather::Force { cover: 1.0, rain: 5.0, wind: 0.0, temp: None, snow: None, fog: 0.0 });
    let built = s.elec.builds;
    s.force = rain;
    wait(&mut s, 1.0);
    assert_eq!(s.leak_at(b[3]), engine::power::LEAK_W, "drawn at the step that found it");
    assert_eq!(s.elec.builds, built + 1, "its graph made again once");
    for k in 0..6 {
        s.force = if k % 2 == 0 { None } else { rain };
        wait(&mut s, 1.0);
        assert_eq!(s.leak_at(b[3]), if k % 2 == 0 { 0.0 } else { engine::power::LEAK_W }, "second {k}");
    }
    assert_eq!(s.elec.builds, built + 1, "no graph built again while the rain comes and goes");
}

/// Cost of 1,000 m bare wire in rain (docs/perf-debt.md, [draft]): ten 100 m lines, each step's wall time.
#[test]
fn a_long_bare_run_in_rain_costs_what_perf_debt_says() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((0..10).flat_map(|y| (1..=100).map(move |x| (x, 2 * y, 1, "bare wire"))));
    put.extend((0..19).map(|y| (1, y, 1, "bare wire")).filter(|c| c.1 % 2 == 1));
    put.push((0, 0, 1, "electric lamp"));
    let b = machines_at(&mut s, &l[0], &put);
    s.force = Some(engine::weather::Force { cover: 1.0, rain: 5.0, wind: 0.0, temp: None, snow: None, fog: 0.0 });
    wait(&mut s, 3.0);
    let wet = b.iter().filter(|c| s.leak_at(**c) > 0.0).count();
    let mut each = Vec::new();
    for _ in 0..5 {
        for _ in 0..(TICK_HZ as usize - 1) {
            s.tick();
        }
        let t = std::time::Instant::now();
        s.tick();
        each.push(t.elapsed().as_secs_f64() * 1e3);
    }
    each.sort_by(f64::total_cmp);
    eprintln!("1,000 m of bare wire in rain ({wet} cells wet): the power step's tick {:.2} ms (median of 5), {:.2} ms most", each[2], each[4]);
    assert!(wet > 900, "{wet}");
}

/// [draft] Charging bench: a pack fills at 1 kW while powered; unpowered or full, it draws nothing.
#[test]
fn a_charging_bench_fills_a_pack_only_while_powered() {
    let pack = ITEMS.named("battery pack").unwrap();
    for powered in [true, false] {
        let (mut s, l) = server_with(1);
        let put: Vec<(i32, i32, i32, &str)> = if powered { vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "charging bench")] } else { vec![(1, 0, 0, "charging bench")] };
        let bench = *machines_at(&mut s, &l[0], &put).last().unwrap();
        let empty = Stack { payload: 300_000, ..Stack::new(pack, 1) };
        s.chests.insert(key(bench), { let mut v = vec![None; engine::items::CHEST_SLOTS]; v[0] = Some(empty); v });
        wait(&mut s, 10.0);
        let got = engine::items::charge_left(s.chests[&key(bench)][0].unwrap()).unwrap();
        if powered {
            assert!((7_000.0..=11_000.0).contains(&got), "{got} J in 10 s at 1 kW");
            assert!(s.elec.share(key(bench)) > 0.0, "told working");
        } else {
            assert_eq!((got, s.elec.share(key(bench))), (0.0, 0.0), "no power: no charge");
        }
    }
    // full, it draws nothing
    let (mut s, l) = server_with(1);
    let bench = *machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "charging bench")]).last().unwrap();
    s.chests.insert(key(bench), { let mut v = vec![None; engine::items::CHEST_SLOTS]; v[0] = Some(Stack::new(pack, 1)); v });
    wait(&mut s, 5.0);
    assert_eq!(s.elec.share(key(bench)), 0.0, "a full pack: no work");
}

/// The charging bench fills a suit's battery as it does a pack, leaves its air as it was, and draws nothing for a full one or for armour that runs on
/// helium-3; an open window is sent it by the kilojoule.
#[test]
fn a_charging_bench_fills_a_space_suit() {
    use engine::items::{suit_left, suit_payload, CHEST_SLOTS, ITEMS};
    let id = |n: &str| ITEMS.named(n).unwrap();
    let suit = |n: &str| ITEMS.get(id(n)).unwrap().suit.unwrap();
    let row = suit("space suit");
    let with = |st: Stack| {
        let (mut s, l) = server_with(1);
        let bench = *machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "charging bench")]).last().unwrap();
        s.chests.insert(key(bench), { let mut v = vec![None; CHEST_SLOTS]; v[0] = Some(st); v });
        (s, l, bench)
    };
    let (mut s, l, bench) = with(Stack { payload: suit_payload(&row, 300.0, 0.0), ..Stack::new(id("space suit"), 1) });
    wait(&mut s, 10.0);
    let (air, charge) = suit_left(&row, s.chests[&key(bench)][0].unwrap().payload);
    assert!((7_000.0..=11_000.0).contains(&charge), "{charge} J in 10 s at 1 kW");
    assert!((air - 300.0).abs() < 0.01, "its air is the liquefier's: {air}");
    // (the window: sent about once a second, not each step)
    s.clients[0].phys.pos = s.world.block_centre(bench);
    s.clients[0].chest = Some(bench);
    s.tick();
    drain(&l[0]);
    wait(&mut s, 5.0);
    let sent = drain(&l[0]).iter().filter(|m| matches!(m, ToClient::Chest { .. })).count();
    assert!((3..=7).contains(&sent), "{sent} in 5 s");
    let armour = suit("lunar armour");
    for (what, st) in [("full", Stack::new(id("space suit"), 1)), ("helium", Stack { payload: suit_payload(&armour, 0.0, 0.0), ..Stack::new(id("lunar armour"), 1) })] {
        let (mut s, _l, bench) = with(st);
        wait(&mut s, 3.0);
        assert_eq!((s.elec.share(key(bench)), s.chests[&key(bench)][0].unwrap().payload), (0.0, st.payload), "{what}: no work");
    }
}

/// [draft] The review of the charging bench: on a weak network, under half a joule a step, a pack still fills over time, and never by more
/// than the bench was given; an open window is sent the bench's slots when a pack's whole kilojoules change, not each joule.
#[test]
fn a_weak_bench_fills_by_what_it_is_given_and_its_window_by_the_kilojoule() {
    let pack = ITEMS.named("battery pack").unwrap();
    let (mut s, l) = server_with(1);
    let bench = *machines_at(&mut s, &l[0], &[(1, 0, 0, "charging bench")]).last().unwrap();
    let empty = Stack { payload: 300_000, ..Stack::new(pack, 1) };
    s.chests.insert(key(bench), { let mut v = vec![None; engine::items::CHEST_SLOTS]; v[0] = Some(empty); v });
    let got = |s: &Server| engine::items::charge_left(s.chests[&key(bench)][0].unwrap()).unwrap();
    for _ in 0..100 {
        s.deed(bench, engine::power::Does::Charge, 0.3, &mut Default::default());
    }
    assert!((29.0..=30.0).contains(&got(&s)), "{} J from 30 J given in steps of 0.3", got(&s));
    for _ in 0..10 {
        s.deed(bench, engine::power::Does::Charge, 0.7, &mut Default::default());
    }
    assert!((35.0..=37.0).contains(&got(&s)), "{} J from 37 J given", got(&s));
    // the window: a joule more is not sent, a kilojoule more is
    s.clients[0].phys.pos = s.world.block_centre(bench);
    s.clients[0].chest = Some(bench);
    s.tick();
    let sent = |l: &Link<ToServer, ToClient>| drain(l).iter().filter(|m| matches!(m, ToClient::Chest { .. })).count();
    sent(&l[0]);
    s.chests.get_mut(&key(bench)).unwrap()[0].as_mut().unwrap().payload -= 1;
    s.tick();
    assert_eq!(sent(&l[0]), 0, "a joule");
    s.chests.get_mut(&key(bench)).unwrap()[0].as_mut().unwrap().payload -= 1000;
    s.tick();
    assert_eq!(sent(&l[0]), 1, "a kilojoule");
}

/// [draft] Transformer and poles: flywheel through a transformer onto a wooden pole, `gap` m to a second pole,
/// transformer down to a lamp (`low`); client 0 strings it when `strung`.
fn pole_line(gap: i32, low: &'static str, strung: bool) -> (Server, Vec<Link<ToServer, ToClient>>, Vec<Block>, String) {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "electric flywheel"), (1, 0, 0, low), (2, 0, 0, "wooden power pole"), (2 + gap, 0, 0, "wooden power pole"), (3 + gap, 0, 0, "pole transformer"), (4 + gap, 0, 0, "electric lamp")];
    let b = machines_at(&mut s, &l[0], &put);
    coils_in_hand(&mut s, 5);
    let said = if strung { s.string(0, b[2], b[3]) } else { String::new() };
    wait(&mut s, 3.0);
    (s, l, b, said)
}

/// Client 0 holds `n` line coils.
fn coils_in_hand(s: &mut Server, n: u16) {
    let h = s.clients[0].hand as usize;
    s.clients[0].slots[h] = Some(items::Stack::new(ITEMS.named(engine::power::COIL).unwrap(), n));
}

/// The line coils lying loose.
fn coils_lying(s: &Server) -> u16 {
    let coil = ITEMS.named(engine::power::COIL).expect("the line coil");
    s.world.rigid.loose().iter().filter(|l| l.1.stack.item == coil).map(|l| l.1.stack.n).sum()
}

/// [draft] A pole line carries power only when strung by hand (developer, 2026-12-18): unstrung poles 20 m apart carry
/// nothing; strung, the lamp lights, the multimeter reads 60 W. 25 m (past a wooden pole's 24 m) is refused.
#[test]
fn a_pole_line_carries_power_where_strung() {
    let lit = |s: &Server, b: &[Block]| s.world.block(b[5]) == BLOCKS.id("electric lamp lit");
    let (s, _l, b, _) = pole_line(20, "pole transformer", false);
    assert!(!lit(&s, &b), "poles in reach but not strung");
    let (s, l, b, said) = pole_line(20, "pole transformer", true);
    assert!(lit(&s, &b), "lit across 20 m of line: {said}");
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Spans(v) if v.len() == 1 && [v[0].0, v[0].1].contains(&b[2]) && [v[0].0, v[0].1].contains(&b[3]))), "the clients told");
    let (flow, _, loss, _) = s.cable_flow(b[2]).expect("a pole reads its line");
    eprintln!("the pole reads {flow} W, {loss} W lost");
    assert!((flow - 60.0).abs() < 1e-6 && loss < 0.01, "{flow} {loss}");
    let (s, _l, b, said) = pole_line(25, "pole transformer", true);
    assert!(!lit(&s, &b) && said.starts_with("too far") && s.span_list().is_empty(), "25 m is past a wooden pole's reach: {said}");
    let (s, _l, b, _) = pole_line(20, "copper cable", true);
    assert!(!lit(&s, &b), "a pole joins a cable only through a transformer");
}

/// [draft] A strung span is kept by a save and found again by its load, the lamp across it lit again; a save without the tail has none.
#[test]
fn a_strung_span_survives_save_and_load() {
    let (s, _l, b, _) = pole_line(20, "pole transformer", true);
    let save = s.snapshot();
    assert_eq!(save.spans.len(), 1);
    let mut back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.span_list(), s.span_list());
    wait(&mut back, 3.0);
    assert_eq!(back.world.block(b[5]), BLOCKS.id("electric lamp lit"), "lit again after the load");
    let mut old = save;
    old.spans.clear();
    assert!(Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1).span_list().is_empty());
}

/// [draft] A pole dug takes its lines down: no span is left, the lamp goes dark, and the line's coil lies where the pole stood.
#[test]
fn digging_a_pole_drops_its_lines_coils() {
    let (mut s, _l, b, _) = pole_line(20, "pole transformer", true);
    let coils = coils_lying;
    assert_eq!(coils(&s), 0);
    s.world.set_block(b[3], AIR);
    s.note_power(&[(b[3], AIR)]);
    assert!(s.span_list().is_empty(), "its line came down");
    assert_eq!(coils(&s), 1, "its coil dropped");
    wait(&mut s, 3.0);
    assert_ne!(s.world.block(b[5]), BLOCKS.id("electric lamp lit"));
}

/// [draft] A creative-strung line costs its coil too (review, 2026-12-18).
#[test]
fn a_creative_player_pays_a_coil_for_a_line() {
    let (s, _l, _b, said) = pole_line(20, "pole transformer", true);
    assert!(s.clients[0].creative && said.starts_with("strung"), "{said}");
    let h = s.clients[0].hand as usize;
    assert_eq!(s.clients[0].slots[h].map(|st| st.n), Some(4), "one of the five coils went into the line");
}

/// [draft] A save's line on an unloaded body (Luna, after restart) is kept (review, 2026-12-18).
#[test]
fn a_line_on_an_unloaded_body_is_kept_by_a_load() {
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, channel().1);
    let i = (0..s.world.lazy.len()).find(|i| s.world.lazy[*i].is_some()).expect("a lazy body");
    s.world.lazy[i].as_mut().unwrap().loaded = false;
    let (a, b) = (Block { body: i as _, face: 0, pos: glam::IVec3::new(5, 5, 5) }, Block { body: i as _, face: 0, pos: glam::IVec3::new(15, 5, 5) });
    s.restore_spans(&[(a, b)]);
    assert_eq!(s.span_list().len(), 1);
    wait(&mut s, 1.0);
    assert_eq!(Save::from_bytes(&s.snapshot().to_bytes()).unwrap().spans.len(), 1, "saved again");
}

/// [draft] A pole that leaves with no edit (built over unseen) takes its lines down, and one swapped for a pole of shorter reach drops
/// the lines now past it, their coils on the ground (the review, 2026-12-18).
#[test]
fn a_line_leaves_with_its_pole_or_its_reach() {
    let (mut s, _l, b, _) = pole_line(20, "pole transformer", true);
    s.world.set_block(b[3], AIR);
    // (seen at the next step, and the networks built before the one after)
    wait(&mut s, 2.0);
    assert!(s.span_list().is_empty() && coils_lying(&s) == 1, "{:?} {}", s.span_list(), coils_lying(&s));
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "steel power pole"), (40, 0, 0, "steel power pole")]);
    coils_in_hand(&mut s, 5);
    let said = s.string(0, b[0], b[1]);
    assert_eq!(s.span_list().len(), 1, "{said}");
    let wooden = BLOCKS.id("wooden power pole");
    s.world.set_block(b[1], wooden);
    s.note_power(&[(b[1], wooden)]);
    assert!(s.span_list().is_empty() && coils_lying(&s) == 1, "40 m is past a wooden pole's 24 m");
}

/// [draft] A span whose line would pass through solid ground or wall is refused, saying why (developer, 2026-12-18).
#[test]
fn a_span_through_a_hill_is_refused() {
    let (mut s, l) = server_with(1);
    let put: Vec<(i32, i32, i32, &str)> = [(0, 0, 0, "wooden power pole"), (20, 0, 0, "wooden power pole")].into_iter().chain((0..8).map(|z| (10, 0, z, "granite"))).collect();
    let b = machines_at(&mut s, &l[0], &put);
    coils_in_hand(&mut s, 5);
    let said = s.string(0, b[0], b[1]);
    assert!(said.starts_with("blocked") && s.span_list().is_empty(), "{said}");
    let h = s.clients[0].hand as usize;
    assert_eq!(s.clients[0].slots[h].map(|st| st.n), Some(5), "no coil spent");
}

/// [draft] A block placed into a strung line's path is refused, as into a cell a player stands in; one beside it is placed.
#[test]
fn a_block_placed_into_a_line_is_refused() {
    let (mut s, l, b, said) = pole_line(20, "pole transformer", true);
    assert!(said.starts_with("strung"), "{said}");
    let mid = engine::lines::curve(&s.world, b[2], b[3])[4];
    let cell = s.world.block_at(mid);
    s.clients[0].phys.pos = s.world.block_centre(cell) - engine::phys::up(&s.world, mid) * 3.0;
    s.clients[0].player.pos = s.clients[0].phys.pos.to_array();
    // looked at, the line reads as its own span: the lamp's 60 W
    l[0].send(ToServer::LookSpan(b[2], b[3]));
    s.tick();
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Cable { at, flow, .. } if *at == b[2] && (*flow - 60.0).abs() < 1e-3)), "the span read");
    let stone = BLOCKS.id("granite");
    let mut changed = Vec::new();
    // (as into a cell a player stands in: the edit is taken and changes nothing)
    s.edit(0, &engine::edit::Shape::one(cell), stone, None, &mut changed);
    assert_eq!(s.world.block(cell), AIR, "nothing placed into the line");
    let beside = Block { pos: cell.pos + glam::IVec3::Y * 2, ..cell };
    s.edit(0, &engine::edit::Shape::one(beside), stone, None, &mut changed);
    assert_eq!(s.world.block(beside), stone, "placed beside it");
}

/// [draft] The place button with a pick on a line looked at takes that one span down and gives its coil back (the developer,
/// 2026-12-18); a pole's other span stays up. The look reads the span (its 60 W) as the multimeter reads a pole.
#[test]
fn a_pick_on_a_line_takes_that_span_down() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "wooden power pole"), (20, 0, 0, "wooden power pole"), (20, 20, 0, "wooden power pole")]);
    coils_in_hand(&mut s, 2);
    s.string(0, b[0], b[1]);
    s.string(0, b[1], b[2]);
    assert_eq!(s.span_list().len(), 2);
    let h = s.clients[0].hand as usize;
    s.clients[0].slots[h] = Some(items::Stack::new(ITEMS.named("flint pick").unwrap(), 1));
    // under the first line's middle
    let mid = engine::lines::curve(&s.world, b[0], b[1])[4];
    let feet = mid - engine::phys::up(&s.world, mid) * 4.0;
    l[0].send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l[0].send(ToServer::UseSpan(b[0], b[1]));
    s.tick();
    assert_eq!(s.span_list().len(), 1, "that one span came down");
    assert!(!s.span_list().iter().any(|sp| [sp.0, sp.1].contains(&b[0])), "the first span's");
    let coils: u16 = s.clients[0].slots.iter().flatten().filter(|st| Some(st.item) == ITEMS.named(engine::power::COIL)).map(|st| st.n).sum();
    assert_eq!(coils, 1, "its coil back");
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Spans(v) if v.len() == 1)), "the clients told");
}

/// A coil given back to a full ape is laid down: put in a slot that is not for it (the back, an unopened row), every later
/// move of its slots was refused.
#[test]
fn a_coil_back_to_a_full_ape_is_laid_down() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "wooden power pole"), (20, 0, 0, "wooden power pole")]);
    coils_in_hand(&mut s, 1);
    s.string(0, b[0], b[1]);
    assert_eq!(s.span_list().len(), 1);
    let pick = items::Stack::new(ITEMS.named("flint pick").unwrap(), 1);
    for k in items::usable(&s.clients[0].slots) {
        s.clients[0].slots[k] = Some(pick);
    }
    let was = s.clients[0].slots.clone();
    s.string(0, b[0], b[1]);
    assert!(s.span_list().is_empty(), "the line came down");
    assert_eq!(s.clients[0].slots, was, "nothing in a slot not for it");
    assert!(items::ape_fits(&s.clients[0].slots));
    assert_eq!(coils_lying(&s), 1, "its coil on the ground");
}

/// [draft] A pole or line is not placed through a player (review, 2026-12-18: held in it for good).
#[test]
fn a_pole_or_a_line_is_refused_through_a_player() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "wooden power pole"), (20, 0, 0, "wooden power pole")]);
    coils_in_hand(&mut s, 5);
    // the player stands where the line hangs, its middle at chest height
    let mid = engine::lines::curve(&s.world, b[0], b[1])[4];
    let u = engine::phys::up(&s.world, mid);
    s.clients[0].phys.pos = mid - u * 1.2;
    s.clients[0].player.pos = s.clients[0].phys.pos.to_array();
    let said = s.string(0, b[0], b[1]);
    assert!(said.starts_with("in the way") && s.span_list().is_empty(), "{said}");
    s.clients[0].phys.pos = mid + u * 3.0;
    let said = s.string(0, b[0], b[1]);
    assert!(said.starts_with("strung"), "away from it, strung: {said}");
    // a pole under the player's feet's overhang: its post would stand through the box
    let cell = Block { pos: b[0].pos + glam::IVec3::new(5, 0, 0), ..b[0] };
    let over = s.world.block_centre(cell) + engine::phys::up(&s.world, s.world.block_centre(cell)) * 1.6;
    s.clients[0].phys.pos = over;
    s.clients[0].player.pos = over.to_array();
    let mut changed = Vec::new();
    s.edit(0, &engine::edit::Shape::one(cell), BLOCKS.id("wooden power pole"), None, &mut changed);
    assert_eq!(s.world.block(cell), AIR, "not placed through the player");
    s.clients[0].phys.pos = over + engine::phys::up(&s.world, over) * 4.0;
    s.clients[0].player.pos = s.clients[0].phys.pos.to_array();
    s.edit(0, &engine::edit::Shape::one(cell), BLOCKS.id("wooden power pole"), None, &mut changed);
    assert_eq!(s.world.block(cell), BLOCKS.id("wooden power pole"), "placed with the player off it");
}

/// The rocket parts ([draft]): the induction furnace and the rocket works form out of their casings, draw through their walls and make a
/// batch of steel and an engine core; the single machines make theirs on a flywheel at their side.
#[test]
fn the_rocket_parts_machines_make_their_batches() {
    use engine::furnace::{Furnace, INS, OUT};
    let id = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("no {n}"));
    let run = |name: &str, casing: Option<&str>, ins: &[(&str, u16)], secs: f32| {
        let (mut s, l) = server_with(1);
        let b = match casing {
            Some(casing) => {
                let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
                let face = format!("{name} interface");
                let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, if d == glam::IVec3::ZERO { face.as_str() } else { casing })).collect();
                let top = p.cells(0).map(|c| c.0.z).max().unwrap() + 1;
                put.extend((0..9).map(|k| (k % 3, 1 + k / 3, top, "electric flywheel")));
                let b = machines_at(&mut s, &l[0], &put);
                let mut changed = vec![(b[0], BLOCKS.id(&face))];
                s.boilers(&mut changed);
                s.note_power(&changed);
                assert_eq!(s.world.block(b[0]), BLOCKS.id(name), "{name}: formed");
                b
            }
            None => machines_at(&mut s, &l[0], &[(0, 0, 0, name), (1, 0, 0, "electric flywheel"), (0, 1, 0, "electric flywheel")]),
        };
        let mut f = Furnace::default();
        for (&k, &(item, n)) in INS.iter().zip(ins) {
            f.slots[k] = Some(Stack::new(id(item), n));
        }
        s.furnaces.insert(key(b[0]), f);
        wait(&mut s, secs);
        s.furnaces.get(&key(b[0])).and_then(|f| f.slots[OUT]).map(|o| (ITEMS.name(o.item).to_string(), o.n))
    };
    let got = |n: &str, k: u16| Some((n.to_string(), k));
    assert_eq!(run("induction furnace", Some("bus casing"), &[("iron ingot", 32), ("coke", 8)], 90.0), got("steel ingot", 32));
    assert_eq!(run("machine works", Some("bus casing"), &[("reduction gear", 4), ("electric motor", 8), ("steel plate", 64)], 80.0), got("drive unit", 1));
    assert_eq!(run("machine works", Some("bus casing"), &[("control board", 4), ("copper cable", 16), ("steel plate", 32)], 80.0), got("control unit", 1));
    assert_eq!(run("rocket works", Some("works casing"), &[("combustion chamber", 1), ("engine nozzle", 1), ("turbopump", 4)], 100.0), got("engine core", 1));
    assert_eq!(run("rocket works", Some("works casing"), &[("engine core", 2), ("propellant valve", 4), ("wiring harness", 4)], 80.0), got("ship engine", 1));
    // (a third more than its seconds: in the open air with no water beside it a machine runs a little warm)
    assert_eq!(run("hydraulic press", None, &[("duralumin billet", 32)], 22.0), got("duralumin plate", 32));
    assert_eq!(run("autoclave", None, &[("alumina", 2), ("carbon fibre", 8)], 90.0), got("heat tile", 16));
    assert_eq!(run("cryocooler", None, &[("empty canister", 8)], 24.0), got("liquid oxygen canister", 8));
    assert_eq!(run("cryocooler", None, &[("liquid oxygen canister", 8), ("kerosene", 8)], 14.0), got("propellant canister", 8));
}

/// [draft] A batch machine is fed as a factory feeds it: a chest of all it needs, mixed, one belt into its wall and one out of it. No surplus of one
/// input jams the others out.
#[test]
fn one_belt_of_mixed_inputs_feeds_a_batch_machine() {
    let id = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("no {n}"));
    let run = |name: &str, casing: &str, ins: &[(&str, u16)], out: &str, secs: usize| {
        let (mut s, l) = server_with(1);
        let p = engine::multiblocks::MULTIBLOCKS.named(name).unwrap();
        let face = format!("{name} interface");
        let cells: Vec<glam::IVec3> = p.cells(0).map(|c| c.0).collect();
        let (lo, hi) = (cells.iter().copied().reduce(glam::IVec3::min).unwrap(), cells.iter().copied().reduce(glam::IVec3::max).unwrap());
        // (its foot on the ground: the belts run along it into its left wall and out of its right)
        let mut put: Vec<(i32, i32, i32, &str)> = cells.iter().map(|d| (d.x, d.y, d.z - lo.z, if *d == glam::IVec3::ZERO { face.as_str() } else { casing })).collect();
        let (y, w, e) = (hi.y, lo.x, hi.x);
        let line = put.len();
        put.extend([(w - 4, y, 0, "chest"), (w - 3, y, 0, "conveyor"), (w - 2, y, 0, "conveyor"), (w - 1, y, 0, "conveyor"), (e + 1, y, 0, "conveyor"), (e + 2, y, 0, "chest")]);
        put.extend((0..9).map(|k| (k % 3 - 1, y - k / 3, hi.z - lo.z + 1, "electric flywheel")));
        put.push((w - 2, y + 1, 0, "electric flywheel"));
        put.push((e + 1, y + 1, 0, "electric flywheel"));
        let b = machines_at(&mut s, &l[0], &put);
        let heart = b[cells.iter().position(|d| *d == glam::IVec3::ZERO).unwrap()];
        let mut changed = vec![(heart, BLOCKS.id(&face))];
        s.boilers(&mut changed);
        s.note_power(&changed);
        assert_eq!(s.world.block(heart), BLOCKS.id(name), "{name}: formed");
        super::funnels::fit(&mut s, &b[line..line + 6]);
        let mut chest = vec![None; items::CHEST_SLOTS];
        for (k, &(item, n)) in ins.iter().enumerate() {
            chest[k] = Some(Stack::new(id(item), n));
        }
        s.chests.insert(key(b[line]), chest);
        for t in 0..secs * TICK_HZ as usize {
            s.tick();
            if t % (10 * TICK_HZ as usize) == 0 {
                println!("{name} {} s: {:?}", t / TICK_HZ as usize, s.furnaces.get(&key(heart)).map(|f| f.slots.iter().flatten().map(|o| (ITEMS.name(o.item), o.n)).collect::<Vec<_>>()));
            }
        }
        let got = s.chests.get(&key(b[line + 5])).cloned().unwrap_or_default();
        let n: u16 = got.iter().flatten().filter(|o| o.item == id(out)).map(|o| o.n).sum();
        n
    };
    assert_eq!(run("induction furnace", "bus casing", &[("iron ingot", 64), ("iron ingot", 64), ("iron ingot", 64), ("coke", 16)], "steel ingot", 150), 64);
    assert_eq!(run("machine works", "bus casing", &[("reduction gear", 8), ("electric motor", 16), ("steel plate", 64), ("steel plate", 64)], "drive unit", 220), 2);
    assert_eq!(run("rocket works", "works casing", &[("combustion chamber", 8), ("turbopump", 8), ("engine nozzle", 2)], "engine core", 220), 2);
}

/// [draft] A hydraulic press in a line of belts: ingots out of a chest come as plates into the next, eight at a time.
#[test]
fn a_hydraulic_press_works_between_two_belts() {
    let id = |n: &str| ITEMS.named(n).unwrap();
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "chest"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "hydraulic press"), (4, 0, 0, "conveyor"), (5, 0, 0, "chest"), (3, 1, 0, "electric flywheel"), (2, 1, 0, "electric flywheel"), (4, 1, 0, "electric flywheel")]);
    super::funnels::fit(&mut s, &b);
    let mut chest = vec![None; items::CHEST_SLOTS];
    chest[0] = Some(Stack::new(id("steel ingot"), 40));
    s.chests.insert(key(b[0]), chest);
    wait(&mut s, 60.0);
    let got: u16 = s.chests.get(&key(b[5])).into_iter().flatten().flatten().filter(|o| o.item == id("steel plate")).map(|o| o.n).sum();
    assert_eq!(got, 40, "{:?}", s.furnaces.get(&key(b[3])));
}

/// The developer, 2026-12-24: Mercury's reward. A magnet motor against a wired machine drives it half as fast again, for half as much more power;
/// two do no more than one.
#[test]
fn a_magnet_motor_drives_a_machine_half_as_fast_again() {
    use engine::furnace::{Furnace, IN};
    // the seconds a press takes for six lots of copper, and its power
    let run = |motors: usize| {
        let (mut s, l) = server_with(1);
        let mut put = vec![(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric flywheel"), (1, 0, 0, "hydraulic press")];
        put.extend([(1, 0, 1, "magnet motor"), (2, 0, 0, "magnet motor")].into_iter().take(motors));
        let b = machines_at(&mut s, &l[0], &put);
        let ingot = ITEMS.named("copper ingot").unwrap();
        s.furnaces.insert(key(b[2]), { let mut f = Furnace::default(); f.slots[IN] = Some(Stack::new(ingot, 48)); f });
        let drawn = s.power_ledger().used;
        let mut t = 0.0;
        while s.furnaces[&key(b[2])].slots[IN].is_some() && t < 60.0 {
            wait(&mut s, 0.25);
            t += 0.25;
        }
        (t, (s.power_ledger().used - drawn) / t)
    };
    let (none, one, two) = (run(0), run(1), run(2));
    assert!(none.0 < 60.0 && (none.0 / one.0 - 1.5).abs() < 0.1, "{none:?} {one:?}");
    assert!((one.1 / none.1 - 1.5).abs() < 0.1, "{none:?} {one:?}");
    assert_eq!(one.0, two.0);
}

/// The developer, 2026-12-24: Callisto's reward. An iridium mining drill digs twice as fast as a mining drill, and faster still with a magnet motor.
#[test]
fn an_iridium_mining_drill_digs_twice_as_fast() {
    let (mut s, l) = server_with(1);
    let mut put = vec![];
    for (y, m) in [(0, "mining drill 2"), (6, "iridium mining drill 2"), (12, "iridium mining drill 2")] {
        put.extend([(0, y, 0, m), (0, y + 1, 0, "electric flywheel"), (0, y + 2, 0, "electric flywheel"), (1, y, 0, "chest")]);
        put.extend((1..=8).map(|x| (-x, y, 0, "stone")));
    }
    put.push((0, 11, 0, "magnet motor"));
    let b = machines_at(&mut s, &l[0], &put);
    let dug = |s: &Server, y: i32| put.iter().zip(&b).filter(|(p, b)| p.1 == y && p.0 < 0 && s.world.block(**b) == AIR).count();
    // (from the first stone to the seventh)
    let mut at = [(0.0, 0.0); 3];
    for k in 1..=400 {
        wait(&mut s, 0.1);
        for (t, y) in at.iter_mut().zip([0, 6, 12]) {
            let (now, n) = (k as f64 * 0.1, dug(&s, y));
            if t.0 == 0.0 && n >= 1 {
                t.0 = now;
            }
            if t.1 == 0.0 && n >= 7 {
                t.1 = now;
            }
        }
    }
    let took = at.map(|t| t.1 - t.0);
    assert!((took[0] / took[1] - 2.0).abs() < 0.25 && (took[0] / took[2] - 3.0).abs() < 0.4, "{took:?}");
}

/// Blocks set down one a tick (robots at a blueprint) build the networks again twice a second at most, and each has its power at the next step.
#[test]
fn many_edits_build_the_networks_seldom() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric heater")]);
    wait(&mut s, 2.0);
    let built = s.elec.builds;
    let cable = BLOCKS.id("copper cable");
    for k in 1..=40 {
        let put = [(Block { pos: b[1].pos + glam::IVec3::new(k, 0, 0), ..b[1] }, if k == 40 { BLOCKS.id("electric heater") } else { cable })];
        s.world.set_block(put[0].0, put[0].1);
        s.note_power(&put);
        s.tick();
    }
    assert!((2..=5).contains(&(s.elec.builds - built)), "{} times in 2 s", s.elec.builds - built);
    wait(&mut s, 1.0);
    let end = Block { pos: b[1].pos + glam::IVec3::new(40, 0, 0), ..b[1] };
    assert!(s.elec.share(key(end)) > 0.9, "the last one has power");
}

/// Every panel is looked at once a second, also while a machine a tick is set down before it in the list and the networks stay stale.
#[test]
fn panels_are_looked_at_while_others_build() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel")];
    put.extend((0..30).map(|k| (30 + k % 6, k / 6, 0, "solar panel")));
    let b = machines_at(&mut s, &l[0], &put);
    wait(&mut s, 2.0);
    assert!(b[1..].iter().all(|b| s.elec.sun.contains_key(&key(*b))));
    s.elec.sun.clear();
    // (from a tick past the step, which looks at any that has none)
    while s.tick % TICK_HZ as u64 != 1 {
        s.tick();
        s.elec.sun.clear();
    }
    for k in 0..18 {
        let at = [(Block { pos: b[0].pos + glam::IVec3::new(k - 30, 0, 0), ..b[0] }, BLOCKS.id("copper cable"))];
        s.world.set_block(at[0].0, at[0].1);
        s.note_power(&at);
        s.tick();
    }
    let seen = b[1..].iter().filter(|b| s.elec.sun.contains_key(&key(**b))).count();
    assert!(seen >= 24, "{seen} of 30 in 18 ticks");
}
