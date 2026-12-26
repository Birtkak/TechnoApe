//! Server: the player drones ([draft], `engine::avatar`). A pad keeps one drone. Whoever calls it, at a drone console with power, over a
//! relay satellite or beside the pad, works through it: their `Client` becomes the drone, with its place and its slots, so digging,
//! building, crafting and every machine's window work as for a player who stands there. Their own body is kept as one who left the
//! server is (`Server::absent`): a ship carries it on, nothing hurts it, and it is seen where it stands (`sleeper`). A drone nobody
//! works through lies in `absent` too, under a name no player can have, so a save holds it without a list of its own.
//! It gets as far as the robots of the station network over its pad; a power cut does not ground it: that is when it is needed.
use super::*;
use crate::drones::{console, WORKS};
use engine::avatar;
use engine::notice::{Notice, Tone};

/// The drone a client works through.
pub(super) struct Worn {
    pub(super) pad: Block,
    /// The console it is worked from; none: over a relay satellite, from beside the pad, or by the radio of a ship on its way (`remote`).
    pub(super) console: Option<Block>,
    /// Called from beside its pad: it needs no radio.
    beside: bool,
    /// The robot stations that hold it (`avatar::hold`).
    pub(super) posts: Vec<DVec3>,
    /// The ship or station the body stands in, and where in it: it moves on meanwhile.
    aboard: Option<(u32, DVec3)>,
    /// The ship whose helm the body left for it: it goes back there.
    pub(super) helm: Option<u32>,
    /// The copilot's seat it left for it, the ship and the cell: it sits there again.
    mate: Option<(u32, glam::IVec3)>,
    /// What the body had taken in, as it was: a drone neither heals it nor hurts it.
    body: (vitals::Breath, vitals::Core, vitals::AirClock, engine::radiation::Dose),
}

impl Worn {
    /// One at `pad` for a test that only asks whether there is one.
    #[cfg(test)]
    pub(super) fn at(pad: Block) -> Worn {
        Worn { pad, console: None, beside: true, posts: Vec::new(), aboard: None, helm: None, mate: None, body: Default::default() }
    }

    pub(super) fn taken_in(&self) -> super::TakenIn {
        let (breath, core, _, dose) = self.body;
        (breath, core, dose)
    }
}

pub(super) fn is_pad(m: u16) -> bool {
    m == BLOCKS.id(avatar::PAD)
}

/// The name the drone of pad `k` is kept by in `Server::absent`: a player's has no control character.
fn name_of(k: PileKey) -> String {
    format!("\u{1}{} {} {} {} {} {}", avatar::PAD, k.0, k.1, k.2, k.3, k.4)
}

/// What a save keeps of the drone client `c` works through.
pub(super) fn kept(c: &Client, a: &Worn) -> Saved {
    Saved { name: name_of(key(a.pad)), pos: c.phys.pos.to_array(), fwd: c.phys.fwd.as_vec3().to_array(), creative: false, slots: c.slots.clone(), water: c.water, vitals: Vitals::default(), marks: Default::default(), journal: Vec::new() }
}

/// What a pilot is told: what is the matter, and what to do about it.
type Card = (&'static str, &'static str);
const GONE: Card = ("The drone's pad is gone", "Its things lie where the pad stood");
const NO_STATION: Card = ("No robots by the drone", "Set up a robot station within 32 m of its pad");
const NO_ROOM: Card = ("No room for the drone", "Clear the two blocks over its pad");
const NO_RADIO: Card = ("No signal to the drone", "Use a drone console, or launch a relay satellite over it");
const DARK: Card = ("The drone console is dark", "Give it 150 W by wire");

/// Whether a drone can do nothing with block `m` by the place button: what is sat on, slept in, flown or worked by hands.
fn not_for_drones(m: u16) -> bool {
    engine::ship::is_helm(m) || phys::is_lift(m) || BLOCKS.get(m).is_some_and(|d| d.seat || d.name == "balloon" || d.name == "elevator cabin door" || d.window.as_deref() == Some("drone"))
}

impl Server {
    /// This tick's edits: the pads put down and taken up. What the drone of one taken up held lies there.
    pub(super) fn note_avatars(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            if is_pad(m) {
                self.avatars.entry(k).or_insert(None);
                continue;
            }
            if !self.avatars.contains_key(&k) {
                continue;
            }
            if let Some(i) = self.clients.iter().position(|c| c.avatar.as_ref().is_some_and(|a| a.pad == b)) {
                self.drop_avatar(i, Some(GONE));
            }
            self.avatars.remove(&k);
            if let Some(sv) = self.absent.remove(&name_of(k)) {
                let (arm, rest): (Vec<Stack>, Vec<Stack>) = sv.slots.into_iter().flatten().partition(|s| items::fixed(Some(*s)));
                for s in arm {
                    *self.item_made.entry(s.item).or_default() -= s.n as i64;
                }
                self.lay(b, rest, (0, 0));
            }
        }
    }

    /// Where the drone of pad `k` hangs, its middle, and whether that is away from its pad.
    pub(super) fn avatar_at(&self, k: PileKey) -> (DVec3, bool) {
        let home = avatar::home(&self.world, unkey(k));
        let worn = self.clients.iter().find(|c| c.avatar.as_ref().is_some_and(|a| key(a.pad) == k)).map(|c| c.phys.pos);
        let feet = worn.or_else(|| self.absent.get(&name_of(k)).map(|s| DVec3::from_array(s.pos))).unwrap_or(home);
        (feet + phys::up(&self.world, feet) * (phys::HEIGHT * 0.5), feet.distance(home) > 3.0)
    }

    /// Whether a robot station reaches the pad `k`.
    pub(super) fn pad_covered(&self, k: PileKey) -> bool {
        let at = self.world.block_centre(unkey(k));
        self.bots.stations_on(k.0).any(|b| self.world.block_centre(b).distance(at) <= engine::robots::REACH_M)
    }

    /// Every drone as those near it see it.
    pub(super) fn avatars_seen(&self) -> impl Iterator<Item = (DVec3, engine::drone::Seen)> + '_ {
        self.avatars.keys().filter(|k| self.world.loaded(k.0 as usize)).map(|&k| {
            let (p, _) = self.avatar_at(k);
            let worn = self.clients.iter().find(|c| c.avatar.as_ref().is_some_and(|a| key(a.pad) == k)).map(|c| c.phys.fwd.as_vec3().to_array());
            let fwd = worn.or_else(|| self.absent.get(&name_of(k)).map(|s| s.fwd)).unwrap_or([0.0, 0.0, 1.0]);
            let fwd = phys::tangent(DVec3::from_array(fwd.map(f64::from)), phys::up(&self.world, p), DVec3::X).as_vec3().to_array();
            (p, engine::drone::Seen { dock: unkey(k), player: true, pos: p.to_array(), fwd })
        })
    }

    /// The body of client `c` while it works through a drone, as others are told of it.
    pub(super) fn sleeper(&self, c: &Client) -> Option<Player> {
        let a = c.avatar.as_ref()?;
        let b = self.absent.get(&c.player.name)?;
        let pos = a.aboard.and_then(|(id, l)| Some(self.world.rigid.get(id)?.to_world(l).to_array())).unwrap_or(b.pos);
        Some(Player { pos, fwd: b.fwd, pitch: 0.0, hand: AIR, wear: items::seen_worn(&b.slots), off: 0, ..c.player.clone() })
    }

    /// Whether the player of client i can have cell `b` worked on from where they are: anyone on foot, a drone only where its robots reach.
    pub fn avatar_reaches(&self, i: usize, b: Block) -> bool {
        self.clients[i].avatar.as_ref().is_none_or(|a| a.pad.body == b.body && avatar::covered(&a.posts, self.world.block_centre(b)))
    }

    /// Client i is told, now and then, that its drone works only where the robots do.
    pub(super) fn out_of_reach(&mut self, i: usize) {
        if !self.clients[i].busy(self.tick, 40) {
            self.drone_card(i, ("Out of robot coverage", "Build a robot station nearer first"));
        }
    }

    /// Where the body of client i is: their own place, or where it was left while they work through a drone.
    pub(super) fn body_at(&self, i: usize) -> DVec3 {
        let c = &self.clients[i];
        self.sleeper(c).map_or(c.phys.pos, |b| DVec3::from_array(b.pos))
    }

    /// The place button of client i on block `at`: beside a pad its drone is taken over; a drone itself is told what it has no use for.
    /// Whether that was all of it.
    pub(super) fn use_avatar(&mut self, i: usize, at: Block) -> bool {
        let m = self.world.block(at);
        let c = &self.clients[i];
        if c.avatar.is_some() {
            if !self.avatar_reaches(i, at) {
                self.out_of_reach(i);
                return true;
            }
            let no = not_for_drones(m) || is_pad(m) || phys::lift_car(&self.world, at).is_some();
            if no {
                self.drone_card(i, ("The drone can't use that", "Do that yourself, on foot"));
            }
            return no;
        }
        if !is_pad(m) {
            return false;
        }
        if c.vitals.dead.is_none() && !c.spectator && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
            if let Err(why) = self.wear_avatar(i, None, true, key(at)) {
                self.drone_card(i, why);
            }
        }
        true
    }

    /// Client i takes over the drone of pad `k` from afar: at a drone console with power in reach, or over a relay satellite; or is told why
    /// not. One already at work through another goes over to it from where their body is.
    pub(super) fn go_through(&mut self, i: usize, k: PileKey) {
        let tick = self.tick;
        if self.clients[i].vitals.dead.is_some() || self.clients[i].spectator || self.clients[i].avatar.as_ref().is_some_and(|a| key(a.pad) == k) || self.clients[i].busy(tick, 2) {
            return;
        }
        let near = engine::drone::consoles(&self.world, self.body_at(i));
        let lit = near.iter().find(|b| self.elec.share(key(**b)) >= WORKS).copied();
        // (what stops them is told before the drone they have is let go)
        let why = if let Err(why) = self.may_wear(i, k) {
            Some(why)
        } else if lit.is_some() || self.ship_radio(i) || self.relayed(k.0) {
            self.drop_avatar(i, None);
            self.wear_avatar(i, lit, false, k).err()
        } else if near.is_empty() {
            Some(NO_RADIO)
        } else {
            Some(DARK)
        };
        if let Some(why) = why {
            self.drone_card(i, why);
        }
    }

    /// Whether client i may take over the drone of pad `k`, the signal aside; why not.
    fn may_wear(&self, i: usize, k: PileKey) -> Result<(), Card> {
        let c = &self.clients[i];
        let me = c.player.id;
        if c.player.name.is_empty() {
            return Err(("The drone needs a name", "Join with a name first"));
        }
        if self.avatars.get(&k).copied().flatten().is_some_and(|p| p != me) {
            return Err(("The drone is in use", "Wait until its pilot leaves it"));
        }
        // (a ship on its way flies itself: its pilot may leave the helm to it, `remote`; and a copilot their seat)
        let helm = self.at_controls(me).is_some();
        if (c.rides || c.aboard.is_some() || helm) && !(helm && self.ship_radio(i)) {
            return Err(("You are at a helm or in a seat", "Leave it first"));
        }
        if !self.world.loaded(k.0 as usize) {
            return Err(("That world is still loading", "Try again in a moment"));
        }
        if self.pad_covered(k) { Ok(()) } else { Err(NO_STATION) }
    }

    /// Where the drone of pad `k`, flown by nobody, is taken over within the reach of `posts`: where it hangs, or back over its pad when it was
    /// built in there or is outside the reach of the stations there are now. None: built in there too.
    fn hangs_at(&self, k: PileKey, posts: &[DVec3]) -> Option<DVec3> {
        let fits = |p: DVec3| !phys::blocked(&self.world, p);
        let left = self.absent.get(&name_of(k)).map(|s| DVec3::from_array(s.pos)).filter(|p| fits(*p) && avatar::covered(posts, *p));
        left.or(Some(avatar::home(&self.world, unkey(k))).filter(|p| fits(*p)))
    }

    /// Whether the drone of pad `k` can be taken over where it is: robots reach it and nothing is built in its place.
    pub(super) fn has_room(&mut self, k: PileKey) -> bool {
        if !self.world.loaded(k.0 as usize) || !self.pad_covered(k) {
            return false;
        }
        let posts = self.posts_over(k.0, self.world.block_centre(unkey(k)));
        self.hangs_at(k, &posts).is_some()
    }

    /// Client i becomes the drone of pad `k`; why not.
    fn wear_avatar(&mut self, i: usize, console: Option<Block>, beside: bool, k: PileKey) -> Result<(), Card> {
        self.may_wear(i, k)?;
        let (pad, me) = (unkey(k), self.clients[i].player.id);
        let posts = self.posts_over(k.0, self.world.block_centre(pad));
        if posts.is_empty() {
            return Err(NO_STATION);
        }
        let Some(at) = self.hangs_at(k, &posts) else { return Err(NO_ROOM) };
        // (a /goto still waiting for its world would take the drone there)
        self.goto_off(i);
        self.drop_drone(i, None);
        self.tell_dig(i, None);
        self.uncraft(i);
        let sv = self.absent.remove(&name_of(k));
        let arm = ITEMS.named(avatar::ARM).expect("data/items.toml has the drone's arm");
        let (look, water) = sv.as_ref().map_or((DVec3::X, 0), |s| (DVec3::from_array(s.fwd.map(f64::from)), s.water));
        let slots = sv.map_or_else(
            || {
                *self.item_made.entry(arm).or_default() += 1;
                let mut v = items::ape();
                v[0] = Some(Stack::new(arm, 1));
                v
            },
            |s| s.slots,
        );
        let c = &self.clients[i];
        let aboard = self.world.rigid.list.iter().find(|b| b.loose.is_none() && b.aboard(b.to_local(c.phys.pos))).map(|b| (b.id, b.to_local(c.phys.pos)));
        self.absent.insert(c.player.name.clone(), saved_in(c, &self.world));
        self.drones.mine.insert(me, k);
        let mate = self.clients[i].berth.map(|l| (l.body, l.at)).filter(|_| self.at_controls(me).is_some());
        let helm = self.ships.iter_mut().find(|s| s.pilot == Some(me)).map(|s| {
            s.pilot = None;
            s.body
        });
        if helm.is_some() {
            self.let_go_helm(Some(me));
        }
        let c = &mut self.clients[i];
        let body = (std::mem::take(&mut c.breath), std::mem::take(&mut c.core), std::mem::take(&mut c.air), std::mem::take(&mut c.dose));
        self.fresh(i);
        self.put(i, at, look);
        self.avatars.insert(k, Some(me));
        let c = &mut self.clients[i];
        // (a bin goes with no one: it would carry things from one world to another)
        (c.slots, c.water, c.creative, c.inv_dirty, c.bin) = (slots, water, false, true, None);
        (c.vitals, c.marks) = (Vitals::default(), Default::default());
        c.avatar = Some(Worn { pad, console, beside, posts, aboard, helm, mate, body });
        self.tell_avatar(i);
        Ok(())
    }

    /// What client i was about, let go: it goes on in another body.
    fn fresh(&mut self, i: usize) {
        let c = &mut self.clients[i];
        c.hold.done();
        c.laid.clear();
        c.hooks.clear();
        (c.body_dig, c.hook, c.hooked, c.strung, c.look, c.look_span, c.beam, c.mirror) = (None, None, None, None, None, None, None, None);
        (c.crust, c.deep, c.burn, c.gesture, c.last) = (None, None, 0, 0, Input::default());
        (c.breath, c.air, c.core, c.felt, c.rays) = (Default::default(), Default::default(), Default::default(), None, Default::default());
    }

    /// Client i back in its own body, told why when it was not the pilot who left; the drone hangs where it is.
    pub(super) fn drop_avatar(&mut self, i: usize, why: Option<Card>) {
        if self.clients[i].avatar.is_none() {
            return;
        }
        self.tell_dig(i, None);
        self.uncraft(i);
        let kept = saved(&self.clients[i]);
        self.absent.insert(kept.name.clone(), kept);
        let a = self.clients[i].avatar.take().expect("worn");
        if let Some(p) = self.avatars.get_mut(&key(a.pad)) {
            *p = None;
        }
        self.fresh(i);
        let c = &mut self.clients[i];
        c.link.send(ToClient::Avatar(None));
        if let Some(why) = why {
            self.drone_card(i, why);
        }
        let c = &self.clients[i];
        let Some(sv) = self.absent.remove(&c.player.name) else { return };
        let on = a.aboard.and_then(|(id, l)| Some(self.world.rigid.get(id)?.to_world(l)));
        let p = on.unwrap_or(DVec3::from_array(sv.pos));
        // (someone built where it stood: onto the open ground there, as one who joins again)
        let p = if on.is_none() && phys::blocked(&self.world, p) { phys::open_ground(&self.world, p).unwrap_or(p) } else { p };
        self.put(i, p, DVec3::from_array(sv.fwd.map(f64::from)));
        let c = &mut self.clients[i];
        (c.slots, c.water, c.creative, c.vitals, c.marks, c.inv_dirty, c.bin) = (sv.slots, sv.water, sv.creative, sv.vitals, sv.marks, true, None);
        (c.breath, c.core, c.air, c.dose) = a.body;
        if !a.helm.is_some_and(|id| self.helm_again(i, id)) && !a.mate.is_some_and(|m| self.mate_again(i, m)) {
            self.board_again(i);
        }
    }

    /// A card for the pilot.
    fn drone_card(&self, i: usize, (what, todo): Card) {
        self.clients[i].tell(Notice::new(Tone::Care, "drone", what, todo));
    }

    fn tell_avatar(&self, i: usize) {
        let c = &self.clients[i];
        let Some(a) = &c.avatar else { return };
        let k = key(a.pad);
        let n = self.avatars.keys().filter(|p| p.0 == k.0).position(|p| *p == k).unwrap_or(0) + 1;
        let name = format!("{} {n}", self.world.bodies[k.0 as usize].name);
        c.link.send(ToClient::Avatar(Some(avatar::Told { pad: a.pad, name, posts: a.posts.iter().map(|p| p.to_array()).collect(), console: a.console.is_some() })));
    }

    /// The player drones' tick: who can work through one no longer is back in their body, and a network that grew or shrank is its new reach.
    pub(super) fn avatars(&mut self) {
        for i in 0..self.clients.len() {
            let Some(a) = &self.clients[i].avatar else { continue };
            let (pad, at, beside) = (a.pad, a.console, a.beside);
            let why = if at.is_some_and(|b| !console(self.world.block(b))) && !self.relayed(pad.body) {
                Some(("The drone console is gone", "Put one up again, or launch a relay satellite"))
            } else if at.is_some_and(|b| self.elec.share(key(b)) < WORKS) && !self.relayed(pad.body) {
                Some(DARK)
            } else if at.is_none() && !beside && !self.relayed(pad.body) && self.on_trip(i).is_none() {
                Some(NO_RADIO)
            } else {
                None
            };
            if why.is_some() {
                self.drop_avatar(i, why);
                continue;
            }
            let posts = self.posts_over(pad.body, self.world.block_centre(pad));
            if posts.is_empty() {
                self.drop_avatar(i, Some(NO_STATION));
                continue;
            }
            // (carried off by something, or its station taken down: back over its pad)
            let pos = self.clients[i].phys.pos;
            if posts.iter().all(|s| s.distance(pos) > engine::robots::REACH_M + 2.0) {
                let (home, look) = (avatar::home(&self.world, pad), self.clients[i].phys.fwd);
                if phys::blocked(&self.world, home) {
                    self.drop_avatar(i, Some(NO_ROOM));
                    continue;
                }
                self.put(i, home, look);
            }
            if self.clients[i].avatar.as_ref().is_some_and(|a| a.posts != posts) {
                self.clients[i].avatar.as_mut().expect("worn").posts = posts;
                self.tell_avatar(i);
            }
        }
        // (a pilot who left the game works through none)
        for p in self.avatars.values_mut() {
            *p = p.filter(|id| self.clients.iter().any(|c| c.player.id == *id && c.avatar.is_some()));
        }
    }
}
