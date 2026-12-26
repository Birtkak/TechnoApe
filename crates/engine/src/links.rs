//! Which neighbours are joined, for the connected looks: a model's parts named `link+x`, `link-x` and so on for y (up)
//! and z are drawn only on the sides where `linked` holds, parts named `open+y` and so on only where it does not
//! (client `models.rs`, the guide screen). One rule for every kind of network, each asked in turn: shafts and chutes
//! today; pipes and belts add theirs here.
use crate::same::Same;
use glam::IVec3;

/// Whether block `a` and block `b`, one grid step `d` from it, are joined.
pub fn linked(a: u16, b: u16, d: IVec3) -> bool {
    // (a blast furnace and what blows it, side by side; and the chute that feeds it, standing in its stack's place)
    let blast = |f: u16| crate::recipes::RECIPES.furnace(f).and_then(|f| f.blast).map(|b| b.0);
    let blown = d.z == 0 && (blast(a) == Some(b) || blast(b) == Some(a));
    let chute = |id: u16| crate::blocks::BLOCKS.get(id).is_some_and(|d| d.name == "chute");
    // (a cable reaches out to every electric machine it touches, ADR 0402; they show nothing for it)
    let electric = |id: u16| crate::power::MACHINES.of(id).map(|m| m.kind);
    // (but not to a pole that touches it with no transformer between, [draft]: they are not joined)
    let cable = matches!(electric(a), Some(crate::power::Kind::Wire { .. })) && electric(b).is_some_and(|k| crate::power::joins(electric(a).unwrap(), k));
    // a fence, a wall, a railing (ADR 0419): to its like, and to a whole block beside it that is solid and not seen through
    let def = |id: u16, f: fn(&crate::blocks::Def) -> bool| crate::blocks::BLOCKS.get(id).is_some_and(f);
    let fence = d.z == 0 && def(a, |x| x.fence) && def(b, |y| y.fence || y.solid && y.model.is_none() && y.see == crate::blocks::See::Opaque);
    // a carpet to its own row beside it, one rug of many (the developer, 2026-12-09)
    let carpet = d.z == 0 && a == b && def(a, |x| x.carpet);
    // (a pipe reaches out to a pipe, a pressure tank, a pump and a boiler on any side, ADR 0418; they show nothing for it)
    let named = |id: u16, n: &str| crate::blocks::BLOCKS.get(id).is_some_and(|d| d.name == n);
    let boiler = |id: u16| {
        crate::boiler::part(id) || crate::shaft::SHAFTS.of(id).is_some_and(|p| matches!(p.kind, crate::shaft::Kind::Engine { .. })) && crate::recipes::RECIPES.furnace(id).is_some()
    };
    let pump = |id: u16| crate::blocks::BLOCKS.get(id).is_some_and(|d| named(d.upright(), "pump") || named(d.upright(), "electric pump"));
    let pipe = crate::pipes::is_pipe(a) && (crate::pipes::is_cell(b) || pump(b) || boiler(b));
    // fuel tanks on any side, one tank of any size and shape (the developer, 2026-12-23)
    let tank = a == b && named(a, "fuel tank");
    // ship windows side by side, one large window
    let window = a == b && named(a, "ship window");
    // a funnel to the belt it stands on, and to the holder at its back (it reaches over to one a block lower)
    let funnel = crate::belt::funnel(a).is_some_and(|f| if d == -IVec3::Z { crate::belt::runs(b).is_some() } else { d == f.back && (crate::belt::holder(b) || crate::belt::stores(b) || crate::multiblocks::formed(b).is_some()) });
    crate::shaft::linked(a, b, d) || funnel || tank || window || fence || carpet || cable || pipe || blown || d.z != 0 && chute(a) && chute(b) || d.z > 0 && blast(a).is_some() && chute(b)
}

/// Quarter turns of block `id`'s model, `next` a grid step away: its row's; a shaft's load (the crusher, joined on four
/// sides) lies along the way it is joined (grid i if neither or both). A load half of a pair (the offshore pump's base,
/// [draft]) lies in line with its other half.
pub fn turn(id: u16, next: impl Fn(IVec3) -> u16) -> u8 {
    let row = crate::blocks::BLOCKS.get(id).map_or(0, |d| d.turn);
    let paired = crate::blocks::BLOCKS.get(id).and_then(|d| d.above).is_some_and(|a| next(IVec3::new(crate::edit::TURNS[row as usize][0], crate::edit::TURNS[row as usize][1], 0)) == a);
    if paired || !crate::shaft::SHAFTS.of(id).is_some_and(|p| p.load()) {
        return row;
    }
    // (a shaft or a gearbox before another load beside it)
    let along = |t: usize, drive: bool| {
        let d = IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0);
        [d, -d].into_iter().any(|d| crate::shaft::linked(id, next(d), d) && (!drive || crate::shaft::SHAFTS.of(next(d)).is_some_and(|p| !p.load())))
    };
    let drive = along(0, true) || along(1, true);
    (!along(0, drive) && along(1, drive)) as u8
}

/// Which piece of a joined windmill blade a blade cell is drawn as ([draft], server `wind`; the developer 2026-12-18: blades in a
/// straight line are one slim tapered blade, not a row of slabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Next to the hub or frame it hangs from: round where it joins, flaring to its widest.
    Root,
    /// Between two blades of its row.
    Middle,
    /// The free end of a row.
    Tip,
}

impl Piece {
    /// Its model's name (data/models).
    pub fn model(self) -> &'static str {
        match self {
            Piece::Root => "windmill blade root",
            Piece::Middle => "windmill blade middle",
            Piece::Tip => "windmill blade tip",
        }
    }
}

/// Whether block `m` is a windmill blade, either way it is turned.
pub fn is_blade(m: u16) -> bool {
    // (asked of every cell of a yard of 290,000)
    static IDS: std::sync::LazyLock<[u16; 2]> = std::sync::LazyLock::new(|| ["windmill blade", "windmill blade 1"].map(|n| crate::blocks::BLOCKS.id(n)));
    IDS.contains(&m)
}

/// Whether block `m` is what a windmill's blades hang from: its bearing or a rotor's frame (the hub, steel, iron, planks, any log).
pub fn rotor_frame(m: u16) -> bool {
    let b = &crate::blocks::BLOCKS;
    b.get(m).map(|d| b.get(d.upright()).unwrap_or(d)).is_some_and(|d| ["windmill bearing", "windmill hub", "steel", "white steel", "iron", "planks"].contains(&d.name.as_str()) || d.name.ends_with(" log"))
}

/// How far a row of blades is looked along for its hub, steps: more than twice what a rotor has room for.
const ROW: i32 = 32;
/// How wide each blade of a row is drawn against the one before it: a blade of nine ends half as wide as its shoulder.
const TAPER: f64 = 0.92;

/// How blade `id` is drawn among its neighbours (`next`, some grid steps away): its piece, the step its length points along, from the hub end
/// to the free end, and how wide it is against its shoulder where it starts; None for a lone blade (drawn whole). Only in-plane neighbours of
/// its own turn count (grid i at turn 0, j at turn 1): a middle has a blade both sides, a root frame on one, a tip a blade on one side.
pub fn blade(id: u16, next: impl Fn(IVec3) -> u16) -> Option<(Piece, IVec3, f64)> {
    if !is_blade(id) {
        return None;
    }
    let turn = crate::blocks::BLOCKS.get(id)?.turn;
    let across = if turn % 2 == 0 { IVec3::Y } else { IVec3::X };
    let ways = [IVec3::Z, across];
    let row = |d: IVec3| next(d) == id;
    let frame = |d: IVec3| { let m = next(d); rotor_frame(m) && !is_blade(m) };
    // the blades that way before the row ends, and whether a frame holds it there
    let end = |d: IVec3| { let n = (1..ROW).find(|k| !row(d * *k)).unwrap_or(ROW); (n - 1, frame(d * n)) };
    // (the shoulder is the root's far end: the blade next to it starts as wide)
    let out = |n: i32| TAPER.powi_same((n - 1).max(0));
    // (a row no frame holds, straight across a bearing: two blades, back to back in its middle)
    let from_middle = |near: i32, far: i32| TAPER.powi_same((far - near) / 2);
    if let Some(&d) = ways.iter().find(|d| row(**d) && row(-**d)) {
        let ((up, held_up), (down, held_down)) = (end(d), end(-d));
        // which way its length points, by its hub or the nearer of two; by its nearer free end where it has none
        let (points_up, wide) = match (held_up, held_down) {
            (true, false) => (false, out(up)),
            (false, true) => (true, out(down)),
            (true, true) => (up >= down, out(up.min(down))),
            (false, false) => (up <= down, from_middle(up.min(down), up.max(down))),
        };
        return Some((Piece::Middle, if points_up { d } else { -d }, wide));
    }
    let sides = ways.iter().flat_map(|d| [*d, -*d]);
    if let Some(d) = sides.clone().find(|d| frame(*d)) {
        return Some((Piece::Root, -d, 1.0));
    }
    sides.clone().find(|d| row(*d)).map(|d| {
        let (n, held) = end(d);
        (Piece::Tip, -d, if held { out(n) } else { from_middle(0, n) })
    })
}

/// Whether an edit of the block at a place where `next` looks from may change how the blades in line with it are drawn: those within this
/// many steps along each way of the grid; 0 where no blade is by.
pub fn blades_by(next: impl Fn(IVec3) -> u16) -> i32 {
    let by = [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    if by.iter().any(|d| is_blade(next(*d))) { ROW } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;

    /// Fuel tanks join on all six sides, and to nothing else.
    #[test]
    fn a_fuel_tank_joins_its_like() {
        let id = |n: &str| BLOCKS.id(n);
        for d in [IVec3::X, IVec3::Y, IVec3::Z] {
            assert!(linked(id("fuel tank"), id("fuel tank"), d) && linked(id("fuel tank"), id("fuel tank"), -d));
            assert!(["ship hull", "ship engine", "large fuel tank wall"].iter().all(|n| !linked(id("fuel tank"), id(n), d)));
        }
    }

    /// [draft] offshore pump: a pump's base with its intake is drawn by its own turn, in line with the intake, whichever side a shaft
    /// joins it; one of an older save with no intake still lines up with the shaft. A pipe joins every pump's base, turned or electric.
    #[test]
    fn a_pump_is_drawn_by_its_turn_and_joins_pipes() {
        let id = |n: &str| BLOCKS.id(n);
        let side = crate::shaft::axis(id("wooden shaft 1")).unwrap();
        for k in 0..4usize {
            let pump = BLOCKS.placeable().find(|d| d.faces == Some(id("pump")) && d.turn as usize == k).unwrap().id;
            let (intake, along) = (BLOCKS.get(pump).unwrap().above.unwrap(), IVec3::new(crate::edit::TURNS[k][0], crate::edit::TURNS[k][1], 0));
            let drawn = turn(pump, |d| if d == along { intake } else if d == side || d == -side { id("wooden shaft 1") } else { 0 });
            assert_eq!(drawn as usize, k, "pump {k}");
            for p in [pump, id("electric pump")] {
                assert!(linked(id("copper pipe"), p, side), "a pipe joins {}", BLOCKS.get(p).unwrap().name);
            }
        }
        assert_eq!(turn(id("pump"), |d| if d == side { id("wooden shaft 1") } else { 0 }), 1, "an old pump along its shaft");
    }

    /// A crusher turns its shaft in line with the one beside it, whichever side that is on; a shaft passing by its side
    /// and a block that is no shaft turn nothing, and a shaft keeps its own row's turn.
    #[test]
    fn a_crusher_lines_up_with_the_shaft_beside_it() {
        let id = |n: &str| BLOCKS.id(n);
        let a = crate::shaft::axis(id("wooden shaft")).unwrap();
        let b = crate::shaft::axis(id("wooden shaft 1")).unwrap();
        let beside = |d: IVec3, m: &str| turn(id("crusher"), |s| if s == d { id(m) } else { 0 });
        for s in [1, -1] {
            assert_eq!((beside(a * s, "wooden shaft"), beside(b * s, "wooden shaft 1")), (0, 1));
            assert_eq!((beside(b * s, "wooden shaft"), beside(b * s, "granite")), (0, 0));
            assert_eq!(beside(b * s, "portable boiler 1"), 1, "a boiler's shaft as well");
            let two = turn(id("crusher"), |d| if d == b * s { id("wooden shaft 1") } else if d == a { id("crusher") } else { 0 });
            assert_eq!((two, beside(b * s, "crusher")), (1, 1), "its shaft before a crusher beside it");
        }
        assert_eq!(turn(id("wooden shaft 1"), |_| 0), BLOCKS.get(id("wooden shaft 1")).unwrap().turn);
    }

    /// A gearbox is drawn one way whatever is joined to it, and a machine beside one lines up with it as with a shaft.
    #[test]
    fn a_gearbox_never_turns_and_machines_line_up_with_it() {
        let id = |n: &str| BLOCKS.id(n);
        let b = crate::shaft::axis(id("wooden shaft 1")).unwrap();
        let a = crate::shaft::axis(id("wooden shaft")).unwrap();
        assert_eq!(turn(id("gearbox"), |d| if d == b { id("wooden shaft 1") } else { 0 }), 0);
        for m in ["crusher", "sawmill", "trip hammer", "wire drawer", "bellows", "dynamo"] {
            assert_eq!(turn(id(m), |d| if d == b { id("gearbox") } else if d == a { id("crusher") } else { 0 }), 1, "{m}");
        }
    }

    /// Chutes one on another are joined, side by side not; a chute joins no chest or machine over or under it, nor those it.
    #[test]
    fn chutes_link_up_and_down() {
        let id = |n: &str| BLOCKS.id(n);
        let chute = id("chute");
        assert!(linked(chute, chute, IVec3::Z) && linked(chute, chute, -IVec3::Z));
        assert!(!linked(chute, chute, IVec3::X) && !linked(chute, chute, -IVec3::Y));
        for m in ["chest", "crusher", "wooden shaft", "air"] {
            assert!(!linked(chute, id(m), IVec3::Z) && !linked(id(m), chute, -IVec3::Z), "{m}");
        }
    }

    /// A cable reaches out to a cable, a lamp and a dynamo on any side, to no stone; a dynamo shows no shaft's coupling for a cable.
    #[test]
    fn a_cable_links_to_what_is_electric() {
        let id = |n: &str| BLOCKS.id(n);
        for d in [IVec3::X, -IVec3::Y, IVec3::Z, -IVec3::Z] {
            for w in ["copper cable", "thick cable", "bus bar"] {
                for m in ["copper cable", "thick cable", "bus bar", "electric lamp", "electric lamp dim", "electric lamp lit", "dynamo", "vacuum pump"] {
                    assert!(linked(id(w), id(m), d), "{w} {m}");
                }
                assert!(!linked(id(w), id("granite"), d) && !linked(id("dynamo"), id(w), d));
            }
            assert!(!linked(id("copper cable"), id("granite"), d) && !linked(id("dynamo"), id("copper cable"), d));
        }
    }

    /// A pipe reaches out to a pipe, a pressure tank, a pump and a boiler on any side (ADR 0418), to no stone, shaft or cable.
    #[test]
    fn a_pipe_links_to_pipes_pumps_and_boilers() {
        let id = |n: &str| BLOCKS.id(n);
        for (pipe, d) in [id("copper pipe"), id("lagged pipe")].into_iter().flat_map(|p| [IVec3::X, -IVec3::Y, IVec3::Z, -IVec3::Z].map(|d| (p, d))) {
            for m in ["copper pipe", "lagged pipe", "pressure tank", "pump", "portable boiler"] {
                assert!(linked(pipe, id(m), d), "{m}");
            }
            for m in ["granite", "wooden shaft", "copper cable", "water wheel"] {
                assert!(!linked(pipe, id(m), d), "{m}");
            }
        }
    }

    /// Bellows join a blast furnace on their four sides and it them, and it the chute over it; none of it turns the bellows,
    /// which lie along their shaft.
    #[test]
    fn bellows_link_to_a_blast_furnace() {
        let id = |n: &str| BLOCKS.id(n);
        let (bellows, furnace, chute) = (id("bellows"), id("blast furnace"), id("chute"));
        for d in [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y] {
            assert!(linked(bellows, furnace, d) && linked(furnace, bellows, d));
            assert!(!linked(bellows, id("bloomery"), d) && !linked(furnace, furnace, d));
        }
        assert!(!linked(furnace, bellows, IVec3::Z) && linked(furnace, chute, IVec3::Z) && !linked(furnace, chute, -IVec3::Z));
        let b = crate::shaft::axis(id("wooden shaft 1")).unwrap();
        assert_eq!(turn(bellows, |d| if d == b { furnace } else { 0 }), 0);
        assert_eq!(turn(bellows, |d| if d == b { id("wooden shaft 1") } else { furnace }), 1);
    }

    /// ADR 0419: a fence joins a fence of any kind, a gate either way it is swung, and a whole solid block beside
    /// it; nothing above or below it, no model that is no fence, no air; and nothing else joins a fence.
    #[test]
    fn fences_join_their_like_and_whole_blocks() {
        let id = |n: &str| BLOCKS.id(n);
        let fence = id("wooden fence");
        for d in [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y] {
            for next in ["wooden fence", "stone wall", "iron railing", "iron bars", "wooden gate", "open wooden gate 1", "planks", "granite"] {
                assert!(linked(fence, id(next), d), "{next}");
            }
            for next in ["chair", "torch", "ladder", "air", "wooden trapdoor", "broadleaf leaves"] {
                assert!(!linked(fence, id(next), d), "{next}");
            }
            assert!(!linked(id("planks"), fence, d) && !linked(id("wooden shaft"), fence, d));
        }
        assert!(!linked(fence, fence, IVec3::Z) && !linked(fence, id("planks"), -IVec3::Z));
    }

    /// Shafts in line are joined, side by side not; a crusher takes a shaft on any of its four sides; a shaft
    /// joins nothing that is no machine, nor anything above it.
    #[test]
    fn shafts_link_along_their_axle_and_to_a_crusher() {
        let id = |n: &str| BLOCKS.id(n);
        let a = crate::shaft::axis(id("wooden shaft")).unwrap();
        let side = IVec3::new(a.y, a.x, 0);
        assert!(linked(id("wooden shaft"), id("wooden shaft"), a));
        assert!(linked(id("wooden shaft"), id("crusher"), -a));
        assert!(linked(id("crusher"), id("wooden shaft"), a));
        assert!(!linked(id("wooden shaft"), id("wooden shaft"), side));
        assert!(!linked(id("crusher"), id("wooden shaft"), side), "the shaft's side faces the crusher");
        assert!(linked(id("crusher"), id("wooden shaft 1"), side));
        assert!(!linked(id("wooden shaft"), id("granite"), a));
        assert!(!linked(id("crusher"), id("crusher"), IVec3::Z));
    }

    /// Only a blade joins into a blade: a column of iron ladders or ladders, and a chest beside planks, stay themselves.
    #[test]
    fn only_blades_are_blade_pieces() {
        let id = |n: &str| BLOCKS.id(n);
        for n in ["iron ladder", "ladder", "wooden shaft"] {
            assert_eq!(blade(id(n), |d| if d.z != 0 || d.x != 0 { id(n) } else { crate::blocks::AIR }), None, "{n}");
        }
        assert_eq!(blade(id("chest"), |d| if d == IVec3::Y { id("planks") } else { crate::blocks::AIR }), None);
    }

    /// A straight row of blades from a hub is one blade: a root by the hub, middles, a tip at the free end, all pointing away from the
    /// hub; a blade alone is drawn whole, a blade turned the other way or out of its plane does not join, and frame makes a root.
    #[test]
    fn a_row_of_blades_joins_into_one_blade() {
        let id = |n: &str| BLOCKS.id(n);
        let (b, hub) = (id("windmill blade"), id("windmill hub"));
        // (a row up from a hub at z 0: blades at z 1 to 4)
        let up = |z: i32| blade(b, |d| match z + d.z {
            _ if d.x != 0 || d.y != 0 => crate::blocks::AIR,
            0 => hub,
            1..=4 => b,
            _ => crate::blocks::AIR,
        });
        let of = |p: Option<(Piece, IVec3, f64)>| p.map(|p| (p.0, p.1));
        assert_eq!([1, 2, 3, 4].map(|z| of(up(z))), [Some((Piece::Root, IVec3::Z)), Some((Piece::Middle, IVec3::Z)), Some((Piece::Middle, IVec3::Z)), Some((Piece::Tip, IVec3::Z))]);
        // each starts as wide as the one before it ends, and hanging down from the hub it is the same blade
        assert_eq!([1, 2, 3, 4].map(|z| up(z).unwrap().2), [1.0, 1.0, TAPER, TAPER * TAPER]);
        let down = |z: i32| blade(b, |d| match z + d.z {
            _ if d.x != 0 || d.y != 0 => crate::blocks::AIR,
            0 => hub,
            -4..=-1 => b,
            _ => crate::blocks::AIR,
        });
        for z in 1..=4 {
            let (u, v) = (up(z).unwrap(), down(-z).unwrap());
            assert!(u.0 == v.0 && u.1 == -v.1 && u.2 == v.2, "{z}: {u:?} {v:?}");
        }
        // nine across a bearing, held by none: two blades back to back, as wide in the middle, narrowing to both tips
        let across = |j: i32| blade(b, |d| if d.x == 0 && d.z == 0 && (-4..=4).contains(&(j + d.y)) { b } else { crate::blocks::AIR }).unwrap();
        for j in 1..=4 {
            let (r, l) = (across(j), across(-j));
            assert!(r.1 == IVec3::Y && l.1 == -IVec3::Y && r.0 == l.0 && r.2 == l.2, "{j}: {r:?} {l:?}");
            assert!((r.2 - TAPER.powi(j)).abs() < 1e-9, "{j}: {r:?}");
        }
        assert!(across(4).0 == Piece::Tip && across(0).2 == 1.0);
        // between two hubs it narrows from each to the middle
        let held = |z: i32| blade(b, |d| match z + d.z { _ if d.x != 0 || d.y != 0 => crate::blocks::AIR, 0 | 7 => hub, 1..=6 => b, _ => crate::blocks::AIR }).unwrap();
        assert_eq!([1, 2, 3, 4, 5, 6].map(|z| (held(z).1.z, held(z).2)), [(1, 1.0), (1, 1.0), (1, TAPER), (-1, TAPER), (-1, 1.0), (-1, 1.0)]);
        assert_eq!(blade(b, |_| crate::blocks::AIR), None, "alone");
        // across: a turn-0 blade joins along j, not along i (its thin way)
        let along = |d0: IVec3, m: u16| blade(b, |d| if d == d0 { m } else { crate::blocks::AIR });
        assert_eq!(of(along(IVec3::Y, b)), Some((Piece::Tip, -IVec3::Y)));
        assert_eq!(along(IVec3::X, b), None, "a blade beside it along its thin way");
        assert_eq!(along(IVec3::Y, id("windmill blade 1")), None, "a blade turned the other way");
        assert_eq!(of(along(-IVec3::Z, id("steel"))), Some((Piece::Root, IVec3::Z)), "hung from steel");
        assert_eq!(along(-IVec3::Z, id("granite")), None, "granite is no frame");
        let b1 = id("windmill blade 1");
        assert_eq!(of(blade(b1, |d| if d == IVec3::X { hub } else { crate::blocks::AIR })), Some((Piece::Root, -IVec3::X)), "a turn-1 blade joins along i");
    }
}
