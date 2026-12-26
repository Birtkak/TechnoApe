//! How harsh each world is, by numbers: a table to judge the worlds by (`cargo test -p engine --lib how_harsh -- --ignored --nocapture`).
use crate::items::ITEMS;
use crate::vents::Kind;
use crate::vitals::suit_power_draw;
use crate::world::{Block, World, GENERATION};
use glam::DVec3;

/// A line a world: its air, the coldest and hottest ground of a day, the minutes a space suit's battery lasts in the cold of night and any but a mirror suit lets its
/// wearer stand in the heat, the dose of its sky, and what its ground does: the marks, how often one of them goes, their share of the land.
/// `N` and `SEED` choose the world; `ONLY` the bodies, by commas.
#[test]
#[ignore = "a survey"]
fn how_harsh_is_each_world() {
    let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (n, only) = (env("N", crate::bodies::NEW_TERRA), std::env::var("ONLY").unwrap_or_default());
    let mut w = World::baked_lazy(n, crate::bodies::moon_columns(n), env("SEED", 10), 1.0, GENERATION, true);
    let suit = |s: &str| ITEMS.get(ITEMS.named(s).unwrap()).unwrap().suit.unwrap();
    let (space, mirror) = (suit("space suit"), suit("mirror suit"));
    println!("| world | radius m | g | air kPa | ground C, night to noon | space suit's battery, min | mirror suit at noon, min | sick in a space suit after, min | marks | one goes every, min | their share of the land | in 500 m of one | quake every, min | geysers |");
    for i in 1..w.bodies.len() {
        let name = w.bodies[i].name.clone();
        if w.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        if let Some(l) = w.loader(i) {
            let b = l().unwrap();
            w.put(i, b);
        }
        let b = &w.bodies[i];
        // even over the whole of it
        let dirs: Vec<DVec3> = (0..2000).map(|k| {
            let (z, a) = (1.0 - (2.0 * k as f64 + 1.0) / 2000.0, k as f64 * 2.399_963);
            DVec3::new((1.0 - z * z).sqrt() * a.cos(), (1.0 - z * z).sqrt() * a.sin(), z)
        }).collect();
        let mut t: Vec<f64> = dirs.iter().step_by(8).map(|d| {
            let over = w.air_over_ground(i, *d);
            let top = Block { pos: over.pos - glam::IVec3::Z, ..over };
            if b.air { w.block_temp(over, None) } else { w.dust_temp_wait(top, 0.0, true) }
        }).collect();
        t.sort_by(f64::total_cmp);
        let (cold, hot) = (t[t.len() / 20], t[t.len() * 19 / 20]);
        let lasts = |s: &crate::items::Suit, c: f64| match suit_power_draw(s, c) {
            p if p > 0.0 => format!("{:.0}", s.battery_j / p / 60.0),
            _ => "for ever".into(),
        };
        let p = b.centre + dirs[1000] * (b.height(dirs[1000]) + 1.6);
        let sky = crate::radiation::sky(0.0, w.field(i));
        let dose = crate::radiation::rate(if b.air { [0.0; 2] } else { sky }, false, if b.air { 0.0 } else { crate::radiation::belts(&w, p) }, 0.0);
        let v = w.vents(i);
        let kinds = |f: fn(&Kind) -> bool| v.iter().filter(|v| f(&v.kind)).count();
        let often: f64 = v.iter().map(|v| 1.0 / v.every()).sum();
        let share = |more: f64| dirs.iter().filter(|d| v.iter().any(|v| v.far(**d, b.radius) < v.reach + more)).count() as f64 / dirs.len() as f64 * 100.0;
        println!(
            "| {name} | {:.0} | {:.1} | {:.1} | {cold:.0} to {hot:.0} | {} | {} | {} | {} lava, {} sink, {} slip, {} crack | {} | {:.1} % | {:.0} % | {} | {} |",
            b.radius,
            b.interior.surface_g,
            w.rows[i].gases.map_or(0.0, |g| g.pa / 1000.0),
            lasts(&space, cold),
            lasts(&mirror, hot),
            if dose > 0.0 { format!("{:.0}", crate::radiation::RAD.sick_msv / dose / 60.0) } else { "never".into() },
            kinds(|k| *k == Kind::Lava), kinds(|k| *k == Kind::Sinks), kinds(|k| matches!(k, Kind::Slips(_))), kinds(|k| matches!(k, Kind::Cracks(_))),
            if often > 0.0 { format!("{:.0}", 1.0 / often / 60.0) } else { "-".into() },
            share(0.0),
            share(500.0),
            crate::quakes::row(&name).map_or("-".into(), |r| format!("{:.0}", r.every_s / 60.0)),
            b.jets.len(),
        );
    }
}
