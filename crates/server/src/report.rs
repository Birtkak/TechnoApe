//! The per-seed report of what the ground holds (W4): `technoape-server report=1 seed=1337 planet=6144` prints
//! one JSON line: each rock province's share of the surface, the caves, and every mineral's bodies, tonnage,
//! depth and distance from the spawn against `data/minerals.toml`'s budget (ADR 0063), and the ground water (ADR 0190).
use engine::bake::rock::NAMES;
use engine::world::World;

/// The report as one JSON line.
pub fn report(w: &World) -> String {
    let b = &w.bodies[0];
    let map = b.map().expect("a baked planet");
    let mut share = [0f64; NAMES.len()];
    for &p in &map.rock {
        share[p as usize] += 1.0 / map.rock.len() as f64;
    }
    let provinces: Vec<String> = NAMES.iter().zip(share).take(engine::bake::rock::OCEAN as usize + 1).map(|(n, s)| format!("\"{n}\": {:.3}", s)).collect();
    let rock_of = |c: &engine::world::Cave| engine::rock::ROCKS.at(b.rock_at(c.face as usize, c.at.x, c.at.y, b.dir(c.face as usize, c.at.x, c.at.y)), b.layer_r(c.at.z) as f32, 0);
    let lime = engine::blocks::BLOCKS.id("limestone");
    let (in_lime, depth): (usize, Vec<f64>) = (b.caves.iter().filter(|c| rock_of(c) == lime).count(), b.caves.iter().map(|c| b.ground_r(c.face as usize, c.at.x, c.at.y) - b.layer_r(c.at.z)).collect());
    let (dmin, dmax) = depth.iter().fold((f64::MAX, f64::MIN), |(a, z), &d| (a.min(d), z.max(d)));
    let open = depth.iter().zip(&b.caves).filter(|(d, c)| **d < c.r).count();
    // at the ground and at the crust's floor
    let (f, i, j) = b.locate(b.spawn);
    let ground = b.layer_of(b.ground_r(f, i, j));
    let heat = |z: f64| b.heat(f as u8, i as i32, j as i32, z).unwrap_or(f32::NAN);
    let pressure = |z: f64| b.pressure(f as u8, i as i32, j as i32, z).unwrap_or(f32::NAN);
    // under the spawn and under the nearest column of the hottest and the coldest province (by `heat` a metre)
    let p = &engine::rock::ROCKS.provinces;
    // (the planet's land provinces: the ocean floor, its last, lies under the sea; Luna's come after it)
    let land = || (0..engine::bake::rock::OCEAN).map(|k| (p[k as usize].heat, k));
    let (hot, cold) = (land().max_by(|a, c| a.0.total_cmp(&c.0)).unwrap().1, land().min_by(|a, c| a.0.total_cmp(&c.0)).unwrap().1);
    let deep: Vec<String> = [("spawn", None), ("hottest", Some(hot)), ("coldest", Some(cold))].iter().filter_map(|&(name, prov)| deep_column(b, f as u8, i as i32, j as i32, prov).map(|c| format!("\"{name}\": {c}"))).collect();
    // the caves and the crust's ore bodies alone: the hash of the same world before the mantle's minerals
    let crust: Vec<engine::ore::OreBody> = b.ores.iter().copied().filter(|o| !engine::ore::MINERALS.kinds[o.kind as usize].deep()).collect();
    let out = format!(
        "{{\"seed\": {}, \"planet\": {}, \"gen\": {}, \"spawn\": [{:.5}, {:.5}, {:.5}], \"made_hash\": \"{:016x}\", \"made_hash_crust\": \"{:016x}\", \"provinces\": {{{}}}, \"flows\": {{{}}}, \"limestone\": {}, \"caves\": {{\"balls\": {}, \"in_limestone\": {}, \"in_basalt\": {}, \"depth_m\": [{:.1}, {:.1}], \"open_to_the_sky\": {}, \"kinds\": {{{}}}}}, \"heat_c_under_the_spawn\": [{:.1}, {:.1}], \"pressure_mpa_under_the_spawn\": [{:.3}, {:.3}], \"deep\": {{{}}}, \"interior\": {{{}}}, \"minerals\": {{{}}}, \"volcanoes\": [{}], \"ground_water\": {}, \"near_the_spawn\": {}}}",
        map.seed, map.n, b.gen, b.spawn.x, b.spawn.y, b.spawn.z, made_hash(&b.caves, &b.ores), made_hash(&b.caves, &crust), provinces.join(", "), flows(b).join(", "), limestone(b), b.caves.len(), in_lime, b.caves.len() - in_lime, dmin, dmax, open, kinds(b).join(", "), heat(ground), heat(0.0), pressure(ground), pressure(0.0), deep.join(", "), interior(w).join(", "), minerals(b).join(", "), volcanoes(w).join(", "), ground_water(b), near_spawn(b)
    );
    // the home's first moon after it (0166-luna-ore-and-caves): her rock field's ore and caves, from generation 4
    let moon = &w.bodies[w.moon];
    let Some(lmap) = moon.map() else { return format!("{}}}", &out[..out.len() - 1]) };
    let mut share = [0f64; NAMES.len()];
    let mut cols = 0.0;
    for f in 0..6u8 {
        for i in (4..moon.n).step_by(8) {
            for j in (4..moon.n).step_by(8) {
                share[moon.col_rock(f, i, j).province as usize % NAMES.len()] += 1.0;
                cols += 1.0;
            }
        }
    }
    let provinces: Vec<String> = NAMES.iter().zip(share).skip(engine::bake::rock::OCEAN as usize + 1).map(|(n, s)| format!("\"{n}\": {:.3}", s / cols)).collect();
    let out = format!(
        "{}, \"{}\": {{\"n\": {}, \"made_hash\": \"{:016x}\", \"provinces\": {{{}}}, \"baked_tubes\": {}, \"lit_rims\": {}, \"caves\": {{\"balls\": {}, \"kinds\": {{{}}}}}, \"minerals\": {{{}}}}}}}",
        &out[..out.len() - 1],
        moon.name.to_lowercase(),
        lmap.n,
        made_hash(&moon.caves, &moon.ores),
        provinces.join(", "),
        baked_tubes(moon),
        lit_rims(moon),
        moon.caves.len(),
        kinds(moon).join(", "),
        minerals(moon).join(", ")
    );
    // every other body on a planet's crust (Mars, generation 5) or an icy one (the giant's moon, 7): its kinds,
    // heights and the tubes its map marks
    let mut out = out;
    for p in w.bodies.iter().filter(|b| b.map().is_some_and(|m| engine::bake::mars::is(m.version) || m.version == engine::bake::icy::VERSION)) {
        out = format!("{}, \"{}\": {}}}", &out[..out.len() - 1], p.name.to_lowercase(), planet(p));
    }
    out
}

/// A planet's crust in the world (Mars), or an icy body's: its map's kinds by area of the columns, its heights over
/// the datum, the world's caves and ore bodies on it (none yet: no rock provinces), and the lava tubes its map marks.
fn planet(b: &engine::world::Body) -> String {
    use engine::bake::{icy, mars};
    let map = b.map().unwrap();
    let (first, kinds): (u8, &[&str]) = if map.version == icy::VERSION { (icy::PLAIN, &icy::KINDS) } else { (mars::HIGHLAND, &mars::KINDS) };
    let mut share = vec![0f64; kinds.len()];
    let mut cols = 0.0;
    for f in 0..6usize {
        for i in (4..b.n).step_by(8) {
            for j in (4..b.n).step_by(8) {
                let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
                // (a kind not Mars's is counted in no share)
                if let Some(s) = b.biome_at(f, ci, cj, b.dir(f, ci, cj)).and_then(|k| share.get_mut(k.checked_sub(first)? as usize)) {
                    *s += 1.0;
                }
                cols += 1.0;
            }
        }
    }
    let kinds: Vec<String> = kinds.iter().zip(share).map(|(n, s)| format!("\"{n}\": {:.3}", s / cols)).collect();
    let (lo, hi) = map.h.iter().fold((f32::MAX, f32::MIN), |(a, z), &h| (a.min(h), z.max(h)));
    let mean = map.h.iter().map(|&h| h as f64).sum::<f64>() / map.h.len() as f64;
    format!(
        "{{\"n\": {}, \"map_hash\": \"{:016x}\", \"made_hash\": \"{:016x}\", \"kinds\": {{{}}}, \"height_m\": [{lo:.1}, {mean:.1}, {hi:.1}], \"caves\": {}, \"ores\": {}, \"marked_tubes\": {}}}",
        map.n,
        map.hash,
        made_hash(&b.caves, &b.ores),
        kinds.join(", "),
        b.caves.len(),
        b.ores.len(),
        baked_tubes(b)
    )
}

/// The lava tubes baked into a Luna map (ADR 0070), whether this world cuts them or not: chains of balls,
/// how many, their lengths along the chain (median, longest) and their pits; the `inside` stand only where cut.
fn baked_tubes(b: &engine::world::Body) -> String {
    let Some(map) = b.map() else { return "null".into() };
    let (m, k) = (map.m as usize, b.n as f64 / map.m as f64);
    let at = |c: u32| {
        let c = c as usize;
        let (f, i, j) = (c / (m * m), c % m, (c / m) % m);
        // (the map's cell in the block grid, which the warp moves, ADR 0131)
        let (ci, cj) = b.unwarp_col((i as f64 + 0.5) * k, (j as f64 + 0.5) * k);
        b.dir(f, ci, cj) * b.radius
    };
    // a chain breaks where the next ball is farther than three of its radii (the next tube)
    let (mut lengths, mut len, mut pits) = (Vec::new(), 0.0, 0);
    for (n, t) in map.tubes.iter().enumerate() {
        pits += (t.1 < t.2) as usize;
        let step = map.tubes.get(n + 1).map(|u| (at(u.0) - at(t.0)).length());
        match step {
            Some(d) if d < 3.0 * t.2 as f64 => len += d,
            _ => {
                lengths.push(len);
                len = 0.0;
            }
        }
    }
    lengths.sort_by(f64::total_cmp);
    // the first pit, and a roofed ball four on from it with its depth under the ground (`run=stand at= depth=`)
    let pit = map.tubes.iter().position(|t| t.1 < t.2).unwrap_or(0);
    // only where this world cuts them (to generation 3); from 4 the made tubes' lines under `caves` serve
    let on = map.tubes.get(pit + 4).filter(|t| t.1 > t.2 && !b.rock_field() && engine::bake::luna::is(map.version)).map_or("null".to_string(), |t| {
        let d = at(t.0).normalize();
        format!("\"at={:.6},{:.6},{:.6} depth={:.1}\"", d.x, d.y, d.z, t.1 + t.2 - 1.0)
    });
    let p = map.tubes.get(pit).map_or(glam::DVec3::ZERO, |t| at(t.0).normalize());
    format!(
        "{{\"tubes\": {}, \"balls\": {}, \"median_m\": {:.0}, \"longest_m\": {:.0}, \"pits\": {pits}, \"pit_at\": [{:.6}, {:.6}, {:.6}], \"inside\": {on}}}",
        lengths.len(),
        map.tubes.len(),
        lengths.get(lengths.len() / 2).copied().unwrap_or(0.0),
        lengths.last().copied().unwrap_or(0.0),
        p.x,
        p.y,
        p.z
    )
}

/// Luna's lit rims (research feature 7, `luna::LIT_RIM`): how many (their map cells that touch, on one face), their
/// area, and the nearest to the polar ice (`luna::SHADOW`): metres across to it and a stand line on the rim
/// (`run=stand at=`). Null on a body without them.
/// shortcut: a rim across a face's seam counts as two.
fn lit_rims(b: &engine::world::Body) -> String {
    use engine::bake::luna::{LIT_RIM, SHADOW};
    let Some(map) = b.map().filter(|m| engine::bake::luna::is(m.version)) else { return "null".into() };
    let (m, k) = (map.m as usize, b.n as f64 / map.m as f64);
    let fij = |c: usize| (c / (m * m), c % m, (c / m) % m);
    let at = |c: usize| {
        let (f, i, j) = fij(c);
        let (ci, cj) = b.unwarp_col((i as f64 + 0.5) * k, (j as f64 + 0.5) * k);
        b.dir(f, ci, cj)
    };
    // the rims: groups of touching cells
    let mut group = vec![u32::MAX; map.biome.len()];
    let mut rims = 0u32;
    for c0 in 0..map.biome.len() {
        if map.biome[c0] != LIT_RIM || group[c0] != u32::MAX {
            continue;
        }
        group[c0] = rims;
        let mut todo = vec![c0];
        while let Some(c) = todo.pop() {
            let (f, i, j) = fij(c);
            for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (a, bj) = (i as i64 + di, j as i64 + dj);
                if a < 0 || bj < 0 || a >= m as i64 || bj >= m as i64 {
                    continue;
                }
                let n = (f * m + bj as usize) * m + a as usize;
                if map.biome[n] == LIT_RIM && group[n] == u32::MAX {
                    group[n] = rims;
                    todo.push(n);
                }
            }
        }
        rims += 1;
    }
    let cells = group.iter().filter(|&&g| g != u32::MAX).count();
    // the nearest rim cell to the ice, on every fourth cell each way (both lie in blocks of 4 x 4)
    let every = |want: u8| (0..map.biome.len()).filter(move |&c| map.biome[c] == want && fij(c).1 % 4 == 0 && fij(c).2 % 4 == 0);
    let ice: Vec<glam::DVec3> = every(SHADOW).map(at).collect();
    let near = every(LIT_RIM).map(|c| (c, ice.iter().map(|&d| (at(c) - d).length()).fold(f64::MAX, f64::min))).min_by(|a, c| a.1.total_cmp(&c.1));
    let (stand, metres) = near.filter(|n| n.1 < f64::MAX).map_or(("null".to_string(), "null".to_string()), |(c, d)| {
        let p = at(c);
        (format!("\"at={:.6},{:.6},{:.6}\"", p.x, p.y, p.z), format!("{:.0}", d * b.radius))
    });
    // (a cell's mean area: the sphere's over the map's cells)
    let area = cells as f64 * 4.0 * std::f64::consts::PI * b.radius * b.radius / (6 * m * m) as f64;
    format!("{{\"rims\": {rims}, \"cells_2m\": {cells}, \"km2\": {:.4}, \"nearest_ice_m\": {metres}, \"nearest_ice_at\": {stand}}}", area / 1e6)
}

/// Each body's interior as derived from its row (0162-planet-interior): its zones' outer radius (m) and
/// density (kg/m3), mass (kg), the pull at the ground (m/s^2), the liquid core's volume (m^3) and share, and the
/// magnetic field over Terra's; whether it is gas (step 6a: its zones are its gas, conducting fluid and core), its
/// mass over the home's and its sphere of influence (m).
fn interior(w: &World) -> Vec<String> {
    use engine::interior::ZONE_NAMES;
    w.bodies
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let a = &b.interior;
            let zones: Vec<String> = a.zones.iter().zip(ZONE_NAMES).map(|(z, n)| format!("{{\"zone\": \"{n}\", \"outer_m\": {:.1}, \"density\": {:.0}}}", z.outer, z.density)).collect();
            format!("\"{}\": {{\"gas\": {}, \"radius_m\": {:.1}, \"zones\": [{}], \"mass_kg\": {:.4e}, \"masses\": {:.2}, \"surface_g\": {:.4}, \"weight_g\": {:.4}, \"liquid_m3\": {:.4e}, \"liquid_share\": {:.4}, \"field\": {:.4}, \"soi_m\": {:.0}}}", b.name, b.gas, a.radius, zones.join(", "), a.mass, a.mass / w.bodies[0].interior.mass, a.surface_g, a.weight_g, a.liquid, a.liquid_share, a.field, w.soi(i))
        })
        .collect()
}

/// Each kind of `data/caves.toml` as made (only a planet with the mantle has them): how many, their open cells under
/// the ground, their length and openings to the sky, and the nearest opening to the spawn: its distance over the
/// ground, its direction (`run=stand at=`) and how deep the cave's floor (a fissure's middle) lies under it there.
fn kinds(b: &engine::world::Body) -> Vec<String> {
    use engine::caves::{cells, systems, CAVES};
    let t = std::time::Instant::now();
    // (the home's kinds come with its mantle, another body's without one: `caves::make`)
    let sys = b.baked_seed().filter(|_| b.mantle > 0 || b.rock_body() != 0).map_or(Vec::new(), |s| systems(b, s));
    // what making them costs a planet's load (`make` does the same once)
    let made = format!("\"made_s\": {:.3}", t.elapsed().as_secs_f64());
    // how findable they are from the surface (ADR 0237): mouths away from the sea a km2 of land, their spacing, the walk to one
    let m = engine::caves::mouth_stats(b, &sys);
    // (none at all: null, not inf, which is no JSON)
    let metres = |x: f64| if x.is_finite() { format!("{x:.0}") } else { "null".to_string() };
    let made = format!("{made}, \"inland_mouths\": {{\"count\": {}, \"land_km2\": {:.1}, \"per_km2\": {:.2}, \"median_gap_m\": {}, \"median_walk_to_one_m\": {}}}", m.inland, m.land_km2, m.per_km2, metres(m.gap_m), metres(m.reach_m));
    std::iter::once(made).chain(CAVES
        .kinds
        .iter()
        .enumerate()
        .filter(|(_, kind)| (kind.generations[0]..=kind.generations[1]).contains(&b.gen) && kind.body == b.rock_body())
        .map(|(k, kind)| {
            let of: Vec<&engine::caves::System> = sys.iter().filter(|s| s.kind as usize == k).collect();
            let open: std::collections::HashSet<(u8, i32, i32, i32)> = of.iter().flat_map(|s| s.balls.iter().flat_map(|c| cells(b, c).into_iter().map(move |(i, j, z)| (c.face, i, j, z)))).collect();
            let karst = kind.shape == engine::caves::Shape::Karst;
            // (a karst's axis jumps from each passage to the next)
            let length_of = |s: &engine::caves::System| s.axis.windows(2).map(|p| (p[1] - p[0]).truncate().length()).filter(|&d| d < 1.5).sum::<f64>();
            let mut lengths: Vec<f64> = of.iter().map(|s| length_of(s)).collect();
            lengths.sort_by(f64::total_cmp);
            let length: f64 = lengths.iter().sum();
            let median = lengths.get(lengths.len() / 2).copied().unwrap_or(0.0);
            let away = |s: &engine::caves::System, o: &(usize, usize)| {
                let p = s.axis[(o.0 + o.1) / 2];
                b.radius * b.dir(s.face as usize, p.x, p.y).angle_between(b.spawn)
            };
            let near = of.iter().flat_map(|s| s.openings.iter().map(move |o| (s, o))).min_by(|x, y| away(x.0, x.1).total_cmp(&away(y.0, y.1)));
            let near = near.map_or("null".to_string(), |(s, o)| {
                let k = (o.0 + o.1) / 2;
                let (f, p) = (s.face as usize, s.axis[k]);
                let d = b.dir(f, p.x, p.y);
                // two ready stand lines: from the ground a few metres before the opening, looking at it; and inside,
                // a tube 15 m on from it looking back up the tube to its light, a fissure at its bottom looking up
                let look = |q: glam::DVec3, at: glam::DVec3, depth: f64, pitch: f64| {
                    let up = b.dir(f, q.x, q.y);
                    let r = if up.y.abs() > 0.9 { glam::DVec3::Z } else { glam::DVec3::Y };
                    let ahead = (r - up * r.dot(up)).normalize();
                    let to = b.dir(f, at.x, at.y) - up;
                    let yaw = to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees();
                    format!("at={:.6},{:.6},{:.6} depth={depth:.1} yaw={yaw:.0} pitch={pitch:.0}", up.x, up.y, up.z)
                };
                let tube = engine::caves::CAVES.kinds[s.kind as usize].shape == engine::caves::Shape::Tube;
                let before = s.axis[o.0.saturating_sub(if tube { 5 } else if karst { 16 } else { 10 })];
                let outside = look(before, p, 0.0, -45.0);
                // inside: the middle of the open column nearest q, feet on its lowest open cell
                let inside = |q: glam::DVec3, toward: glam::DVec3, pitch: f64| {
                    let (i0, j0) = (q.x.floor() as i32, q.y.floor() as i32);
                    let best = (-1..=1).flat_map(|a| (-1..=1).map(move |c| (i0 + a, j0 + c))).filter_map(|(i, j)| s.balls.iter().filter_map(|c| c.span(i, j)).map(|x| x.0).min().map(|lo| (i, j, lo))).min_by_key(|&(i, j, _)| (i - i0).abs() + (j - j0).abs());
                    best.map_or("none".to_string(), |(i, j, lo)| {
                        let c = glam::DVec3::new(i as f64 + 0.5, j as f64 + 0.5, 0.0);
                        look(c, toward, b.ground_r(f, c.x, c.y) - b.layer_r(lo as f64), pitch)
                    })
                };
                // a tube's station farthest along its axis from every opening, looking on along it
                let gap = |k: usize| s.openings.iter().map(|o| if k < o.0 { o.0 - k } else { k.saturating_sub(o.1) }).min().unwrap_or(usize::MAX);
                let far = (0..s.axis.len().saturating_sub(6)).max_by_key(|&k| gap(k)).filter(|_| tube || karst);
                let closed = far.map_or("none".to_string(), |k| format!("{} (axis point {k} of {}, {} from an opening)", inside(s.axis[k], s.axis[k + 5], 0.0), s.axis.len(), gap(k)));
                // a karst's hall nearest the spawn (of any system): its middle column, feet on its floor
                let hall = of.iter().flat_map(|s| s.halls.iter().map(move |&h| (s.face, s.balls[h]))).min_by(|x, y| {
                    let d = |c: &(u8, engine::world::Cave)| b.dir(c.0 as usize, c.1.at.x, c.1.at.y).angle_between(b.spawn);
                    d(x).total_cmp(&d(y))
                });
                let hall = hall.map_or("none".to_string(), |(hf, c)| {
                    let (i, j) = (c.at.x.floor() as i32, c.at.y.floor() as i32);
                    let (lo, hi) = c.span(i, j).unwrap();
                    let up = b.dir(hf as usize, i as f64 + 0.5, j as f64 + 0.5);
                    format!("at={:.6},{:.6},{:.6} depth={:.1} yaw=0 pitch=5 ({:.0} m from the spawn, {:.0} m across, {} m tall)", up.x, up.y, up.z, b.ground_r(hf as usize, i as f64 + 0.5, j as f64 + 0.5) - b.layer_r(lo as f64), b.radius * up.angle_between(b.spawn), 2.0 * c.r, hi - lo)
                });
                let inside = if tube { inside(s.axis[(o.1 + 15).min(s.axis.len() - 1)], p, 10.0) } else { inside(p, s.axis[(k + 4).min(s.axis.len() - 1)], 75.0) };
                format!("{{\"m\": {:.0}, \"at\": [{:.6}, {:.6}, {:.6}], \"depth_m\": {:.1}, \"outside\": \"{outside}\", \"inside\": \"{inside}\", \"closed\": \"{closed}\", \"hall\": \"{hall}\"}}", away(s, o), d.x, d.y, d.z, b.ground_r(f, p.x, p.y) - p.z)
            });
            // a karst's systems: its halls, and its largest system's passages and the depth of their floors
            let largest = of.iter().max_by(|x, y| length_of(x).total_cmp(&length_of(y))).map_or("null".to_string(), |s| {
                let (lo, hi) = s.axis.iter().map(|q| b.ground_r(s.face as usize, q.x, q.y) - q.z).fold((f64::MAX, f64::MIN), |(l, h), d| (l.min(d), h.max(d)));
                format!("{{\"length_m\": {:.0}, \"depth_m\": [{lo:.1}, {hi:.1}], \"halls\": {}, \"sinkholes\": {}}}", length_of(s), s.halls.len(), s.openings.len())
            });
            // the hillside mouths (generation 18) and sea caves' (19): how many, and a stand line 12 m out from the nearest, looking at it
            let mouth = of.iter().flat_map(|s| s.mouths.iter().map(move |m| (s, m.0))).min_by(|x, y| {
                let d = |c: &(&&engine::caves::System, glam::DVec3)| b.dir(c.0.face as usize, c.1.x, c.1.y).angle_between(b.spawn);
                d(x).total_cmp(&d(y))
            });
            let mouth = mouth.map_or("null".to_string(), |(s, m)| {
                let f = s.face as usize;
                // (a side passage's station: the nearest axis point; a sea cave's mouth is on its axis: 3 m on in)
                let q = match s.axis.iter().position(|x| *x == m) {
                    Some(k) => &s.axis[(k + 3).min(s.axis.len() - 1)],
                    None => s.axis.iter().min_by(|x, y| (x.truncate() - m.truncate()).length().total_cmp(&(y.truncate() - m.truncate()).length())).unwrap(),
                };
                let out = m.truncate() + (m.truncate() - q.truncate()).normalize_or_zero() * 12.0;
                let up = b.dir(f, out.x, out.y);
                let r = if up.y.abs() > 0.9 { glam::DVec3::Z } else { glam::DVec3::Y };
                let ahead = (r - up * r.dot(up)).normalize();
                let to = b.dir(f, m.x, m.y) - up;
                let yaw = to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees();
                let at = b.dir(f, m.x, m.y);
                // (pitched at the mouth's middle from the eye, 1.6 m over the ground out there: a mouth may stand over a slope)
                let pitch = (m.z + 1.5 - b.ground_r(f, out.x, out.y) - 1.6).atan2(12.0).to_degrees();
                format!("{{\"m\": {:.0}, \"at\": [{:.6}, {:.6}, {:.6}], \"outside\": \"at={:.6},{:.6},{:.6} yaw={yaw:.0} pitch={pitch:.0}\"}}", b.radius * at.angle_between(b.spawn), at.x, at.y, at.z, up.x, up.y, up.z)
            });
            let near = format!("{near}, \"mouths\": {}, \"nearest_mouth\": {mouth}", of.iter().map(|s| s.mouths.len()).sum::<usize>());
            let near = if karst { format!("{near}, \"halls\": {}, \"largest\": {largest}", of.iter().map(|s| s.halls.len()).sum::<usize>()) } else { near };
            format!("\"{}\": {{\"caves\": {}, \"open_cells\": {}, \"length_m\": {length:.0}, \"median_m\": {median:.0}, \"longest_m\": {:.0}, \"openings\": {}, \"nearest_opening\": {near}}}", kind.name, of.len(), open.len(), lengths.last().copied().unwrap_or(0.0), of.iter().map(|s| s.openings.len()).sum::<usize>())
        }))
        .collect()
}

/// Limestone on the land (columns over the sea, every 8th each way): the share of the land with it right under
/// the soil band (where a sinkhole can open), and with it at the water table (where a karst passage can run).
fn limestone(b: &engine::world::Body) -> String {
    let (sea, lime) = (b.radius - engine::world::SEA_DEPTH, engine::blocks::BLOCKS.id("limestone"));
    let (mut land, mut band, mut table) = (0u64, 0u64, 0u64);
    for f in 0..6u8 {
        for i in (4..b.n).step_by(8) {
            for j in (4..b.n).step_by(8) {
                let (r, g) = (b.col_rock(f, i, j), b.col_height(f, i, j));
                if g > sea {
                    land += 1;
                    band += (b.rock(r, (g - 4.5) as f32, 0) == lime) as u64;
                    table += (b.rock(r, (sea + engine::caves::water_table(b, f as usize, i as f64 + 0.5, j as f64 + 0.5) + 1.0) as f32, 0) == lime) as u64;
                }
            }
        }
    }
    format!("{{\"land_under_the_soil\": {:.3}, \"land_at_the_water_table\": {:.3}}}", band as f64 / land as f64, table as f64 / land as f64)
}

/// The water table (ADR 0190; `null` on a map without one): its depth under the ground on land (the median over the
/// land's cells that hold an aquifer, by province, and in the wettest and the driest quarter of land by rain), the
/// share of land on tight rock (no table), the cells where it meets the ground (springs) and the rivers that start at
/// one (their streams), the share of the caves (balls by their middle; columns that hold a cave, every 4th each way)
/// under the table (flooded), its depth under the spawn, and how the bake's solve ended (its sweeps, its residual,
/// and whether it settled under the cap: a field not settled is kept, and shows here).
fn ground_water(b: &engine::world::Body) -> String {
    use engine::bake::ground::DRY;
    let Some(map) = b.map().filter(|m| !m.table.is_empty()) else { return "null".into() };
    let median = |mut v: Vec<f32>| -> f64 {
        if v.is_empty() {
            return f64::NAN;
        }
        v.sort_unstable_by(f32::total_cmp);
        v[v.len() / 2] as f64
    };
    let lake: std::collections::HashSet<u32> = map.lakes.iter().map(|l| l.0).collect();
    let river: std::collections::HashSet<u32> = map.rivers.iter().map(|r| r.cell).collect();
    let fed: std::collections::HashSet<u32> = map.rivers.iter().map(|r| r.to).collect();
    let (m, mut land, mut tight) = (map.m as usize, 0u64, 0u64);
    let mut by: Vec<Vec<f32>> = vec![Vec::new(); NAMES.len()];
    let mut rainy: Vec<(f32, f32)> = Vec::new();
    let (mut springs, mut streams) = (0u64, 0u64);
    for c in 0..map.h.len() {
        if map.h[c] <= 0.0 || lake.contains(&(c as u32)) {
            continue;
        }
        land += 1;
        let t = map.table[c];
        if t == DRY {
            tight += 1;
            continue;
        }
        let seeps = t >= map.h[c] - 1e-3;
        springs += (seeps && !river.contains(&(c as u32))) as u64;
        streams += (seeps && river.contains(&(c as u32)) && !fed.contains(&(c as u32))) as u64;
        if river.contains(&(c as u32)) {
            continue;
        }
        let d = map.h[c] - t;
        by[map.rock[c] as usize].push(d);
        if c % 4 == 0 {
            let (f, i, j) = (c / (m * m), (c % m) as f64 + 0.5, ((c / m) % m) as f64 + 0.5);
            if let Some((_, _, rain)) = map.climate_at(f, i, j) {
                rainy.push((rain, d));
            }
        }
    }
    rainy.sort_unstable_by(|a, c| a.0.total_cmp(&c.0));
    let q = rainy.len() / 4;
    let (dry, wet) = (median(rainy[..q].iter().map(|x| x.1).collect()), median(rainy[rainy.len() - q..].iter().map(|x| x.1).collect()));
    let (dry_rain, wet_rain) = (median(rainy[..q].iter().map(|x| x.0).collect()), median(rainy[rainy.len() - q..].iter().map(|x| x.0).collect()));
    let provinces: Vec<String> = (0..=engine::bake::rock::OCEAN as usize).filter(|&p| !by[p].is_empty()).map(|p| format!("\"{}\": {:.1}", NAMES[p], median(by[p].clone()))).collect();
    // the caves under the table: balls by their middle, and the columns that hold one
    let flooded = b.caves.iter().filter(|c| b.table_at(c.face as u8, c.at.x.floor() as i32, c.at.y.floor() as i32).is_some_and(|t| c.at.z < t)).count();
    let (mut cave_cols, mut wet_cols, mut under_cols) = (0u64, 0u64, 0u64);
    for f in 0..6u8 {
        for i in (0..b.n).step_by(4) {
            for j in (0..b.n).step_by(4) {
                let caves = b.col_caves(f, i, j);
                if !caves.is_empty() {
                    cave_cols += 1;
                    wet_cols += !b.ground_water_col(f, i, j).is_empty() as u64;
                    under_cols += b.table_at(f, i, j).is_some_and(|t| caves.iter().any(|c| (c.0 as f64) < t)) as u64;
                }
            }
        }
    }
    // the table's depth under the ground's top (the first open layer) at the spawn's column and in the 30 m round it
    let (f, x, y) = b.locate(b.spawn);
    let depth = |i: i32, j: i32| b.table_at(f as u8, i, j).map(|t| b.first_air(b.col_height(f as u8, i, j)) as f64 - t);
    let (si, sj) = (x as i32, y as i32);
    let spawn = depth(si, sj).unwrap_or(f64::NAN);
    let mut ring: Vec<f64> = (-30..=30).flat_map(|di: i32| (-30..=30).map(move |dj: i32| (di, dj))).filter(|(di, dj)| di * di + dj * dj <= 900).filter_map(|(di, dj)| depth(si + di, sj + dj)).collect();
    ring.sort_unstable_by(f64::total_cmp);
    let (ring_min, ring_mid) = (ring.first().copied().unwrap_or(f64::NAN), ring.get(ring.len() / 2).copied().unwrap_or(f64::NAN));
    format!(
        "{{\"table_depth_m\": {{{}}}, \"wettest_quarter\": {{\"rain_mm_a_day\": {wet_rain:.2}, \"table_depth_m\": {wet:.1}}}, \"driest_quarter\": {{\"rain_mm_a_day\": {dry_rain:.2}, \"table_depth_m\": {dry:.1}}}, \"tight_land\": {:.3}, \"springs\": {springs}, \"spring_streams\": {streams}, \"caves_flooded\": {{\"balls\": {:.3}, \"columns\": {:.3}, \"cave_columns\": {cave_cols}, \"columns_cave_under_table\": {under_cols}}}, \"under_the_spawn_m\": {spawn:.1}, \"round_the_spawn_30m\": {{\"shallowest_m\": {ring_min:.1}, \"median_m\": {ring_mid:.1}, \"columns\": {}}}, \"solve\": {{\"sweeps\": {}, \"residual_m\": {:.1e}, \"settled\": {}}}}}",
        provinces.join(", "),
        tight as f64 / land.max(1) as f64,
        flooded as f64 / b.caves.len().max(1) as f64,
        wet_cols as f64 / cave_cols.max(1) as f64,
        ring.len(),
        map.solve.0,
        map.solve.1,
        (map.solve.0 as usize) < engine::bake::ground::SWEEPS,
    )
}

/// Each province with a lava flow (`data/rocks.toml` `flow`): the share of its land (columns over the sea, every
/// 8th each way) that lies under one (none before generation 2).
fn flows(b: &engine::world::Body) -> Vec<String> {
    let sea = b.radius - engine::world::SEA_DEPTH;
    let (mut land, mut under) = ([0u64; NAMES.len()], [0u64; NAMES.len()]);
    for f in 0..6u8 {
        for i in (4..b.n).step_by(8) {
            for j in (4..b.n).step_by(8) {
                let r = b.col_rock(f, i, j);
                let p = r.province as usize;
                if engine::rock::ROCKS.provinces.get(p).is_some_and(|p| p.flow.is_some()) && b.col_height(f, i, j) > sea {
                    land[p] += 1;
                    under[p] += (r.flow > 0.0) as u64;
                }
            }
        }
    }
    (0..NAMES.len()).filter(|&p| land[p] > 0).map(|p| format!("\"{}\": {:.3}", NAMES[p], under[p] as f64 / land[p] as f64)).collect()
}

/// A column's ground, each mantle boundary (the first layer, going down, of that rock or a deeper one: the first
/// is the crust's floor) and the floor, each as its depth under the ground (m), heat (C) and pressure (MPa):
/// the spawn's column (`province` None) or the nearest of that province on the spawn's face, searched in steps of
/// 32 columns; None where there is none.
fn deep_column(b: &engine::world::Body, face: u8, i0: i32, j0: i32, province: Option<u8>) -> Option<String> {
    use engine::rock::ROCKS;
    let (i, j) = match province {
        None => (i0, j0),
        Some(p) => (0..b.n).step_by(32).flat_map(|i| (0..b.n).step_by(32).map(move |j| (i, j))).filter(|&(i, j)| b.col_rock(face, i, j).province == p).min_by_key(|&(i, j)| (i - i0).pow(2) + (j - j0).pow(2))?,
    };
    let (ground, rock) = (b.col_height(face, i, j), b.col_rock(face, i, j));
    let line = |name: &str, z: f64| format!("{{\"at\": \"{name}\", \"depth_m\": {:.1}, \"heat_c\": {:.1}, \"mpa\": {:.3}}}", ground - b.layer_r(z), b.heat(face, i, j, z).unwrap_or(f32::NAN), b.pressure(face, i, j, z).unwrap_or(f32::NAN));
    let mut out = vec![line("ground", b.layer_of(ground))];
    for (k, d) in ROCKS.mantle.iter().enumerate() {
        let top = (0..b.layer_of(ground) as i32).rev().find(|&z| ROCKS.mantle[k..].iter().any(|m| m.block == b.rock(rock, b.layer_r(z as f64 + 0.5) as f32, 0)));
        if let Some(z) = top {
            out.push(line(&engine::blocks::BLOCKS.get(d.block).unwrap().name, z as f64 + 0.5));
        }
    }
    out.push(line("floor", 0.0));
    Some(format!("{{\"province\": \"{}\", \"lines\": [{}]}}", engine::bake::rock::NAMES.get(rock.province as usize).unwrap_or(&"none"), out.join(", ")))
}

/// Ore blocks of each element on the 4 km planet, from `docs/design/ore-budget.md` ("What that is in the
/// ground"). shortcut: here until `data/budget.toml` holds the budget; move it there with the recipes.
const BUDGET: [(&str, u32); 10] = [("copper", 390_000), ("tin", 18_000), ("iron", 800_000), ("coal", 1_100_000), ("aluminium", 190_000), ("lead", 35_000), ("gold", 4_000), ("uranium", 1_000), ("diamond", 480), ("oil", 96_000)];

/// Every element's bodies as generated: blocks and ingots in the ground, the budget's blocks (scaled by area),
/// how many bodies, the nearest one's distance from the spawn over the ground and the depth range of their
/// middles, metres; then each kind's. The budget is the home's; another body lists the elements its kinds give.
fn minerals(b: &engine::world::Body) -> Vec<String> {
    use engine::ore::MINERALS;
    let me = b.rock_body();
    let held = engine::ore::count(b);
    let scale = (b.n as f64 / 6144.0).powi(2);
    let away = |o: &engine::ore::OreBody| b.radius * b.dir(o.face as usize, o.at.x, o.at.y).angle_between(b.spawn);
    let depth = |o: &engine::ore::OreBody| if MINERALS.kinds[o.kind as usize].shape.follows_ground() { o.at.z } else { b.ground_r(o.face as usize, o.at.x, o.at.y) - b.layer_r(o.at.z) };
    let line = |name: &str, of: &dyn Fn(&engine::ore::OreBody) -> bool, budget: Option<u32>| {
        let ks: Vec<usize> = (0..b.ores.len()).filter(|&k| of(&b.ores[k])).collect();
        let (blocks, ingots) = ks.iter().fold((0u64, 0u64), |(a, i), &k| (a + held[k].blocks as u64, i + held[k].ingots as u64));
        let near = ks.iter().map(|&k| away(&b.ores[k])).fold(f64::MAX, f64::min);
        // where the nearest one lies, a direction from the planet's centre (`run=stand at=`)
        let at = ks.iter().min_by(|&&x, &&y| away(&b.ores[x]).total_cmp(&away(&b.ores[y]))).map_or(glam::DVec3::ZERO, |&k| b.dir(b.ores[k].face as usize, b.ores[k].at.x, b.ores[k].at.y));
        let (lo, hi) = ks.iter().map(|&k| depth(&b.ores[k])).fold((f64::MAX, f64::MIN), |(a, z), d| (a.min(d), z.max(d)));
        let budget = budget.map_or(String::new(), |n| format!(", \"budget_blocks\": {:.0}", n as f64 * scale));
        format!("\"{name}\": {{\"bodies\": {}, \"blocks\": {blocks}, \"ingots\": {ingots}{budget}, \"nearest_m\": {:.0}, \"nearest_at\": [{:.6}, {:.6}, {:.6}], \"depth_m\": [{:.1}, {:.1}]}}", ks.len(), if ks.is_empty() { -1.0 } else { near }, at.x, at.y, at.z, lo, hi)
    };
    let mut out: Vec<String> = if me == 0 {
        BUDGET.iter().map(|&(e, n)| line(e, &|o| MINERALS.kinds[o.kind as usize].gives == e, Some(n))).collect()
    } else {
        let mut gives: Vec<&str> = MINERALS.kinds.iter().filter(|k| k.body == me && !k.gives.is_empty()).map(|k| k.gives.as_str()).collect();
        gives.dedup();
        gives.iter().map(|&e| line(e, &|o| MINERALS.kinds[o.kind as usize].gives == e, None)).collect()
    };
    // the altered rock round each kind's bodies (ADR 0095), blocks per grade outermost first: no metal
    let halo = engine::ore::count_halo(b);
    for (k, kind) in MINERALS.kinds.iter().enumerate().filter(|(_, k)| k.body == me) {
        let l = line(&format!("kind {}", kind.name), &|o| o.kind as usize == k, None);
        // the samples lying over its bodies (ADR 0138)
        let l = if kind.sample.is_some() { format!("{}, \"samples\": {}}}", &l[..l.len() - 1], samples(b, k)) } else { l };
        if kind.halo.is_empty() {
            out.push(l);
            continue;
        }
        let grades: Vec<String> = kind.halo.iter().enumerate().map(|(g, &m)| format!("\"{}\": {}", engine::blocks::BLOCKS.get(m).unwrap().name, (0..b.ores.len()).filter(|&o| b.ores[o].kind as usize == k).map(|o| halo[o][g] as u64).sum::<u64>())).collect();
        out.push(format!("{}, \"halo_blocks\": {{{}}}}}", &l[..l.len() - 1], grades.join(", ")));
    }
    out
}

/// The first pick-ups lying on the generated ground within `NEAR` columns of the spawn in spring (ADR 0288: the
/// flint and loose stone, the first tools' stone): how many, and the nearest's distance in columns.
fn near_spawn(b: &engine::world::Body) -> String {
    use engine::world::CS;
    const NEAR: i32 = 64;
    // the wild crops are rare (60 to 200 a km2, ADR 0378): a wider look, so the report says whether a playthrough can meet one
    const NEAR_WILD: i32 = 400;
    let Some(seed) = b.baked_seed() else { return "null".into() };
    let (f, si, sj) = b.locate(b.spawn);
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let rows = &*engine::clutter::CLUTTER;
    let names = ["flint", "loose stone", "pebbles", "wild potato", "wild carrot"];
    let mut found = vec![(0usize, i32::MAX); names.len()];
    let mut tiles = std::collections::HashMap::new();
    for (i, j) in (si - NEAR_WILD..=si + NEAR_WILD).flat_map(|i| (sj - NEAR_WILD..=sj + NEAR_WILD).map(move |j| (i, j))) {
        if !(0..b.n).contains(&i) || !(0..b.n).contains(&j) {
            continue;
        }
        let tile = tiles.entry((i.div_euclid(CS), j.div_euclid(CS))).or_insert_with(|| b.tile(f, 0, i.div_euclid(CS), j.div_euclid(CS)));
        let Some((_, top, biome)) = engine::clutter::ground(b, tile, f, i, j) else { continue };
        let Some(t) = engine::clutter::pick(b, seed, f, i, j, biome, top, 0, &tile.trees) else { continue };
        let Some(k) = names.iter().position(|n| rows[t.row].name == *n) else { continue };
        // (the common three are counted within reach of a spawn; the wild crops over the wider look)
        if k >= 3 || (i - si).abs().max((j - sj).abs()) <= NEAR {
            found[k] = (found[k].0 + 1, found[k].1.min((i - si).abs().max((j - sj).abs())));
        }
    }
    let parts: Vec<String> = names.iter().zip(found).map(|(n, (c, d))| format!("\"{n}\": {{\"columns\": {c}, \"nearest\": {}}}", if c > 0 { d.to_string() } else { "null".into() })).collect();
    format!("{{\"within\": {NEAR}, \"wild_within\": {NEAR_WILD}, {}}}", parts.join(", "))
}

/// The samples of kind k lying on the generated ground over its bodies' spreads (`clutter::sample`), each column
/// once.
fn samples(b: &engine::world::Body, k: usize) -> usize {
    use engine::world::CS;
    let (Some(seed), Some(row)) = (b.baked_seed(), engine::clutter::SAMPLES[k]) else { return 0 };
    let mut cols = std::collections::BTreeSet::new();
    let mut tiles = std::collections::HashMap::new();
    for o in b.ores.iter().filter(|o| o.kind as usize == k) {
        let r = o.a.max(o.b).max(engine::ore::SAMPLE_SPREAD_M).ceil() as i32 + 1;
        let (ci, cj) = (o.at.x as i32, o.at.y as i32);
        for (i, j) in (ci - r..=ci + r).flat_map(|i| (cj - r..=cj + r).map(move |j| (i, j))) {
            if !(0..b.n).contains(&i) || !(0..b.n).contains(&j) || o.spread(i, j).is_none() {
                continue;
            }
            let tile = tiles.entry((i.div_euclid(CS), j.div_euclid(CS))).or_insert_with(|| b.tile(o.face, 0, i.div_euclid(CS), j.div_euclid(CS)));
            if engine::clutter::ground(b, tile, o.face, i, j).is_some() && engine::clutter::sample(b, seed, o.face, i, j).is_some_and(|t| t.row == row) {
                cols.insert((o.face, i, j));
            }
        }
        tiles.clear();
    }
    cols.len()
}

/// The caves and ore bodies as made, as one number: a Linux server and a Windows client must print the same
/// (ADR 0063: both make them from the map with the platform's float functions).
/// Terra's volcanoes (generation 10 on): where each stands (`at`, a direction for `run=stand at=`), its rim over the
/// sea, its crater's radius, whether it is alive and the layer of its lava lake's level; a live one's chamber (draft
/// eruptions): the melt over its rest and what its plug bears, m3, its overpressure, MPa, and the game years to its
/// next eruption.
fn volcanoes(w: &World) -> Vec<String> {
    let b = &w.bodies[0];
    b.craters()
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let d = b.dir(c.face as usize, c.at.0, c.at.1);
            let m3 = |u: f64| u / engine::liquid::U as f64;
            let chamber = w.chamber(k).map_or(String::new(), |ch| format!(", \"chamber\": {{\"fill_m3\": {:.1}, \"holds_m3\": {:.1}, \"pressure_mpa\": {:.2}, \"next_years\": {:.2}}}", m3(ch.fill), m3(ch.holds), ch.pressure(), ch.next() / w.sky.year));
            format!("{{\"at\": [{:.5}, {:.5}, {:.5}], \"summit_m\": {:.1}, \"crater_m\": {:.1}, \"alive\": {}, \"lake_layer\": {}{chamber}}}", d.x, d.y, d.z, c.v.summit, c.v.crater, c.heat > 0.0, c.lake.map_or("null".into(), |l| l.to_string()))
        })
        .collect()
}

fn made_hash(caves: &[engine::world::Cave], ores: &[engine::ore::OreBody]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |v: u64| {
        for byte in v.to_le_bytes() {
            h = (h ^ byte as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    for c in caves {
        [c.face as u64, c.at.x.to_bits(), c.at.y.to_bits(), c.at.z.to_bits(), c.r.to_bits()].into_iter().for_each(&mut put);
        // a kind's shape too (a plain ball's hash is the one from before the kinds)
        if c.kind != engine::world::Cave::BALL {
            [c.kind as u64, c.h.to_bits(), c.floor.to_bits()].into_iter().for_each(&mut put);
        }
    }
    for o in ores {
        [o.kind as u64, o.face as u64, o.at.x.to_bits(), o.at.y.to_bits(), o.at.z.to_bits(), o.a.to_bits(), o.b.to_bits(), o.h.to_bits(), o.angle.to_bits()].into_iter().for_each(&mut put);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Luna's lit rims in the report (research feature 7): some, and the nearest to her polar ice within her polar cap.
    #[test]
    fn the_report_counts_lunas_lit_rims_and_the_nearest_to_the_ice() {
        use std::sync::Arc;
        let w = World::with_grid(256, 1664, 1, None, Some(Arc::new(engine::bake::luna::bake(1, 1664))), 0.0, engine::world::GENERATION);
        let line = lit_rims(&w.bodies[engine::bodies::moon(&engine::bodies::BODIES).unwrap()]);
        eprintln!("{line}");
        let num = |k: &str| line.split(&format!("\"{k}\": ")).nth(1).and_then(|s| s.split([',', '}']).next()).and_then(|s| s.parse::<f64>().ok());
        assert!(num("rims").unwrap() >= 1.0 && num("cells_2m").unwrap() > 0.0, "{line}");
        assert!(num("nearest_ice_m").is_some_and(|m| m < 500.0) && line.contains("\"nearest_ice_at\": \"at="), "{line}");
    }

    /// The `inside` stand line of Luna's baked tubes puts its feet in air: a world that does not cut them
    /// (generation 4) prints none (the made tubes have their own lines under `caves`).
    #[test]
    fn the_baked_tubes_inside_stand_is_in_air() {
        use std::sync::Arc;
        for gen in [3, 4] {
            let w = World::with_grid(256, 1664, 1, None, Some(Arc::new(engine::bake::luna::bake(1, 1664))), 0.0, gen);
            let b = &w.bodies[engine::bodies::moon(&engine::bodies::BODIES).unwrap()];
            let line = baked_tubes(b);
            let Some(s) = line.split("\"inside\": \"").nth(1) else {
                assert!(gen >= 4 && line.contains("\"inside\": null"), "generation {gen}: {line}");
                continue;
            };
            let v: Vec<f64> = s.trim_start_matches("at=").split([',', ' ', '=', '"']).filter_map(|x| x.parse().ok()).collect();
            let up = glam::DVec3::new(v[0], v[1], v[2]).normalize();
            let feet = b.centre + up * (b.top(up) - v[3] + 0.5);
            let id = w.generated_block(w.block_at(feet));
            assert!(!engine::blocks::BLOCKS.solid(id), "generation {gen}: the stand's feet are in block {id}: {line}");
        }
    }
}
