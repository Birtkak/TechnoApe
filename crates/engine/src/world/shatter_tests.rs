//! A body struck past its binding energy breaks (ADR 0340 4b): the plan's law, masses, momentum and cells, and the
//! break applied on a world, a client's and a rider's.
use super::*;
use crate::impact::{destroyer, disruption, impactor_kg, Strike};

const FEW: usize = 12;

fn world() -> World {
    World::new(768, 256, 7)
}

fn strike(w: &World) -> Strike {
    destroyer(w.bodies[0].radius)
}

fn plan(w: &World, s: &Strike) -> Option<Shatter> {
    w.plan_break(0, DVec3::Y * w.bodies[0].radius, s, DVec3::NEG_Y, 99, FEW)
}

#[test]
fn a_strike_just_past_the_threshold_breaks_and_one_just_short_does_not() {
    let w = world();
    let s = strike(&w);
    let d1 = disruption(w.mass(0), w.bodies[0].radius, impactor_kg(&s), 1.0, w.big_g());
    let v = (d1.q_rd / d1.q_r).sqrt();
    assert!(plan(&w, &Strike { speed: v * 0.99, ..s }).is_none(), "under Q_RD* it holds");
    assert!(plan(&w, &Strike { speed: v * 1.01, ..s }).is_some(), "past Q_RD* it breaks");
}

#[test]
fn the_masses_follow_the_law_and_add_up() {
    let w = world();
    let s = strike(&w);
    let p = plan(&w, &s).expect("the destroyer breaks it");
    let m_tot = w.mass(0) + impactor_kg(&s);
    let d = disruption(w.mass(0), w.bodies[0].radius, impactor_kg(&s), s.speed, w.big_g());
    let pieces: f64 = p.pieces.iter().map(|(_, f)| f.m).sum();
    assert!((p.mass - p.returned - d.lr * m_tot).abs() < 1e-9 * m_tot, "the body keeps the largest remnant and the bound dust");
    assert!((pieces + d.lr * m_tot + p.returned + p.lost.0 - m_tot).abs() < 1e-9 * m_tot, "every kg somewhere");
    assert!(!p.pieces.is_empty() && p.pieces.len() <= FEW && p.returned > 0.0 && p.lost.0 > 0.0, "{} pieces", p.pieces.len());
    // the biggest piece is far under the remnant, and the pieces fall in size roughly by the law
    assert!(p.pieces.iter().all(|(_, f)| f.m < 0.1 * p.mass));
}

#[test]
fn the_momentum_is_kept() {
    let w = world();
    let s = strike(&w);
    let p = plan(&w, &s).unwrap();
    let rot = w.pose(0, p.t).rot;
    let before = rot * DVec3::NEG_Y * (s.speed * impactor_kg(&s));
    let after = p.dv * p.mass + p.pieces.iter().map(|(_, f)| (f.v + p.dv) * f.m).sum::<DVec3>() + p.lost.1 * p.lost.0;
    assert!((after - before).length() < 1e-9 * before.length(), "{before} -> {after}");
    assert!(p.dv.length() > 0.0, "the body recoils");
}

#[test]
fn the_cells_divide_the_cap_and_share_one_warp() {
    let w = world();
    let p = plan(&w, &strike(&w)).unwrap();
    let cells: Vec<&Cell> = p.pieces.iter().map(|(f, _)| &f.cut.as_ref().unwrap().cell).collect();
    assert!(cells.iter().all(|c| c.noise_seed == p.cap.noise_seed && c.noise_amp == p.cap.noise_amp && c.valid()), "one warp for the break");
    let r = w.bodies[0].radius;
    let mut s = 12345u64;
    let mut roll = || {
        s = mix(s.wrapping_add(0x9e37_79b9_7f4a_7c15));
        (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    let (mut seen, mut outside) = (0, 0);
    for _ in 0..40_000 {
        let q = DVec3::new(roll(), roll(), roll()) * (r + 50.0);
        let n = cells.iter().filter(|c| c.inside(q)).count();
        assert!(n <= 1, "{q} in {n} pieces");
        if n == 1 {
            assert!(p.cap.inside(q), "{q}: a piece's cell outside the cap");
            seen += 1;
        } else if !p.cap.inside(q) {
            outside += 1;
        }
    }
    assert!(seen > 100 && outside > 100, "{seen} in pieces, {outside} out of the cap");
}

/// A break the world cannot take whole changes nothing (the review of 0a4f21d6: a piece refused after the cap was out
/// left the server and its clients apart), and `fit` makes one fit: the pieces past the room leave as the lost mass,
/// the mass and momentum kept, their names after the fragments made meanwhile.
#[test]
fn a_break_that_does_not_fit_changes_nothing_and_fits_when_fitted() {
    let mut w = world();
    let mut p = w.plan_break(0, DVec3::Y * w.bodies[0].radius, &strike(&w), DVec3::NEG_Y, 99, 4).unwrap();
    assert!(p.pieces.len() > 2);
    let (n0, m0) = (w.bodies.len(), w.mass(0));
    let mut bad = p.clone();
    bad.pieces.last_mut().unwrap().0.cut.as_mut().unwrap().far = 0.0;
    assert!(w.shatter(&bad).is_err());
    assert_eq!((w.bodies.len(), w.mass(0), w.bodies[0].removed().len()), (n0, m0, 0), "a refused break left a change");
    // a fragment made meanwhile, of the first piece's name, and room for two pieces
    w.add_fragment(crate::bodies::Fragment { name: p.pieces[0].0.name.clone(), from: 0, size: 8.0, orbit: (3.0, 0.0), cut: None }).unwrap();
    let momentum = |s: &Shatter| s.pieces.iter().map(|(_, f)| (f.v + s.dv) * f.m).sum::<DVec3>() + s.lost.1 * s.lost.0;
    let (mass, mom) = (p.pieces.iter().map(|x| x.1.m).sum::<f64>() + p.lost.0, momentum(&p));
    w.fit(&mut p, 2);
    assert_eq!(p.pieces.len(), 2);
    assert!((p.pieces.iter().map(|x| x.1.m).sum::<f64>() + p.lost.0 - mass).abs() < 1e-9 * mass);
    assert!((momentum(&p) - mom).length() < 1e-9 * mom.length());
    w.shatter(&p).unwrap();
    let mut names: Vec<String> = w.rows.iter().map(|r| r.name.clone()).collect();
    let n = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), n, "two bodies of one name");
}

#[test]
fn a_client_applying_the_break_ends_as_the_server() {
    let mut server = world();
    let p = server.plan_break(0, DVec3::Y * server.bodies[0].radius, &strike(&server), DVec3::NEG_Y, 99, 4).unwrap();
    let bytes = postcard::to_allocvec(&p).unwrap();
    let mut client = world();
    let range = server.shatter(&p).unwrap();
    let told: Shatter = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(client.shatter(&told).unwrap(), range.clone());
    assert_eq!(client.bodies.len(), server.bodies.len());
    assert_eq!(client.free_states(), server.free_states());
    assert_eq!(client.bodies[0].removed(), server.bodies[0].removed());
    for i in 0..client.bodies.len() {
        assert_eq!(client.mass(i), server.mass(i), "body {i}");
        assert_eq!(client.bodies[i].radius, server.bodies[i].radius, "body {i}");
    }
    assert!((server.mass(0) - p.mass).abs() < 1e-6 * p.mass);
    // the land does not jump: a piece's ground stands where its parent's was, in the inertial frame
    let (i, (f, _)) = (range.start, &p.pieces[0]);
    let c = f.cut.as_ref().unwrap();
    let q = c.t.inverse().translation;
    let x0 = server.pose(0, server.time).to_inertial(server.nominal(0), server.bodies[0].centre + q);
    let x1 = server.pose(i, server.time).to_inertial(server.nominal(i), server.bodies[i].centre);
    assert!((x0 - x1).length() < 1e-6, "{x0} {x1}");
    // and the two step on alike
    server.free_to(server.time + 5.0);
    client.free_to(client.time + 5.0);
    assert_eq!(client.free_states(), server.free_states());
}

#[test]
fn one_standing_in_a_cell_rides_its_piece() {
    let mut w = world();
    let p = w.plan_break(0, DVec3::Y * w.bodies[0].radius, &strike(&w), DVec3::NEG_Y, 99, 4).unwrap();
    let range = w.shatter(&p).unwrap();
    let q = p.pieces[1].0.cut.as_ref().unwrap().t.inverse().translation;
    let mut pos = w.bodies[0].centre + q;
    let mut vel = DVec3::new(0.0, 0.0, 1.0);
    let k = w.piece_at(&p, range.start, pos).expect("in a piece's cell");
    assert_eq!(k, range.start + 1);
    // high over the body, in an outer cell's cone perhaps, but on no piece
    let r = w.bodies[0].radius;
    let far = (0..p.pieces.len())
        .flat_map(|j| {
            let m = p.pieces[j].0.cut.as_ref().unwrap().t.inverse().translation;
            (1..200).map(move |s| m.normalize() * (r + 100.0 * s as f64) + (m - m.normalize() * m.length()))
        })
        .find(|x| x.length() > r + 5_000.0 && p.pieces.iter().any(|(f, _)| f.cut.as_ref().unwrap().cell.inside(*x)))
        .expect("an outer cell open outwards");
    assert_eq!(w.piece_at(&p, range.start, w.bodies[0].centre + far), None, "one far over the body rides nothing");
    let x = w.to_inertial(pos);
    w.ride(&mut pos, &mut vel, k);
    assert_eq!(w.frame_at(pos), k);
    assert!((w.to_inertial(pos) - x).length() < 1e-6, "handed over where it stood");
    assert!((vel - DVec3::new(0.0, 0.0, 1.0)).length() < 1e-9, "its motion over the ground kept");
    // the piece flies off and takes it along: its place on the piece stays, the body's falls behind
    let x_on_body = w.to_inertial(w.bodies[0].centre + q);
    w.time += 3.0;
    w.free_to(w.time);
    let rider = w.to_inertial(pos);
    assert!((rider - w.pose(k, w.time).to_inertial(w.nominal(k), w.bodies[k].centre)).length() < 1e-6);
    assert!((rider - w.to_inertial(w.bodies[0].centre + q)).length() > 100.0, "the piece left the body: {}", (rider - x_on_body).length());
}

/// A second break at the first one's site makes no piece of the land the first took away (the bug hunt's T3: its
/// pieces held the first cap's ground again, ores and all, and their masses counted its empty room).
#[test]
fn a_second_break_holds_none_of_the_first_ones_hole() {
    let mut w = world();
    let r = w.bodies[0].radius;
    let first = w.plan_break(0, DVec3::Y * r, &strike(&w), DVec3::NEG_Y, 99, FEW).unwrap();
    w.shatter(&first).unwrap();
    let second = w.plan_break(0, DVec3::Y * r, &strike(&w), DVec3::NEG_Y, 7, FEW).expect("the destroyer breaks it again");
    // points well inside the first hole (past both warps), on a lattice through it
    let (mut inside, mut held) = (0, 0);
    for x in -20..=20 {
        for y in 0..=40 {
            for z in -20..=20 {
                let q = DVec3::new(x as f64, y as f64, z as f64) * (r / 40.0);
                if q.length() > r || first.cap.margin(q) > -12.0 {
                    continue;
                }
                inside += 1;
                held += second.pieces.iter().any(|(f, _)| f.cut.as_ref().unwrap().cell.inside(q)) as usize;
            }
        }
    }
    println!("{} pieces of the second break, {held} of {inside} points of the first hole in one", second.pieces.len());
    assert!(inside > 100, "{inside} points in the first hole");
    assert_eq!(held, 0, "{held} points of the first hole in a piece of the second break");
}

/// A second break's ejecta are the law's share less what of its cap the first hole left empty (the review of T3: the
/// pieces' masses spread the hole's share over the ground there is): the body keeps it, every kg still somewhere.
#[test]
fn a_second_break_ejects_no_mass_of_the_first_ones_hole() {
    let mut w = world();
    let r = w.bodies[0].radius;
    let first = w.plan_break(0, DVec3::Y * r, &strike(&w), DVec3::NEG_Y, 99, FEW).unwrap();
    w.shatter(&first).unwrap();
    let s = strike(&w);
    let second = w.plan_break(0, DVec3::Y * r, &s, DVec3::NEG_Y, 7, FEW).expect("the destroyer breaks it again");
    let m_tot = w.mass(0) + impactor_kg(&s);
    let d = disruption(w.mass(0), r, impactor_kg(&s), s.speed, w.big_g());
    // the share of the second cap the first hole leaves as ground, on a lattice (the warps' few metres aside)
    let (mut cap, mut ground) = (0usize, 0usize);
    for x in -40..=40 {
        for y in -40..=40 {
            for z in -40..=40 {
                let q = DVec3::new(x as f64, y as f64, z as f64) * (r / 40.0);
                if q.length() <= r && second.cap.margin(q) <= 0.0 {
                    cap += 1;
                    ground += (first.cap.margin(q) > 0.0) as usize;
                }
            }
        }
    }
    let kept = ground as f64 / cap as f64;
    let ejecta = m_tot - (second.mass - second.returned);
    let share = ejecta / ((1.0 - d.lr) * m_tot);
    println!("the second cap {kept:.3} ground on the lattice, its ejecta {share:.3} of the law's");
    assert!(kept < 0.9, "a test of a cap the first hole takes some of: {kept:.3} ground");
    assert!((share - kept).abs() < 0.03, "ejecta {share:.3} of the law's share, the cap {kept:.3} ground");
    let pieces: f64 = second.pieces.iter().map(|(_, f)| f.m).sum();
    assert!((pieces + second.returned + second.lost.0 - ejecta).abs() < 1e-9 * m_tot, "every kg somewhere");
}

/// A break's seeds are distinct points however many points its cap holds (the review of T3: every 7919th repeated
/// where the count was a multiple of 7919, and two seeds at one point have no plane between them).
#[test]
fn a_breaks_seeds_are_distinct_points() {
    for (np, ns) in [(120_000, 24), (2 * 7919, 24), (7919, 40), (24, 24), (1, 1)] {
        let mut k = super::shatter::seed_points(np, ns);
        k.sort();
        k.dedup();
        assert_eq!(k.len(), ns, "{ns} seeds of {np} points");
    }
}

/// A break makes 3 to `PER_BREAK` (10) pieces (ADR 0370: fewer bodies to step and draw): the destroyer's at most 10,
/// a strike just past the threshold, whose law has no piece over `R_MIN`, still 3.
#[test]
fn a_break_makes_three_to_ten_pieces() {
    let w = world();
    let s = strike(&w);
    let at = |s: &Strike| w.plan_break(0, DVec3::Y * w.bodies[0].radius, s, DVec3::NEG_Y, 99, PER_BREAK).expect("it breaks").pieces.len();
    let d1 = disruption(w.mass(0), w.bodies[0].radius, impactor_kg(&s), 1.0, w.big_g());
    let just = Strike { speed: (d1.q_rd / d1.q_r).sqrt() * 1.01, ..s };
    let (big, small) = (at(&s), at(&just));
    assert!(PER_BREAK == 10 && (3..=10).contains(&big) && (3..=10).contains(&small), "{big} and {small} pieces");
}


/// A break reads its body's turning the short way (bugs/2026-12-05_04-31-22, "terra is leaving without luna"): on the
/// 8 km planet the poses half a second either side of the break came out as opposite quaternions, the turn of
/// 0.0035 rad read as 6.28, Terra spinning once a second, its pieces flung at km/s and Terra kicked 3,950 m/s. The
/// kick is the impactor's momentum over the masses and the ejecta's recoil: under 3 times the first.
#[test]
fn a_break_on_the_huge_planet_reads_its_turning_the_short_way() {
    let w = World::with_grid(12288, 3328, 7, None, None, 0.0, crate::world::GENERATION);
    let s = strike(&w);
    let p = w.plan_break(0, DVec3::Y * w.bodies[0].radius, &s, DVec3::NEG_Y, 99, PER_BREAK).unwrap();
    let push = s.speed * impactor_kg(&s) / (w.mass(0) + impactor_kg(&s));
    assert!(p.dv.length() < 3.0 * push, "Terra kicked {:.0} m/s, the impactor's momentum {push:.0} m/s", p.dv.length());
}
