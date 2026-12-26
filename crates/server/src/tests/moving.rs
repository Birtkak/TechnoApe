use super::*;

#[test]
fn walking_input_moves_the_player_on_the_ground() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let start = DVec3::from_array(s.clients[0].player.pos);
    links[0].send(ToServer::Input(Input { mv: [1.0, 0.0], jump: true, fwd: [1.0, 0.0, 0.0], pitch: 0.0, ..Default::default() }));
    for _ in 0..60 {
        s.tick(); // 3 s at the default 20 Hz
    }
    let p = &s.clients[0].phys;
    let up = phys::up(&s.world, p.pos);
    // the spawn faces a steep slope that takes a jump per wall; walking speed is phys's test
    assert!((p.pos - start).reject_from(up).length() > 3.0, "moved {:?}", p.pos - start);
    assert!(!phys::inside(&s.world, p));
    let seen = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::You { me, .. } = m { Some(me) } else { None }).next_back().unwrap();
    assert_eq!(seen.pos, p.pos, "clients get the server's position");
}

#[test]
fn steps_are_taken_once_in_order_and_replay_to_the_same_place() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    let start = s.clients[0].phys;
    // each step at its own time near the server's clock, as a client sends it: the moon's pull moves with
    // the clock (ADR 0024)
    let t0 = s.world.time + 0.5;
    let inp = |k: u32| Input { mv: [1.0, (k % 7) as f32 / 7.0 - 0.5], jump: k.is_multiple_of(40), fwd: [1.0, 0.0, 0.2], pitch: 0.0, t: t0 + k as f64 * phys::DT, ..Default::default() };
    // 3 s of steps in batches of three, one batch a tick, with a duplicate and an old one thrown in
    let mut me = start;
    for t in 0..60u32 {
        l.send(ToServer::Steps { first: t * 3 + 1, inputs: (t * 3 + 1..t * 3 + 4).map(inp).collect() });
        if t == 30 {
            l.send(ToServer::Steps { first: 2, inputs: vec![inp(2)] });
        }
        for k in t * 3 + 1..t * 3 + 4 {
            phys::step_at(&mut s.world, &mut me, &inp(k), phys::DT);
        }
        s.tick();
    }
    let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(you, (180, me), "the server took every step once and lands where the client predicted");
    // a client ten seconds ahead is held to real time: QUEUE_MAX steps waiting at most, and in one tick the
    // three of this tick, the three it had left over and the one more of a late queue (`QUEUE_LATE`)
    l.send(ToServer::Steps { first: 181, inputs: (181..181 + QUEUE_MAX as u32 + 40).map(inp).collect() });
    s.tick();
    assert_eq!((s.clients[0].acked, s.clients[0].queue.len()), (187, QUEUE_MAX - 7));
    // and the wait shortens, where it stood for good: in step with real time it is under a second's again
    for t in 0..(QUEUE_MAX as u32) {
        let first = 181 + QUEUE_MAX as u32 + t * 3;
        l.send(ToServer::Steps { first, inputs: (first..first + 3).map(inp).collect() });
        s.tick();
    }
    assert!(s.clients[0].queue.len() <= QUEUE_LATE, "{} steps still waiting", s.clients[0].queue.len());
    assert!((start.pos - me.pos).length() > 3.0);
}

/// Sprint (ADR 0118): a survival player sprinting 100 ticks ends where the engine's step puts it and has lost
/// the sprint's hunger; at the floor the bit is refused and it walks; creative sprints for nothing.
#[test]
fn a_sprint_lands_where_predicted_costs_hunger_and_stops_at_the_floor() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    let mut seq = 0u32;
    // 100 ticks of sprinting steps sent as a client sends them; `predict` the sprint bit the client steps with
    let mut go = |s: &mut Server, predict: bool| {
        let (mut me, mut sprinted) = (s.clients[0].phys, 0);
        for _ in 0..100 {
            let t0 = s.world.time + 0.5;
            // as a client steers: by turning, with a jump now and then
            let inp = |k: u32, sprint: bool| Input { mv: [1.0, 0.0], jump: k.is_multiple_of(40), turn: if k.is_multiple_of(50) { 0.4 } else { 0.0 }, t: t0 + (k % 3) as f64 * phys::DT, sprint, ..Default::default() };
            let inputs: Vec<Input> = (seq + 1..seq + 4).map(|k| inp(k, true)).collect();
            for k in seq + 1..seq + 4 {
                sprinted += phys::step_at(&mut s.world, &mut me, &inp(k, predict), phys::DT) as u32;
            }
            l.send(ToServer::steps(seq + 1, inputs));
            seq += 3;
            s.tick();
        }
        let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { me, .. } = m { Some(me) } else { None }).next_back().unwrap();
        (you, me, sprinted)
    };
    let h0 = s.clients[0].vitals.hunger;
    let (you, me, sprinted) = go(&mut s, true);
    assert_eq!(you, me, "the server sprinted where the client predicted");
    // a sprint's drain for each step that sprinted (not a ledge's, which stopped it), a walk's for the rest
    let lost = h0 - s.clients[0].vitals.hunger;
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (sprinted as f64 * 3.0 + (300 - sprinted) as f64);
    assert!(sprinted > 200 && (lost - want).abs() < 1e-9, "lost {lost}, the rule says {want} ({sprinted} of 300 sprinted)");
    s.clients[0].vitals.hunger = 6.0;
    let (you, me, _) = go(&mut s, false);
    assert_eq!(you, me, "at 6 of 20 the bit is refused and the player walks");
    l.send(ToServer::Creative(true));
    s.tick();
    let h = s.clients[0].vitals.hunger;
    let (you, me, _) = go(&mut s, true);
    assert_eq!((you, s.clients[0].vitals.hunger), (me, h), "creative sprints at the floor and for nothing");
}

/// Swimming (ADR 0118): a dive along the look, a turn under water and a stroke back up to the surface land
/// where the client predicted, step for step, and the stroke costs a sprint's hunger.
#[test]
fn a_dive_turn_and_surfacing_land_where_predicted() {
    // (a planet whose sea is deeper than the test planet's 4 m)
    let (tx, rx) = channel();
    let mut s = Server::new(1536, 32, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let l = &l;
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = spread(4000)
        .min_by(|a, c| b.height(*a).total_cmp(&b.height(*c)))
        .unwrap();
    assert!(b.height(d) < sea - 6.0, "the deepest sea is {} m", sea - b.height(d));
    let at = b.centre + d * (sea - 1.0);
    l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let mut me = s.clients[0].phys;
    let h0 = s.clients[0].vitals.hunger;
    let t0 = s.world.time + 0.5;
    // 2 s down at a pitch of -0.9, a turn, 6 s up at +0.7 with a little strafe: 160 ticks of 3 steps
    let inp = |k: u32| {
        let pitch = if k < 120 { -0.9 } else { 0.7 };
        Input { mv: [1.0, if k >= 120 { 0.2 } else { 0.0 }], sprint: true, pitch, turn: if k == 120 { 1.2 } else { 0.0 }, t: t0 + k as f64 * phys::DT, ..Default::default() }
    };
    let (mut deepest, mut strokes) = (0f64, 0);
    for t in 0..160u32 {
        let (first, inputs): (u32, Vec<Input>) = (t * 3 + 1, (t * 3 + 1..t * 3 + 4).map(inp).collect());
        for i in &inputs {
            strokes += phys::step_at(&mut s.world, &mut me, i, phys::DT) as u32;
        }
        deepest = deepest.max(sea - (me.pos - s.world.bodies[0].centre).length());
        l.send(ToServer::steps(first, inputs));
        s.tick();
    }
    let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(you, (480, me), "the server swam where the client predicted");
    let feet = sea - (me.pos - s.world.bodies[0].centre).length();
    eprintln!("dived to {deepest:.2} m, came up to {feet:.2} m under");
    assert!(deepest > 4.0 && feet < 1.8, "dived to {deepest} m and came up to {feet} m under");
    let lost = h0 - s.clients[0].vitals.hunger;
    // every step that stroked (or sprinted) drains at the sprint's rate, the rest as a walk
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (strokes as f64 * vitals::SPRINT_DRAIN + (480 - strokes) as f64);
    assert!(strokes > 300 && (lost - want).abs() < 1e-9, "lost {lost}, {want} for {strokes} strokes");
}

/// The review of ADR 0118: a client that predicts hunger across its steps with the server's drain refuses the
/// sprint at the very step the server does, so a run through the floor reconciles with no correction.
#[test]
fn a_sprint_through_the_hunger_floor_needs_no_correction() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let l = &links[0];
    s.clients[0].vitals.hunger = 6.0507; // (the floor falls inside a tick)
    let (mut me, mut h) = (s.clients[0].phys, 6.0507);
    let t0 = s.world.time + 0.5;
    let inp = |k: u32| Input { mv: [1.0, 0.0], jump: k.is_multiple_of(40), turn: if k.is_multiple_of(50) { 0.4 } else { 0.0 }, t: t0 + k as f64 * phys::DT, sprint: true, ..Default::default() };
    let mut refused = 0;
    for t in 0..40u32 {
        let inputs: Vec<Input> = (t * 3 + 1..t * 3 + 4).map(inp).collect();
        // the client's prediction: each step gated at the hunger it predicts, then drained as the server drains
        for i in &inputs {
            let g = vitals::gate(*i, h, false);
            refused += !g.sprint as u32;
            let sprinted = phys::step_at(&mut s.world, &mut me, &g, phys::DT);
            h = vitals::drained(h, vitals::rate(&g, sprinted));
        }
        l.send(ToServer::steps(t * 3 + 1, inputs));
        s.tick();
        let you = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, hunger, .. } = m { Some((step, me, hunger)) } else { None }).next_back().unwrap();
        assert_eq!(you, (t * 3 + 3, me, h), "tick {t}: a correction");
    }
    assert!(refused > 30 && refused < 110, "the floor was crossed on the way: {refused} steps refused");
}

/// The review of ADR 0118: a sprint held in the sea drains as a sprint only on the steps that stroke along the
/// look, the rest (the body not yet deep enough in) as a walk.
#[test]
fn a_sprint_held_in_the_sea_drains_only_where_it_strokes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = spread(2000)
        .find(|&d| b.height(d) < sea - 3.0)
        .expect("the planet has sea");
    l.send(ToServer::Move { pos: (b.centre + d * (sea - 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let (h0, mut me, mut strokes) = (s.clients[0].vitals.hunger, s.clients[0].phys, 0);
    let inp = Input { mv: [1.0, 0.0], sprint: true, ..Default::default() };
    for t in 0..20u32 {
        for _ in 0..3 {
            strokes += phys::step_at(&mut s.world, &mut me, &inp, phys::DT) as u32;
        }
        l.send(ToServer::steps(t * 3 + 1, vec![inp; 3]));
        s.tick();
    }
    let lost = h0 - s.clients[0].vitals.hunger;
    let want = vitals::DRAIN * vitals::WALK_DRAIN * (strokes as f64 * vitals::SPRINT_DRAIN + (60 - strokes) as f64);
    assert!((lost - want).abs() < 1e-9, "lost {lost}, {want} for {strokes} strokes");
}

#[test]
fn a_client_whose_clock_is_off_lands_where_it_predicted_in_space() {
    // out of a body's frame, up and the way ahead follow where the bodies are: the server must step at
    // the client's time, or every flight there is corrected (the camera glitch of bugs/2026-11-10_19-03-47)
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    s.tick();
    let w = &s.world;
    let (pc, mc) = (w.sky.planet(w.time).centre, w.sky.moon(w.time).centre);
    // (past Terra's frame: as far out as Luna, on the other side; ADR 0041 moved Luna to 60 radii)
    let (pos, f) = w.locate(pc + (pc - mc).normalize() * w.sky.moon_orbit);
    assert_eq!(f, engine::world::INERTIAL);
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let mut me = s.clients[0].phys;
    let mut cw = World::new(256, 32, 1);
    for t in 0..40u32 {
        cw.time = s.world.time - 0.04; // the client's clock a little behind the server's
        let inp = Input { mv: [1.0, 0.3], fwd: [0.0, 1.0, 0.0], fly: 1000.0, jump: t % 2 == 0, t: cw.time, ..Default::default() };
        for _ in 0..3 {
            phys::step(&cw, &mut me, &inp, phys::DT);
        }
        l.send(ToServer::Steps { first: t * 3 + 1, inputs: vec![inp; 3] });
        s.tick();
    }
    let (step, server) = drain(l).into_iter().filter_map(|m| if let ToClient::You { step, me, .. } = m { Some((step, me)) } else { None }).next_back().unwrap();
    assert_eq!(step, 120);
    assert!((server.pos - me.pos).length() < 1e-9, "the server is {} m off", (server.pos - me.pos).length());
    assert!((me.pos - pos).length() > 100.0, "it flew");
}

/// Feel-run correction after a dig (ADR 0015, 0019): steps a client sent before its edit are taken before the edit too,
/// however few were stepped; else they fell where the client stood.
#[test]
fn the_steps_sent_before_an_edit_are_taken_before_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    let ground = Block { pos: over.pos - glam::IVec3::Z, ..over };
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // steps standing, all taken: it lands on the ground
    l.send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 60] });
    wait(&mut s, 2.0);
    drain(l);
    assert!(s.clients[0].phys.on_ground && s.clients[0].queue.is_empty() && s.world.block(ground) != AIR);
    // what the client predicted: six steps standing on the ground, then the dig under its feet
    let (first, inputs) = (s.clients[0].acked + 1, vec![Input::default(); 6]);
    let mut truth = s.clients[0].phys;
    for inp in &inputs {
        phys::step_at(&mut s.world, &mut truth, inp, phys::DT);
    }
    let last = first + inputs.len() as u32 - 1;
    l.send(ToServer::Steps { first, inputs });
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(ground), material: AIR, put: None });
    for _ in 0..20 {
        s.tick();
        if s.clients[0].acked == last {
            break;
        }
    }
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!((s.clients[0].acked, s.world.block(ground)), (last, AIR));
    let d = s.clients[0].phys.pos.distance(truth.pos);
    assert!(d < 1e-9, "after step {last} the server's player is {d:.3} m from where the client's steps took it");
}

/// The same for a place (the feel run's hammer box over the feet): a cell the player walked into before the
/// place is kept clear on the server as in the client's prediction, judged where the steps took it.
#[test]
fn a_place_is_kept_clear_of_where_the_steps_before_it_took_the_player() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 60] });
    wait(&mut s, 2.0);
    drain(l);
    // half a second walking ahead, then stone placed in the cell its body is in by then
    let (first, inputs) = (s.clients[0].acked + 1, vec![Input { mv: [1.0, 0.0], ..Default::default() }; 30]);
    let (start, mut truth) = (s.clients[0].phys, s.clients[0].phys);
    for inp in &inputs {
        phys::step_at(&mut s.world, &mut truth, inp, phys::DT);
    }
    let cell = s.world.block_at(truth.pos + phys::up(&s.world, truth.pos) * 0.5);
    assert!(s.world.block(cell) == AIR && phys::holds(&s.world, &truth, cell) && !phys::holds(&s.world, &start, cell));
    l.send(ToServer::Steps { first, inputs });
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(cell), material: BLOCKS.id("stone"), put: None });
    wait(&mut s, 1.0);
    assert_eq!(s.world.block(cell), AIR, "stone placed in the cell the player had walked into");
}

/// The review: steps taken ahead of the credit at an edit stop at its floor, so a flood of a second of steps
/// and an edit, again and again in one tick, takes no more steps in that tick than a full queue and the credit.
#[test]
fn a_flood_of_steps_and_edits_takes_a_bounded_number_of_steps() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let before = s.clients[0].acked;
    let mut first = before + 1;
    for k in 0..MSGS_PER_TICK as u32 / 2 {
        l.send(ToServer::Steps { first, inputs: vec![Input { mv: [1.0, 0.0], ..Default::default() }; QUEUE_MAX] });
        // refused (survival, nothing held), which must not matter
        l.send(ToServer::Edit { seq: k + 1, shape: Shape::one(over), material: BLOCKS.id("stone"), put: None });
        first += QUEUE_MAX as u32;
    }
    s.tick();
    let taken = (s.clients[0].acked - before) as usize;
    assert!(taken <= (EDIT_FLOOR + CREDIT_MAX) as usize, "{taken} steps in one tick");
}

/// bugs/2026-11-30_18-28-02: a player holding the down key on the ground is sent to the others as crouching
/// (`Mover::CROUCH`), so their figure sneaks; let go, it stands.
#[test]
fn a_crouch_is_sent_to_the_others() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    let crouched = |s: &mut Server, down: bool| {
        for _ in 0..4 {
            s.clients[1].last.down = down;
            s.clients[1].phys.on_ground = true;
            s.tick();
        }
        let other = s.clients[1].player.id;
        drain(&links[0]).iter().rev().find_map(|m| match m {
            ToClient::Near(v) => v.iter().find(|n| n.id == other).map(|n| n.state & engine::net::Mover::CROUCH != 0),
            _ => None,
        })
    };
    crouched(&mut s, false);
    assert_eq!(crouched(&mut s, true), Some(true), "crouching");
    assert_eq!(crouched(&mut s, false), Some(false), "standing");
}

/// A wave, a point and a sit go to the others (ADR 0625); one that walks off no longer sits, whatever it says, and the dead do nothing.
#[test]
fn gestures_are_sent_to_the_others_while_they_can_be_so() {
    use engine::net::gesture::{EAT, EAT_S, POINT, SIT, WAVE};
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    let seen = |s: &mut Server, mv: [f32; 2]| {
        for _ in 0..4 {
            (s.clients[1].last.mv, s.clients[1].phys.on_ground) = (mv, true);
            s.tick();
        }
        let other = s.clients[1].player.id;
        drain(&links[0]).iter().rev().find_map(|m| match m {
            ToClient::Near(v) => v.iter().find(|n| n.id == other).map(|n| n.gesture),
            _ => None,
        })
    };
    assert_eq!(seen(&mut s, [0.0; 2]), Some(0));
    links[1].send(ToServer::Gesture(WAVE | SIT));
    assert_eq!(seen(&mut s, [0.0; 2]), Some(WAVE | SIT));
    assert_eq!(seen(&mut s, [1.0, 0.0]), Some(WAVE), "a walker waves on, and does not slide over the ground sitting");
    // (bits there are none of are another client's garbage)
    links[1].send(ToServer::Gesture(0xF0 | EAT | POINT));
    assert_eq!(seen(&mut s, [0.0; 2]), Some(POINT));
    // its hand goes to its mouth as it eats, walking too, and down again (bugs/2026-12-26_15-07-21)
    let hand = s.clients[1].hand as usize;
    s.clients[1].slots[hand] = Some(Stack::new(ITEMS.named("berries").unwrap(), 2));
    s.clients[1].vitals.hunger = 1.0;
    links[1].send(ToServer::Eat);
    assert_eq!(seen(&mut s, [1.0, 0.0]), Some(POINT | EAT));
    (0..(EAT_S * TICK_HZ) as usize).for_each(|_| s.tick());
    assert_eq!(seen(&mut s, [0.0; 2]), Some(POINT), "eaten");
    s.clients[1].vitals.dead = Some("a test".into());
    assert_eq!(seen(&mut s, [0.0; 2]), Some(0), "the dead point at nothing");
}

/// A ping goes to everyone with who pinged and where, the one who did too; not one too far off, too soon after the last, of no place there
/// is, or of the dead.
#[test]
fn a_ping_is_shown_to_everyone_from_where_one_can_see() {
    use engine::net::PingAt;
    let (mut s, links) = server_with(3);
    let (pole, _) = on_land(&s);
    links[1].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let id = s.clients[1].player.id;
    let mut ping = |s: &mut Server, at: Block, wait: usize| -> Vec<Option<(u32, Block)>> {
        (0..wait).for_each(|_| s.tick());
        links.iter().for_each(|l| drop(drain(l)));
        links[1].send(ToServer::Ping(PingAt::Block(at)));
        s.tick();
        links.iter().map(|l| drain(l).into_iter().find_map(|m| if let ToClient::Ping { id, at: PingAt::Block(at), .. } = m { Some((id, at)) } else { None })).collect()
    };
    let feet = s.world.block_at(s.clients[1].phys.pos);
    let near = Block { pos: feet.pos + glam::IVec3::new(20, 0, 0), ..feet };
    assert_eq!(ping(&mut s, near, 0), vec![Some((id, near)); 3]);
    assert_eq!(ping(&mut s, near, 0), vec![None; 3], "too soon");
    assert_eq!(ping(&mut s, near, 20), vec![Some((id, near)); 3]);
    let far = Block { body: 1, face: 0, pos: glam::IVec3::new(4, 4, 4) };
    assert!(s.exists(far));
    assert_eq!(ping(&mut s, far, 20), vec![None; 3], "on Luna");
    assert_eq!(ping(&mut s, Block { face: 9, ..near }, 20), vec![None; 3], "nowhere");
    s.clients[1].vitals.dead = Some("a test".into());
    assert_eq!(ping(&mut s, near, 20), vec![None; 3], "the dead");
}

/// A shared waypoint goes to every other player, by a name of one line, and its sharer is told with whom; alone it is told so; one that is
/// nowhere, or has no name, goes to nobody.
#[test]
fn a_waypoint_is_shared_with_everyone_playing() {
    use engine::net::Spot;
    let (mut s, links) = server_with(3);
    s.clients.iter_mut().zip(["ann", "bob", "cas"]).for_each(|(c, n)| c.player.name = n.into());
    let spot = Spot { name: " Iron\nhill ".into(), body: 0, rel: [0.0, 0.0, 170.0], colour: 3, icon: 1 };
    let mut share = |s: &mut Server, k: usize, spot: &Spot| -> (Vec<Option<Spot>>, String) {
        (0..20).for_each(|_| s.tick());
        links.iter().for_each(|l| drop(drain(l)));
        links[k].send(ToServer::Share(spot.clone()));
        s.tick();
        let mut said = String::new();
        let got = (0..links.len()).map(|i| {
            let mut got = None;
            for m in drain(&links[i]) {
                match m {
                    ToClient::Shared { by, spot } => {
                        assert_eq!(by, s.clients[k].player.name);
                        got = Some(spot);
                    }
                    ToClient::Notice(n) if i == k && n.about == "shared" => said = n.line(),
                    _ => {}
                }
            }
            got
        });
        (got.collect(), said)
    };
    let clean = Some(Spot { name: "Ironhill".into(), ..spot.clone() });
    let (got, said) = share(&mut s, 1, &spot);
    assert_eq!(got, [clean.clone(), None, clean]);
    assert_eq!(said, "Waypoint shared. It went to 2 players");
    for bad in [Spot { body: 999, ..spot.clone() }, Spot { rel: [f64::NAN; 3], ..spot.clone() }, Spot { rel: [1e12; 3], ..spot.clone() }, Spot { name: "\n ".into(), ..spot.clone() }] {
        let (got, said) = share(&mut s, 1, &bad);
        assert_eq!(got, vec![None; 3], "{bad:?}");
        assert!(said.starts_with("This waypoint can't be shared"), "{said}");
    }
    // as far out as a body holds a place (`World::frame_at`), over the home and over its moon
    for body in 0..2 {
        let far = Spot { body, name: "High".into(), rel: [0.0, 0.0, 1.45 * s.world.soi(body as usize)], ..spot.clone() };
        assert_eq!(share(&mut s, 1, &far).0[0], Some(far));
    }
    let (mut one, alone) = server_with(1);
    alone[0].send(ToServer::Share(spot));
    one.tick();
    assert!(drain(&alone[0]).iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "Nobody to share it with")));
}

/// A blueprint goes to every other player as it is; an empty book to nobody, and its sharer is told why.
#[test]
fn a_blueprint_is_shared_with_everyone_playing() {
    use engine::blueprint::{Blueprint, Book, Item};
    let (mut s, links) = server_with(3);
    s.clients.iter_mut().zip(["ann", "bob", "cas"]).for_each(|(c, n)| c.player.name = n.into());
    let mut share = |item: &Item| -> (Vec<Option<(String, Item)>>, Vec<String>) {
        (0..20).for_each(|_| s.tick());
        links.iter().for_each(|l| drop(drain(l)));
        links[0].send(ToServer::SharePlan(item.clone()));
        s.tick();
        let mut said = Vec::new();
        let got = links.iter().map(|l| drain(l).into_iter().fold(None, |got, m| match m {
            ToClient::SharedPlan { by, item } => Some((by, item)),
            ToClient::Notice(n) if n.about == "shared" => { said.push(n.line()); got }
            _ => got,
        })).collect();
        (got, said)
    };
    let one = Item::One(Blueprint::one(BLOCKS.id("chest")));
    let to = Some(("ann".to_string(), one.clone()));
    assert_eq!(share(&one), (vec![None, to.clone(), to], vec!["Blueprint shared. It went to 2 players".to_string()]));
    assert_eq!(share(&Item::Book(Book::default())), (vec![None; 3], vec!["This blueprint can't be shared. That book is empty.".to_string()]));
    // another in the same breath goes to nobody, and it says so
    links[0].send(ToServer::SharePlan(one));
    s.tick();
    assert!(!drain(&links[1]).iter().any(|m| matches!(m, ToClient::SharedPlan { .. })));
    assert!(drain(&links[0]).iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "Not shared: too fast")));
}

/// A move whose pitch is no number is dropped whole, as one whose place is: the pitch goes to every other client.
#[test]
fn a_move_with_a_pitch_that_is_no_number_is_dropped() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: f32::NAN });
    s.tick();
    assert!(s.clients[0].player.pitch.is_finite());
}

/// A forged place far past the world, a number all the same, stops nothing: the server ticks on, for a survival player,
/// a creative one and a spectator.
#[test]
fn a_forged_far_place_does_not_stop_the_server() {
    let (mut s, links) = server_with(3);
    links[1].send(ToServer::Creative(true));
    links[2].send(ToServer::Chat("/playmode spectator".into()));
    s.tick();
    for far in [1e9, 1e19, 1e160, 1e300, f64::MAX] {
        for l in &links {
            l.send(ToServer::Move { pos: [far, -far, far], fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
            l.send(ToServer::Input(Input { mv: [1.0, 0.0], fwd: [1.0, 0.0, 0.0], ..Default::default() }));
        }
        for _ in 0..25 {
            s.tick();
        }
        assert!(s.clients.iter().all(|c| c.phys.pos.is_finite()), "{far}: {:?}", s.clients.iter().map(|c| c.phys.pos).collect::<Vec<_>>());
    }
}
