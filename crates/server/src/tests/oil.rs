//! [draft] Oil (`server::oil`): the derrick drills into a field and pumps its crude while powered; the refinery column splits it.
use super::*;
use engine::furnace::{Furnace, IN, OUT, OUT2, OUT3};

/// A derrick on the ground over a lens of oil-bearing limestone `w` by `w`, 8 m under it in limestone, `wheels` charged flywheels beside
/// it, the player by it. Its cell and the lens's cells.
fn field(s: &mut Server, l: &Link<ToServer, ToClient>, w: i32, wheels: usize) -> (Block, Vec<Block>) {
    let (pole, under) = on_land(s);
    let at = |x: i32, y: i32, z: i32| Block { pos: under.pos + glam::IVec3::new(x + 3, y, z), ..under };
    let mut lens = Vec::new();
    for x in -w..=w {
        for y in -w..=w {
            for z in -10..0 {
                let oil = z == -8 && x.abs() <= w / 2 && y.abs() <= w / 2;
                s.world.set_block(at(x, y, z), BLOCKS.id(if oil { "oil-bearing limestone" } else { "limestone" }));
                if oil {
                    lens.push(at(x, y, z));
                }
            }
        }
    }
    let mut put = vec![(at(0, 0, 0), BLOCKS.id("oil derrick"))];
    put.extend([(1, 0), (0, 1), (-1, 0)].iter().take(wheels).map(|&(x, y)| (at(x, y, 0), BLOCKS.id("electric flywheel"))));
    for &(b, m) in &put {
        s.world.set_block(b, m);
    }
    s.note_power(&put);
    s.note_instruments(&put);
    s.restore_charges(&put[1..].iter().map(|p| (p.0, 9.0e6)).collect::<Vec<_>>());
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    (at(0, 0, 0), lens)
}

/// A derrick bores its well down to the field and pumps crude into its tank while powered, its rate falling as the field drains (the
/// rock it drained turned to limestone); an empty bucket used on it comes away a crude oil bucket; with no power it neither bores nor
/// pumps.
#[test]
fn a_derrick_on_a_field_pumps_crude_while_powered_and_stops_without() {
    let (mut s, l) = server_with(1);
    let (d, lens) = field(&mut s, &l[0], 8, 2);
    wait(&mut s, 30.0);
    assert_eq!(s.bore(d), 7, "bored down to the field: {}", s.derrick_panel(d));
    let pumped = |s: &mut Server, secs: f32| {
        let was = s.crude(key(d));
        wait(s, secs);
        s.crude(key(d)) - was
    };
    let early = pumped(&mut s, 60.0);
    // (81 cells in reach of its 256: about a third of its full rate)
    let full = crate::oil::PUMP * 60.0;
    assert!(early > 0.25 * full && early < 0.4 * full, "{early} units a minute of {full}: {}", s.derrick_panel(d));
    // drained, the rock nearest the well is limestone, the well's foot casing; with less left it pumps slower
    let drained = lens.iter().filter(|c| s.world.block(**c) == BLOCKS.id("limestone")).count();
    assert!(drained >= 1 && s.world.block(Block { pos: d.pos - glam::IVec3::Z * 8, ..d }) == BLOCKS.id("well casing"), "{drained}");
    let left: Vec<Block> = lens.iter().copied().filter(|c| s.world.block(*c) == BLOCKS.id("oil-bearing limestone")).collect();
    for c in &left[..left.len() - 20] {
        s.world.set_block(*c, BLOCKS.id("limestone"));
    }
    s.oil.field.clear();
    let late = pumped(&mut s, 60.0);
    assert!(late > 0.0 && late < 0.5 * early, "{late} against {early}");
    // an empty bucket in hand used on it
    s.clients[0].slots = items::ape();
    let hand = s.clients[0].hand as usize;
    s.clients[0].slots[hand] = Some(Stack::new(ITEMS.named("bucket").unwrap(), 1));
    s.ins.tanks.entry(key(d)).or_default()[0] = 2.0 * U as f64;
    l[0].send(ToServer::Use(d));
    wait(&mut s, 0.2);
    assert_eq!(s.clients[0].slots[hand].map(|st| st.item), ITEMS.named("crude oil bucket"), "{:?}", s.clients[0].slots[hand]);
    // a derrick with no power: no well, no crude
    let (mut s, l) = server_with(1);
    let (d, _) = field(&mut s, &l[0], 4, 0);
    wait(&mut s, 30.0);
    assert!(s.bore(d) == 0 && s.crude(key(d)) == 0.0, "{}", s.derrick_panel(d));
}

/// The refinery column, formed of its interface under five column sections and powered at its sections, splits a crude oil bucket into
/// naphtha, diesel and heavy residue and gives the bucket back; short of power it stands warm and splits nothing.
#[test]
fn the_refinery_column_splits_crude_while_heated() {
    let run = |wheels: i32| {
        let (mut s, l) = server_with(1);
        let p = engine::multiblocks::MULTIBLOCKS.named("refinery column").unwrap();
        let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(c, _)| (c.x, c.y, c.z, if c == glam::IVec3::ZERO { "refinery column interface" } else { "column section" })).collect();
        put.extend((0..wheels).map(|k| (0, if k % 2 == 0 { 1 } else { -1 }, 1 + k / 2, "electric flywheel")));
        let b = super::power::machines_at(&mut s, &l[0], &put);
        let mut changed = vec![(b[0], BLOCKS.id("refinery column interface"))];
        s.boilers(&mut changed);
        s.note_power(&changed);
        assert_eq!(s.world.block(b[0]), BLOCKS.id("refinery column"), "formed");
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack { payload: U as u64, ..Stack::new(ITEMS.named("crude oil bucket").unwrap(), 1) });
        s.furnaces.insert(key(b[0]), f);
        wait(&mut s, 120.0);
        s.furnaces.get(&key(b[0])).cloned().unwrap_or_default()
    };
    let on = run(4);
    let got = |f: &Furnace, k: usize| f.slots[k].map(|st| (ITEMS.name(st.item).to_string(), st.n));
    assert_eq!([got(&on, OUT), got(&on, OUT2), got(&on, OUT3)], [Some(("naphtha".into(), 1)), Some(("diesel".into(), 1)), Some(("heavy residue".into(), 1))], "{on:?}");
    assert_eq!(on.slots[IN].map(|st| st.item), ITEMS.named("bucket"), "the bucket back");
    let off = run(0);
    assert!(off.slots[OUT].is_none() && off.heat < 350.0, "no power: {off:?}");
}
