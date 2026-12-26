//! ADR 0648 Jupiter's moons: the belts and the suit against them, the flux mast, the ice borer.
use super::power::machines_at;
use super::*;
use engine::items::{self, Stack, ITEMS};

/// A server of a small new world with one player stood on `moon`'s ground, 2 m clear of it.
pub(super) fn on_moon(moon: &str) -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::Chat("/creative".into()));
    c.send(ToServer::Chat(format!("/goto {moon}")));
    let v = engine::bodies::find(moon).unwrap();
    let t0 = std::time::Instant::now();
    while !s.world.loaded(v) {
        assert!(t0.elapsed().as_secs() < 120, "{moon} never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    c.send(ToServer::Input(Input::default()));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), v, "on {moon}");
    s.clients[0].vitals.health = engine::vitals::MAX;
    (s, c)
}

/// The lowest cell of air over the highest ground within 12 m of the player's column, open to the sky: nothing on these small worlds' hills over it.
pub(super) fn open_ground(s: &Server) -> Block {
    let here = s.world.block_at(s.clients[0].phys.pos);
    let b = &s.world.bodies[here.body as usize];
    let near = |x: i32, y: i32| (x, y, b.first_air(b.col_height(here.face, x, y)));
    let (x, y, z) = (-12..=12).flat_map(|i| (-12..=12).map(move |j| (here.pos.x + i, here.pos.y + j))).filter(|&(x, y)| (0..b.n).contains(&x) && (0..b.n).contains(&y)).map(|(x, y)| near(x, y)).max_by_key(|c| c.2).unwrap();
    Block { pos: glam::IVec3::new(x, y, z), ..here }
}

/// On Io the belts give hundreds of times the plain sky's dose and say so once; the belt suit keeps most of it off; Callisto lies outside them.
#[test]
fn io_burns_a_space_suit_through_and_not_a_belt_suit() {
    let (mut s, c) = on_moon("io");
    s.clients[0].creative = false;
    let b = open_ground(&s);
    s.clients[0].phys.pos = s.world.block_centre(b);
    let rate = |s: &mut Server, suit: &str| {
        s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack::new(ITEMS.named(suit).unwrap(), 1));
        for _ in 0..30 {
            s.clients[0].vitals.health = engine::vitals::MAX;
            s.tick();
        }
        s.clients[0].rad_rate * engine::sky::DAY
    };
    let (thin, thick) = (rate(&mut s, "space suit"), rate(&mut s, "belt suit"));
    let told = drain(&c).into_iter().filter(|m| m.told().is_some_and(|t| t.contains("Deadly radiation here"))).count();
    println!("Io, mSv a day: {thin:.0} in a space suit, {thick:.0} in a belt suit; told {told} times");
    assert!(thin > 2000.0 && thick < 0.15 * thin, "{thin} {thick}");
    assert_eq!(told, 1);
    let (mut s, _c) = on_moon("callisto");
    s.clients[0].creative = false;
    let b = open_ground(&s);
    s.clients[0].phys.pos = s.world.block_centre(b);
    assert!(rate(&mut s, "space suit") < 400.0);
}

/// The mast makes its watts on Io under the open sky, none under a roof, none at home.
#[test]
fn a_flux_mast_gives_power_by_its_giant_and_open_sky() {
    for (moon, roofed, share) in [(Some("io"), false, 0.8..1.01), (Some("io"), true, 0.0..0.001), (None, false, 0.0..0.001)] {
        let (mut s, b) = match moon {
            Some(m) => { let (s, _c) = on_moon(m); let b = open_ground(&s); (s, b) }
            None => { let (mut s, l) = server_with(1); let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "flux mast")])[0]; (s, b) }
        };
        if roofed {
            s.world.set_block(Block { pos: b.pos + glam::IVec3::Z * 3, ..b }, BLOCKS.id("stone"));
        }
        let got = s.mast(b);
        assert!(share.contains(&got), "{moon:?} roofed {roofed}: {got}");
        let why = if roofed { Some(engine::factory::Why::Roofed) } else if moon.is_none() { Some(engine::factory::Why::NoField) } else { None };
        assert_eq!(s.mast_lacks(b), why, "{moon:?} roofed {roofed}");
        // a roof put over it later counts from its next look on
        if moon.is_some() && !roofed {
            s.world.set_block(Block { pos: b.pos + glam::IVec3::Z * 3, ..b }, BLOCKS.id("stone"));
            assert_eq!(s.mast(b), got, "held between two looks");
            s.tick += 11 * TICK_HZ as u64;
            assert_eq!(s.mast(b), 0.0, "and looked at again");
        }
    }
}

/// What a mast's look costs, and what a tick reads of it between two looks.
#[test]
#[ignore]
fn cost_of_the_masts() {
    let (mut s, _c) = on_moon("io");
    let b = open_ground(&s);
    let mut time = |held: bool| {
        let t0 = std::time::Instant::now();
        for _ in 0..1000 {
            if !held {
                s.elec.masts.clear();
            }
            std::hint::black_box(s.mast(b));
        }
        t0.elapsed().as_secs_f64() * 1e3
    };
    println!("a flux mast: {:.1} us a look, {:.3} us held", time(false), time(true));
}

/// The borer goes down through ice alone, into the chest behind it, and leaves rock and what was built standing.
#[test]
fn an_ice_borer_melts_down_through_ice_and_leaves_rock() {
    let (mut s, l) = server_with(1);
    let mut put = vec![(0, 0, 0, "ice borer 2"), (1, 0, 0, "chest")];
    put.extend([(0, 1, 0, "electric flywheel"), (0, 2, 0, "electric flywheel"), (0, 3, 0, "electric flywheel"), (0, 4, 0, "electric flywheel")]);
    put.extend([(-1, 0, 0, "hard ice"), (-2, 1, 0, "brown ice"), (-3, -1, 0, "ice"), (-1, -1, 0, "stone"), (-4, 0, 0, "ice")]);
    let b = machines_at(&mut s, &l[0], &put);
    let w: Vec<(Block, f64)> = b[2..6].iter().map(|b| (*b, 9.0e7)).collect();
    s.restore_charges(&w);
    wait(&mut s, 12.0);
    let at = |k: usize| BLOCKS.get(s.world.block(b[k])).unwrap().name.clone();
    assert_eq!([6, 7, 8, 9, 10].map(at), ["air", "air", "air", "stone", "ice"], "ice in its three by three alone");
    let ice = s.chests.get(&key(b[1])).map_or(0, |c| c.iter().flatten().map(|t| t.n).sum::<u16>());
    assert!(ice >= 3, "into the chest behind: {ice}");
}
