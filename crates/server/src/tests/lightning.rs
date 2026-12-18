//! Lightning ([draft], `lightning`): what a strike meets and does.
use super::power::machines_at;
use super::*;
use engine::lightning::{rod, Hit};

/// The unit direction from the planet's centre through cell b.
fn dir_of(s: &Server, b: Block) -> DVec3 {
    (s.world.block_centre(b) - s.world.bodies[0].centre).normalize()
}

/// A column of `m` `k` cells tall on the ground at (di, dj) from `under` (a ground cell): its top.
fn column(s: &mut Server, under: Block, di: i32, dj: i32, k: i32, m: &str) -> Block {
    let b = &s.world.bodies[0];
    let (i, j) = (under.pos.x + di, under.pos.y + dj);
    let z = b.first_air(b.col_height(under.face, i, j));
    let cells: Vec<(Block, u16)> = (0..k).map(|h| (Block { pos: glam::IVec3::new(i, j, z + h), ..under }, BLOCKS.id(m))).collect();
    for &(c, id) in &cells {
        s.world.set_block(c, id);
    }
    cells.last().unwrap().0
}

/// A strike on a powered network trips its breaker: the bus bar beside the flywheels struck, the breaker on its network
/// trips, though the lamps draw far under its rating.
#[test]
fn a_strike_on_a_powered_network_trips_its_breaker() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "circuit breaker"), (2, 0, 0, "bus bar")];
    put.extend((0..4).map(|k| (3, k, 0, "electric lamp")));
    let b = machines_at(&mut s, &l[0], &put);
    // (the player, creative, away from it)
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(b[1]), BLOCKS.id("circuit breaker"), "holds before the strike");
    let mut changed = Vec::new();
    let hit = s.bolt_at(dir_of(&s, b[2]), &mut changed);
    assert!(matches!(hit, Some(Hit::Cell(c)) if b.contains(&c)), "{hit:?} struck a machine");
    assert_eq!(s.world.block(b[1]), BLOCKS.id("circuit breaker tripped"), "the surge tripped it");
    assert!(changed.contains(&(b[1], BLOCKS.id("circuit breaker tripped"))));
    assert!(s.events.iter().any(|e| matches!(e, Event::Strike { .. })), "the clients are told");
}

/// A grounded rod takes the strikes within its reach: a wooden tower struck alight without it, and with a 4 m rod mast on
/// the soil 6 m off nothing burns.
#[test]
fn a_grounded_rod_keeps_the_strikes_off_the_wood_near_it() {
    for with_rod in [false, true] {
        let (mut s, _l) = server_with(0);
        let (_, under) = on_land(&s);
        let wood = column(&mut s, under, 0, 0, 6, "planks");
        let mast = with_rod.then(|| column(&mut s, under, 6, 0, 4, "lightning rod"));
        let mut changed = Vec::new();
        let hit = s.bolt_at(dir_of(&s, wood), &mut changed);
        match mast {
            None => {
                assert_eq!(hit, Some(Hit::Cell(wood)));
                assert!(s.burning.get(wood).is_some(), "the struck planks burn");
            }
            Some(top) => {
                assert_eq!(s.world.block(top), rod());
                assert_eq!(hit, Some(Hit::Rod { top, grounded: true }));
                assert!(s.burning.is_empty(), "nothing burns");
            }
        }
    }
}

/// A player on a hilltop (a 10 m tower) is the tallest thing there and is struck: hurt, alive.
#[test]
fn a_player_standing_highest_is_struck_and_hurt() {
    let (mut s, l) = server_with(1);
    let (_, under) = on_land(&s);
    let top = column(&mut s, under, 0, 0, 10, "stone");
    let b0 = &s.world.bodies[0];
    let up = dir_of(&s, top);
    let feet = b0.centre + up * b0.layer_r(top.pos.z as f64 + 1.0);
    s.clients[0].phys.pos = feet;
    s.clients[0].creative = false;
    drain(&l[0]);
    let mut changed = Vec::new();
    let hit = s.bolt_at(dir_of(&s, Block { pos: top.pos + glam::IVec3::X * 3, ..top }), &mut changed);
    assert_eq!(hit, Some(Hit::Player(0)));
    let health = s.clients[0].vitals.health;
    assert!(health < engine::vitals::MAX && s.clients[0].vitals.dead.is_none(), "health {health}");
}

/// Storm cells over the whole planet, `m` columns a face edge.
fn storm(m: usize) -> Vec<engine::weather::Cell> {
    vec![engine::weather::encode(1.0, 20.0, [0.0; 2], 0.0, 10.0); 6 * m * m]
}

/// Two players standing together see each strike once: the schedule of both is the schedule of one, over every second of
/// ten minutes; two a column apart share most of theirs.
#[test]
fn players_close_together_get_each_strike_once() {
    use crate::lightning::schedule;
    let sky = storm(16);
    let d = DVec3::new(1.0, 0.1, 0.05).normalize();
    let near = DVec3::new(1.0, 0.1 + 1.6 / 16.0, 0.05).normalize();
    let (mut one, mut two, mut apart) = (0, 0, 0);
    for t in 0..600 {
        let (a, b) = (t as f64, t as f64 + 1.0);
        let s1 = schedule(&sky, 16, 7, &[d], a, b);
        let s2 = schedule(&sky, 16, 7, &[d, d], a, b);
        assert_eq!(s1, s2, "second {t}");
        (one, two) = (one + s1.len(), two + s2.len());
        apart += schedule(&sky, 16, 7, &[d, near], a, b).len();
    }
    assert!(one > 10 && one == two, "{one} {two}");
    let alone = (0..600).map(|t| schedule(&sky, 16, 7, &[near], t as f64, t as f64 + 1.0).len()).sum::<usize>();
    assert!(apart >= one.max(alone) && apart < one + alone, "one {one}, the other alone {alone}, together {apart}");
}

/// A tick strikes `MOST_A_TICK` at most, the earliest of its span.
#[test]
fn a_tick_strikes_at_most_its_cap_the_earliest_first() {
    use crate::lightning::{schedule, MOST_A_TICK};
    let sky = storm(16);
    let d = DVec3::new(1.0, 0.1, 0.05).normalize();
    let mut all = engine::lightning::strikes(&sky, 16, 7, d, 1.0, 0.0, 3600.0, engine::lightning::WITHIN);
    assert!(all.len() > MOST_A_TICK);
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let got = schedule(&sky, 16, 7, &[d], 0.0, 3600.0);
    assert_eq!(got, all.iter().take(MOST_A_TICK).map(|s| s.1).collect::<Vec<_>>());
}

/// Struck sand on land fuses to glass (a fulgurite); sand on the seabed under the sea does not: the strike meets the water.
#[test]
fn sand_fuses_to_glass_on_land_and_never_on_the_seabed() {
    let (mut s, _l) = server_with(0);
    let (_, under) = on_land(&s);
    let top = column(&mut s, under, 0, 0, 6, "sand");
    let mut changed = Vec::new();
    assert_eq!(s.bolt_at(dir_of(&s, top), &mut changed), Some(Hit::Cell(top)));
    assert_eq!(s.world.block(top), BLOCKS.id("glass"), "a fulgurite");
    // out at sea, 8 m deep or more for 40 m round
    let w = &s.world;
    let depth = |d: DVec3| {
        let bed = w.block_centre(w.air_over_ground(0, d));
        w.water_surface(bed).map_or(-1.0, |r| r - (bed - w.bodies[0].centre).length())
    };
    let radius = w.bodies[0].radius;
    let d = (0..20000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 20000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| {
            let side = d.any_orthonormal_vector() * (34.0 / radius);
            depth(d) > 4.0 && [side, -side, d.cross(side), -d.cross(side)].iter().all(|&o| depth((d + o).normalize()) > 1.0)
        })
        .unwrap_or_else(|| panic!("a deep sea: {:.1} m the deepest", (0..2000).map(|k| depth(DVec3::new(k as f64 - 1000.0, 300.0, 1.0).normalize())).fold(-9.0, f64::max)));
    let bed = s.world.air_over_ground(0, d);
    let bed = Block { pos: bed.pos - glam::IVec3::Z, ..bed };
    s.world.set_block(bed, BLOCKS.id("sand"));
    let hit = s.bolt_at(dir_of(&s, bed), &mut changed);
    assert!(matches!(hit, Some(Hit::Water(w)) if w.pos.z > bed.pos.z + 3), "{hit:?}: the sea's surface");
    assert_eq!(s.world.block(bed), BLOCKS.id("sand"), "no glass on the seabed");
    assert!(s.burning.is_empty());
}
