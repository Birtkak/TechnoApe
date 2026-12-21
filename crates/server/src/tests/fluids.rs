use super::*;

/// Reeds standing in water are cut (ADR 0147): the fibre arrives and the water in and around the cell is
/// as it was, nothing woken.
#[test]
fn reeds_in_water_are_cut_and_the_water_is_unchanged() {
    use engine::clutter::CLUTTER;
    // reeds grow only in wetland, rare on the small planet: every face's fresh water columns (asked first:
    // cheap), seed after seed
    let (mut s, l, at) = (1..40)
        .find_map(|seed| {
            beside_in(seed, |s| {
                let w = &s.world;
                let b = &w.bodies[0];
                let n = b.n;
                // (not on a face's edge: `around` below asks the eight columns about it by the face's own numbers)
                (0..6u8)
                    .flat_map(|f| (1..n - 1).flat_map(move |i| (1..n - 1).map(move |j| (f, i, j))))
                    .filter(|&(f, i, j)| b.water_at(f, i, j).is_some_and(|w| w.1 != engine::liquid::SEA))
                    .find_map(|(f, i, j)| {
                        let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
                        let (z, _, _) = engine::clutter::ground_under(b, &tile, f, i, j, engine::clutter::WADE)?;
                        let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
                        let th = engine::clutter::thing_at(w, at, 0.0, engine::clutter::VEGETATION[2], false, |_, _| true)?;
                        (CLUTTER[th.row].wades && b.water_at(f, i, j).is_some_and(|w| (z as f64) < w.0)).then_some(at)
                    })
            })
        })
        .expect("reeds in water");
    // the water in and around the cell, as the game sees it: a stored column's surface, else generation's
    let around = |s: &Server| {
        use engine::liquid::Ground;
        let w = &s.world;
        let g = engine::world::Solid::at(&w.bodies, &w.edits, &w.sky, w.time);
        let mut v = Vec::new();
        for (di, dj) in (-1..=1).flat_map(|a| (-1..=1).map(move |c| (a, c))) {
            let c = engine::world::World::col(Block { pos: at.pos + glam::IVec3::new(di, dj, 0), ..at });
            let (lo, hi) = g.generated(c);
            v.push(match w.water.column(c) {
                Some(mut n) => n.find(|n| n.water > 0).map(|n| n.surface()),
                None => (lo < hi).then_some(hi),
            });
        }
        (v, w.water.counted())
    };
    let (before, awake) = (around(&s), s.world.water.awake());
    assert!(before.0[4].is_some(), "water over the reeds' cell");
    let (fibre, n) = CLUTTER[engine::clutter::thing_at(&s.world, at, 0.0, engine::clutter::VEGETATION[2], false, |_, _| true).unwrap().row].item().unwrap();
    assert_eq!(take_once(&mut s, &l, 1, at), (true, true), "the reeds are cut");
    assert_eq!(fallen(&s, fibre), n as u32, "on the ground, not in the slots");
    assert_eq!(around(&s), before, "the water in and around the cell is as it was");
    assert!(s.world.water.awake() <= awake, "nothing woken: {} awake, {awake} before", s.world.water.awake());
}

/// A bucket scoops a block of sea and pours it back; creative water is counted as made. Through save and load no unit
/// appears or vanishes (the ledger stays 0). Bug (the developer, 2026-12-09): water poured from high on a tree's side
/// landed at once; it now lands after the fall's real time, sqrt(2h/g), and the ledger holds in the air.
#[test]
fn water_poured_high_up_lands_after_its_fall() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let floor = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(under_of(floor), BLOCKS.id("stone"));
    let h = 6;
    for dz in 0..=h + 1 {
        s.world.set_block(Block { pos: floor.pos + glam::IVec3::Z * dz, ..floor }, AIR);
    }
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack { payload: engine::liquid::U as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    s.tick();
    let (ledger, had) = (s.water_ledger(), s.world.water.counted());
    let at = Block { pos: floor.pos + glam::IVec3::Z * h, ..floor };
    l.send(ToServer::Bucket { seq: 1, at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }), "poured");
    assert_eq!(s.clients[0].slots[k].map(|t| t.item), ITEMS.named("bucket"), "the bucket empty at once");
    let fall = (2.0 * h as f64 / engine::phys::G).sqrt();
    let mut landed = None;
    for t in 1..60 {
        assert_eq!(s.water_ledger(), ledger, "the ledger holds at tick {t}");
        if landed.is_none() && s.world.water.counted() != had {
            landed = Some(t as f64 / engine::net::TICK_HZ);
        }
        s.tick();
    }
    let landed = landed.expect("it lands");
    assert!((landed - fall).abs() < 0.15, "landed after {landed} s, a fall of {h} m takes {fall} s");
}

#[test]
fn the_bucket_carries_water_and_none_is_lost() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    // a spot over 2 m of sea
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) < sea - 2.0)
        .expect("the planet has sea");
    let at = s.world.block_at(b.centre + d * (sea - 0.25));
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (b.centre + d * (sea + 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // (survival scoops into a bucket in hand, ADR 0217)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    l.send(ToServer::Bucket { seq: 1, at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("water bucket"));
    assert!(got.iter().any(|m| matches!(m, ToClient::Water(v) if !v.is_empty())), "the scoop is sent");
    assert_eq!(s.water_ledger(), 0);
    // a second scoop fills nothing: the bucket is full
    l.send(ToServer::Bucket { seq: 2, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: false }));
    for _ in 0..100 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    // a spectator's bucket does nothing (the server checks every scoop of a held right click, 2026-12-09)
    s.clients[0].spectator = true;
    l.send(ToServer::Bucket { seq: 20, at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 20, ok: false }), "a spectator pours nothing");
    s.clients[0].spectator = false;
    l.send(ToServer::Bucket { seq: 3, at, fill: false });
    l.send(ToServer::Creative(true));
    s.tick();
    // creative with a copper bucket in hand: the bucket's own rule, scooped into it (bugs/2026-11-29_15-13-57)
    l.send(ToServer::Bucket { seq: 6, at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 3, ok: true }) && got.contains(&ToClient::Done { seq: 6, ok: true }), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("water bucket"), "creative fills the bucket in hand");
    // the client is told: it does not predict the bucket's swap (review of the branch)
    assert!(got.iter().any(|m| matches!(m, ToClient::Inventory { .. })), "creative's filled bucket is sent: {got:?}");
    l.send(ToServer::Bucket { seq: 7, at, fill: false });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 7, ok: true }) && got.iter().any(|m| matches!(m, ToClient::Inventory { .. })), "{got:?}");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item), ITEMS.named("bucket"));
    // creative's bucket tool, no bucket in hand: the `/fluid` chosen, made from nothing
    empty_hands(&mut s, 0);
    l.send(ToServer::Bucket { seq: 4, at, fill: false });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 4, ok: true }));
    assert_eq!((s.clients[0].water, s.made), (0, U));
    // stored while it moves: a save and a load keep it
    assert!(s.world.water.stored() > 0);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.hash() == s.hash(), back.water_ledger()), (false, 0), "players differ, water does not");
    assert_eq!(back.world.water.all(), s.world.water.all());
    for _ in 0..200 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    // far out of reach: refused
    l.send(ToServer::Bucket { seq: 5, at: s.world.block_at(b.centre - d * sea), fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: false }));
    // settled level with the sea again: forgotten, what it brought booked to the sea
    assert_eq!((s.world.water.stored(), s.world.water.sea_extra), (0, U));
}

/// Thin water is scooped too (bugs/2026-11-30_18-39-32): a film a few centimetres deep fills the bucket part way; a
/// part-full bucket takes more until it holds a block (a cubic metre, 1000 mB). No unit appears or vanishes.
#[test]
fn a_bucket_takes_thin_water_and_tops_up_to_a_block() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let dry = (0..4000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .unwrap();
    let top = s.world.air_over_ground(0, dry);
    // two pits a block deep and a column wide, apart
    let pits: Vec<Block> = [0, 3].into_iter().map(|i| Block { pos: top.pos + glam::IVec3::new(i, 0, -1), ..top }).collect();
    for &p in &pits {
        s.world.set_block(p, 0);
        s.world.regap(p);
    }
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    // a film in each pit: an eighth of a block, and three quarters
    let made = U / 8 + 3 * U / 4;
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour(&g, World::col(pits[0]), pits[0].pos.z, U / 8));
        assert!(water.pour(&g, World::col(pits[1]), pits[1].pos.z, 3 * U / 4));
    }
    s.made += made;
    for _ in 0..20 {
        s.tick();
    }
    let payload = |s: &Server| s.clients[0].slots[s.clients[0].hand as usize].map(|st| (st.item, st.payload));
    let full = ITEMS.named("water bucket").unwrap();
    l.send(ToServer::Bucket { seq: 1, at: pits[0], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }), "the film is scooped");
    assert_eq!(payload(&s), Some((full, (U / 8) as u64)));
    l.send(ToServer::Bucket { seq: 2, at: pits[1], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: true }), "a bucket part full takes more");
    assert_eq!(payload(&s), Some((full, made as u64)));
    assert_eq!(s.water_ledger(), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a full bucket /give made holds none: it scoops as an empty one would, and no bucket appears or vanishes
    // (the review: it was booked as an empty one used up)
    empty_hands(&mut s, 0);
    l.send(ToServer::Chat("/give water bucket 1".into()));
    s.tick();
    {
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        assert!(water.pour(&g, World::col(pits[0]), pits[0].pos.z, U / 4));
    }
    s.made += U / 4;
    l.send(ToServer::Bucket { seq: 3, at: pits[0], fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    assert_eq!(payload(&s), Some((full, (U / 4) as u64)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Real buckets (ADR 0217, bug 2026-11-25_20-17-58): a copper bucket in hand takes a block of sea water and pours it on
/// land, into the liquid sim; no unit or item appears or vanishes. Copper melts in lava (1085 C; lava pours at 1150 C);
/// steel carries it [draft].
#[test]
fn a_copper_bucket_carries_a_block_of_water_and_refuses_lava() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let dirs = |want: &dyn Fn(f64) -> bool| {
        (0..4000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .find(|&d| want(b.height(d)))
            .unwrap()
    };
    let wet = dirs(&|h| h < sea - 2.0);
    let at = s.world.block_at(b.centre + wet * (sea - 0.25));
    let (bucket, full) = (ITEMS.named("bucket").unwrap(), ITEMS.named("water bucket").unwrap());
    let hand = |s: &Server| s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.item);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (b.centre + wet * (sea + 1.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    empty_hands(&mut s, 0);
    // no bucket in hand: nothing scooped
    l.send(ToServer::Bucket { seq: 1, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: false }));
    l.send(ToServer::Chat("/give bucket 1".into()));
    s.tick();
    assert_eq!(hand(&s), Some(bucket));
    let water0 = s.world.water.counted();
    l.send(ToServer::Bucket { seq: 2, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: true }));
    assert_eq!((hand(&s), s.clients[0].water), (Some(full), 0), "the bucket in hand is full");
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize].map(|st| st.payload), Some(U as u64), "a block of water in it");
    assert_eq!(s.world.water.counted(), water0 - U, "a block of water left the sea");
    assert_eq!(s.water_ledger(), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a full one scoops no more
    l.send(ToServer::Bucket { seq: 3, at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: false }));
    // poured on land, in a pit: the water is there, the bucket empty again
    let dry = dirs(&|h| h > sea + 3.0);
    let top = s.world.air_over_ground(0, dry);
    // (two pits a column wide, apart: a block poured stays a block in its column)
    for (di, dj, dz) in [0, 3].into_iter().flat_map(|i| [(i, 0, 1), (i, 0, 2)]) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let pit = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Bucket { seq: 4, at: pit, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 4, ok: true }));
    assert_eq!(hand(&s), Some(bucket));
    assert!(s.world.water.stored() > 0, "the water is in the pit's columns");
    for _ in 0..100 {
        s.tick();
        assert_eq!(s.water_ledger(), 0);
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // and taken back up from the pit: a block of it, as it went in
    l.send(ToServer::Bucket { seq: 5, at: pit, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: true }));
    assert_eq!(hand(&s), Some(full));
    l.send(ToServer::Bucket { seq: 6, at: pit, fill: false });
    s.tick();
    drain(l);
    // lava in the pit: the copper bucket refuses it, and says why
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    s.tick();
    let over = Block { pos: pit.pos + glam::IVec3::new(3, 0, 0), ..pit };
    // (creative's tool pours from an empty hand: the copper bucket in hand keeps its own rule)
    let k = s.clients[0].hand;
    let free = (0..9u8).find(|&j| s.clients[0].slots[j as usize].is_none()).unwrap();
    l.send(ToServer::Hand(free));
    l.send(ToServer::Bucket { seq: 7, at: over, fill: false });
    l.send(ToServer::Hand(k));
    l.send(ToServer::Creative(false));
    s.tick();
    let col = World::col(over);
    let g = engine::world::Solid::at(&s.world.bodies, &s.world.edits, &s.world.sky, s.world.time);
    let z = (0..3).map(|dz| over.pos.z + dz).find(|&z| s.world.water.kind_at(&g, col, z as f64 + 0.5) == Some(lava));
    let lava_at = Block { pos: glam::IVec3::new(over.pos.x, over.pos.y, z.expect("lava in the pit")), ..over };
    drain(l);
    l.send(ToServer::Bucket { seq: 8, at: lava_at, fill: true });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 8, ok: false }), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("melted"))), "{got:?}");
    // ([draft] any liquid: the lava there is hotter than copper melts, so the copper bucket is gone and the lava stays)
    assert_eq!(hand(&s), None, "the copper bucket melted in the lava");
    let g = engine::world::Solid::at(&s.world.bodies, &s.world.edits, &s.world.sky, s.world.time);
    assert_eq!(s.world.water.kind_at(&g, col, lava_at.pos.z as f64 + 0.5), Some(lava), "the lava stays");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a steel bucket (steel melts at 1480 C) takes it, the lava and its heat in its payload, and pours it back
    let steel = ITEMS.named("steel bucket").unwrap();
    l.send(ToServer::Chat("/give steel_bucket 1".into()));
    s.tick();
    l.send(ToServer::Bucket { seq: 80, at: lava_at, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 80, ok: true }));
    let held = s.clients[0].slots[s.clients[0].hand as usize].unwrap();
    let (kind, units, heat) = ITEMS.held_fluid(held).expect("lava in the steel bucket");
    assert!(held.item == steel && kind == lava && units > 0 && heat > 1085.0, "{held:?} {heat}");
    l.send(ToServer::Bucket { seq: 81, at: lava_at, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 81, ok: true }));
    assert_eq!(s.clients[0].slots[s.clients[0].hand as usize], Some(Stack::new(steel, 1)), "empty again");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(bucket, 1));
    *s.item_made.entry(steel).or_default() -= 1;
    *s.item_made.entry(bucket).or_default() += 1;
    // a full one thrown onto creative's grid: its water is booked as removed, the ledger holds (the review)
    l.send(ToServer::Bucket { seq: 9, at: pit, fill: true });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 9, ok: true }));
    assert_eq!(hand(&s), Some(full));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Items { seq: 10, from: (Holder::Ape, s.clients[0].hand as u16), to: (Holder::Grid, 0), n: 1 });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 10, ok: true }));
    assert_eq!(hand(&s), None);
    assert_eq!(s.water_ledger(), 0, "the thrown bucket's water is booked");
    // a full bucket holding nothing (/give, creative's grid) pours nothing and is an empty bucket again
    l.send(ToServer::Creative(false));
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(full, 1));
    *s.item_made.entry(full).or_default() += 1;
    l.send(ToServer::Bucket { seq: 11, at: pit, fill: false });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 11, ok: true }));
    assert_eq!(hand(&s), Some(bucket));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(s.water_ledger(), 0);
}

/// Creative's bucket pours lava (`/fluid lava`) on land: a client told over the wire (postcard) holds the very units
/// the server does; a save and load keep it, water's ledger untouched.
#[test]
fn lava_poured_on_land_reaches_the_client_and_the_save() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    // a pit 3 x 3 and two deep, so the lava comes to rest (on a slope it creeps on for minutes)
    let top = s.world.air_over_ground(0, d);
    for (di, dj, dz) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    for seq in 1..=3 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    let mut client = engine::liquid::Liquids::default();
    let hear = |client: &mut engine::liquid::Liquids, got: Vec<ToClient>| {
        for m in got {
            let bytes = postcard::to_allocvec(&m).unwrap();
            if let ToClient::Water(v) = postcard::from_bytes::<ToClient>(&bytes).unwrap() {
                for (t, cols) in &v {
                    client.set_tile(*t, cols);
                }
            }
        }
    };
    s.tick();
    let got = drain(l);
    assert!((1..=3).all(|seq| got.contains(&ToClient::Done { seq, ok: true })), "{got:?}");
    hear(&mut client, got);
    assert_eq!(s.world.water.counted_of(lava), 3 * U);
    // until it lies still and the client has heard the last of it
    for _ in 0..2000 {
        s.tick();
        hear(&mut client, drain(l));
        if s.world.water.awake() == 0 && client.all() == s.world.water.all() {
            break;
        }
    }
    assert_eq!(s.world.water.awake(), 0, "the lava settles");
    // (its thinnest edge may have crusted over already: the heat steps a twentieth of the nodes a tick, so some come
    // before the second is out)
    let (held, froze) = (s.world.water.counted_of(lava), s.world.water.froze.get(&lava).copied().unwrap_or(0));
    assert_eq!((client.all(), client.counted_of(lava)), (s.world.water.all(), held), "the client holds what the server does");
    assert_eq!((held + froze, s.water_ledger(), s.world.water.counted()), (3 * U, 0, 0), "water's ledger is untouched");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.all(), back.world.water.counted_of(lava)), (s.world.water.all(), held), "the save keeps the lava");
}

/// Oil poured on water in a pit lies on it, and the client and the save hold the two layers (liquids.md step 4); then
/// lava poured in boils water off: the clients hear of the steam (an `Event::Boil`), basalt is set through the edits,
/// and water's ledger, its steam counted, holds through a save.
#[test]
fn oil_on_water_reaches_the_client_and_lava_into_it_makes_basalt_and_steam() {
    let (mut s, links) = server_of(1, engine::world::GENERATION);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    let top = s.world.air_over_ground(0, d);
    for (di, dj, dz) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -2), ..top };
    let fluids = engine::fluids::FLUIDS.now();
    let (oil, lava) = (fluids.kind("oil").unwrap(), fluids.kind("lava").unwrap());
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    for seq in 1..=9 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    l.send(ToServer::Chat("/fluid oil".into()));
    l.send(ToServer::Bucket { seq: 10, at, fill: false });
    let mut client = engine::liquid::Liquids::default();
    let mut events: Vec<engine::events::Event> = Vec::new();
    let mut hear = |client: &mut engine::liquid::Liquids, got: Vec<ToClient>| {
        for m in got {
            let bytes = postcard::to_allocvec(&m).unwrap();
            match postcard::from_bytes::<ToClient>(&bytes).unwrap() {
                ToClient::Water(v) => v.iter().for_each(|(t, cols)| client.set_tile(*t, cols)),
                ToClient::Events(v) => events.extend(v),
                _ => {}
            }
        }
    };
    s.tick();
    let got = drain(l);
    assert!((1..=10).all(|seq| got.contains(&ToClient::Done { seq, ok: true })), "{got:?}");
    hear(&mut client, got);
    for _ in 0..3000 {
        s.tick();
        hear(&mut client, drain(l));
        if s.world.water.awake() == 0 && client.all() == s.world.water.all() {
            break;
        }
    }
    let two = |w: &engine::liquid::Liquids| w.all().iter().filter(|(_, g)| g.len() > 1).count();
    assert!(two(&s.world.water) > 0, "a gap of oil on water: {:?}", s.world.water.all());
    assert_eq!((client.all(), client.counted_of(oil)), (s.world.water.all(), U), "the client holds both layers as the server does");
    assert_eq!((s.world.water.counted_of(oil), s.water_ledger()), (U, 0));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.water.all(), back.world.water.counted_of(oil)), (s.world.water.all(), U), "the save keeps the layers");
    // lava into the pool
    l.send(ToServer::Chat("/fluid lava".into()));
    l.send(ToServer::Bucket { seq: 11, at, fill: false });
    let basalt = engine::blocks::BLOCKS.id("basalt");
    for _ in 0..5 * TICK_HZ as usize {
        s.tick();
        hear(&mut client, drain(l));
    }
    let boiled = s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    assert!(boiled > 0 && events.iter().any(|e| matches!(e, engine::events::Event::Boil { .. })), "steam: {boiled} units, the client told");
    assert!(s.gas.made[engine::gas::H2O] > 0, "the steam into the near gas (ADR 0332)");
    assert!(events.iter().any(|e| matches!(e, engine::events::Event::Edit { now, .. } if *now == basalt)), "basalt through the edits");
    assert_eq!(s.water_ledger(), 0, "water's ledger, its steam counted");
    assert_eq!(s.world.water.counted_of(lava) + s.world.water.froze.get(&lava).copied().unwrap_or(0), U, "lava's");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((back.water_ledger(), back.world.water.vapour.clone()), (0, s.world.water.vapour.clone()), "the steam booked through the save");
}

/// The water tiles a client lacks, found from the cells near it, are the old scan over every tile's:
/// on a random set of tiles, versions, places and what each client has.
#[test]
fn water_wanted_from_near_cells_equals_the_scan_of_every_tile() {
    let (mut s, _links) = server_with(0);
    let mut r = 12345u64;
    let mut rnd = |n: u64| {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (r >> 33) % n
    };
    for t in 0..20 {
        s.tick = t;
        let cols: Vec<Col> = (0..200).map(|_| Col::new(0, rnd(6) as u8, rnd(256) as i32, rnd(256) as i32)).collect();
        s.water_changed(&cols);
    }
    let all: Vec<(Col, (u64, DVec3))> = s.tiles.iter().map(|(t, v)| (*t, *v)).collect();
    for _ in 0..50 {
        let (_, (_, at)) = all[rnd(all.len() as u64) as usize];
        let me = at + DVec3::new(rnd(200) as f64, rnd(200) as f64, rnd(200) as f64) - DVec3::splat(100.0);
        let have: FxMap<Col, u64> = all.iter().filter_map(|(t, _)| (rnd(3) == 0).then_some(*t)).collect::<Vec<_>>().into_iter().map(|t| (t, rnd(22))).collect();
        // the old scan: every tile, nearest first
        let mut old: Vec<(u64, Col)> = all
            .iter()
            .filter(|(t, (v, _))| have.get(t).is_none_or(|s| s < v))
            .map(|(t, (_, at))| ((at.distance(me) * 16.0) as u64, *t))
            .filter(|(d, _)| (*d as f64) < WATER_RANGE * 16.0)
            .collect();
        old.sort_unstable();
        assert!(!old.is_empty());
        assert_eq!(wanted(&s.tiles, &s.near, me, &have), old);
    }
}

/// An eruption's lava 138 m from a player looking at the volcano reached the server's world and never the client
/// (F9 2026-11-26_14-53-31: smoke and sound, no lava): fluid is sent as far as an eruption is watched from.
#[test]
fn fluid_a_few_hundred_metres_off_is_sent() {
    let (mut s, _links) = server_with(0);
    let t = Col::new(0, 2, 100, 100);
    s.water_changed(&[t]);
    let at = s.tiles[&t.tile()].1;
    let up = at.normalize();
    let side = up.cross(DVec3::X).normalize();
    for (d, h) in [(130.0, 80.0), (180.0, 120.0)] {
        let me = at + side * d + up * h;
        assert!(wanted(&s.tiles, &s.near, me, &FxMap::default()).iter().any(|w| w.1 == t.tile()), "a tile {d} m off and {h} m under is sent");
    }
}

/// A still view (`still_water`, client's `flow=0`): the water lies as it was however long a load took (the lake view
/// varied 1.7 to 2 % of its pixels run to run); it moves again once off.
#[test]
fn still_water_lies_as_it_was() {
    let (mut s, _links) = server_with(1);
    flood(&mut s, 6);
    let before = s.world.water.all();
    s.still_water = true;
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.world.water.all() == before, "the water moved under still_water");
    s.still_water = false;
    for _ in 0..40 {
        s.tick();
    }
    assert!(s.world.water.all() != before, "the water stayed with still_water off");
}

/// A still view sends no wind sea either: the sea's rest state was laid on a worker over a few ticks, so a view's
/// sea showed waves or none by how long its load took (the coast view, 11.6 % of its pixels from run to run).
#[test]
fn still_water_sends_no_wind_sea() {
    let (tx, rx) = channel();
    let mut s = banded(rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.still_water = true;
    for _ in 0..=2 * FAR_TICKS + FAR_TICKS / 2 {
        s.tick();
    }
    assert!(!drain(&c).iter().any(|m| matches!(m, ToClient::Waves { .. })), "a wind sea was sent under still_water");
}

/// Stored fluid past WATER_RANGE is seen from afar (far water): a player 1 km over the lava they poured gets its coarse
/// copy, 4 x 4 columns a cell at the surface, and the tile is taken back; it comes again on the way down.
#[test]
fn far_lava_is_sent_as_a_coarse_copy_and_the_whole_tile_comes_back_near() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies.clone();
    let b = &b[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = (0..2000)
        .map(|k| {
            let z = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let t = k as f64 * 2.4;
            DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
        })
        .find(|&d| b.height(d) > sea + 3.0)
        .expect("the planet has land");
    // a pit 6 x 6 and one deep: it holds a whole cell of 4 x 4 columns wherever it lies
    let top = s.world.air_over_ground(0, d);
    for (di, dj) in (-3..=2).flat_map(|i| (-3..=2).map(move |j| (i, j))) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -1), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let at = Block { pos: top.pos + glam::IVec3::new(0, 0, -1), ..top };
    let lava = engine::fluids::FLUIDS.kind("lava").unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: s.world.block_centre(top).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/fluid lava".into()));
    for seq in 1..=18 {
        l.send(ToServer::Bucket { seq, at, fill: false });
    }
    for _ in 0..3000 {
        s.tick();
        drain(l);
        if s.world.water.awake() == 0 {
            break;
        }
    }
    s.tick();
    drain(l);
    let lit: Vec<Col> = s.world.water.all().iter().map(|w| w.0.tile()).collect();
    assert!(!lit.is_empty() && lit.iter().all(|t| s.water_seen(0).contains(t)), "the client holds the lava's tiles");
    let near = s.clients[0].player.pos;
    let up = DVec3::from_array(near).normalize();
    l.send(ToServer::Move { pos: (DVec3::from_array(near) + up * 1000.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let mut far: Vec<(Col, Vec<(u8, f32, u8)>)> = Vec::new();
    for _ in 0..=2 * FAR_TICKS {
        s.tick();
        far.extend(drain(l).into_iter().filter_map(|m| if let ToClient::FarWater(v) = m { Some(v) } else { None }).flatten());
    }
    let cells: Vec<(u8, f32, u8)> = far.iter().filter(|f| lit.contains(&f.0)).flat_map(|f| f.1.clone()).collect();
    assert!(!cells.is_empty(), "the far copy holds the lava: {far:?}");
    let z = at.pos.z as f32;
    assert!(cells.iter().all(|c| c.2 == lava && c.1 > z && c.1 < z + 1.0), "at the lava's surface, in the pit's layer {z}: {cells:?}");
    assert!(lit.iter().all(|t| !s.water_seen(0).contains(t)), "the whole tiles are taken back");
    l.send(ToServer::Move { pos: near, fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..5 {
        s.tick();
        drain(l);
    }
    assert!(lit.iter().all(|t| s.water_seen(0).contains(t)), "near again, the whole tiles come back");
}

/// Far water's cost (`cargo test --profile play -p server far_water_cost -- --ignored --nocapture`): one `send_far`
/// round to a client 1 km over 1,536 far tiles of a flood (every tile of the small planet, a third of their columns wet) (first round: every copy built; then: nothing new), and
/// the bytes.
#[test]
#[ignore]
fn far_water_cost() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Move { pos: (pole * 10.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let g_cols: Vec<Col> = (0..1536i32).flat_map(|k| { let t = Col::new(0, (k % 6) as u8, (k / 6) % 16, (k / 96) % 16); (0..TILE * TILE).step_by(3).map(move |m| Col::new(0, t.face(), t.i() * TILE + m % TILE, t.j() * TILE + m / TILE)) }).collect();
    for &c in &g_cols {
        let floor = engine::liquid::Ground::gaps(&s.world.ground(), c).last().unwrap().0;
        s.world.water.set_column(&(c, vec![(floor, engine::liquid::OPEN, U / 2)]));
    }
    s.water_changed(&g_cols);
    for round in 0..4 {
        let t = std::time::Instant::now();
        s.send_far();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let bytes: usize = drain(l).iter().map(|m| postcard::to_allocvec(m).unwrap().len()).sum();
        let (t, mut ticks, mut most) = (std::time::Instant::now(), 0, 0.0f64);
        while !s.far_queue.is_empty() {
            let b = std::time::Instant::now();
            s.build_far();
            (ticks, most) = (ticks + 1, most.max(b.elapsed().as_secs_f64() * 1e3));
        }
        eprintln!("round {round}: send {ms:.2} ms, {bytes} bytes; then {ticks} ticks' build_far, the longest {most:.2} ms, {:.1} ms in all", t.elapsed().as_secs_f64() * 1e3);
    }
}

/// The wind sea (ADR 0255): a baked world's open sea carries waves from the air's wind from the first second (field
/// spun up to its rest state), the same on two servers of one tick sequence; clients get nearby cells quantised (Hs in
/// 4 cm, peak period in 0.1 s, direction in 256ths of a turn). On `banded`'s map, under the forces (ADR 0264) the air
/// is near calm (1.1 m/s at most, 1.2 m/s under the wind the viscosity takes), so there is no sea at all.
#[test]
fn the_wind_sea_is_sent_to_the_clients_near_it() {
    let (tx, rx) = channel();
    let mut s = banded(rx);
    let mut t = banded(channel().1);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    // past its rest state's laying, to a round's sending tick: the sea steps every WAVE_TICKS, so it stands as sent
    // (the rest state lands at its tick only if done: both wait for theirs, so both land at the same tick)
    let done = |x: &Server| x.seas.iter().flat_map(|q| &q.spin).all(|(j, ..)| j.is_finished());
    for _ in 0..=2 * FAR_TICKS + FAR_TICKS / 2 {
        while !done(&s) || !done(&t) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        s.tick();
        t.tick();
    }
    let w = s.seas.iter().find(|s| s.body == 0).and_then(|s| s.waves.as_ref()).expect("the planet has a sea and air");
    assert!(w.e.iter().any(|&e| e > 0.0), "the wind made a sea");
    assert_eq!((w.e.clone(), w.d.clone()), (t.seas[0].waves.as_ref().unwrap().e.clone(), t.seas[0].waves.as_ref().unwrap().d.clone()), "deterministic");
    let sent: Vec<(u32, [u8; 3])> = drain(&c).into_iter().filter_map(|m| if let ToClient::Waves { body: 0, cells, .. } = m { Some(cells) } else { None }).flatten().collect();
    // (this small planet's air makes a sea of a centimetre or two: under Hs's 4 cm step, but its period shows it)
    assert!(sent.iter().any(|c| c.1[1] > 0), "a client is sent the sea near it: {} cells", sent.len());
    // what the client last heard of each cell is the field now, to within the threshold it is sent past
    let told: std::collections::BTreeMap<u32, [u8; 3]> = sent.iter().copied().collect();
    for (id, q) in &told {
        let k = w.cells.iter().position(|c| c == id).expect("a sea cell");
        assert!(!engine::waves::Waves::moved(*q, w.sent(k)), "cell {id}: told {q:?}, now {:?}", w.sent(k));
    }
}

/// The near gas's lava found once a second (ADR 0257): a live crater's lake beside a player is its own square of
/// columns, the same surfaces as asking every column of the lake (the reference here), which for 50 players held
/// a tick 220 to 410 ms once a second (`run=sim`, 2026-11-28).
#[test]
fn lava_near_a_player_is_the_lakes_columns_within_reach() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let b = s.world.bodies[0].clone();
    let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake").clone();
    let (lake, (i, j)) = (c.lake.unwrap(), c.lake_cols[c.lake_cols.len() / 2]);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let stand = s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake + 2) });
    s.clients[0].phys.pos = stand;
    let found: std::collections::BTreeSet<(i32, i32, i32)> = s.lava_near().iter().map(|(c, z, _)| (c.i(), c.j(), *z)).collect();
    let g = s.world.ground();
    let want: std::collections::BTreeSet<(i32, i32, i32)> = c
        .lake_cols
        .iter()
        .filter(|&&(i, j)| {
            let near = (s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake) }) - stand).length() < 24.0;
            near && engine::liquid::Ground::gaps(&g, engine::liquid::Col::new(0, c.face, i, j)).iter().any(|&(f, top)| lake >= f && lake < top)
        })
        .map(|&(i, j)| (i, j, lake))
        .collect();
    assert!(want.len() > 100, "a lake round the player: {}", want.len());
    assert_eq!(found, want);
}

/// The water on a block in the sea in bugs/2026-11-30_18-37-16's save (and 18-32-47's): what the columns there hold, and
/// whether it runs off. `cargo test -p server --profile play --lib probe_bug_water -- --ignored --nocapture` with the
/// map in saves/bakes.
#[test]
#[ignore]
fn probe_bug_water() {
    let dir = std::env::var("BUG").unwrap_or("../../bugs/2026-11-30_18-37-16".into());
    let (f, i, j) = (4u8, 6826, 11779);
    let (f, i, j) = (std::env::var("F").map_or(f, |v| v.parse().unwrap()), std::env::var("I").map_or(i, |v| v.parse().unwrap()), std::env::var("J").map_or(j, |v| v.parse().unwrap()));
    let bytes = std::fs::read(format!("{dir}/world.sav")).unwrap();
    let mut s = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
    let show = |s: &Server, t: &str| {
        for dj in -2..=2 {
            for di in -2..=2 {
                let c = engine::liquid::Col::new(0, f, i + di, j + dj);
                if let Some(ns) = s.world.water.column(c) {
                    let v: Vec<_> = ns.filter(|n| n.water > 0).map(|n| (n.floor, n.ceil, n.water, n.kind)).collect();
                    if !v.is_empty() {
                        println!("{t} ({di},{dj}): {v:?}");
                    }
                }
            }
        }
    };
    show(&s, "load");
    if let Ok(r) = std::env::var("SCAN") {
        // thin water standing over a lower neighbour, within r columns, now and after 10 s of ticks
        let r: i32 = r.parse().unwrap();
        let scan = |s: &Server, t: &str| {
            let mut n = 0;
            for dj in -r..=r {
                for di in -r..=r {
                    let c = engine::liquid::Col::new(0, f, i + di, j + dj);
                    let Some(ns) = s.world.water.column(c) else { continue };
                    for x in ns.filter(|x| x.water > 0 && x.water < 2 * engine::liquid::MIN) {
                        let low = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(a, b)| s.world.water.column(engine::liquid::Col::new(0, f, i + di + a, j + dj + b)).is_some_and(|mut m| m.any(|y| y.floor < x.floor && y.surface() < x.floor as i64 * U)));
                        if low {
                            n += 1;
                            if n <= 12 {
                                println!("{t} film ({di},{dj}) floor {} water {}", x.floor, x.water);
                            }
                        }
                    }
                }
            }
            println!("{t}: {n} films over an edge");
        };
        scan(&s, "load");
        for _ in 0..200 {
            s.tick();
        }
        scan(&s, "10 s");
        return;
    }
    for _ in 0..200 {
        s.tick();
    }
    show(&s, "10 s");
    // dug out, the sea settled, and set back block by block as a player places them (WAIT ticks apart)
    let wait: usize = std::env::var("WAIT").map_or(4, |v| v.parse().unwrap());
    let b = |z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
    let (m6, m7) = (s.world.block(b(3006)), s.world.block(b(3007)));
    println!("pillar blocks {m6} {m7}");
    for z in [3007, 3006] {
        s.world.set_block(b(z), 0);
        s.world.regap(b(z));
    }
    for _ in 0..400 {
        s.tick();
    }
    show(&s, "dug");
    for (z, m) in [(3006, m6), (3007, m7)] {
        s.world.set_block(b(z), m);
        s.world.regap(b(z));
        for _ in 0..wait {
            s.tick();
        }
    }
    show(&s, "placed");
    for _ in 0..200 {
        s.tick();
    }
    show(&s, "placed 10 s");
}

/// ADR 0337: gas let out beside a player is sent to it once a second, each cell's excess over the air at rest: what
/// the 3D gas overlay draws.
#[test]
fn gas_beside_a_player_is_sent_for_the_overlay() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = b.first_air(b.col_height(f, i + 2, j));
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, b.first_air(b.col_height(f, i, j))) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = Block { body: 0, face: f, pos: glam::IVec3::new(i + 2, j, top) };
    s.gas_due.push((at, engine::gas::CO2, 2.0, 300.0));
    for _ in 0..(2 * TICK_HZ as usize) {
        s.tick();
    }
    let sent = drain(l).into_iter().filter_map(|m| if let ToClient::Gas(v) = m { Some(v) } else { None }).next_back().expect("the gas sent");
    let co2: f32 = sent.iter().map(|c| c.1[engine::gas::CO2]).sum();
    eprintln!("{} cells in the store, {} sent, {co2} kg of CO2 in them", s.gas.len(), sent.len());
    assert!(co2 > 0.5 && sent.iter().all(|c| engine::gas::seen(&c.1, c.2).is_some()), "the CO2 beside the player: {co2} kg in {} cells", sent.len());
    let (lo, hi) = sent.iter().fold((f32::MAX, 0.0f32), |a, c| (a.0.min(c.3), a.1.max(c.3)));
    eprintln!("pressures sent: {lo} to {hi} Pa");
    // (a cell the release's wave all but empties holds a thousandth of its air)
    assert!(lo > 0.0 && (9e4..5e5).contains(&hi), "each with its pressure: {lo} to {hi} Pa");
    assert!(sent.len() < 2000, "not the release's pressure wave: {} cells", sent.len());
}

/// bugs/2026-12-09_19-36-03: steam from lava meeting the sea far from every player made gas cells all over the
/// planet each tick, and the store's step grew to seconds a tick (the dev laser barely dug, the camera jittered).
/// Gas let out farther than `gas::KEEP` from every player is given to the air at rest: no cell is made.
#[test]
fn gas_let_out_far_from_every_player_makes_no_cell() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    l.send(ToServer::hello("ape".into()));
    let stand = s.world.block_centre(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, b.first_air(b.col_height(f, i, j))) });
    l.send(ToServer::Move { pos: stand.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let far = Block { body: 0, face: f, pos: glam::IVec3::new(i + 60, j, b.first_air(b.col_height(f, i + 60, j))) };
    s.gas_due.push((far, engine::gas::CO2, 2.0, 300.0));
    s.tick();
    assert_eq!(s.gas.len(), 0, "a cell made {} m from the player", s.world.block_centre(far).distance(stand));
}

/// A wind sea's rest state laid slower than its tick (a busy PC: 7 s on the 8 km planet, 2026-12-15) never holds the
/// tick: it lands at the first wave step after it is done.
#[test]
fn a_slow_wind_sea_never_holds_the_tick() {
    let mut s = banded(channel().1);
    while s.seas.iter().all(|x| x.spin.is_none()) {
        s.tick();
    }
    let sea = s.seas.iter_mut().find(|x| x.spin.is_some()).unwrap();
    let (job, at, cells) = sea.spin.take().unwrap();
    let w = job.join().unwrap();
    sea.spin = Some((std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(3)); w }), at, cells));
    s.tick = at + WAVE_SPIN_LAG + cells / WAVE_SPIN_CELLS;
    let t0 = std::time::Instant::now();
    s.step_waves();
    assert!(t0.elapsed().as_secs_f64() < 1.0, "the tick waited {:.1} s for the sea", t0.elapsed().as_secs_f64());
    assert!(s.seas.iter().any(|x| x.spin.is_some()), "not landed before it is done");
    while !s.seas.iter().flat_map(|x| &x.spin).all(|(j, ..)| j.is_finished()) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    s.step_waves();
    assert!(s.seas.iter().all(|x| x.spin.is_none()) && s.seas.iter().any(|x| x.waves.is_some()), "landed once done");
}
