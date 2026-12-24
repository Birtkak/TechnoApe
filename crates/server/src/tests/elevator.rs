//! [draft] The space elevator (`server::elevator`): its stages, its pods, its cabin.
use super::*;
use engine::pods::{Away, What};
use engine::tether::{self, Tether, RULES};

/// The air over body 0's equator (`north` of it by so many degrees), and the cells from there.
pub(super) fn high(s: &Server, north: f64) -> Block {
    let b = &s.world.bodies[0];
    let (z, x) = north.to_radians().sin_cos();
    let under = s.world.block_at(b.centre + DVec3::new(x * 0.99, x * 0.14, z).normalize() * (b.radius + 1.0));
    let top = b.height(b.dir(under.face as usize, under.pos.x as f64 + 0.5, under.pos.y as f64 + 0.5)).max(b.radius);
    let at = s.world.block_at(b.centre + (s.world.block_centre(under) - b.centre).normalize() * (top + 20.0));
    at
}

fn lay_down(s: &mut Server, edits: &[(Block, u16)]) {
    for &(b, m) in edits {
        s.world.set_block(b, m);
    }
    s.note_power(edits);
    s.note_elevators(edits);
}

/// An anchor formed with its heart at `at`: its desk and its cabin door.
pub(super) fn anchor(s: &mut Server, at: Block) -> (Block, Block) {
    let p = engine::multiblocks::MULTIBLOCKS.named("space elevator").unwrap();
    let cell = |d: glam::IVec3| Block { pos: at.pos + d, ..at };
    let (desk, cabin) = (cell(glam::IVec3::new(0, 1, 0)), cell(glam::IVec3::new(0, -1, 0)));
    let edits: Vec<(Block, u16)> = p.cells(0).map(|(d, _)| cell(d)).map(|b| (b, BLOCKS.id(if b == at { "space elevator" } else if b == desk { "elevator control desk" } else if b == cabin { "elevator cabin door" } else { "anchor wall" }))).collect();
    lay_down(s, &edits);
    (desk, cabin)
}

pub(super) fn stack(n: &str, k: u16) -> Stack {
    Stack::new(ITEMS.named(n).unwrap(), k)
}

fn count(s: &Server, b: Block, n: &str) -> u32 {
    s.chests.get(&key(b)).map_or(0, |c| c.iter().flatten().filter(|t| t.item == ITEMS.named(n).unwrap()).map(|t| t.n as u32).sum())
}

/// Puts `n` of an item into the hold through a wall, as a belt does; how many were left over.
fn feed(s: &mut Server, wall: Block, item: u16, mut n: u32) {
    let to = s.down_chutes(wall);
    for _ in 0..2000 {
        if n == 0 {
            return;
        }
        let k = n.min(ITEMS.stack(item) as u32) as u16;
        n -= (k - s.fill(to, Stack::new(item, k))) as u32;
        wait(s, 1.0);
    }
    panic!("{n} {} never went in", ITEMS.name(item));
}

fn full(s: &mut Server, at: Block) {
    s.lifters.list.get_mut(&key(at)).unwrap().charge = 1.0e12;
}

/// Its rows agree: the last stage draws what data/power.toml says, no more.
#[test]
fn the_last_stage_draws_the_rows_watts() {
    let row = engine::power::MACHINES.of(BLOCKS.id("space elevator")).unwrap();
    assert_eq!(row.kind, engine::power::Kind::Use { watts: RULES.stages.last().unwrap().watts, lit: &[] });
}

/// Fed its first bill through a wall, a belt's way, the anchor hangs its tether; the desk counts down what is left; a second bill goes on from there;
/// all of it is kept by a save.
#[test]
fn an_anchor_fed_its_bills_goes_up_stage_by_stage_and_is_saved() {
    let (mut s, _l) = server_with(1);
    let at = high(&s, 0.0);
    let (desk, _) = anchor(&mut s, at);
    let wall = Block { pos: at.pos + glam::IVec3::new(6, 0, 1), ..at };
    let t = s.stands(at).unwrap();
    let bill = RULES.bill(&t, 0);
    let line = s.elevator_panel(desk).unwrap();
    assert!(line.starts_with("No tether yet. The seed ribbon still takes ") && line.contains(&format!("{} tether spool", bill[0].1)) && line.len() <= 200, "{line}");
    feed(&mut s, wall, bill[0].0, bill[0].1);
    wait(&mut s, 2.0);
    let line = s.elevator_panel(desk).unwrap();
    assert!(!line.contains("tether spool") && line.contains("1 climber car"), "{line}");
    for &(item, n) in &bill[1..] {
        feed(&mut s, wall, item, n);
    }
    wait(&mut s, 2.0);
    assert_eq!(s.lifters.list[&key(at)].stage, 1);
    assert_eq!(s.chests.get(&key(at)).map_or(0, |c| c.iter().flatten().count()), 0, "all built in");
    // the second stage half brought, and a pod under way, over a save
    let next = RULES.bill(&t, 1);
    feed(&mut s, wall, next[1].0, 1);
    wait(&mut s, 2.0);
    full(&mut s, at);
    s.lifters.pods.push((at, 90.0, vec![stack("iron ingot", 7)]));
    let save = s.snapshot();
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!((&back.lifters.list, &back.lifters.pods), (&s.lifters.list, &s.lifters.pods));
    println!("{}", back.elevator_panel(desk).unwrap());
    // the anchor taken apart: its tether waits for it
    s.world.set_block(at, BLOCKS.id("space elevator interface"));
    s.note_elevators(&[(at, BLOCKS.id("space elevator interface"))]);
    wait(&mut s, 2.0);
    lay_down(&mut s, &[(at, BLOCKS.id("space elevator"))]);
    assert_eq!(s.lifters.list[&key(at)].stage, 1);
}

/// Away from the equator no tether hangs: the desk says how far and which way to go.
#[test]
fn an_anchor_far_from_the_equator_says_which_way_it_is() {
    let (mut s, _l) = server_with(1);
    let at = high(&s, 30.0);
    let (desk, _) = anchor(&mut s, at);
    let line = s.elevator_panel(desk).unwrap();
    assert!(line.contains("equator") && line.contains("further south"), "{line}");
    let m: f64 = line.split("at least ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let want = 20f64.to_radians() * s.world.bodies[0].radius;
    assert!((m - want).abs() < 0.05 * want, "{m} of {want}");
}

/// A pad asks for more of what lies in it: the hold's go to it in pods, a pod item each, a minute on the way, until it has its fill; nothing is lost or
/// made; what leaves the pad by belt leaves one behind, and the hold gives nothing back.
#[test]
fn pods_bring_a_pad_what_it_asks_for() {
    let (mut s, l) = server_with(1);
    s.clients[0].falls_told = true;
    let at = high(&s, 0.0);
    anchor(&mut s, at);
    let pad = Block { pos: at.pos + glam::IVec3::new(-20, 0, 0), ..at };
    lay_down(&mut s, &[(pad, BLOCKS.id("pod pad"))]);
    s.fill(pad, stack("iron ingot", 1));
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    s.fill(at, stack("iron ingot", 64));
    s.fill(at, stack("iron ingot", 64));
    s.fill(at, stack("iron ingot", 64));
    s.fill(at, stack("copper ingot", 64));
    s.fill(at, stack("cargo pod", 2));
    wait(&mut s, 3.0);
    assert_eq!(s.lifters.pods.len(), 0, "no power, no pod");
    full(&mut s, at);
    wait(&mut s, 2.0);
    let of = |s: &Server| count(s, at, "iron ingot") + count(s, pad, "iron ingot") + s.lifters.pods.iter().flat_map(|p| &p.2).map(|t| t.n as u32).sum::<u32>();
    assert_eq!((s.lifters.pods.len(), count(&s, at, "iron ingot"), count(&s, at, "cargo pod"), of(&s)), (1, 64, 1, 193), "two stacks up");
    let left = s.lifters.pods[0].1;
    assert!(left > 20.0, "{left} s to go");
    // everyone is told once that it set out, and who joins later how far it is
    let away = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Aways(v) = m { Some(v) } else { None }).flatten().collect::<Vec<_>>();
    assert_eq!(away(&l[0]), [Away { what: What::Pod, from: Some(at), pad, secs: 60.0, left: 60.0 }]);
    wait(&mut s, 1.0);
    // (once its world stands: at its first word, not while it loads)
    s.clients[0].falls_told = false;
    s.tick();
    assert_eq!(away(&l[0]), []);
    let here = s.clients[0].phys.pos.to_array();
    for _ in 0..2 {
        l[0].send(ToServer::Move { pos: here, fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
    }
    let late = away(&l[0]);
    assert!(late.len() == 1 && (56.0..60.0).contains(&late[0].left), "{late:?}");
    let left = s.lifters.pods[0].1;
    // and a world loaded again still knows of it
    let saved = s.elevators_file();
    s.aways.list.clear();
    s.restore_elevators(&[], &saved);
    s.tell_sky(0);
    let again = away(&l[0]);
    assert!(again.len() == 1 && again[0].pad == pad && (again[0].left - left).abs() < 0.1, "{again:?}");
    wait(&mut s, left as f32 - 2.0);
    assert_eq!(count(&s, pad, "iron ingot"), 1, "on its way");
    wait(&mut s, 4.0);
    assert_eq!(count(&s, pad, "iron ingot"), 129);
    wait(&mut s, 130.0);
    assert_eq!((count(&s, pad, "iron ingot"), count(&s, at, "iron ingot"), count(&s, at, "copper ingot"), count(&s, at, "cargo pod")), (193, 0, 64, 0));
    // the pad's last one stays
    let mut out = 0;
    while let Some(t) = s.draw(pad, 1, None) {
        out += t.n;
    }
    assert_eq!((out, count(&s, pad, "iron ingot")), (192, 1));
    assert!(s.draw(at, 1, None).is_none(), "the hold's go up only");
}

/// A pad on another body gets nothing from a ribbon to the balance height, and its pod from one past escape.
#[test]
fn a_ribbon_past_escape_slings_pods_to_other_worlds() {
    let (mut s, l) = server_with(1);
    l[0].send(ToServer::Chat("/goto luna".into()));
    wait(&mut s, 3.0);
    let under = s.world.block_at(s.clients[0].phys.pos);
    let pad = Block { pos: under.pos + glam::IVec3::new(4, 0, 3), ..under };
    assert_ne!(pad.body, 0);
    let at = high(&s, 0.0);
    anchor(&mut s, at);
    lay_down(&mut s, &[(pad, BLOCKS.id("pod pad"))]);
    s.fill(pad, stack("steel ingot", 1));
    s.fill(at, stack("steel ingot", 64));
    s.fill(at, stack("cargo pod", 4));
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    full(&mut s, at);
    wait(&mut s, 5.0);
    assert!(s.lifters.pods.is_empty(), "too short");
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 2;
    wait(&mut s, 2.0);
    assert_eq!(s.lifters.pods.len(), 1);
    assert!((400.0..500.0).contains(&s.lifters.pods[0].1), "eight minutes to a moon: {}", s.lifters.pods[0].1);
    s.lifters.pods[0].1 = 2.0;
    wait(&mut s, 4.0);
    assert_eq!(count(&s, pad, "steel ingot"), 65);
}

/// It charges by wire at any wall, a stage's share of its row at the most.
#[test]
fn it_charges_by_wire_through_its_walls() {
    let (mut s, _l) = server_with(1);
    let at = high(&s, 0.0);
    anchor(&mut s, at);
    let wheels: Vec<(Block, u16)> = (0..5).map(|y| (Block { pos: at.pos + glam::IVec3::new(7, y - 2, 1), ..at }, BLOCKS.id("electric flywheel"))).collect();
    lay_down(&mut s, &wheels);
    s.restore_charges(&wheels.iter().map(|w| (w.0, 9.0e6)).collect::<Vec<_>>());
    wait(&mut s, 3.0);
    assert_eq!(s.lifters.list[&key(at)].charge, 0.0, "nothing to lift with no tether");
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    wait(&mut s, 20.0);
    let got = s.lifters.list[&key(at)].charge;
    // (five flywheels give 10 kW each at the most, or what fills it)
    let full = 2.0 * RULES.lift_j(&s.stands(at).unwrap(), RULES.stages[0].load);
    println!("charged {got:.0} J of {full:.0}");
    assert!(got > 0.6e6 && got < 1.05e6 || got >= full && got < full * 1.5, "{got} J");
}

/// The cabin takes its rider up to the balance height, unharmed with no suit, holds there, and brings it back to where it got in; a leaving rider is
/// saved on the ground.
#[test]
fn the_cabin_rides_to_the_balance_height_and_back() {
    let (mut s, l) = server_with(1);
    let at = high(&s, 0.0);
    let (_, door) = anchor(&mut s, at);
    let up = (s.world.block_centre(at) - s.world.bodies[0].centre).normalize();
    // (a floor to stand on before the door)
    let floor: Vec<(Block, u16)> = (1..4).flat_map(|x| (-3..3).map(move |y| (x, y))).map(|(x, y)| (Block { pos: at.pos + glam::IVec3::new(-x, y, -1), ..at }, BLOCKS.id("stone"))).collect();
    lay_down(&mut s, &floor);
    let foot = s.world.block_centre(Block { pos: at.pos + glam::IVec3::new(-2, -1, 0), ..at }) - up * 0.49;
    s.clients[0].phys.pos = foot;
    s.clients[0].player.pos = foot.to_array();
    s.clients[0].creative = false;
    wait(&mut s, 0.5);
    let foot = s.clients[0].phys.pos;
    s.use_block(0, door, &mut Vec::new());
    assert!(s.lifters.rides.is_empty(), "no tether yet");
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    full(&mut s, at);
    s.use_block(0, door, &mut Vec::new());
    assert_eq!(s.lifters.rides.len(), 1);
    let t: Tether = s.stands(at).unwrap();
    let high = t.balance - t.radius;
    let health = s.clients[0].vitals.shown();
    let mut secs = 0;
    while s.lifters.rides[0].up < high {
        wait(&mut s, 1.0);
        secs += 1;
        assert!(secs < 600 && s.lifters.rides.len() == 1, "after {secs} s");
    }
    println!("{high:.0} m in {secs} s");
    let told = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Tethers(v) = m { Some(v) } else { None }).collect::<Vec<_>>();
    let me = s.clients[0].player.id;
    assert!(told.len() > 20 && told.iter().all(|v| v.len() == 1 && v[0].fits()), "told each second");
    assert!(told.iter().any(|v| v[0].cabin.is_some_and(|c| c.rider == me && (100.0..=tether::CLIMBS).contains(&c.speed))), "and fast on the way");
    assert!(((s.clients[0].phys.pos - s.world.bodies[0].centre).length() - (foot - s.world.bodies[0].centre).length() - high).abs() < 1.0);
    assert_eq!(s.clients[0].vitals.shown().0, health.0, "unharmed");
    assert_eq!(DVec3::from_array(crate::saved(&s.clients[0]).pos), foot, "saved on the ground");
    wait(&mut s, 125.0);
    while !s.lifters.rides.is_empty() && secs < 1200 {
        wait(&mut s, 1.0);
        secs += 1;
    }
    let c = &s.clients[0];
    assert!(c.seat.is_none() && c.aboard.is_none() && c.phys.pos.distance(foot) < 1.5 && c.vitals.dead.is_none(), "{:?} from {foot:?}", c.phys.pos);
    assert!(tether::is_elevator(s.world.block(at)));
}
