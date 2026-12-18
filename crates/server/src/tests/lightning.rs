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
