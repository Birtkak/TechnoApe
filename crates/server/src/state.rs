//! Server: making one, from a save or not, snapshots, recording, ledgers, hashes, the run loop and live data.
use super::*;

impl Server {
    /// A server on the noise land (tests, saves from before the bake).
    pub fn new(planet_n: i32, moon_n: i32, seed: i32, accept: Receiver<ServerLink>) -> Server {
        Server::with_world(World::new(planet_n, moon_n, seed), seed, accept)
    }
    /// A new game's server: its planet baked (ADR 0043), from memory, the disk or baked now.
    pub fn baked(planet_n: i32, moon_n: i32, seed: i32, accept: Receiver<ServerLink>) -> Server {
        Server::with_world(World::baked(planet_n, moon_n, seed), seed, accept)
    }
    /// `baked`, the world of generation `gen` (`Body::gen`): the newest unless `gen=` (`gen_arg`); the
    /// save and the welcome say it, and the block grid follows from it (`world::grid_warp`, ADR 0131). `warp`
    /// warps the grid of a world of an earlier generation (tests; it is in no save).
    pub fn baked_warp(planet_n: i32, moon_n: i32, seed: i32, warp: f64, gen: u8, accept: Receiver<ServerLink>) -> Server {
        let lazy = World::baked_lazy(planet_n, moon_n, seed, warp, gen, true);
        Server::with_world(lazy, seed, accept)
    }
    /// A server on `bodies` (columns and baked map hash of every row, as a save has them; 0163-n-bodies), each body on
    /// the map of its hash (None: noise); a map coming out other than its hash stops the game. `gen`: the world's
    /// generation (`Body::gen`), as the save says (0 if none), also on the noise land since `World::new` makes the
    /// newest (2026-12-05).
    pub fn on_map(bodies: &[(i32, Option<u64>)], seed: i32, gen: u8, accept: Receiver<ServerLink>) -> Server {
        // a world has the rows of its generation (a world from before generation 5 has no Mars)
        let baked = bodies.first().is_some_and(|b| b.1.is_some());
        let rows = engine::bodies::of(gen);
        assert_eq!(bodies.len(), rows.len(), "this world has {} bodies and data/bodies.toml {} of its generation {gen}: it cannot be carried on", bodies.len(), rows.len());
        if !baked {
            return Server::with_world(World::of(rows, bodies.iter().map(|b| (b.0, None)).collect(), seed, 0.0, gen), seed, accept);
        }
        let bake = |row: &'static engine::bodies::Row| row.bake.as_ref().unwrap_or_else(|| panic!("{} has no bake in data/bodies.toml, but this world has a map of it", row.name));
        // the maps it stands on at once, read side by side (the home's on this thread: a bake's bar is this one's)
        let now: Vec<_> = bodies.iter().zip(rows.iter()).enumerate().filter_map(|(i, (&(n, h), row))| h.filter(|_| !engine::world::lazy_row(rows, i)).map(|h| (bake(row), n, h))).collect();
        let mut maps = std::thread::scope(|s| {
            let rest: Vec<_> = now.iter().skip(1).map(|&(b, n, h)| s.spawn(move || b.for_hash(seed, n, h))).collect();
            let first = now.first().map(|&(b, n, h)| b.for_hash(seed, n, h));
            first.into_iter().chain(rest.into_iter().map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))).collect::<Vec<_>>()
        })
        .into_iter();
        // (a body loaded on approach is checked against its hash when it comes in, `World::loader`)
        let list = bodies
            .iter()
            .zip(rows.iter())
            .enumerate()
            .map(|(i, (&(n, h), row))| match h {
                Some(h) if engine::world::lazy_row(rows, i) => (n, engine::world::Source::Later(h)),
                h => {
                    let m = h.map(|_| {
                        let bake = bake(row);
                        maps.next().flatten().unwrap_or_else(|| panic!("this world was played on another map of {} of seed {seed} (map version {}): it cannot be carried on", row.name, bake.version()))
                    });
                    (n, engine::world::Source::Now(m))
                }
            })
            .collect();
        Server::with_world(World::of_sources(rows, list, seed, 0.0, gen), seed, accept)
    }
    pub fn with_world(mut world: World, seed: i32, accept: Receiver<ServerLink>) -> Server {
        // WORLD_LAPS=1: what a load spends its seconds on (a ledger opened, the weather, the seas), as the bake's
        // BAKE_LAPS does for a map
        let laps = std::env::var_os("WORLD_LAPS").is_some();
        let mut t = std::time::Instant::now();
        // (a world handed over with its ledger open, as a test's edited one, keeps it)
        engine::bake::report("the ore ledger", 0.82);
        if world.ore_left.is_none() {
            world.open_ledger();
        }
        if laps {
            eprintln!("[world] the ore ledger: {:.2} s", t.elapsed().as_secs_f64());
            t = std::time::Instant::now();
        }
        let ore_open = world.ore_left.clone().unwrap_or_default();
        engine::bake::report("the weather and its cycle", 0.86);
        let weather = world.bodies[0].map().and_then(|m| {
            let w = engine::weather::Weather::new(m.climate.as_ref()?, None, world.sky.year).expect("a map's climate was checked on load");
            // the water cycle (ADR 0236 stage 3): the coarse land under the air
            Some(w.cycle(m, None).expect("a land at the bake's rest fits its map"))
        });
        if laps {
            eprintln!("[world] the weather and its cycle: {:.2} s", t.elapsed().as_secs_f64());
            t = std::time::Instant::now();
        }
        let seas = Server::seas(&world, weather.as_ref());
        let tide = tide::Tide::of(&world);
        if world.bodies[0].gen >= engine::world::COUNTED_MASS {
            world.weigh = Some(Default::default());
        }
        engine::bake::report("the seas", 0.9);
        if laps {
            eprintln!("[world] the seas: {:.2} s", t.elapsed().as_secs_f64());
        }
        Server {
            air0: weather.as_ref().map_or(0, |w| w.ledger()),
            weather,
            airs: Vec::new(),
            shown_airs: Default::default(),
            seas,
            world,
            seed,
            accept,
            clients: Vec::new(),
            next_id: 1,
            tick: 0,
            data: "data".into(),
            tick0: 0,
            storm_phase: None,
            dust_phase: Default::default(),
            acid: Default::default(),
            vent_phase: Default::default(),
            flood_phase: Default::default(),
            sleep_vote: Vec::new(),
            sleeping: None,
            warp: 1,
            dt: 1.0 / TICK_HZ,
            debt: 0.0,
            rec: None,
            absent: BTreeMap::new(),
            taken_in: BTreeMap::new(),
            pages: Vec::new(),
            loaded: None,
            autosave: None,
            admin_all: true,
            ops: BTreeSet::new(),
            saving: None,
            regions: None,
            made: 0,
            removed: 0,
            sealed: f64::NEG_INFINITY,
            pours: Vec::new(),
            water_skipped: 0,
            air_ready: false,
            airs_told: false,
            save_owed: false,
            water_bytes: 0,
            tiles: FxMap::default(),
            far_built: FxMap::default(),
            far_queue: VecDeque::new(),
            far_queued: FxMap::default(),
            near: FxMap::default(),
            tick_ms: None,
            watchdog_s: 10.0,
            slow: VecDeque::new(),
            // TICK_LAPS=1: where a tick's time goes, by its parts (`Laps`), as WORLD_LAPS does for a load
            laps: std::env::var_os("TICK_LAPS").map(|_| Laps::default()),
            map_post: None,
            ore_open,
            herds: engine::herds::compiled(seed),
            defs: None,
            waves_owed: false,
            live_data: false,
            still_water: false,
            water_cap: WATER_CAP,
            sim_reach: SIM_REACH,
            herds_loaded: None,
            atmos_loaded: None,
            falls: Default::default(),
            meteors: Vec::new(),
            shelter: None,
            stowed: Vec::new(),
            fall_t: None,
            shower_t: None,
            shower_asker: None,
            showering: Vec::new(),
            warned: Vec::new(),
            quiet: Vec::new(),
            fall_asker: None,
            flying: Vec::new(),
            bombs: 0,
            sky: Vec::new(),
            sky_at: None,
            force: None,
            struck: f64::NAN,
            strikes: Vec::new(),
            snow_always: false,
            piles: BTreeMap::new(),
            piles_changed: Vec::new(),
            item_made: BTreeMap::new(),
            worked: None,
            factory: Default::default(),
            alarms: Default::default(),
            lights: Default::default(),
            belt_heads: Default::default(),
            matter_out: BTreeMap::new(),
            taken: BTreeMap::new(),
            taken_changed: Vec::new(),
            furnaces: BTreeMap::new(),
            chests: BTreeMap::new(),
            crops: BTreeSet::new(),
            decay: BTreeSet::new(),
            decaying: BTreeSet::new(),
            saplings: BTreeSet::new(),
            unripe: BTreeSet::new(),
            elec: Default::default(),
            shafts: Default::default(),
            chutes: BTreeSet::new(),
            loaders: Vec::new(),
            funnels: BTreeSet::new(),
            takers: Vec::new(),
            full_ends: HashMap::new(),
            stood: HashMap::new(),
            drains: HashMap::new(),
            old_ends: Default::default(),
            split: BTreeSet::new(),
            belts_told: false,
            bots: Default::default(),
            boilers: Default::default(),
            pipes: Default::default(),
            drills: Default::default(),
            drones: Default::default(),
            avatars: Default::default(),
            rovers: Default::default(),
            ins: Default::default(),
            dials: Default::default(),
            oil: Default::default(),
            cool: Default::default(),
            mills: Vec::new(),
            mills_found: false,
            mining: Default::default(),
            strips: Default::default(),
            stops: Default::default(),
            diggers: Default::default(),
            silos: Default::default(),
            autos: Default::default(),
            signals: Default::default(),
            rooms: Default::default(),
            suns: Default::default(),
            gears: Default::default(),
            rooms_full: Default::default(),
            shots: Default::default(),
            lifters: Default::default(),
            aways: Default::default(),
            findings: Vec::new(),
            carts: Vec::new(),
            cart_next: 0,
            carts_sent: Vec::new(),
            lifts: Vec::new(),
            space: Default::default(),
            balloons: Vec::new(),
            ships: Vec::new(),
            sites: BTreeMap::new(),
            left: BTreeMap::new(),
            bags: BTreeMap::new(),
            burns: BTreeMap::new(),
            shards: Vec::new(),
            moored: BTreeMap::new(),
            tanks: BTreeMap::new(),
            flown: BTreeSet::new(),
            runs: Default::default(),
            places_sent: Vec::new(),
            fuelling: Default::default(),
            grav: Default::default(),
            grav_wait: Default::default(),
            fires_changed: Vec::new(),
            pots: BTreeSet::new(),
            atmos: Vec::new(),
            sea_m3: Vec::new(),
            tide,
            heats: BTreeMap::new(),
            gas: Default::default(),
            gas_sources: Vec::new(),
            gas_fires: Vec::new(),
            gas_sent: false,
            gas_due: Vec::new(),
            digs: Vec::new(),
            forming: Vec::new(),
            pouring: Vec::new(),
            dev_heat: FxMap::default(),
            dev_owed: FxMap::default(),
            dev_taken: 0,
            burning: Default::default(),
            tiles_asked: Default::default(),
            events: Vec::new(),
            loads: Default::default(),
            looks: looks_listed(std::path::Path::new("data/models")),
            charts: BTreeMap::new(),
            designs: BTreeMap::new(),
            worn: BTreeMap::new(),
            looks_due: false,
            street: Default::default(),
            reached: Default::default(),
            away: Default::default(),
            tallies: Default::default(),
            labels: Default::default(),
            rules: Default::default(),
            finds: Default::default(),
            boosts: Default::default(),
        }
    }

    /// The herds kept beside save `save` (`<save>.herds`, ADR 0083): none means no herd was met; players' charts
    /// (`<save>.charts`) and the rest are read the same way. One that cannot be read is told on stderr and kept under
    /// another name (`read_beside`), and its part of the world starts anew.
    pub fn read_herds(&mut self, save: &Path) {
        read_beside(save, "atmos", |b| {
            self.atmos = postcard::from_bytes(b).map_err(|e| e.to_string())?;
            self.atmos_loaded = Some(b.to_vec());
            Ok(())
        });
        read_beside(save, "charts", |b| Ok(self.charts = postcard::from_bytes(b).map_err(|e| e.to_string())?));
        // the BlockCutter's pieces and designs (`<save>.cuts`, ADR 0420): the cells already name them
        read_beside(save, "cuts", |b| {
            let (table, designs) = postcard::from_bytes::<CutsFile>(b).map_err(|e| e.to_string())?;
            for (id, c) in table {
                self.world.cuts.put(id, c);
            }
            self.designs = designs;
            Ok(())
        });
        // the prospecting drills and what they found (`<save>.survey`, ADR 0475)
        read_beside(save, "survey", |b| self.read_survey(b));
        // the satellites and flights (`<save>.space`, [draft])
        read_beside(save, "space", |b| self.read_space(b));
        // (a save that holds the two itself counts: the files may be a save older or younger, `Save::out`)
        self.read_out();
        read_beside(save, "herds", |b| {
            self.herds.load(b).map_err(|e| e.to_string())?;
            self.herds_loaded = Some(b.to_vec());
            Ok(())
        });
    }

    fn read_survey(&mut self, b: &[u8]) -> Result<(), String> {
        let (drills, findings) = postcard::from_bytes::<crate::drills::SurveyFile>(b).map_err(|e| e.to_string())?;
        (self.drills, self.findings) = (drills.into_iter().collect(), findings);
        Ok(())
    }

    fn read_space(&mut self, b: &[u8]) -> Result<(), String> {
        let mut kept = crate::space::Kept::from_bytes(b)?;
        kept.check(&self.world);
        self.space.kept = kept;
        Ok(())
    }

    /// What the save loaded holds of the satellites, the rockets, the drills and the finds (`Save::out`), if it does.
    fn read_out(&mut self) {
        let Some((space, survey)) = self.loaded.as_ref().and_then(|s| s.out.clone()) else { return };
        for (what, got) in [("satellites and rockets", self.read_space(&space)), ("drills and finds", self.read_survey(&survey))] {
            if let Err(e) = got {
                eprintln!("[technoape-server] the save's {what} unread: {e}");
            }
        }
    }

    /// Writes the pieces' table and the designs (`<save>.cuts`, ADR 0420) beside the save at `path`, before the save.
    pub(super) fn write_cuts((_, _, _, cuts, _, _): &Beside, path: &Path) -> std::io::Result<()> {
        crate::save::synced(cuts, &path.with_extension("cuts.tmp"), &path.with_extension("cuts"))
    }

    /// Writes the herds, the players' charts (`charts`, postcard) and the bodies' air (`atmos`, postcard) beside the save at `path`, each through a
    /// temporary file synced as the save's is.
    pub(super) fn write_herds((herds, charts, atmos, _, survey, space): &Beside, path: &Path) -> std::io::Result<()> {
        // the herds first: charts that cannot be written never cost them
        crate::save::synced(herds, &path.with_extension("herds.tmp"), &path.with_extension("herds"))?;
        crate::save::synced(charts, &path.with_extension("charts.tmp"), &path.with_extension("charts"))?;
        crate::save::synced(survey, &path.with_extension("survey.tmp"), &path.with_extension("survey"))?;
        crate::save::synced(space, &path.with_extension("space.tmp"), &path.with_extension("space"))?;
        crate::save::synced(atmos, &path.with_extension("atmos.tmp"), &path.with_extension("atmos"))
    }

    /// What `write_herds` writes: the herds' bytes, the charts' and the bodies' air's.
    pub(super) fn beside(&self) -> Beside {
        let (space, survey) = self.out();
        let cuts: CutsFile = (self.world.cuts.all().filter(|c| c.1.shape.count() > 0).collect(), self.designs.clone());
        (self.herds.to_bytes(), postcard::to_allocvec(&self.charts).expect("the charts serialise"), postcard::to_allocvec(&self.atmos).expect("the air serialises"), postcard::to_allocvec(&cuts).expect("the pieces serialise"), survey, space)
    }

    /// The satellites, rockets, drills and finds as bytes (`Save::out`).
    fn out(&self) -> (Vec<u8>, Vec<u8>) {
        let survey: crate::drills::SurveyFile = (self.drills.iter().map(|(k, d)| (*k, d.clone())).collect(), self.findings.clone());
        (self.space.kept.to_bytes(), postcard::to_allocvec(&survey).expect("the survey serialises"))
    }

    /// A server that carries on from `save` (its seed and planet win over any given elsewhere).
    pub fn from_save(save: Save, accept: Receiver<ServerLink>) -> Server {
        engine::world::known_generation(save.gen).unwrap_or_else(|e| panic!("{e}"));
        let mut s = Server::on_map(&save.bodies, save.seed, save.gen, accept);
        s.load_wet(&save.water);
        for (b, m) in &save.edits {
            s.world.set_block(*b, *m);
        }
        // (before anything below edits more)
        s.restore_weigh(&save.weight);
        s.note_crops(&save.edits);
        s.note_power(&save.edits);
        s.rooms_full = s.elec.machines.iter().filter(|m| crate::luna::is_habitat(*m.1)).map(|m| *m.0).chain(save.edits.iter().filter(|e| engine::ship::is_air(e.1)).map(|e| key(e.0))).collect();
        s.note_pipes(&save.edits);
        // the works ([draft]): the rock the wells cooled, and the tanks of the liquefiers still standing
        s.restore_works(&save.edits, &save.works);
        s.note_dials(&save.edits);
        s.note_shafts(&save.edits);
        s.note_chutes(&save.edits);
        s.old_ends = save.old_ends.iter().map(|o| (key(o.0), o.1)).collect();
        if save.version < 29 {
            s.find_old_ends(&save.edits);
        }
        s.note_space(&save.edits);
        s.note_loaders(&save.edits);
        s.note_drones(&save.edits);
        s.avatars = save.edits.iter().filter(|e| crate::avatars::is_pad(e.1)).map(|e| (key(e.0), None)).collect();
        s.note_rovers(&save.edits);
        s.note_bases(&save.edits);
        s.note_robots(&save.edits);
        s.restore_robots(&save.robots, &save.marks);
        s.restore_elevators(&save.edits, &save.elevators);
        // a multiblock that forms as it loads is a part and a furnace as one formed in play is
        let mut formed = save.edits.iter().filter(|e| engine::multiblocks::heart(e.1).is_some()).copied().collect();
        s.boilers(&mut formed);
        s.note_crops(&formed);
        s.note_shafts(&formed);
        s.note_loaders(&formed);
        s.note_elevators(&formed);
        s.note_pipes(&formed);
        // the stores' charge (ADR 0438), into the stores the edits made
        s.restore_charges(&save.charge);
        // and the cables' heat (ADR 0441)
        s.restore_cable_heat(&save.cable_heat);
        // and the pole lines strung ([draft])
        s.restore_spans(&save.spans);
        // and the casings' heat and the pumps' pressure ([draft])
        s.restore_cooling(&save.cooling);
        // a lift saved on its way goes on, empty, to its next stop ([draft]): a ride is not saved, its car is
        for &(b, m) in &save.edits {
            if crate::lifts::is_lift(m) {
                s.lift_goes_on(b);
            }
        }
        // a block saved mid-fall, or over a hole it had not fallen into yet, carries on (ADR 0079): each falling
        // block of the edits, and the one over each dug cell when it falls, is looked at once
        for (b, m) in &save.edits {
            let over = Block { pos: b.pos + glam::IVec3::Z, ..*b };
            if BLOCKS.get(*m).is_some_and(|d| d.falls) {
                s.falls.poke(*b);
            } else if *m == AIR && BLOCKS.get(s.world.block(over)).is_some_and(|d| d.falls) {
                s.falls.poke(over);
            }
        }
        // every ice block an edit set or laid open is followed again (water's phases; their melt so far is not saved)
        for (b, _) in &save.edits {
            s.world.watch_ice_near(*b);
        }
        // the clock of the save's last step first (a save's tick is one past it): its water is restored at that
        // step's second, and the next step's once-a-second work falls when the running world's did
        s.world.time = save.tick.saturating_sub(1) as f64 / TICK_HZ;
        // (nobody rides yet; one off this planet's grid, or two in a cell, from a damaged save, left out)
        for c in &save.carts {
            if s.exists(c.at) && (0.0..=1.0).contains(&c.s) && c.v.abs() <= engine::rail::FASTEST && s.carts.iter().all(|o| o.at != c.at && o.id != c.id) {
                s.carts.push(engine::rail::Cart { rider: None, ..*c });
            }
        }
        s.cart_next = s.carts.iter().map(|c| c.id).max().unwrap_or(0);
        // the scars on its land (ADR 0351), before its water, which lies in their bowls
        let n = s.world.bodies.len();
        for &(b, m) in save.melts.iter().filter(|m| (m.0 as usize) < n && m.1.dir.is_normalized()) {
            s.world.set_melt(b as usize, m);
        }
        s.world.quiet = save.quiet.iter().cloned().collect();
        for &(b, sc) in &save.scars {
            if (b as usize) < s.world.bodies.len() {
                s.world.add_scar(b as usize, sc);
            }
        }
        // where its sea stood, before the water that lies in it
        if let Some(&(_, k)) = save.reaches.1.iter().find(|r| r.0 == tide::SAVED) {
            s.world.set_tide(0, k as i32);
        }
        let World { bodies, edits, water, time, .. } = &mut s.world;
        water.restore(&engine::world::Solid::at(bodies, edits, *time), &save.water);
        water.restore_gens(&save.water, &save.gens);
        water.restore_heat(&engine::world::Solid::at(bodies, edits, *time), &save.heat.0, &save.kinds);
        water.froze = save.heat.1.iter().copied().collect();
        (water.vapour, water.spilt, water.waiting) = (save.booked.0.iter().copied().collect(), save.booked.1.iter().copied().collect(), save.booked.2.clone());
        (water.chambers, water.erupted) = save.chambers.clone();
        water.crust = save.crust.iter().map(|&(c, k, f, u)| ((c, k), (f, u))).collect();
        (water.ground_extra, water.rim) = (save.ground.0, save.ground.1);
        water.aquifer = save.ground.2.iter().cloned().collect();
        (s.made, s.removed, water.sea_extra) = (save.made, save.removed, save.sea_extra);
        water.rained = save.reaches.0;
        water.reach_extra = save.reaches.1.iter().copied().filter(|r| r.0 != engine::liquid::POURED && r.0 != tide::SAVED).collect();
        water.poured = save.reaches.1.iter().find(|r| r.0 == engine::liquid::POURED).map_or(0, |r| r.1);
        water.rain_held = save.rain.0.iter().copied().collect();
        water.steps = save.rain.2;
        water.level_reshaped(&engine::world::Solid::at(bodies, edits, *time), &save.water);
        if save.version < 27 {
            let took = water.clear_sheets(&engine::world::Solid::at(bodies, edits, *time));
            if took > 0 {
                eprintln!("[technoape-server] an older save: {} blocks of water taken off the sea ice", took / engine::liquid::U);
            }
        }
        s.tick0 = save.tick;
        // the pipes' water (ADR 0418), after `removed`, which books any whose pipe is gone
        s.world.belts = engine::belt::Belts::of(save.belts.clone());
        s.restore_pipes(&save.pipes, &save.steam, &save.pipe_heat, &save.pipe_kinds);
        // the stored lakes that fall are held and fed again (ADR 0236 stage 1; not saved)
        s.world.restore_falls();
        // the aquifers of what was stored are warmed before the first tick: the first seep would otherwise ask the
        // map for every column of a broken world on the tick (2.9 s, docs/perf-debt.md)
        s.world.warm_aquifers();
        // the air carries on from the save; an older save on a map with a climate starts from the map's
        if let (Some(state), Some(m)) = (&save.air, s.world.bodies[0].map().filter(|m| m.climate.is_some())) {
            match engine::weather::Weather::new(m.climate.as_ref().unwrap(), Some(state), s.world.sky.year) {
                Ok(w) => {
                    let w = match w.cycle(m, save.land.as_ref()) {
                        Ok(w) => w,
                        Err(e) => {
                            eprintln!("[technoape-server] the save's land does not fit its map ({e}): it starts from the bake's rest");
                            engine::weather::Weather::new(m.climate.as_ref().unwrap(), Some(state), s.world.sky.year).unwrap().cycle(m, None).unwrap()
                        }
                    };
                    s.weather = Some(w.with_pending(save.rain.1.clone(), s.tick));
                }
                Err(e) => eprintln!("[technoape-server] the save's air does not fit its map ({e}): it starts from the map's"),
            }
        }
        s.world.snow.restore(&save.snow);
        s.air0 = s.weather.as_ref().map_or(0, |w| w.ledger()) + s.world.water.rained as i128 + (s.world.snow.lent - s.world.snow.owing()) as i128;
        let cols: Vec<Col> = save.water.iter().map(|w| w.0).collect();
        s.water_changed(&cols);
        s.absent = save.players.iter().map(|p| (p.name.clone(), p.clone())).collect();
        // the piles, and the players of a save from before slots (ADR 0074): their stacks into slots, what does
        // not fit laid at their feet
        // the bodies first (ADR 0226): what is laid below is let go among them as loose stacks (ADR 0341)
        s.world.rigid = save.rigid.clone();
        // balloons in flight: a ridden one hangs where it was for its rider to come back aboard
        s.balloons = save.balloons.iter().filter(|b| s.world.rigid.get(b.0).is_some()).map(|&(body, flight, ridden)| balloons::Balloon::saved(body, flight, ridden)).collect();
        s.load_ships(&save.ships);
        s.load_holes(&save.holes);
        s.load_faults(&save.faults);
        for (b, own, eaten) in &save.acid {
            s.acid.own.insert(key(*b), own.clone());
            if *eaten {
                s.acid.eaten.insert(key(*b));
            }
        }
        s.load_airships(&save.airships);
        s.load_yards(&save.yards);
        // (their frames before anyone steps: a client has them as it joins)
        let hung = s.hung();
        s.world.set_frames(&hung);
        s.load_cranes(&save.cranes);
        s.load_rovers(&save.rovers, &save.crafts);
        s.load_carried(&save.carried);
        s.load_aims(&save.aims);
        s.load_runs(&save.runs);
        s.load_left(&save.left);
        s.load_ends(&save.ends);
        // ejecta flying when it was saved fly on by gravity (ADR 0350 review: the solver would let them through the
        // ground), and those the water slowed sink on (ADR 0396); a lava bomb keeps to the solver
        let bomb = engine::blocks::BLOCKS.id("lava bomb");
        s.flying = s.world.rigid.list.iter().filter(|b| b.cells.len() == 1 && b.loose.is_none() && b.cells[0] != bomb && !b.asleep && (b.v.length() > crate::commands::REST_V || s.world.fluid_surface(b.pos).is_some())).map(|b| (b.id, 0)).collect();
        // their shapes now: players step before the bodies do, and stand on them from the first tick
        for b in &mut s.world.rigid.list {
            b.shape();
            // the tick starts at 0 again: a wait from the last session would hold for hours
            if let Some(l) = &mut b.loose {
                l.wait = (0, 0);
            }
        }
        // (any whose slots do not fit: a save from before slots, a pack or a stack made smaller in data/items.toml)
        // (a chest's slots lie in the same list, `CHEST_SLOTS` long where a pile's are `PILE_SLOTS`: lane C)
        let chest = |p: &&(Block, Vec<Slot>)| p.1.len() == items::CHEST_SLOTS;
        // (one whose stacks no longer fit, a stack made smaller in data/items.toml, packed again; what is over lies on it)
        // (a silo's one stack is as big as a silo: packed by the stack, most of it would lie on the ground after every load)
        let silos: std::collections::HashSet<PileKey> = save.edits.iter().filter(|e| crate::goods::is_silo(e.1)).map(|e| key(e.0)).collect();
        let full = |b: &Block, v: &[Slot]| silos.contains(&key(*b)) && v[0].is_some_and(|s| (1..=crate::goods::SILO).contains(&s.n)) && v[1..].iter().all(|s| s.is_none());
        for (b, old) in save.held.piles.iter().filter(chest) {
            if items::stacks_fit(old) || full(b, old) {
                s.chests.insert(key(*b), old.clone());
                continue;
            }
            let mut slots = vec![None; items::CHEST_SLOTS];
            let over: Vec<Stack> = old.iter().flatten().filter_map(|st| Some(Stack { n: items::add(&mut slots, 0..items::CHEST_SLOTS, *st), ..*st }).filter(|o| o.n > 0)).collect();
            s.chests.insert(key(*b), slots);
            s.lay(*b, over, (0, 0));
        }
        s.piles = save.held.piles.iter().filter(|p| !chest(p) && items::stacks_fit(&p.1)).map(|(b, slots)| (key(*b), Pile { slots: slots.clone(), wait: (0, 0) })).collect();
        for (b, slots) in save.held.piles.iter().filter(|p| !chest(p) && !items::stacks_fit(&p.1)) {
            let over: Vec<Stack> = slots.iter().flatten().filter(|s| s.n > 0).flat_map(|s| items::stacks(s.item, s.n as u32).map(|t| Stack { payload: s.payload, ..t })).collect();
            s.lay(*b, over, (0, 0));
        }
        // a save from before the ape's own rows (ADR 0288): its rows and cells move up past the new rows
        for p in s.absent.values_mut().filter(|p| [items::OLD_APE_SLOTS, items::OLD_APE_SLOTS + items::CRAFT].contains(&p.slots.len())) {
            p.slots.splice(items::ROWS_AT..items::ROWS_AT, [None; items::BASE_ROWS]);
        }
        // a save from before the crafting grid (ADR 0140) has no cells: empty ones
        for p in s.absent.values_mut().filter(|p| p.slots.len() == items::APE_SLOTS) {
            p.slots.resize(items::SLOTS, None);
        }
        // a save from before the clothes (ADR 0298): none worn; from before the offhand (ADR 0321): nothing in it
        // from before the armour's slots (ADR 0479): a chest plate or leggings worn in the clothes' slot moves to its own
        for p in s.absent.values_mut().filter(|p| [items::WEAR_AT, items::OFFHAND, items::ARMOUR_AT, items::ARMOUR_AT + 2].contains(&p.slots.len())) {
            p.slots.resize(items::SLOTS, None);
            // (and a helmet or armoured boots from before their own, ADR 0481)
            for k in 0..4 {
                let to = p.slots[items::WEAR_AT + k].and_then(|s| items::worn_at(s.item)).filter(|&to| to >= items::ARMOUR_AT);
                if let Some(to) = to {
                    p.slots[to] = p.slots[items::WEAR_AT + k].take();
                }
            }
        }
        let old: Vec<String> = s.absent.iter().filter(|(_, p)| !items::ape_fits(&p.slots)).map(|(n, _)| n.clone()).collect();
        for n in old {
            let p = s.absent.get_mut(&n).unwrap();
            let stacks = std::mem::replace(&mut p.slots, items::ape());
            let over: Vec<Stack> = stacks.into_iter().flatten().filter_map(|st| Some(Stack { n: items::give(&mut p.slots, st), ..st }).filter(|o| o.n > 0)).collect();
            let feet = DVec3::from_array(p.pos);
            let at = s.world.block_at(feet + phys::up(&s.world, feet) * 0.5);
            s.lay(at, over, (0, 0));
        }
        // the furnaces (ADR 0141): one whose stacks no longer fit lays them where it stands, as a pile's
        // (one of fewer slots, from a recording's save that skipped the save's load, padded as that load does: the review of ADR 0492)
        for (b, f) in &save.held.furnaces {
            let mut f = f.clone().whole();
            // (a cast chosen before ADR 0323 means nothing now, and would keep an empty fire from being let go)
            f.choice = f.choice.filter(|_| engine::recipes::RECIPES.furnace(s.world.block(*b)).is_some_and(|d| d.assembles));
            if items::stacks_fit(&f.slots) && f.slots.len() == engine::furnace::SLOTS {
                s.furnaces.insert(key(*b), f);
            } else {
                let over: Vec<Stack> = f.slots.iter().flatten().filter(|s| s.n > 0).flat_map(|s| items::stacks(s.item, s.n as u32).map(|t| Stack { payload: s.payload, ..t })).collect();
                s.lay(*b, over, (0, 0));
            }
        }
        s.piles_changed.clear();
        s.taken =save.held.taken.iter().map(|(b, y)| (key(*b), *y)).collect();
        s.item_made = s.held_now();
        s.worn = save.looks.iter().cloned().collect();
        // a save's piles (ADR 0074) are let go as loose stacks where they lay (ADR 0341); a death's mark on one goes
        // with them
        let piles = std::mem::take(&mut s.piles);
        for (k, p) in piles {
            let b = unkey(k);
            let owner = s.absent.iter().find(|(_, a)| a.marks.death.contains(&b)).map(|(n, _)| super::piles::mark_of(n)).unwrap_or(0);
            let ids = s.let_go(s.world.block_centre(b), DVec3::ZERO, p.slots.into_iter().flatten().collect(), (0, 0), owner);
            if owner == 0 {
                continue;
            }
            for a in s.absent.values_mut().filter(|a| a.marks.death.contains(&b)) {
                a.marks.death.retain(|d| *d != b);
                let cells: Vec<Block> = ids.iter().filter_map(|id| s.world.rigid.get(*id)).map(|r| s.world.block_at(r.pos)).collect();
                a.marks.extend_death(cells.into_iter());
            }
        }
        // the dev heat gun's heat (ADR 0361 amended), kept under the world as loaded
        s.dev_heat = save.dev_heat.0.iter().copied().collect();
        s.dev_owed = save.dev_heat.1.iter().copied().collect();
        s.restore_alarms(&save.alarms);
        *s.factory.output() = save.output.clone();
        s.factory.restore_last(save.lasts.clone());
        // (what no body can be, in a broken file, is left out)
        let sound = |t: &TakenIn| (0.0..=vitals::MAX as f64).contains(&t.0.left) && (0.0..=60.0).contains(&t.1.c) && t.2.msv >= 0.0 && t.2.msv.is_finite();
        s.taken_in = save.taken.iter().filter(|t| sound(&t.1) && s.absent.contains_key(&t.0)).cloned().collect();
        s.street.read(save.street);
        s.reached = save.reached.clone();
        s.tallies = save.tallies.clone();
        s.labels = save.labels.clone().sound(|b| s.exists(b));
        s.rules = save.rules;
        s.finds.file = save.finds.clone().sound(|b| s.exists(b));
        s.boosts = save.boosts.iter().map(|(n, v)| (n.clone(), Boosts::read(v))).collect();
        s.loaded = Some(save);
        s.read_out();
        s
    }

    /// Everything a save holds, from the current state.
    pub fn snapshot(&self) -> Save {
        let mut edits: Vec<(Block, u16)> =
            self.world.edits.iter().flat_map(|(k, cells)| cells.iter().map(move |(pos, m)| (Block { body: k.body, face: k.face, pos: *pos }, *m))).collect();
        edits.sort_unstable_by_key(|(b, _)| (b.body, b.face, b.pos.x, b.pos.y, b.pos.z));
        Save { edits, ..self.head() }
    }

    /// An incremental save to `path` (ADR 0466, `save::Regions`): the header and only the regions whose edits changed
    /// since the last one taken here (every region on the first save to `path`, or after a failed one).
    pub fn snapshot_regions(&mut self, path: &Path) -> save::Regions {
        use save::Region;
        let touched: Vec<engine::world::Key> = self.world.touched.drain().collect();
        let (n, mut index, full) = match self.regions.take() {
            Some((p, n, index)) if p == path => (n + 1, index, false),
            // a new number each run, so no file a header on disk names is ever written over
            _ => (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64), BTreeMap::new(), true),
        };
        let mut fresh: BTreeMap<Region, Vec<(Block, u16)>> = touched.into_iter().map(|k| (Region::of(k), Vec::new())).collect();
        for (k, cells) in &self.world.edits {
            let r = Region::of(*k);
            if full {
                fresh.entry(r).or_default();
            }
            if let Some(v) = fresh.get_mut(&r) {
                v.extend(cells.iter().map(|(pos, m)| (Block { body: k.body, face: k.face, pos: *pos }, *m)));
            }
        }
        for (r, v) in &mut fresh {
            v.sort_unstable_by_key(|(b, _)| (b.body, b.face, b.pos.x, b.pos.y, b.pos.z));
            if v.is_empty() {
                index.remove(r);
            } else {
                index.insert(*r, n);
            }
        }
        fresh.retain(|_, v| !v.is_empty());
        let out = save::Regions { head: Save { out: Some(self.out()), ..self.head() }, n, fresh: fresh.into_iter().collect(), index: index.iter().map(|(r, n)| (*r, *n)).collect() };
        self.regions = Some((path.to_path_buf(), n, index));
        out
    }

    /// Everything a save holds but the edits.
    fn head(&self) -> Save {
        let edits = Vec::new();
        let mut players = self.absent.clone();
        for c in self.clients.iter().filter(|c| !c.player.name.is_empty()) {
            let s = saved_in(c, &self.world);
            players.insert(s.name.clone(), s);
            // (the body of one who works through a player drone lies among the absent; what its player learnt goes with it)
            if let Some(b) = players.get_mut(&c.player.name).filter(|_| c.avatar.is_some()) {
                b.journal = engine::journal::JOURNAL.saved(&c.journal);
            }
        }
        Save {
            version: save::VERSION,
            seed: self.seed,
            bodies: self.bodies(),
            pieces: [0; 4],
            blocks: save::registry(),
            edits,
            players: players.into_values().collect(),
            water: self.world.water.all(),
            made: self.made,
            removed: self.removed,
            sea_extra: self.world.water.sea_extra,
            tick: self.tick0.wrapping_add(self.tick),
            air: self.weather.as_ref().map(|w| w.state()),
            // (what the rivers poured, ADR 0236 stage 1, among them under a key no reach has: no new tail)
            reaches: (self.world.water.rained, self.world.water.reach_extra.iter().map(|(&a, &x)| (a, x)).chain((self.world.water.poured != 0).then_some((engine::liquid::POURED, self.world.water.poured))).chain(Some((tide::SAVED, self.world.bodies[0].tide() as i64)).filter(|t| t.1 != 0)).collect()),
            // after `air`: its `state` takes a job in flight back, which `pending` then names
            rain: (self.world.water.rain_held.iter().map(|(&a, &x)| (a, x)).collect(), self.weather.as_ref().and_then(|w| w.pending(self.tick)), self.world.water.steps),
            held: save::Held { items: ITEMS.table(), piles: self.piles.iter().map(|(k, p)| (unkey(*k), p.slots.clone())).chain(self.chests.iter().filter(|(k, _)| engine::rover::of_rack(unkey(**k)).is_none()).map(|(k, c)| (unkey(*k), c.clone()))).collect(), taken: self.taken.iter().map(|(k, y)| (unkey(*k), *y)).collect(), furnaces: self.furnaces.iter().map(|(k, f)| (unkey(*k), f.clone())).collect() },
            gen: self.world.bodies[0].gen,
            dev_heat: {
                let mut cells: Vec<(Block, f64)> = self.dev_heat.iter().map(|(b, e)| (*b, *e)).collect();
                cells.sort_unstable_by_key(|c| key(c.0));
                let mut owed: Vec<(u8, f64)> = self.dev_owed.iter().map(|(k, u)| (*k, *u)).collect();
                owed.sort_unstable_by_key(|o| o.0);
                (cells, owed)
            },
            heat: (self.world.water.heats(), self.world.water.froze.iter().map(|(&k, &u)| (k, u)).collect()),
            booked: (self.world.water.vapour.iter().map(|(&k, &u)| (k, u)).collect(), self.world.water.spilt.iter().map(|(&k, &u)| (k, u)).collect(), self.world.water.waiting.clone()),
            kinds: self.world.water.heat_kinds(),
            chambers: (self.world.water.chambers.clone(), self.world.water.erupted),
            crust: self.world.water.crust.iter().map(|(&(c, k), &(f, u))| (c, k, f, u)).collect(),
            snow: if self.world.snow.bare() { Default::default() } else { self.world.snow.state() },
            ground: (self.world.water.ground_extra, self.world.water.rim, self.world.water.aquifer.iter().map(|(&k, c)| (k, c.clone())).collect()),
            gens: self.world.water.gens(),
            looks: self.worn.iter().map(|(n, l)| (n.clone(), l.clone())).collect(),
            rigid: self.world.rigid.clone(),
            land: self.weather.as_ref().and_then(|w| w.land_state()),
            carts: self.carts.clone(),
            melts: self.melts(),
            pipes: self.pipes.net.cells().filter(|c| c.1 != 0).collect(),
            steam: (self.pipes.net.cells().map(|c| (c.0, self.pipes.net.steam(c.0).unwrap_or(0))).filter(|c| c.1 != 0).collect(), self.pipes.net.loose),
            charge: self.charges(),
            cable_heat: self.cable_heats(),
            pipe_heat: self.pipes.net.cells().filter(|c| c.1 > 0).map(|c| (c.0, self.pipes.net.heat(c.0).unwrap_or(0))).collect(),
            works: self.works_file(),
            balloons: self.balloons_file(),
            ships: self.ships_file(),
            holes: self.holes_file(),
            faults: self.faults_file(),
            acid: self.acid.own.iter().map(|(k, own)| (unkey(*k), own.clone(), self.acid.eaten.contains(k))).collect(),
            airships: self.airships_file(),
            spans: self.span_list(),
            elevators: self.elevators_file(),
            old_ends: self.old_ends.iter().map(|o| (unkey(o.0), o.1)).collect(),
            yards: self.yards_file(),
            quiet: self.world.quiet.clone().into_iter().collect(),
            cranes: self.cranes_file(),
            rovers: self.rovers_file(),
            carried: self.carried_file(),
            aims: self.aims_file(),
            runs: self.runs_file(),
            weight: self.weigh_file(),
            alarms: self.alarms_file(),
            output: self.factory.output_file(),
            // (on a body not in yet nobody can tell: kept)
            lasts: self.factory.last_file(|k, m| !self.world.loaded(k.0 as usize) || crate::factory::kind(self.world.block(unkey(k))) == m),
            crafts: self.crafts_file(),
            left: self.left_file(),
            ends: self.ends_file(),
            out: None,
            taken: {
                let mut t = self.taken_in.clone();
                t.extend(self.clients.iter().filter(|c| !c.player.name.is_empty()).map(|c| (c.player.name.clone(), taken_in(c))));
                t.retain(|_, t| *t != TakenIn::default());
                t.into_iter().collect()
            },
            street: self.street.file(),
            reached: self.reached.clone(),
            tallies: self.tallies.clone(),
            labels: self.labels.clone(),
            rules: self.rules,
            finds: self.finds.file.clone(),
            boosts: self.boosts.iter().map(|(n, b)| (n.clone(), b.named())).collect(),
            cooling: self.cooling_file(),
            pipe_kinds: self.pipes.net.cells().filter(|c| c.1 > 0).filter_map(|c| Some((c.0, self.pipes.net.kind(c.0).filter(|&k| k != engine::fluids::WATER)?))).collect(),
            belts: {
                // (in one order, so equal worlds are equal saves)
                let mut v = self.world.belts.lanes(|_| true);
                v.sort_unstable_by_key(|b| key(b.0));
                v
            },
            robots: self.bots.save(self.tick),
            marks: self.bots.marks.save(),
            scars: (0..self.world.bodies.len()).flat_map(|i| self.world.bodies[i].scars().into_iter().map(move |s| (i as u16, s))).collect(),
        }
    }

    /// The hash of the baked map the planet stands on, None for the noise land.
    pub fn map_hash(&self) -> Option<u64> {
        self.world.map_hash(0)
    }
    /// Every body's columns and baked map's hash (None: the seed's noise), in row order: what a save, a
    /// recording and a welcome carry (0163-n-bodies).
    pub fn bodies(&self) -> Vec<(i32, Option<u64>)> {
        (0..self.world.bodies.len()).map(|i| (self.world.bodies[i].n, self.world.map_hash(i))).collect()
    }

    pub fn players(&self) -> usize {
        self.clients.len()
    }

    /// Every player as JSON: id, feet and whether it walks; a replay's dump.
    pub fn positions(&self) -> String {
        let v: Vec<String> = self
            .clients
            .iter()
            .map(|c| format!("{{\"id\":{},\"pos\":[{:.3},{:.3},{:.3}],\"walking\":{}}}", c.player.id, c.phys.pos.x, c.phys.pos.y, c.phys.pos.z, c.input.is_some()))
            .collect();
        format!("[{}]", v.join(","))
    }

    /// Records this session to `path` from the first tick on (the flight recorder).
    pub fn record(&mut self, path: &Path) -> std::io::Result<()> {
        if self.tick != 0 {
            return Err(std::io::Error::other("record before the first tick"));
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        self.rec = Some(BufWriter::new(std::fs::File::create(path)?));
        Ok(())
    }

    pub(super) fn log(&mut self, ev: Ev) {
        let Some(w) = self.rec.as_mut() else { return };
        let b = postcard::to_stdvec(&ev).expect("events serialize");
        if let Err(e) = w.write_all(&(b.len() as u32).to_le_bytes()).and_then(|_| w.write_all(&b)) {
            eprintln!("[technoape-server] recording stopped: {e}");
            self.rec = None;
        }
    }

    /// The air's ledger and the rain it handed the rivers, against where they started (W5): 0 while no unit of
    /// the air's water appears or vanishes; None without the live air.
    pub fn air_ledger(&self) -> Option<i128> {
        let snow = &self.world.snow;
        Some(self.weather.as_ref()?.ledger() + self.world.water.rained as i128 + (snow.lent - snow.owing()) as i128 - self.air0)
    }

    /// Conservation (ADR 0020): water that differs from generation plus water in buckets, which only creative
    /// changes. Zero when no unit appeared or vanished.
    pub fn water_ledger(&self) -> i64 {
        let held: i64 = self.clients.iter().map(|c| c.water as i64).chain(self.absent.values().map(|p| p.water as i64)).sum();
        // and the units in every water bucket, wherever it lies (ADR 0217)
        let held = held + self.in_buckets("water");
        // and in the pipes (ADR 0418)
        let held = held + self.pipes.net.held_water();
        // (water a reaction or its heat boiled off is steam, water frozen is ice, both still counted: liquids.md
        // steps 4 and 5)
        let w = &self.world.water;
        let (steam, ice) = (w.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0), w.froze.get(&engine::fluids::WATER).copied().unwrap_or(0));
        // (snow lying is counted water taken from the air's account: what it holds less what it took, ADR 0189)
        let snow = self.world.snow.held() - self.world.snow.lent;
        w.counted() + steam + ice + held + snow - (self.made - self.removed)
    }

    /// Conservation of ore (ADR 0063): the bodies whose ledger differs from a recount from the edits, as
    /// (body, ledger, recount). Empty when no ore block was lost or made unseen.
    pub fn ore_ledger(&self) -> Vec<(usize, i64, i64)> {
        let Some(left) = &self.world.ore_left else { return Vec::new() };
        let again = self.world.ore_recount(&self.ore_open);
        left.iter().zip(&again).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, b))| (k, *a, *b)).collect()
    }

    /// The state as one number: the world's edits and water, every player's physics and input, the time
    /// carried over.
    pub fn hash(&self) -> u64 {
        let mut h = fnv(fnv(self.world.hash(), &self.tick.to_le_bytes()), &self.debt.to_bits().to_le_bytes());
        if let Some(w) = &self.weather {
            h = fnv(h, &w.view().hash.to_le_bytes());
        }
        // the bodies' whole air (ADR 0333), once made
        if !self.atmos.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.atmos).expect("the air serialises"));
        }
        // the rigid bodies (ADR 0227), when there are any, so a replay sees one go astray before it settles
        if !self.world.rigid.list.is_empty() {
            h = fnv(h, &self.world.rigid.hash().to_le_bytes());
        }
        let w = &self.world.water;
        h = fnv(h, &postcard::to_allocvec(&(w.all(), self.made, self.removed, w.sea_extra, &w.reach_extra, &w.rain_held, w.rained)).unwrap());
        for p in self.absent.values() {
            h = fnv(h, &hashed(p));
        }
        h = fnv(h, &self.herds.to_bytes());
        h = fnv(h, &postcard::to_allocvec(&self.piles).unwrap());
        // only when there is one: an empty list's byte would change the hash of every recording from before the crucible
        if !self.furnaces.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.furnaces).unwrap());
        }
        if !self.chests.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.chests).unwrap());
        }
        if !self.carts.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.carts).unwrap());
        }
        // the pole lines strung ([draft])
        if !self.elec.spans.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.elec.spans).unwrap());
        }
        // the casings' heat and the pumps' pressure ([draft]): only when there is any, so a world without keeps its hashes
        if !self.cool.heat.is_empty() || !self.cool.pa.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&(&self.cool.heat, &self.cool.pa)).unwrap());
        }
        // the balloons' gas and ballast ([draft])
        if !self.balloons.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.balloons_file()).unwrap());
        }
        let ships = self.ships_file();
        if ships != Default::default() {
            h = fnv(h, &postcard::to_allocvec(&ships).unwrap());
        }
        let holes = self.holes_file();
        if !holes.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&holes).unwrap());
        }
        for (k, own) in &self.acid.own {
            h = fnv(h, &postcard::to_allocvec(&(unkey(*k), own, self.acid.eaten.contains(k))).unwrap());
        }
        let faults = self.faults_file();
        if !faults.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&faults).unwrap());
        }
        // the works ([draft]): the rock the wells cooled, the liquefiers' tanks; a world without any keeps its hashes
        let works = self.works_file();
        if works != crate::save::Works::default() {
            h = fnv(h, &postcard::to_allocvec(&works).unwrap());
        }
        // the bags of the airships (ADR 0612), alike
        let bags = self.airships_file();
        if bags != Default::default() {
            h = fnv(h, &postcard::to_allocvec(&bags).unwrap());
        }
        // the space elevators and their pods ([draft]), alike
        let yards = self.yards_file();
        if yards != crate::yard::YardsFile::default() {
            h = fnv(h, &postcard::to_allocvec(&yards).unwrap());
        }
        if !self.world.quiet.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.world.quiet).unwrap());
        }
        let cranes = self.cranes_file();
        if !cranes.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&cranes).unwrap());
        }
        // the rovers (ADR 0627), alike
        let rovers = self.rovers_file();
        if !rovers.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&(rovers, self.crafts_file())).unwrap());
        }
        let carried = self.carried_file();
        if !carried.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&carried).unwrap());
        }
        // the landing places picked (ADR 0641), alike
        let aims = self.aims_file();
        if !aims.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&aims).unwrap());
        }
        let runs = self.runs_file();
        if runs != Default::default() {
            h = fnv(h, &postcard::to_allocvec(&runs).unwrap());
        }
        if !self.left.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&self.left_file()).unwrap());
        }
        let ends = self.ends_file();
        if !ends.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&ends).unwrap());
        }
        let lifters = self.elevators_file();
        if lifters != crate::elevator::Saves::default() {
            h = fnv(h, &postcard::to_allocvec(&lifters).unwrap());
        }
        // the same for the volcanoes' chambers (a world without a live one keeps the hashes it had)
        if !w.chambers.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&(&w.chambers, w.erupted)).unwrap());
        }
        if !w.crust.is_empty() {
            h = fnv(h, &postcard::to_allocvec(&w.crust).unwrap());
        }
        // and the snow's (ADR 0189): a world without any keeps its hashes
        if !self.world.snow.bare() {
            h = fnv(h, &postcard::to_allocvec(&self.world.snow.state()).unwrap());
        }
        // and the ground water off its rest (ADR 0190; none in a world without a table)
        if !w.aquifer.is_empty() || w.ground_extra != 0 || w.rim != 0 {
            h = fnv(h, &postcard::to_allocvec(&(&w.aquifer, w.ground_extra, w.rim)).unwrap());
        }
        for c in &self.clients {
            let p = &c.phys;
            h = fnv(h, &c.player.id.to_le_bytes());
            for v in [p.pos, p.vel, p.fwd, p.up] {
                for x in v.to_array() {
                    h = fnv(h, &x.to_bits().to_le_bytes());
                }
            }
            h = fnv(h, &[p.on_ground as u8, c.input.is_some() as u8, c.creative as u8]);
            h = fnv(h, &c.water.to_le_bytes());
            h = fnv(h, &postcard::to_allocvec(&(&c.vitals, c.was.to_array())).unwrap());
            // the ape's own rows (ADR 0288) only when they hold something: the same for the recordings from before them
            h = fnv(h, &postcard::to_allocvec(&without_own_rows(&c.slots)).unwrap());
            // (the journal is not hashed: its ticks are a mark in the book, ADR 0405; a recording from before ADR 0302 in
            // which a survival ape held anything hashed it and no longer replays)
            for x in c.player.pos {
                h = fnv(h, &x.to_bits().to_le_bytes());
            }
            if let Some(i) = c.input {
                for x in [i.mv[0], i.mv[1], i.fwd[0], i.fwd[1], i.fwd[2], i.pitch, i.turn, i.tilt, i.roll] {
                    h = fnv(h, &x.to_bits().to_le_bytes());
                }
                h = fnv(h, &[i.jump as u8]);
            }
        }
        h
    }

    /// Ticks forever at `hz`, sleeping between ticks; the thread or process ends it.
    /// Ticks at `hz` until `stop` is set, then saves (if `autosave` says where) and returns.
    pub fn run(mut self, hz: f64, stop: &std::sync::atomic::AtomicBool) {
        self.dt = 1.0 / hz;
        self.air_ready = true;
        let step = Duration::from_secs_f64(1.0 / hz);
        let mut next = Instant::now();
        let beat = (self.watchdog_s > 0.0).then(|| engine::watchdog::watch(std::path::Path::new("bugs"), "server tick", Duration::from_secs_f64(self.watchdog_s)));
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            if let Some(b) = &beat {
                b.beat();
            }
            let t = Instant::now();
            self.tick();
            if let Some(v) = &self.tick_ms {
                v.lock().unwrap().push(t.elapsed().as_secs_f32() * 1000.0);
            }
            let (d, n) = pace(next, step, Instant::now());
            next = n;
            std::thread::sleep(d);
        }
        drop(beat); // the save at the end is no tick: a big one may take longer than the limit
        self.save_now();
    }

    /// Keeps a slow tick's parts (`slow`).
    pub(super) fn lap_done(&mut self, lap: Lap) {
        if let Some(l) = &mut self.laps {
            l.add(&lap);
        }
        if lap.total() > SLOW_MS {
            if self.slow.len() >= 64 {
                self.slow.pop_front();
            }
            let mut parts = lap.parts.clone();
            parts.sort_by(|a, b| b.1.total_cmp(&a.1));
            let parts: Vec<String> = parts.iter().take(3).map(|(n, ms)| format!("{n} {ms:.1}")).collect();
            eprintln!("[technoape-server] slow tick {}: {:.1} ms ({})", self.tick - 1, lap.total(), parts.join(", "));
            self.slow.push_back((self.tick - 1, lap)); // (called after the tick counted itself)
        }
    }

    /// Saves where `autosave` says, on this thread: for shutting down.
    pub fn save_now(&mut self) {
        self.join_save();
        if let Some((path, _)) = self.autosave.clone() {
            // the pieces' table before the save whose cells name them: it only grows, so a newer one under an
            // older save is safe, the other way round not (ADR 0420)
            let beside = self.beside();
            let s = self.snapshot_regions(&path);
            match Server::write_cuts(&beside, &path).and_then(|_| s.write(&path)).and_then(|_| Server::write_herds(&beside, &path)) {
                Ok(()) => eprintln!("[technoape-server] saved to {}", path.display()),
                Err(e) => {
                    self.regions = None;
                    eprintln!("[technoape-server] save failed: {e}")
                }
            }
        }
    }

    /// Waits for the autosave still writing, if any; one that failed makes the next save write every region again.
    pub(crate) fn join_save(&mut self) {
        if let Some(h) = self.saving.take() {
            if !h.join().unwrap_or(false) {
                self.regions = None;
            }
        }
    }

    /// Live definitions (ADR 0134): the block, item, creature and herd files of `data/`, changed on the disk
    /// (`Watch`), are put in force here and on every client; a bad one is named on stderr and the rows before stay.
    /// No `data/` folder beside the server: the build's rows.
    /// shortcut: parsed on the tick thread (about a millisecond for 25 kB); a recording keeps no
    /// reload, so a session that reloaded replays with the build's rows.
    pub(super) fn watch_defs(&mut self) {
        let read = match &self.defs {
            Some(watch) => watch.read.try_recv().ok(),
            None => {
                // (the first look here, before a player is let in or anything moves: a world may hold a row only the files have)
                let mut look = changed_defs("data".into());
                let first = look();
                self.defs = Some(Watch::new(look));
                first
            }
        };
        let Some((ground, animals)) = read else { return };
        let refused = |e: String| eprintln!("[server] data: refused, the rows before stay: {e}");
        match ground.and_then(|[blocks, items]| engine::live::apply(&blocks, &items)) {
            Ok(false) => {}
            Ok(true) => {
                self.world.refresh_defs();
                let (blocks, items) = engine::live::reloaded().expect("just applied");
                for c in &self.clients {
                    c.link.send(ToClient::Defs { blocks: blocks.clone(), items: items.clone() });
                }
                eprintln!("[server] data: blocks and items reloaded");
            }
            Err(e) => refused(e),
        }
        match animals.and_then(|[creatures, herds]| self.herds.reload(&creatures, &herds)) {
            Ok(false) => {}
            Ok(true) => {
                for c in &self.clients {
                    c.link.send(ToClient::Kinds(self.herds.kinds.iter().map(|k| k.name.clone()).collect()));
                }
                eprintln!("[server] data: creatures and herds reloaded");
            }
            Err(e) => refused(e),
        }
    }
}

/// The text of the data files a server reads live (`DEFS`), the blocks' and items' and the creatures' and herds', or why a pair
/// could not be read.
pub(crate) type Defs = (Result<[String; 2], String>, Result<[String; 2], String>);
const DEFS: [&str; 4] = ["blocks.toml", "items.toml", "creatures.toml", "herds.toml"];

/// The data files looked at once a second on a thread of its own, until this is dropped. Never on the tick: the home
/// server's folder is on a network share, where asking for a file's time can wait seconds behind a big copy (its ticks of
/// 5.8 s and 3.4 s, 2026-12-25; the share as the cause is inferred, not measured).
pub(crate) struct Watch {
    read: std::sync::mpsc::Receiver<Defs>,
    _kept: std::sync::Arc<()>,
}

impl Watch {
    /// `look` gives the files' text when they are not as it last saw them.
    pub(crate) fn new(mut look: impl FnMut() -> Option<Defs> + Send + 'static) -> Watch {
        let (tx, read) = std::sync::mpsc::channel();
        let kept = std::sync::Arc::new(());
        let on = std::sync::Arc::downgrade(&kept);
        let run = move || {
            while on.strong_count() > 0 {
                std::thread::sleep(Duration::from_secs(1));
                if let Some(d) = look() {
                    let _ = tx.send(d);
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("data files".into()).spawn(run) {
            eprintln!("[server] data: not watched: {e}");
        }
        Watch { read, _kept: kept }
    }
}

/// `Watch`'s look at `dir`: four stats, and the files read when one's time or size is another. None without all four. A file that
/// could not be read is tried again at the next look, and told of once.
pub(crate) fn changed_defs(dir: std::path::PathBuf) -> impl FnMut() -> Option<Defs> + Send {
    let (mut seen, mut told) = (None, None);
    move || {
        let mut now = Vec::new();
        for f in DEFS {
            let m = std::fs::metadata(dir.join(f)).ok()?;
            now.push((m.modified().ok()?, m.len()));
        }
        if seen.as_ref() == Some(&now) {
            return None;
        }
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).map_err(|e| format!("data/{f}: {e}"));
        let pair = |a, b| Ok([read(a)?, read(b)?]);
        let defs: Defs = (pair(DEFS[0], DEFS[1]), pair(DEFS[2], DEFS[3]));
        if defs.0.is_ok() && defs.1.is_ok() {
            (seen, told) = (Some(now), None);
        } else if told.replace(now.clone()) == Some(now) {
            return None;
        }
        Some(defs)
    }
}

/// An absent player's bytes in the state hash: its save's, an empty journal's byte left out, so every recording from
/// before the journal holds. `slots` without the ape's own rows (ADR 0288) while they hold nothing.
fn without_own_rows(slots: &[items::Slot]) -> Vec<items::Slot> {
    let own = items::ROWS_AT..items::ROWS_AT + items::BASE_ROWS;
    let empty = slots.len() == items::SLOTS && slots[own.clone()].iter().all(Option::is_none);
    slots.iter().enumerate().filter(|(k, _)| !empty || !own.contains(k)).map(|(_, x)| *x).collect()
}

/// A player as `hashed` sees it: its slots `without_own_rows`, and no journal (its ticks are not hashed, ADR 0405).
fn old_rows(p: &save::Saved) -> save::Saved {
    save::Saved { slots: without_own_rows(&p.slots), journal: Vec::new(), ..p.clone() }
}

pub(crate) fn hashed(p: &save::Saved) -> Vec<u8> {
    let p = &old_rows(p);
    let mut b = postcard::to_allocvec(p).unwrap();
    if p.journal.is_empty() {
        b.pop();
    }
    b
}

/// The files beside a save, in `Server::beside`'s order: the herds, the charts, the air, the pieces and the survey.
pub(super) type Beside = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>);

/// What `<save>.cuts` holds (ADR 0420): the pieces' table, and each player's designs by name.
type CutsFile = (Vec<(u16, engine::cut::Cut)>, BTreeMap<String, Vec<(String, engine::cut::Shape)>>);

/// Hands the file `ext` beside save `save` to `take`; none there is nothing to read. One that cannot be read moves to the
/// first free `<ext>.bad<n>` beside it, or the next autosave would write over the only copy; one that cannot move either
/// (held by another program) stops the server.
pub(super) fn read_beside(save: &Path, ext: &str, take: impl FnOnce(&[u8]) -> Result<(), String>) {
    let file = save.with_extension(ext);
    let read = match std::fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => Err(e.to_string()),
        Ok(b) => take(&b),
    };
    if let Err(e) = read {
        let bad = (1..).map(|n| save.with_extension(format!("{ext}.bad{n}"))).find(|p| !p.exists()).unwrap();
        if let Err(held) = std::fs::rename(&file, &bad) {
            panic!("{}: {e}; it could not be set aside ({held}). Close what holds it and start again", file.display());
        }
        eprintln!("[technoape-server] {}: {e}; kept as {}", file.display(), bad.display());
    }
}
