//! Titan's seas, waves and floods in a world, and the boat on them: one bake for all (a second or so).
use super::tests::titans;
use super::*;
use crate::blocks::{AIR, BLOCKS};
use crate::boat;
use crate::rover::{Drive, Stick};
use crate::world::{Block, Body, Gen, Key, World, CS};
use crate::{phys, swell};

const T: usize = 1;

/// A world whose moon is Titan at her size.
fn world() -> World {
    let mut w = World::new(256, 64, 7);
    let c = w.bodies[T].centre;
    let mut b = Body::new(c, 4864, 1).with_map(std::sync::Arc::new(titans(1)));
    b.interior.surface_g = 1.35;
    b.air = true;
    *w.body_mut(T) = b;
    w
}

/// The world's time at the height of valley `k`'s first flood.
fn flooded(w: &mut World, k: usize) -> f64 {
    let f = flood(1, w.valleys(T)[k].with, 0.0);
    w.time = f.start + RISE_S + 20.0;
    f.high
}

/// A dry valley says when it floods next: right then it does.
#[test]
fn a_valley_says_when_it_floods() {
    let mut w = world();
    for t in (0..20_000).step_by(700) {
        w.time = t as f64;
        let s = w.flood_in(T, 0).unwrap();
        assert!(s > 0.0 && s < 2.0 * EVERY_S, "{t}: {s}");
        w.time = t as f64 + s - 1.0;
        assert_eq!(w.flood_now(T, 0).unwrap().phase(w.time), Phase::Gathers, "{t}");
        w.time += 2.0;
        assert_eq!(w.flood_now(T, 0).unwrap().phase(w.time), Phase::Rises, "{t}");
    }
}

/// Directions on straight lines out of `d`, `step` m apart, by line.
fn round(w: &World, d: DVec3, step: f64, n: usize) -> Vec<Vec<DVec3>> {
    let (a, b) = d.any_orthonormal_pair();
    (0..32).map(|k| {
        let t = k as f64 / 32.0 * std::f64::consts::TAU;
        (0..n).map(|s| (d + (a * t.cos() + b * t.sin()) * (s as f64 * step / w.bodies[T].radius)).normalize()).collect()
    }).collect()
}

#[test]
fn seas_heave_valleys_flood_and_a_boat_rides_both() {
    let mut w = world();
    let (c, level) = (w.bodies[T].centre, w.bodies[T].lakes.expect("lakes").0);
    let rest = w.bodies[T].layer_r(level);
    let at = |d: DVec3, h: f64| c + d * (rest + h);

    // the waves: off the shore of the greatest sea they stand metres high, by its beach not at all, and what is in them is the engine's own surface
    let shore = DVec3::from_array(w.bodies[T].map().unwrap().spawn);
    let field = w.bodies[T].swell().unwrap().clone();
    let share = |w: &World, d: DVec3| { let (f, i, j) = w.bodies[T].locate(d); field.share(f, i, j) };
    let open = round(&w, shore, 24.0, 50).into_iter().flatten().max_by(|a, b| share(&w, *a).total_cmp(&share(&w, *b))).unwrap();
    println!("open sea {:.0} m off the beach, share {:.2}", open.distance(shore) * rest, share(&w, open));
    assert!(share(&w, open) > 0.95 && w.swell_at(T, shore) == 0.0);
    w.time = (0..400).map(|k| k as f64 * 60.0).max_by(|a, b| swell::strength(1, *a).total_cmp(&swell::strength(1, *b))).unwrap();
    let t0 = w.time;
    let mut tops = (0.0f64, 0.0f64);
    for s in 0..240 {
        w.time = t0 + s as f64 * 0.5;
        let h = w.swell_at(T, open);
        tops = (tops.0.min(h), tops.1.max(h));
        assert_eq!(w.fluid_surface(at(open, h + 0.2)), None);
        let (r, _) = w.fluid_surface(at(open, h - 0.2)).expect("in the wave");
        assert!((r - rest - h).abs() < 1e-3);
    }
    println!("waves from {:.1} to {:.1} m", tops.0, tops.1);
    assert!(tops.0 < -1.5 && tops.1 > 1.5);

    // the boat: put down out there it keeps to the waves at full speed, and comes to no harm
    let sail = |w: &mut World, d: &mut Drive, s: Stick, secs: f64| {
        let (mut off, mut struck) = (0.0f64, 0.0f64);
        for _ in 0..(secs * 60.0) as usize {
            w.time += 1.0 / 60.0;
            struck = struck.max(boat::step(w, d, s, 1.0 / 60.0).1);
            let p = d.pos - c;
            if let Some((r, _)) = w.fluid_surface(c + p.normalize() * (p.length() - 1.0)) {
                off = off.max((r - p.length() - 0.35).abs());
            }
        }
        (off, struck)
    };
    w.time = t0;
    let mut d = boat::put(&w, at(open, -0.5), open.any_orthonormal_vector()).expect("room at sea");
    assert!(boat::put(&w, c + shore * (w.bodies[T].height(shore) + 1.5), DVec3::X).is_none(), "not on the beach");
    let ahead = Stick { go: 1.0, ..Default::default() };
    let was = d.pos;
    let (off, struck) = sail(&mut w, &mut d, ahead, 12.0);
    println!("sailed {:.0} m, off the surface by {off:.2} m, {:.1} m/s", d.pos.distance(was), d.speed());
    assert!(d.speed() > 0.95 * boat::FAST && off < 0.5 && struck == 0.0 && d.sound());
    // it comes round with the rudder, and stops
    let nose = d.fwd;
    sail(&mut w, &mut d, Stick { left: 1.0, ..ahead }, 3.0);
    assert!(nose.cross(d.fwd).dot(phys::up(&w, d.pos)) > 0.8, "to the left");
    sail(&mut w, &mut d, Stick { brake: true, ..Default::default() }, 8.0);
    assert!(d.speed().abs() < 0.2);
    // run at the beach it comes to a stand at its edge, near enough to step off, and gets off again
    d.fwd = phys::tangent(shore - (d.pos - c).normalize(), phys::up(&w, d.pos), d.fwd);
    for _ in 0..240 {
        d.fwd = phys::tangent(shore - (d.pos - c).normalize(), phys::up(&w, d.pos), d.fwd);
        sail(&mut w, &mut d, ahead, 1.0);
        if d.on || d.vel.length() < 0.3 {
            break;
        }
    }
    let nose = (d.pos - c + d.fwd * (boat::LONG + 1.0)).normalize();
    assert!(d.on || w.bodies[T].height(nose) > rest - 1.0, "it stopped {:.0} m off, over ground at {:.1}", nose.distance(shore) * rest, w.bodies[T].height(nose) - rest);
    let was = d.pos;
    sail(&mut w, &mut d, Stick { go: -1.0, ..Default::default() }, 15.0);
    println!("backed {:.0} m off the beach", d.pos.distance(was));
    assert!(!d.on && d.pos.distance(was) > 8.0);

    // a flood: over the low bank of the longest valley, away from its mouth, dry before
    let k = 0;
    w.time = 0.0;
    let v = w.valleys(T)[k].clone();
    let bank = |w: &World| {
        let mut all: Vec<DVec3> = round(w, v.mid, 5.0, 60).into_iter().flatten().filter(|d| w.valley_of(T, *d) == Some(k) && v.share(*d, rest) > 0.99).collect();
        all.sort_by(|a, b| w.bodies[T].height(*a).total_cmp(&w.bodies[T].height(*b)));
        all.into_iter().find(|d| w.bodies[T].height(*d) > rest + 1.0).expect("a low bank")
    };
    let bank = bank(&w);
    let cell = w.air_over_ground(T, bank);
    let feet = w.block_centre(cell);
    let ground = w.bodies[T].height(bank) - rest;
    println!("a bank {ground:.1} m over the river; valley of {:.0} m", v.reach);
    assert!(w.fluid_surface(feet).is_none() && !w.washes(cell));
    let high = flooded(&mut w, k);
    let (r, kind) = w.fluid_surface(feet).expect("under the flood");
    assert!((r - rest - high).abs() < 0.05 && Some(kind) == crate::fluids::FLUIDS.kind("methane"));
    assert!(w.washes(cell));
    // a machine in the way of it is washed, one on stilts over it and one walled in are not; nor is a hollow under the ground wet
    let up = |b: Block, n: i32| Block { pos: b.pos + IVec3::Z * n, ..b };
    assert!(!w.washes(up(cell, high.ceil() as i32 + 1)));
    for z in 1..5 {
        w.set_block(up(cell, -z), if z == 3 { AIR } else { BLOCKS.id("stone") });
    }
    assert!(w.fluid_surface(w.block_centre(up(cell, -3))).is_none(), "a shut hollow stays dry");
    w.set_block(up(cell, -1), AIR);
    w.set_block(up(cell, -2), AIR);
    assert!(w.fluid_surface(w.block_centre(up(cell, -3))).is_some(), "an open pit fills");
    // it has no step anywhere: from the middle of the valley to the open sea the surface runs on
    let mut worst = 0.0f64;
    for line in round(&w, v.mouths[0], 1.0, 400) {
        let wet: Vec<Option<f64>> = line.iter().map(|d| {
            let top = w.heave(T, *d);
            (w.bodies[T].height(*d) < rest + top - 0.5).then_some(top)
        }).collect();
        wet.windows(2).filter_map(|p| Some((p[0]? - p[1]?).abs())).for_each(|s| worst = worst.max(s));
    }
    println!("steepest {worst:.2} m a metre");
    assert!(worst < 0.35, "{worst}");
    // it rains there while it gathers, and the drawn quads reach over the bank
    w.time = flood(1, v.with, 0.0).start - 5.0;
    assert!(crate::methane::rain(&w, feet) > 0.9);
    let key = Key { body: T as u16, face: cell.face, level: 0, pos: IVec3::new(cell.pos.x.div_euclid(CS), cell.pos.y.div_euclid(CS), (level as i32).div_euclid(CS)) };
    let quads = crate::world::lake_quads(&w.bodies[T], key, &[], &Gen::Solid);
    let (x, y) = ((cell.pos.x - key.pos.x * CS) as u32, (cell.pos.y - key.pos.y * CS) as u32);
    let over = quads.iter().find(|q| (q[0] & 63..=(q[0] & 63) + (q[0] >> 18 & 31)).contains(&x) && (q[0] >> 6 & 63..=(q[0] >> 6 & 63) + (q[0] >> 23 & 31)).contains(&y)).expect("the bank's quad");
    assert_eq!((over[1] >> 24 & 63, over[1] >> 30 & 1), (k as u32 + 1, 1), "of its valley, and drawn while it floods alone");
    // none of it where somebody had built before the map marked it
    w.quiet.insert(T as u16, w.valleys(T).iter().filter(|o| o.with == v.with).map(|o| o.mouths[0].to_array()).collect());
    flooded(&mut w, k);
    assert!(w.fluid_surface(feet).is_none() && w.valley_at(feet).is_none());
}
