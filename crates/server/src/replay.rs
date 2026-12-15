//! Reading and replaying a flight recording (ADR 0011).
use super::*;

/// What a replay found.
pub struct Replayed {
    pub server: Server,
    pub checks: u64,
    /// The first checkpoint that disagreed: (tick, recorded hash, replayed hash).
    pub diverged: Option<(u64, u64, u64)>,
    /// Every tick over SLOW_MS, with its parts.
    pub slow: Vec<(u64, Lap)>,
}

/// Deletes all but the newest `keep` of singleplayer's own recordings in `dir` (`play-<unix s>.rec`, as the
/// client names them); any other file there, or a folder, is left alone. Returns how many went.
pub fn prune_recordings(dir: &Path, keep: usize) -> std::io::Result<usize> {
    let mut recs: Vec<(u64, std::path::PathBuf)> = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name();
        let Some(t) = name.to_str().and_then(|n| n.strip_prefix("play-")?.strip_suffix(".rec")?.parse::<u64>().ok()) else { continue };
        if e.file_type()?.is_file() {
            recs.push((t, e.path()));
        }
    }
    recs.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let old = recs.get(keep..).unwrap_or_default();
    for (_, p) in old {
        std::fs::remove_file(p)?;
    }
    Ok(old.len())
}

/// Reads a recording.
pub fn read_recording(path: &Path) -> std::io::Result<Vec<Ev>> {
    let bytes = std::fs::read(path)?;
    let (mut evs, mut at) = (Vec::new(), 0);
    // a crash can cut the last record short; everything before it stands
    while at + 4 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let Some(b) = bytes.get(at + 4..at + 4 + n) else { break };
        // (an Edit recorded before its turn was sent, `put`, ends at its material: read with none)
        let mut ev: Ev = postcard::from_bytes(b).or_else(|e| postcard::from_bytes(&[b, &[0]].concat()).map_err(|_| e)).map_err(std::io::Error::other)?;
        // a Hello recorded before the wire's version ends at its name (read as 0; written again it is longer): it was
        // this build's client's. One recorded since keeps the version it came with, refused on replay as it was live.
        if matches!(&ev, Ev::Msg { m: ToServer::Hello { version: 0, .. }, .. }) && postcard::to_stdvec(&ev).map_or(0, |e| e.len()) > b.len() {
            if let Ev::Msg { m: ToServer::Hello { version, .. }, .. } = &mut ev {
                *version = engine::net::PROTOCOL;
            }
        }
        evs.push(ev);
        at += 4 + n;
    }
    Ok(evs)
}

/// Runs a recording again headless, to its end or to tick `until`, stopping at the first checkpoint that
/// disagrees.
pub fn replay(path: &Path, until: Option<u64>) -> std::io::Result<Replayed> {
    let evs = read_recording(path)?;
    // shortcut: a Start21 names Terra's map alone, so Luna is this build's bake whenever Terra is baked; a
    // recording made before W6 or with another Luna version replays with other ground there (ADR 0070)
    let (bodies, seed, dt) = match evs.first() {
        Some(Ev::Start { bodies, seed, dt }) => (bodies.clone(), *seed, *dt),
        Some(Ev::Start21 { planet_n, moon_n, seed, dt, map }) => {
            // (every such recording is of a generation before 27, ADR 0470: refused before Luna is baked for it)
            let gen = match evs.get(1) {
                Some(Ev::Loaded21(s)) => s.gen,
                Some(Ev::Loaded(s)) => s.gen,
                Some(Ev::Gen(g)) => *g,
                Some(Ev::Mantle) => 1,
                _ => 0,
            };
            engine::world::known_generation(gen).map_err(std::io::Error::other)?;
            (vec![(*planet_n, *map), (*moon_n, map.map(|_| engine::bake::luna::get_at(*seed, *moon_n, gen).hash))], *seed, *dt)
        }
        _ => return Err(std::io::Error::other("not a recording: no Start")),
    };
    let (loaded, tails) = match (evs.get(1), evs.get(2)) {
        (Some(Ev::Loaded(_)), Some(Ev::Tails(b))) => (Some(Save::from_bytes(b).map_err(std::io::Error::other)?), 1),
        (Some(Ev::Loaded(save)), _) => (Some(save.clone()), 0),
        (Some(Ev::Loaded21(save)), _) => (Some(Save::from(save.clone())), 0),
        _ => (None, 0),
    };
    let (tx, rx) = channel();
    let (mut s, rest) = match loaded {
        // (a recording carries no version of its own; one that starts from an older save is from before
        // 1 m blocks, ADR 0033. shortcut: one that starts from the seed alone is not told apart)
        Some(save) if save.version < 4 => return Err(std::io::Error::other("a recording of an older world (0.5 m blocks, ADR 0033)")),
        Some(save) => {
            // (a world of a generation no longer played, ADR 0470: refused with words, as its save is)
            engine::world::known_generation(save.gen).map_err(std::io::Error::other)?;
            let mut s = Server::from_save(save, rx);
            let rest = match evs.get(2 + tails) {
                Some(Ev::Herds(b)) => {
                    s.herds.load(b).map_err(std::io::Error::other)?;
                    &evs[3 + tails..]
                }
                _ => &evs[2 + tails..],
            };
            // the bodies' air the run carried on from (ADR 0333)
            match rest.first() {
                Some(Ev::Atmos(b)) => {
                    s.atmos = postcard::from_bytes(b).map_err(std::io::Error::other)?;
                    (s, &rest[1..])
                }
                _ => (s, rest),
            }
        }
        // A recording from the seed is of the generation `Gen` after its Start says, of generation 1 (the deep
        // grid, ADR 0152) when `Mantle` follows it, else (one from before the mantle too) of 0, on the old floor
        _ => {
            let gen = match evs.get(1) {
                Some(Ev::Gen(g)) => Some(*g),
                Some(Ev::Mantle) => Some(1),
                _ => None,
            };
            engine::world::known_generation(gen.unwrap_or(0)).map_err(std::io::Error::other)?;
            (Server::on_map(&bodies, seed, gen.unwrap_or(0), rx), &evs[1 + gen.is_some() as usize..])
        }
    };
    s.dt = dt;
    // a recording from before bodies came in on approach had them all from the start (step 6b)
    // a recording of a server that never waited for the air lands each job where it says (`Ev::Air`)
    if let Some(w) = s.weather.as_mut().filter(|_| evs.iter().any(|e| matches!(e, Ev::AirReady))) {
        w.landing = engine::weather::Land::Told(Default::default());
    }
    // a recording from before the water's budget stepped all of it (ADR 0468)
    (s.water_cap, s.sim_reach) = evs.iter().find_map(|e| if let Ev::Sim { cap, reach } = e { Some((*cap as usize, *reach)) } else { None }).unwrap_or((usize::MAX, f64::INFINITY));
    if evs.iter().any(|e| matches!(e, Ev::Lazy)) {
        s.loads.replaying = true;
    } else {
        s.load_all();
    }
    let mut links: HashMap<u32, Link<ToServer, ToClient>> = HashMap::new();
    let until = until.unwrap_or(u64::MAX);
    let mut r = Replayed { server: s, checks: 0, diverged: None, slow: Vec::new() };
    let run_to = |s: &mut Server, slow: &mut Vec<(u64, Lap)>, links: &HashMap<u32, Link<ToServer, ToClient>>, t: u64| {
        while s.tick < t.min(until) {
            s.tick();
            slow.extend(s.slow.drain(..));
            for l in links.values() {
                while let Recv::Msg(_) = l.try_recv() {}
            }
        }
    };
    for ev in rest {
        let t = match ev {
            Ev::Join { tick, .. } | Ev::Msg { tick, .. } | Ev::Leave { tick, .. } | Ev::Check { tick, .. } | Ev::Body { tick, .. } | Ev::Roles { tick, .. } | Ev::Air { tick } => *tick,
            Ev::Lazy | Ev::AirReady | Ev::Sim { .. } => continue,
            Ev::Start { .. } | Ev::Start21 { .. } | Ev::Loaded(_) | Ev::Loaded21(_) | Ev::Herds(_) | Ev::Atmos(_) | Ev::Tails(_) | Ev::Mantle | Ev::Gen(_) => return Err(std::io::Error::other("a Start, Loaded, Herds or Mantle past the start")),
        };
        run_to(&mut r.server, &mut r.slow, &links, t);
        if r.server.tick >= until {
            break;
        }
        match ev {
            Ev::Join { id, .. } => {
                let (c, sv) = local();
                tx.send(sv).unwrap();
                links.insert(*id, c);
            }
            Ev::Msg { id, m, .. } => {
                if let Some(l) = links.get(id) {
                    l.send(m.clone());
                }
            }
            Ev::Leave { id, .. } => {
                links.remove(id);
            }
            Ev::Body { body, .. } => r.server.loads.replay.push(*body as usize),
            Ev::Air { tick } => {
                if let Some(engine::weather::Land::Told(at)) = r.server.weather.as_mut().map(|w| &mut w.landing) {
                    at.push_back(*tick);
                }
            }
            Ev::Roles { all, ops, .. } => (r.server.admin_all, r.server.ops) = (*all, ops.iter().cloned().collect()),
            Ev::Check { tick, hash } => {
                r.checks += 1;
                let got = r.server.hash();
                if got != *hash {
                    r.diverged = Some((*tick, *hash, got));
                    break;
                }
            }
            Ev::Start { .. } | Ev::Start21 { .. } | Ev::Loaded(_) | Ev::Loaded21(_) | Ev::Herds(_) | Ev::Atmos(_) | Ev::Tails(_) | Ev::Mantle | Ev::Gen(_) | Ev::Lazy | Ev::AirReady | Ev::Sim { .. } => unreachable!(),
        }
    }
    if until != u64::MAX && r.diverged.is_none() {
        run_to(&mut r.server, &mut r.slow, &links, until);
    }
    Ok(r)
}
