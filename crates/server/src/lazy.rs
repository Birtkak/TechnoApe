//! Server: bodies loaded on approach (step 6b). A body past the home's moon (Mars) is a stub until a player is in
//! its frame, a dead one's bed is on it, a /goto is bound for it, a client asks for its map, or the save has a block on it that runs by itself (`runs`:
//! a factory there works on with nobody near, [draft]): then its ground is built on a thread of its
//! own (never the tick, never the global pool) and put in at the start of the tick it is done, a tick the
//! recording keeps (`Ev::Body`) so a replay puts it in at the same one. The server never lets one go again.
use engine::notice::{Notice, Tone};
use std::sync::{mpsc::Sender, Arc};
use super::*;

/// How long a /goto waits for a world being made, ticks: past it the player is told to try again, while the making goes on.
pub(crate) const GOTO_WAIT: u64 = 60 * TICK_HZ as u64;

/// What the server waits on before a body is in: the loads running and what waits for them.
#[derive(Default)]
pub(crate) struct Loads {
    /// Bodies being built, each on its own thread, and the end of the channel it answers on.
    running: Vec<(usize, Receiver<Result<engine::world::Body, String>>)>,
    /// A replay's bodies to put in at the next tick's start (`Ev::Body`): built there, on its own thread.
    pub(crate) replay: Vec<usize>,
    /// Whether loads come from the recording alone (a replay): none is started here.
    pub(crate) replaying: bool,
    /// Bodies whose map this build cannot make: never asked again.
    pub(crate) failed: Vec<usize>,
    /// /goto's bound for a body not in yet: (player id, where to, as typed).
    pub(crate) gotos: Vec<(u32, String, bool)>,
    /// The tick a /goto first asked for each body not in yet (ticks, not the clock: a replay answers alike).
    pub(crate) asked: BTreeMap<usize, u64>,
    /// Map downloads asked for a body not in yet: (player id, hash).
    pub(crate) maps: Vec<(u32, u64)>,
    /// Bodies the save has something running on (`note_bases`): loaded from the start.
    bases: BTreeSet<usize>,
}

/// A baked map and the player's link it goes out on.
pub(crate) type MapFor = (Arc<engine::bake::Map>, Sender<ToClient>);

/// Starts the thread that sends maps. A map is some 90 MB: packed the first time and copied for each player, on the tick it held everybody up
/// (157 ms at the first join after a start, 27 at a later one). One thread, one map at a time, so the pieces of two never mix; it ends with the server.
pub(crate) fn map_post() -> Sender<MapFor> {
    let (tx, rx) = channel::<MapFor>();
    let send = move || {
        // each map's pieces by its hash, made once
        let mut packed: HashMap<u64, Vec<ToClient>> = HashMap::new();
        for (map, to) in rx {
            for p in packed.entry(map.hash).or_insert_with(|| engine::net::map_pieces(&map)) {
                // (gone: the rest is not copied)
                if to.send(p.clone()).is_err() {
                    break;
                }
            }
        }
    };
    std::thread::Builder::new().name("maps".into()).spawn(send).expect("a thread to send maps from");
    tx
}

/// Whether block `m` does something by itself as time goes: a machine of the wires or the shafts, a furnace, a crop, a sapling, a picked fruit tree.
/// A launch gantry too, the pad its rockets land on, a fuel loader, a cargo loader and a player drone. A wire alone does not, nor a chest or a wall. The one rule for it: a new machine that is
/// none of these gets its line here.
fn runs(m: u16) -> bool {
    use engine::power::{Kind, MACHINES};
    MACHINES.of(m).is_some_and(|p| !matches!(p.kind, Kind::Wire { .. })) || engine::shaft::SHAFTS.of(m).is_some() || engine::recipes::RECIPES.furnace(m).is_some() || engine::farm::crop_of(m).is_some() || crate::leaves::sapling_of(m).is_some() || engine::biomes::ROWS.fruit_of(m).is_some_and(|f| f.unripe == m) || crate::space::flies(m) || engine::ship::is_loader(m) || engine::ship::cargo_loader(m).is_some() || crate::avatars::is_pad(m)
}

/// What a /goto to a world still being made after `GOTO_WAIT` is told.
fn not_made(name: &str) -> String {
    format!("{name} isn't made yet: try again in a couple of minutes")
}

impl Server {
    /// A save's edits: the bodies to load at once, for what runs on them. (What is built in play is built on a loaded body, and the server
    /// never lets one go.)
    pub(super) fn note_bases(&mut self, edits: &[(Block, u16)]) {
        self.loads.bases = edits.iter().filter(|e| runs(e.1)).map(|e| e.0.body as usize).collect();
    }

    /// The tick's first step for lazy bodies: finished ones go in (logged), wanted ones start, waiters go on.
    pub(super) fn bodies_in(&mut self) {
        if self.world.lazy.iter().all(|l| l.as_ref().is_none_or(|l| l.loaded)) && self.loads.gotos.is_empty() && self.loads.maps.is_empty() {
            return;
        }
        let mut done: Vec<(usize, Result<engine::world::Body, String>)> = Vec::new();
        self.loads.running.retain(|(i, rx)| match rx.try_recv() {
            Ok(r) => {
                done.push((*i, r));
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                done.push((*i, Err("its loader stopped".into())));
                false
            }
        });
        for i in std::mem::take(&mut self.loads.replay) {
            // (a replay waits for it: the recording says it was in by this tick)
            if let Some(load) = self.world.loader(i) {
                done.push((i, std::thread::spawn(load).join().unwrap_or_else(|_| Err("its loader panicked".into()))));
            }
        }
        for (i, r) in done {
            match r {
                Ok(b) => {
                    self.put_body(i, b);
                }
                Err(e) => {
                    let line = format!("{}'s ground cannot be loaded: {e}", self.world.bodies[i].name);
                    eprintln!("[technoape-server] {line}");
                    self.loads.failed.push(i);
                    // recorded as a load: the replay's (same build, same hash) fails at the same tick
                    self.log(Ev::Body { tick: self.tick, body: i as u16 });
                    // the /goto's that waited for it are answered so
                    let (gone, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.loads.gotos).into_iter().partition(|(_, to, _)| engine::bodies::find(to) == Some(i));
                    self.loads.gotos = wait;
                    for (id, ..) in gone {
                        if let Some(c) = self.clients.iter().find(|c| c.player.id == id) {
                            c.link.send(ToClient::Chat(line.clone()));
                        }
                    }
                }
            }
        }
        // one held by a body that cannot be loaded would be held for ever: it goes to the spawn, told why
        for &b in &self.loads.failed.clone() {
            for ci in 0..self.clients.len() {
                let (w, p) = (&self.world, self.clients[ci].phys.pos);
                if (p - w.bodies[b].centre).length() < w.bodies[b].radius + engine::world::AMP + phys::HOLD_M.max(2.0 * self.clients[ci].phys.vel.length() * phys::DT) {
                    let to = self.spawn();
                    self.put(ci, to, DVec3::X);
                    self.clients[ci].tell(Notice::new(Tone::Bad, "world", "You are back at the spawn", format!("{}'s ground cannot be loaded", self.world.bodies[b].name)));
                }
            }
        }
        // wanted: a player in its frame, something that runs on it, a dead one's bed, a ship on its way there, a /goto or a map bound for it
        let world = &self.world;
        let want: Vec<usize> = (0..world.bodies.len())
            .filter(|&i| !world.loaded(i))
            .filter(|&i| {
                self.clients.iter().any(|c| world.frame_at(c.phys.pos) == i)
                    || self.loads.bases.contains(&i)
                    // (a dead ape's bed: in by the time it wakes there, most times)
                    || self.clients.iter().any(|c| c.vitals.dead.is_some() && c.marks.home.is_some_and(|b| b.body as usize == i))
                    // (from its start: the trip takes longer than a map nobody has made yet)
                    || self.ships.iter().any(|s| s.cross.as_ref().is_some_and(|c| c.to as usize == i))
                    || self.loads.gotos.iter().any(|(_, to, _)| engine::bodies::find(to) == Some(i))
                    || self.loads.maps.iter().any(|&(_, h)| world.map_hash(i) == Some(h))
            })
            .collect();
        for i in want {
            self.want_body(i);
        }
        self.waiting_go_on();
        self.give_up();
    }

    /// Starts building body i on a thread of its own, unless it is in, building, failed, or this is a replay.
    pub(super) fn want_body(&mut self, i: usize) {
        if self.loads.replaying || self.loads.failed.contains(&i) || self.loads.running.iter().any(|r| r.0 == i) {
            return;
        }
        let Some(load) = self.world.loader(i) else { return };
        let (tx, rx) = channel();
        let name = self.world.bodies[i].name.clone();
        std::thread::Builder::new()
            .name(format!("load {name}"))
            .spawn(move || {
                let t = Instant::now();
                let r = load();
                eprintln!("[technoape-server] {name} loaded in {:.2} s", t.elapsed().as_secs_f64());
                let _ = tx.send(r);
            })
            .expect("a thread to load a body on");
        self.loads.running.push((i, rx));
    }

    /// Body i's ground goes in: the world's, the ore ledger's opening, the recording's.
    pub(super) fn put_body(&mut self, i: usize, b: engine::world::Body) {
        let at = self.world.ore_base(i);
        self.ore_open.splice(at..at, b.ore_blocks().iter().copied());
        self.world.put(i, b);
        // one teleported under its ground while it was not in stands on it now (held ones above go on as they were)
        for c in self.clients.iter_mut().filter(|c| self.world.frame_at(c.phys.pos) == i) {
            phys::onto_ground(&self.world, &mut c.phys);
            c.player.pos = c.phys.pos.to_array();
        }
        self.log(Ev::Body { tick: self.tick, body: i as u16 });
    }

    /// The answer to a /goto by player `id` to body `b`, not in yet: it waits and the player is moved when the ground is in (`lazy.rs`'s
    /// head), or, asked for over `GOTO_WAIT` ago, is refused (the developer, 2026-12-24: "just return an error world not created yet").
    pub(super) fn goto_later(&mut self, id: u32, b: usize, to: String, sea: bool) -> String {
        self.loads.gotos.retain(|g| g.0 != id);
        let name = &self.world.bodies[b].name;
        if self.tick >= *self.loads.asked.entry(b).or_insert(self.tick) + GOTO_WAIT {
            return not_made(name);
        }
        self.loads.gotos.push((id, to, sea));
        if self.world.map_hash(b) == Some(engine::world::UNMADE) {
            format!("making {name} for the first time: you go there in a few seconds")
        } else {
            format!("going to {name}: its ground is loading")
        }
    }

    /// Client i went elsewhere by /goto: the one it still waited for is off.
    pub(super) fn goto_off(&mut self, i: usize) {
        let id = self.clients[i].player.id;
        self.loads.gotos.retain(|g| g.0 != id);
    }

    /// The /goto's whose world takes too long stop waiting, told so; its loader goes on.
    fn give_up(&mut self) {
        let (world, asked, tick) = (&self.world, &self.loads.asked, self.tick);
        let late = |to: &str| engine::bodies::find(to).filter(|b| !world.loaded(*b) && asked.get(b).is_some_and(|t| tick >= t + GOTO_WAIT));
        let clients = &mut self.clients;
        self.loads.gotos.retain(|(id, to, _)| {
            let Some(b) = late(to) else { return true };
            if let Some(c) = clients.iter_mut().find(|c| c.player.id == *id) {
                // (an answer to what was typed: in the chat)
                c.link.send(ToClient::Chat(not_made(&world.bodies[b].name)));
            }
            false
        });
    }

    /// The /goto's and map downloads that waited for a body now in.
    fn waiting_go_on(&mut self) {
        let world = &self.world;
        let ready = |to: &str| engine::bodies::find(to).is_none_or(|i| world.loaded(i));
        let (go, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut self.loads.gotos).into_iter().partition(|(_, to, _)| ready(to));
        self.loads.gotos = wait;
        for (id, to, sea) in go {
            let Some(i) = self.clients.iter().position(|c| c.player.id == id) else { continue };
            if let Some((p, look)) = self.goto(&to) {
                let said = match engine::bodies::find(&to) {
                    Some(b) if sea => self.goto_sea(i, b, p, look),
                    b => {
                        self.put(i, p, look);
                        format!("gone to {}", b.map_or("the sun", |b| self.world.bodies[b].name.as_str()))
                    }
                };
                self.clients[i].link.send(ToClient::Chat(said));
            }
        }
        let maps = std::mem::take(&mut self.loads.maps);
        for (id, h) in maps {
            // (one for a body that cannot be loaded is dropped: it would wait for ever)
            if self.loads.failed.iter().any(|&b| self.world.map_hash(b) == Some(h)) {
                continue;
            }
            if !self.world.bodies.iter().any(|b| b.map().is_some_and(|m| m.hash == h)) {
                self.loads.maps.push((id, h));
                continue;
            }
            if let Some(i) = self.clients.iter().position(|c| c.player.id == id) {
                self.send_map(i, h);
            }
        }
    }

    /// Every lazy body in now, on this thread: for a replay of a recording made before bodies came in late.
    pub fn load_all(&mut self) {
        for i in 0..self.world.bodies.len() {
            self.load_now(i).unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Lazy body `i` in now, on this thread.
    fn load_now(&mut self, i: usize) -> Result<(), String> {
        let Some(load) = self.world.loader(i) else { return Ok(()) };
        let b = load()?;
        let at = self.world.ore_base(i);
        self.ore_open.splice(at..at, b.ore_blocks().iter().copied());
        self.world.put(i, b);
        Ok(())
    }

    /// The bodies a save has water stored on, in before it is put back: laid on a stub's ground it was lost to the pit it lay in, its
    /// floors tens of metres off. One that cannot be loaded stays a stub (a player there is told, `bodies_in`).
    /// shortcut: on this thread, some 0.3 s a body from the disk; a map no longer on the disk is baked first.
    pub(super) fn load_wet(&mut self, water: &[engine::liquid::ColWater]) {
        let wet: BTreeSet<usize> = water.iter().map(|w| w.0.body() as usize).collect();
        for i in wet {
            if let Err(e) = self.load_now(i) {
                eprintln!("[technoape-server] the water of {} loads without its ground: {e}", self.world.bodies[i].name);
            }
        }
    }

    /// Sends client i the baked map of hash h, when a body stands on it: from `map_post`'s thread, over the next ticks.
    pub(super) fn send_map(&mut self, i: usize, h: u64) {
        if let Some(m) = self.world.bodies.iter().filter_map(|b| b.map()).find(|m| m.hash == h) {
            if !self.clients[i].maps.contains(&h) {
                self.clients[i].maps.push(h);
            }
            let post = self.map_post.get_or_insert_with(map_post);
            // (the thread is there as long as the server)
            let _ = post.send((m.clone(), self.clients[i].link.tx.clone()));
        }
    }

    /// Whether message m of client i is refused for a body with no ground yet (an edit, dig, bucket, pick-up, strike,
    /// use, items). A refused `seq` gets `Done` false; told once a tick (`told`).
    pub(super) fn refused_on_a_stub(&mut self, i: usize, m: &ToServer, told: &mut bool) -> bool {
        let world_side = |h: &(Holder, u16)| !matches!(h.0, Holder::Ape | Holder::Grid | Holder::Bin);
        let seq = match m {
            ToServer::Edit { seq, .. } | ToServer::Bucket { seq, .. } | ToServer::Take { seq, .. } => Some(*seq),
            ToServer::Items { seq, from, to, .. } if world_side(from) || world_side(to) => Some(*seq),
            ToServer::Dig(Some(_)) | ToServer::Strike(_) | ToServer::Seek(..) | ToServer::Use(_) | ToServer::UseSpan(..) | ToServer::Wrench(_) | ToServer::Survey(_) | ToServer::Choose { .. } | ToServer::Signal(..) | ToServer::Sign(..) => None,
            _ => return false,
        };
        let b = self.world.frame_at(self.clients[i].phys.pos);
        if b >= self.world.bodies.len() || self.world.loaded(b) {
            return false;
        }
        let c = &mut self.clients[i];
        if let Some(seq) = seq {
            c.done.push((seq, false));
            (c.inv_dirty, c.bin_told) = (true, None);
        }
        if !std::mem::replace(told, true) {
            c.tell(Notice::new(Tone::Care, "world", format!("{} is still being made", self.world.bodies[b].name), "You cannot build there yet"));
        }
        true
    }
}
