//! Server: the space station ([draft], `space`): a rigid build over a launch gantry's side of the planet, on the orbit that goes round as the
//! planet turns, so it stands still in the sky and in the world's own frame; the solver leaves it alone. The first station module a rocket
//! brings is the station, each after it is joined to its end. It is a build as any other: walked in, dug and added to. A crew capsule
//! takes whoever stands at the gantry up to it, its docking hatch takes them home, or into the ship docked there (`ships`); inside there is air. Lab capsules grow crystals there, more
//! at once with every module (`LAB`).
//! shortcut: the station holds no machines that work: a rigid body's cells are only blocks.
use engine::notice::{Notice, Tone};
use super::*;
use engine::orbit::Orbit;
use engine::rigid::Rigid;
use engine::ship::{Fuel, SHIPS};
use glam::{DMat3, DQuat, IVec3};

/// The most modules a station has.
pub(super) const MODULES: u8 = 8;
/// The crystals a lab capsule brings home, for each module of the station.
pub(super) const LAB: u16 = 8;
/// A module's cells: along the station, and up.
const LONG: i32 = 6;
const HIGH: i32 = 5;
/// How far the solar wings reach past the first and the last cell across.
const WING: i32 = 16;
/// The docking tunnel's length, out of the first module's end, and how high the mast on that module stands over its roof.
const PORT: i32 = 5;
const MAST: i32 = 4;
/// The hull's first and last cells across.
const HULL: [i32; 2] = [4, 8];
/// The hatch's cell in the first module, and where a crew comes aboard (feet, in cells).
const HATCH: IVec3 = IVec3::new(1, 6, 0);
const ABOARD: DVec3 = DVec3::new(4.5, 6.5, 1.02);
/// Seconds stood on the hatch before the capsule goes home.
const HATCH_S: u32 = 5;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Station {
    /// Its rigid body, and how many modules it was built of.
    pub(super) id: u32,
    pub(super) modules: u8,
    /// The gantry the first was launched from: where a crew comes home to.
    pub(super) gantry: Block,
}

/// What a station of `modules` holds of `engine`'s fuel at most, kg.
pub(super) fn depot(engine: &str, modules: u8) -> f64 {
    SHIPS.depot.iter().find(|d| d.engine == engine).map_or(0.0, |d| d.kg * modules as f64)
}

/// The ship's fuel item `item` is.
pub(super) fn fuel_of(item: u16) -> Option<&'static Fuel> {
    SHIPS.fuel.iter().find(|f| ITEMS.named(&f.item) == Some(item))
}

/// The station's tanks for `engine` with `kg` in them, in words.
pub(super) fn tanks(engine: &str, kg: f64, modules: u8) -> String {
    format!("Fuel for {engine} engines: {:.1} of {:.1} t", kg / 1000.0, depot(engine, modules) / 1000.0)
}

/// The block at `c` of a station of `n` modules as it is brought up: a white hull with its edges cut off, long solar wings on a mast to both
/// sides, a tunnel with a dark collar at one end where a ship docks, and an antenna on the roof. (The developer, 2026-12-23: a ship docked at
/// a small box was "a ship hanging in space".)
fn cell(c: IVec3, n: u8) -> u16 {
    let id = |s: &str| BLOCKS.id(s);
    let x = c.x.rem_euclid(LONG);
    let last = LONG * n as i32 - 1;
    // out from the hull's middle line, across and up
    let (y, z) = ((c.y - 6).abs(), (c.z - 2).abs());
    if c.x < 0 {
        return match (c.x == -PORT, y.max(z)) {
            (true, 0) => id("glass"),
            (true, 2) if y == z => AIR,
            (true, 2) if y.min(z) == 0 => id("blue lamp"),
            (true, _) if y.max(z) <= 2 => id("steel"),
            (false, 1) => id("white steel"),
            _ => AIR,
        };
    }
    if c.z >= HIGH {
        let dish = c.z == HIGH + MAST - 1;
        return match (c.x - 1).abs() + y {
            0 => id("steel"),
            1 if dish => id("white steel"),
            _ => AIR,
        };
    }
    if c == HATCH {
        return id("docking hatch");
    }
    if (HULL[0]..=HULL[1]).contains(&c.y) {
        let side = HULL.contains(&c.y);
        let end = c.x == 0 || c.x == last;
        return match c.z {
            _ if y == 2 && z == 2 => AIR,
            0 => id("steel"),
            4 if c.y == 6 && x == 3 => id("blue lamp"),
            4 => id("white steel"),
            2 if side && (2..=4).contains(&x) => id("glass"),
            2 if c.x == last && c.y == 6 => id("glass"),
            _ if side || end => id("white steel"),
            // (a rack at one wall of every module but the first)
            1 if c.y == 5 && x == 3 && c.x >= LONG => id("compute box"),
            _ => AIR,
        };
    }
    if c.z != 2 {
        return AIR;
    }
    // (panels on both sides of the mast, a gap to the hull and another halfway)
    match x {
        3 => id("steel"),
        1..=5 if y >= 5 && y != 12 => id("solar panel"),
        _ => AIR,
    }
}

/// The first and past the last cell of a station of `n` modules as it is brought up.
fn span(n: u8) -> (IVec3, IVec3) {
    (IVec3::new(-PORT, HULL[0] - WING, 0), IVec3::new(LONG * n as i32, HULL[1] + WING + 1, HIGH + MAST))
}

/// The body's cell the first module's corner is at: the hatch's less its place (blocks built on may have moved it); None with the hatch gone.
fn corner(b: &Rigid) -> Option<IVec3> {
    let hatch = BLOCKS.id("docking hatch");
    let k = b.cells.iter().position(|m| *m == hatch)? as i32;
    Some(IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y)) - HATCH)
}

impl Server {
    /// The station over body `i` and its rigid body.
    pub(super) fn outpost(&self, i: u16) -> Option<(&Station, &Rigid)> {
        let s = self.space.kept.station.as_ref().filter(|s| s.gantry.body == i)?;
        Some((s, self.world.rigid.get(s.id)?))
    }

    /// Why a station module cannot go up from `b` now, in words.
    pub(super) fn module_lacks(&self, b: Block) -> Option<String> {
        if self.space.kept.flights.iter().any(|f| f.kind == engine::orbit::Does::Station) {
            return Some("The module on its way to dock first".into());
        }
        match (self.space.kept.station.as_ref(), self.outpost(b.body)) {
            (Some(s), None) if self.world.rigid.get(s.id).is_some() => Some("The station is over another planet".into()),
            (_, Some((s, _))) if s.modules >= MODULES => Some("Nothing: the station is complete".into()),
            (_, Some((_, r))) if corner(r).is_none() => Some("The station's docking hatch".into()),
            (_, None) if Orbit::still(&self.world, b.body as usize, self.world.block_centre(b), self.world.time).is_none() => Some("A world that turns faster".into()),
            _ => None,
        }
    }

    /// A module from gantry `g` is up: the station begun, or one longer. What to tell.
    pub(super) fn dock(&mut self, g: Block) -> String {
        if let Some((s, r)) = self.outpost(g.body) {
            let (id, n, Some(o)) = (s.id, s.modules + 1, corner(r)) else { return "The station's docking hatch is gone: the module drifted off".into() };
            let r = self.world.rigid.get_mut(id).expect("just found");
            let (lo, hi) = span(n);
            // the box grown first, its cells then written whole, so its shape is not worked out once a cell
            let (a, b) = ((o + lo.with_z(0)).min(IVec3::ZERO), (o + hi.with_z(HIGH)).max(r.dims));
            let size = b - a;
            if size.x as i64 * size.y as i64 * size.z as i64 > engine::rigid::MAX_CELLS as i64 {
                return "The station cannot grow any more: the module drifted off".into();
            }
            // (by its wings' tips and its end's floor: steel all three. What the crew built there stays, and the box is as big already)
            for c in [IVec3::new(hi.x - LONG + 3, lo.y, 2), IVec3::new(hi.x - LONG + 3, hi.y - 1, 2), IVec3::new(hi.x - 1, 6, 0)] {
                let at = corner(r).expect("the hatch stays") + c;
                if !r.solid(at) {
                    r.set_cell(at, BLOCKS.id("steel"));
                }
            }
            let o = corner(r).expect("the hatch stays");
            let com = r.shape().com;
            for x in LONG * (n as i32 - 1) - 1..hi.x {
                for y in lo.y..hi.y {
                    for z in 0..HIGH {
                        let (c, at) = (IVec3::new(x, y, z), o + IVec3::new(x, y, z));
                        // (a station cut down to less than a module's box has no cells there)
                        if at.cmplt(IVec3::ZERO).any() || at.cmpge(r.dims).any() {
                            continue;
                        }
                        let k = ((at.z * r.dims.y + at.y) * r.dims.x + at.x) as usize;
                        // (the old end wall opens, as far as it is still the wall; what the crew built where the module comes stays)
                        let wall = r.cells[k] == cell(c, n - 1);
                        if x > LONG * (n as i32 - 1) - 1 && r.cells[k] == AIR || x == LONG * (n as i32 - 1) - 1 && wall {
                            r.cells[k] = cell(c, n);
                        }
                    }
                }
            }
            r.shape = None;
            let now = r.shape().com;
            r.pos += r.rot * (now - com);
            (r.asleep, r.idle) = (true, 0.0);
            self.world.rigid.changed(id);
            self.space.kept.station.as_mut().expect("just found").modules = n;
            return format!("A module docked: the space station has {n}, and its lab grows {} crystals at once", LAB * n as u16);
        }
        let at = self.world.block_centre(g);
        let Some(o) = Orbit::still(&self.world, g.body as usize, at, self.world.time) else { return "The module fell back: no station can stand over this planet".into() };
        let pos = o.at(&self.world, self.world.time);
        let up = phys::up(&self.world, pos);
        let along = DVec3::Z.cross(up).try_normalize().unwrap_or(DVec3::X);
        let rot = DQuat::from_mat3(&DMat3::from_cols(along, up.cross(along), up)).normalize();
        let (lo, hi) = span(1);
        let cells = (lo.z..hi.z).flat_map(|z| (lo.y..hi.y).flat_map(move |y| (lo.x..hi.x).map(move |x| cell(IVec3::new(x, y, z), 1)))).collect();
        let id = self.world.rigid.spawn(hi - lo, cells, pos, rot, false);
        self.world.rigid.get_mut(id).expect("just spawned").asleep = true;
        self.space.kept.station = Some(Station { id, modules: 1, gantry: g });
        "The space station's first module is in orbit: a crew capsule takes you up".into()
    }

    /// Whether the feet at `p` are inside the station's hull, and on its hatch.
    pub(super) fn in_station(&self, p: DVec3) -> Option<(bool, bool)> {
        let s = self.space.kept.station.as_ref()?;
        let r = self.world.rigid.get(s.id).filter(|r| r.pos.distance(p) < 200.0)?;
        let c = (r.to_local(p + r.rot * DVec3::Z * 0.1)).floor().as_ivec3() - corner(r)?;
        let inside = (0..LONG * s.modules as i32).contains(&c.x) && (HULL[0]..=HULL[1]).contains(&c.y) && (0..HIGH).contains(&c.z);
        Some((inside, inside && c - IVec3::Z == HATCH))
    }

    /// Where a ship docks: over which body, the middle of the face its hull is to touch, and how the station is turned (the ship comes from its -X
    /// side). The cell farthest out there, nearest the tunnel's line: the collar, or what a crew built past it; the end wall of a station from
    /// before the tunnel. None: there is no station.
    pub(super) fn port(&self) -> Option<(usize, DVec3, DQuat)> {
        let s = self.space.kept.station.as_ref()?;
        let r = self.world.rigid.get(s.id)?;
        let line = corner(r).map_or(r.dims / 2, |o| o + IVec3::new(0, 6, 2));
        let c = (0..r.dims.x).find_map(|x| (0..r.dims.z).flat_map(|z| (0..r.dims.y).map(move |y| IVec3::new(x, y, z))).filter(|c| r.solid(*c)).min_by_key(|c| (c.y - line.y).pow(2) + (c.z - line.z).pow(2)))?;
        Some((s.gantry.body as usize, r.to_world(c.as_dvec3() + DVec3::new(0.0, 0.5, 0.5)), r.rot))
    }

    /// Where one who comes aboard stands, and which way they look: along the room at its hatch, not out of the window half a metre from their nose; None: there is no station, or its hatch is gone.
    pub(super) fn aboard(&self) -> Option<(DVec3, DVec3)> {
        let r = self.world.rigid.get(self.space.kept.station.as_ref()?.id)?;
        Some((r.to_world(corner(r)?.as_dvec3() + ABOARD), -(r.rot * DVec3::X)))
    }

    /// How much more of `engine`'s fuel the station's tanks take, kg, what is on its way there counted.
    pub(super) fn depot_room(&self, engine: &str) -> f64 {
        let Some(s) = self.space.kept.station.as_ref() else { return 0.0 };
        let most = depot(engine, s.modules);
        let coming: f64 = self.space.kept.flights.iter().filter(|f| f.kind == engine::orbit::Does::Fuel).flat_map(|f| &f.cargo).filter_map(|c| fuel_of(c.item).filter(|f| f.engine == engine).map(|f| f.kg * c.n as f64)).sum();
        most - self.space.kept.fuel.get(engine).copied().unwrap_or(0.0) - coming
    }

    /// A tanker with `cargo` docks: its fuel goes into the station's tanks. What to tell.
    pub(super) fn dock_tanker(&mut self, body: u16, cargo: &[Stack]) -> String {
        let Some(n) = self.outpost(body).map(|s| s.0.modules) else { return "The fuel tanker found no station: its fuel is lost".into() };
        let mut told = Vec::new();
        for d in &SHIPS.depot {
            let kg: f64 = cargo.iter().filter_map(|c| fuel_of(c.item).filter(|f| f.engine == d.engine).map(|f| f.kg * c.n as f64)).sum();
            if kg > 0.0 {
                let v = self.space.kept.fuel.entry(d.engine.clone()).or_default();
                *v = (*v + kg).min(depot(&d.engine, n));
                told.push(tanks(&d.engine, *v, n));
            }
        }
        format!("A fuel tanker docked at the space station. {}", told.join(". "))
    }

    /// Every tick: who is in the station, a crew capsule or a ship's cabin has air there (`Client::aired`).
    pub(super) fn air_crew(&mut self) {
        let any = self.space.kept.station.is_some() || !self.lifters.yards.is_empty() || !self.space.riding.is_empty() || !self.ships.is_empty();
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let aired = any && (self.space.riding.iter().any(|r| r.0 == c.player.id) || self.in_station(c.phys.pos).is_some_and(|s| s.0) || self.ship_air(c.phys.pos) || self.yard_air(c.phys.pos)) || self.dives(c);
            self.clients[i].aired = aired;
        }
    }

    /// Once a second: who stands on the hatch is counted down and taken home. The rest of the station stays asleep.
    pub(super) fn hatch(&mut self) {
        let Some(s) = self.space.kept.station.clone() else { return };
        // (all of it broken up: a new one can be begun)
        let Some(r) = self.world.rigid.get_mut(s.id) else {
            self.space.kept.station = None;
            self.space.kept.fuel.clear();
            return;
        };
        r.asleep = true;
        let docked = self.hatch_ship();
        if self.ships.iter().all(|s| s.yard.is_some() || s.dock == engine::ship::Dock::Away) {
            self.space.visiting.clear();
        }
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let id = c.player.id;
            if c.spectator || c.vitals.dead.is_some() || !self.in_station(c.phys.pos).is_some_and(|s| s.1) {
                self.space.hatch.remove(&id);
                continue;
            }
            let ship = docked.filter(|k| self.came_by(i, *k));
            let n = self.space.hatch.entry(id).or_insert(0);
            *n += 1;
            let line = match *n {
                1 if ship.is_some() => format!("To the ship in {HATCH_S} s: step off the hatch to stay"),
                1 => format!("Home in {HATCH_S} s: step off the hatch to stay"),
                n if n > HATCH_S => {
                    self.space.hatch.remove(&id);
                    let name = self.clients[i].player.name.clone();
                    self.space.visiting.remove(&name);
                    if let Some(k) = ship {
                        self.step_back(i, k);
                        self.clients[i].tell(Notice::new(Tone::Good, "station", "You are aboard the ship", ""));
                        continue;
                    }
                    let g = self.world.block_centre(s.gantry);
                    match self.world.loaded(s.gantry.body as usize).then(|| self.free_ground(s.gantry.body as usize, g)).flatten() {
                        Some(at) => {
                            let feet = self.world.block_centre(at) - phys::up(&self.world, g) * 0.5;
                            self.put(i, feet, g - feet);
                            "The capsule set you down beside the launch gantry".into()
                        }
                        None => "The capsule finds no ground to land on beside the launch gantry".into(),
                    }
                }
                _ => continue,
            };
            self.clients[i].tell(Notice::told(Tone::Info, "station", &line));
        }
    }

    /// Who rides a crew capsule from gantry `b`: the nearest ape on its feet beside it.
    pub(super) fn boarder(&self, b: Block) -> Option<usize> {
        let at = self.world.block_centre(b);
        let far = |c: &Client| c.phys.pos.distance(at);
        (0..self.clients.len()).filter(|&i| { let c = &self.clients[i]; !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none() && c.seat.is_none() && far(c) < 5.0 }).min_by(|a, b| far(&self.clients[*a]).total_cmp(&far(&self.clients[*b])))
    }

    /// The crew capsules' riders sat in their cabins a tick on (`climb` moved the rockets); one whose rocket is out of sight comes aboard.
    pub(super) fn ride_up(&mut self) {
        for (id, body, pad) in std::mem::take(&mut self.space.riding) {
            let Some(i) = self.clients.iter().position(|c| c.player.id == id && c.vitals.dead.is_none()) else { continue };
            if let Some(seat) = self.world.rigid.get(body).map(|r| r.to_world(DVec3::new(0.5, 0.5, 3.05))) {
                let c = &mut self.clients[i];
                (c.seat, c.rides) = (Some((seat, pad)), true);
                (c.phys.pos, c.phys.vel, c.player.pos) = (seat, DVec3::ZERO, seat.to_array());
                self.space.riding.push((id, body, pad));
                continue;
            }
            let Some((to, look)) = self.aboard() else {
                self.put(i, pad, DVec3::X);
                self.clients[i].tell(Notice::new(Tone::Care, "station", "No station to dock at", "The capsule came back down"));
                continue;
            };
            self.put(i, to, look);
            self.clients[i].tell(Notice::new(Tone::Good, "station", "Docked at the station", "Stand on the yellow hatch to go home"));
        }
    }
}
