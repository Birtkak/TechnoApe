//! The menus and the window: pages, rows, settings applied, display modes, resizing (ADR 0025 L: moved out of main.rs).
use super::*;

/// What a start without arguments runs: the title menu over a throwaway world, seen from orbit.
/// (the title stands on the 500 m planet: its first bake takes seconds, the 8 km one minutes; 2026-11-28)
pub(crate) const TITLE_ARGS: [&str; 6] = ["run=play", "onscreen=1", "title=1", "save=0", "record=0", "planet=768"];
/// shortcut: the title lists the newest six saves; a scrolling list when there are more.
pub(crate) const WORLDS_SHOWN: usize = 20;
/// The home server (ADR 0130) the title's Multiplayer joins; its page hands out the friends' build (`update`, ADR 0297).
pub(crate) const TOWER: &str = "100.124.84.125:7777";
/// The Tower's web page (deploy/web.py): its first `/log` line is the server's stats, `/version.txt` the deployed build.
pub(crate) const TOWER_WEB: u16 = 7780;

/// What the title last heard from the Tower.
pub(crate) struct Tower {
    pub online: bool,
    pub players: Option<u32>,
    /// The deployed commit, the first word of `/version.txt` (deploy.sh: the client and server built from it).
    pub version: Option<String>,
}

/// The title's look at the Tower: again every 10 s on its own thread, never on the frame thread (principle 8).
#[derive(Default)]
pub(crate) struct TowerProbe {
    asked: std::cell::Cell<Option<Instant>>,
    got: Arc<std::sync::Mutex<Option<Tower>>>,
}

impl TowerProbe {
    /// The row's text and its tone for `hud::menu` (`tower_row`).
    pub(crate) fn row(&self) -> (String, u8) {
        if self.asked.get().is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            self.asked.set(Some(Instant::now()));
            let got = self.got.clone();
            std::thread::spawn(move || *got.lock().unwrap() = Some(look_at_tower()));
        }
        tower_row(self.got.lock().unwrap().as_ref(), gpu::BUILD)
    }
}

fn look_at_tower() -> Tower {
    use std::io::BufRead;
    let wait = Duration::from_secs(3);
    let game: std::net::SocketAddr = TOWER.parse().expect("TOWER is an ip:port");
    // the first line of a page's body
    let get = |path: &str| update::get(path, wait).and_then(|(_, r)| r.lines().next()?.ok());
    Tower {
        online: std::net::TcpStream::connect_timeout(&game, wait).is_ok(),
        players: get("/log").and_then(|l| players_of(&l)),
        version: get("/version.txt").and_then(|v| v.split_whitespace().next().map(str::to_string)),
    }
}

/// The player count in the server's stats line (`{"tick":..,"players":2,..}`).
pub(crate) fn players_of(line: &str) -> Option<u32> {
    line.split("\"players\":").nth(1)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// The Multiplayer row: the Tower's state, its players, and whether its build is this one (`build`: gpu::BUILD),
/// with its tone (`hud::TINTS`): grey while it is asked, green up on this version, orange on another, red down.
pub(crate) fn tower_row(t: Option<&Tower>, build: &str) -> (String, u8) {
    const GREY: u8 = 3 + 1;
    const GREEN: u8 = 3 + 4;
    const ORANGE: u8 = 3 + 6;
    const RED: u8 = 3 + 7;
    let (state, tone) = match t {
        None => ("looking...".to_string(), GREY),
        Some(t) if !t.online => ("offline".into(), RED),
        Some(t) => {
            let n = t.players.map_or("? players".into(), |n| format!("{n} player{}", if n == 1 { "" } else { "s" }));
            // two short hashes may differ in length; a build with changes is never the server's
            let same = |v: &str| !build.contains('+') && v.len() >= 7 && build.len() >= 7 && (build.starts_with(v) || v.starts_with(build));
            let (v, tone) = match &t.version {
                Some(v) if same(v) => ("same version", GREEN),
                Some(_) if build != "unknown" => ("other version", ORANGE),
                _ => ("version unknown", ORANGE),
            };
            (format!("online, {n}, {v}"), tone)
        }
    };
    (format!("Multiplayer:   {state}"), tone)
}

#[test]
fn quit_game_shows_without_scrolling_at_1280_by_720() {
    assert_eq!(pause_fit(720.0, PAUSE.len()), PAUSE.len());
    assert_eq!(pause_fit(1080.0, PAUSE.len()), PAUSE.len());
    for h in (480..1200).step_by(20).map(|h| h as f32) {
        let n = pause_fit(h, PAUSE.len());
        let boxes = hud::menu_boxes(1280.0, h, &vec![String::new(); n], &[]);
        assert!(boxes[n - 1][1] + boxes[n - 1][3] <= h, "{h}: {n} rows");
    }
}

#[test]
fn the_multiplayer_row_says_what_the_tower_is() {
    assert_eq!(players_of(r#"{"tick":200482,"players":3,"edits":0,"water":{"stored":0}}"#), Some(3));
    assert_eq!(players_of("Traceback (most recent call last):"), None);
    let t = |online, players, v: &str| Tower { online, players, version: Some(v.into()).filter(|v: &String| !v.is_empty()) };
    assert_eq!(tower_row(None, "5e3c4214"), ("Multiplayer:   looking...".into(), 4));
    assert_eq!(tower_row(Some(&t(false, Some(2), "5e3c4214")), "5e3c4214"), ("Multiplayer:   offline".into(), 10));
    assert_eq!(tower_row(Some(&t(true, Some(1), "5e3c4214")), "5e3c4214"), ("Multiplayer:   online, 1 player, same version".into(), 7));
    assert_eq!(tower_row(Some(&t(true, Some(0), "5e3c421")), "5e3c4214"), ("Multiplayer:   online, 0 players, same version".into(), 7), "short hashes of two lengths");
    assert_eq!(tower_row(Some(&t(true, None, "5e3c4214")), "5e3c4214+changes"), ("Multiplayer:   online, ? players, other version".into(), 9));
    assert_eq!(tower_row(Some(&t(true, Some(4), "aaaa1111")), "5e3c4214"), ("Multiplayer:   online, 4 players, other version".into(), 9));
    assert_eq!(tower_row(Some(&t(true, Some(4), "")), "unknown"), ("Multiplayer:   online, 4 players, version unknown".into(), 9));
}

/// The planets a new world offers: columns per face edge (3 * 2^k, so every level of detail halves evenly)
/// and the radius that gives. Luna is 3.7 times smaller (`engine::bodies::columns`: 3328 under the 8 km Terra, ADR 0041).
/// Two (ADR 0265, 0267): the 8 km Terra and the 16 km giant; the smaller ones' north pole ran warm and lost its ice under
/// the wind by its forces (ADR 0264). A world of another size still loads, and `planet=` still makes one.
pub(crate) const SIZES: [(i32, &str); 2] = [(engine::bodies::NEW_TERRA, "8 km"), (24576, "16 km")];

/// The new world page's rows: headings between them (`NW_HEADS`), so the choices stand in groups.
pub(crate) const NW_NAME: usize = 1;
pub(crate) const NW_SEED: usize = 2;
pub(crate) const NW_SIZE: usize = 4;
pub(crate) const NW_MODE: usize = 6;
/// Land: as baked, the flat world (`world::FLAT`) for tests and views, or the Indigenti's city (`world::CITY`).
pub(crate) const NW_LAND: usize = 7;
pub(crate) const NW_CREATE: usize = 8;
const NW_HEADS: [usize; 3] = [0, 3, 5];
/// What a size is called, and its colour (`hud::TINTS`): the larger, the warmer.
const SIZE_WORDS: [(&str, u8); 2] = [("Terra", 6), ("giant Terra", 7)];

/// The new world page's choices.
#[derive(Default)]
pub(crate) struct NewWorld {
    pub name: String,
    /// As typed: a number is the seed itself, words are hashed to one, nothing takes one from the clock.
    pub seed: String,
    pub size: usize,
    pub creative: bool,
    pub land: Land,
}

/// The new world page's lands, as a click goes through them.
#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) enum Land {
    #[default]
    Natural,
    /// `flat=1`: one height in layers, nothing in the way.
    Flat,
    /// `city=1`: the Indigenti's city and its lit street.
    City,
}

/// The seed a typed text means, None for none typed. (Luna's is the seed + 1, so the ends of i32 are hashed too.)
pub(crate) fn seed_of(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    Some(t.parse::<i32>().ok().filter(|n| n.unsigned_abs() < 2_000_000_000).unwrap_or_else(|| {
        // FNV-1a: the same words give the same world on every machine
        (t.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) & 0x3fff_ffff) as i32
    }))
}

/// A world's name as a file's: letters, digits, spaces, - and _ only.
pub(crate) fn safe_name(text: &str) -> String {
    text.trim().chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(32).collect::<String>().trim().to_string()
}

/// Args starting new world `w`: save under the first free name (`taken`), its seed (`clock` if untyped), sizes.
pub(crate) fn new_world_args(w: &NewWorld, clock: i32, taken: impl Fn(&str) -> bool) -> Vec<String> {
    let name = Some(safe_name(&w.name)).filter(|n| !n.is_empty()).unwrap_or("world".into());
    let save = (1..).map(|n| if n == 1 { format!("saves/{name}.sav") } else { format!("saves/{name}-{n}.sav") }).find(|p| !taken(p)).unwrap();
    let n = SIZES[w.size.min(SIZES.len() - 1)].0;
    let mut a = vec![format!("save={save}"), format!("seed={}", seed_of(&w.seed).unwrap_or(clock)), format!("planet={n}"), format!("moon={}", engine::bodies::moon_columns(n))];
    if w.creative {
        a.push("mode=creative".into());
    }
    match w.land {
        Land::Natural => {}
        Land::Flat => a.push("flat=1".into()),
        Land::City => a.push("city=1".into()),
    }
    a
}

/// What a new world of the arguments `then` bakes: each baked body of its generation (`gen=`; the
/// newest by default) at its columns (planet= and moon=, `bodies::sizes`), with the seed; None without seed= and planet=.
pub(crate) fn world_bakes(then: &[String]) -> Option<(u8, Vec<(engine::bodies::Bake, i32, i32)>)> {
    let num = |k: &str| then.iter().find_map(|a| a.strip_prefix(k)?.strip_prefix('=')?.parse::<i32>().ok());
    let (seed, n) = (num("seed")?, num("planet")?);
    let gen = server::gen_arg(num("gen").unwrap_or(-1), num("flat").unwrap_or(0), num("city").unwrap_or(0));
    let rows = engine::bodies::of(gen);
    let sizes = engine::bodies::sizes(rows, n, num("moon").unwrap_or(engine::bodies::moon_columns(n)));
    // (a far world is made when something first wants it)
    // (the flat world's Terra is made on the spot, `bake::flat`, and so is the city's ground: nothing to bake or wait for)
    let flat = matches!(gen, engine::world::FLAT | engine::world::CITY);
    Some((gen, sizes.into_iter().zip(rows).enumerate().filter(|(i, _)| !(flat && *i == 0 || engine::world::unmade_row(rows, *i))).filter_map(|(_, (k, r))| r.bake.clone().map(|b| (b, seed, k))).collect()))
}

/// Only the bodies of the world's generation are baked: a generation 4 world bakes no Mars; and of the newest those that do not wait
/// (`engine::world::unmade_row`).
#[test]
fn a_new_world_bakes_the_bodies_of_its_generation() {
    let args = |more: &[&str]| ["seed=3", "planet=6144"].iter().chain(more).map(|s| s.to_string()).collect::<Vec<_>>();
    let ks = |a: &[&str]| world_bakes(&args(a)).unwrap().1.iter().map(|b| b.2).collect::<Vec<_>>();
    assert_eq!(ks(&[]), [6144, 1664, 3328, 1536, 5888, 2368], "Terra, Luna, Mars, the giant's icy moon, Venus and Mercury");
    assert_eq!(ks(&[&format!("gen={}", engine::world::OLDEST)]), [6144, 1664, 3328, 1536], "the oldest generation played has them all");
    assert!(world_bakes(&["seed=3".to_string()]).is_none());
}

#[test]
fn a_new_world_starts_as_its_page_says() {
    assert_eq!(seed_of("  "), None);
    assert_eq!((seed_of("5"), seed_of(" -12 ")), (Some(5), Some(-12)));
    let (a, b) = (seed_of("ape planet").unwrap(), seed_of("2147483647").unwrap());
    assert!(a > 0 && b > 0 && b < 0x4000_0000 && seed_of("ape planet") == Some(a) && seed_of("ape planer") != Some(a), "words and the ends of i32 are hashed: {a} {b}");
    let w = NewWorld { name: " my/world: 1 ".into(), seed: "5".into(), size: 1, creative: true, land: Land::Natural };
    assert_eq!(new_world_args(&w, 99, |p| p == "saves/myworld 1.sav"), ["save=saves/myworld 1-2.sav", "seed=5", "planet=24576", "moon=6656", "mode=creative"]);
    assert_eq!(new_world_args(&NewWorld::default(), 99, |_| false), ["save=saves/world.sav", "seed=99", "planet=12288", "moon=3328"]);
    // the flat world: its generation, and Terra's map made on the spot (`bake::flat`)
    let flat = new_world_args(&NewWorld { land: Land::Flat, ..NewWorld::default() }, 99, |_| false);
    assert_eq!(flat.last().map(String::as_str), Some("flat=1"));
    let (gen, bakes) = world_bakes(&flat).unwrap();
    assert_eq!(gen, engine::world::FLAT);
    assert!(bakes.iter().all(|b| b.2 != 12288), "no Terra to bake: {:?}", bakes.iter().map(|b| b.2).collect::<Vec<_>>());
    // and the Indigenti's city as the flat one
    let city = new_world_args(&NewWorld { land: Land::City, ..NewWorld::default() }, 99, |_| false);
    assert_eq!(city.last().map(String::as_str), Some("city=1"));
    let (gen, bakes) = world_bakes(&city).unwrap();
    assert_eq!(gen, engine::world::CITY);
    assert!(bakes.iter().all(|b| b.2 != 12288));
    assert!(SIZES.iter().all(|(n, _)| n % 768 == 0 && (n / 768).count_ones() == 1), "3 * 2^k columns");
}

/// `connect=` as given: host, or host:port (the default port when none).
pub(crate) fn server_addr(a: &str) -> String {
    if a.contains(':') { a.to_string() } else { format!("{a}:{}", net::DEFAULT_PORT) }
}

/// Where the waypoints of a server's world are kept on this computer: by its address, by the player's name (home is
/// theirs alone) and by its seed, size and generation, so another world there begins with none and the old one's stay. shortcut: a world made again of
/// the same three is taken for the old one.
pub(crate) fn server_marks(addr: &str, name: &str, (seed, n, gen): (i32, i32, u8)) -> String {
    let safe = |s: &str| s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect::<String>();
    format!("saves/servers/{}-{}-{seed}-{n}-{gen}.waypoints", safe(&server_addr(addr)), safe(name))
}

#[test]
fn a_servers_waypoints_have_a_file_a_world() {
    let w = (10, 12288, 47);
    assert_eq!(server_marks("Box", "Ape", w), format!("saves/servers/box_{}-ape-10-12288-47.waypoints", net::DEFAULT_PORT));
    assert_eq!(server_marks("[fd7a::1]:7/..\\x", "a/b", (-1, 768, 0)), "saves/servers/_fd7a__1__7_.._x-a_b--1-768-0.waypoints");
    for other in [server_marks("box", "ape", (10, 12288, 48)), server_marks("box", "ape", (10, 6144, 47)), server_marks("box", "eva", w), server_marks("tower", "ape", w)] {
        assert_ne!(server_marks("box", "ape", w), other);
    }
}

/// Every argument but `from`, which comes back as `to` (its address with the port), sorted.
fn swap_arg(args: &HashMap<String, String>, from: &str, to: &str) -> Vec<String> {
    let mut v: Vec<String> = args.iter().filter(|(k, _)| *k != from).map(|(k, v)| format!("{k}={v}")).collect();
    v.extend(args.get(from).map(|a| format!("{to}={}", server_addr(a))));
    v.sort();
    v
}

/// A `connect=` run's arguments for the title screen that downloads the map: all of them, `connect` as `join`.
pub(crate) fn join_args(args: &HashMap<String, String>) -> Vec<String> {
    swap_arg(args, "connect", "join")
}

/// A `join=` title's own arguments back for the run that joins once the map is kept: `join` as `connect`, and
/// `joined=1` so that run never starts a title again.
pub(crate) fn joined_args(args: &HashMap<String, String>) -> Vec<String> {
    let mut v = swap_arg(args, "join", "connect");
    v.push("joined=1".into());
    v.sort();
    v
}

#[test]
fn a_join_keeps_every_argument_and_the_port() {
    assert_eq!((server_addr("box"), server_addr("box:9000"), server_addr("[::1]:7777")), ("box:7777".into(), "box:9000".into(), "[::1]:7777".into()));
    let kv = |v: &[&str]| -> HashMap<String, String> { v.iter().map(|a| a.split_once('=').unwrap()).map(|(k, v)| (k.into(), v.into())).collect() };
    let orig = ["connect=box", "run=play", "onscreen=0", "mode=creative", "seconds=9", "settings=out/x.txt", "name=bob"];
    let title = join_args(&kv(&orig));
    assert_eq!(title, ["join=box:7777", "mode=creative", "name=bob", "onscreen=0", "run=play", "seconds=9", "settings=out/x.txt"]);
    let refs: Vec<&str> = title.iter().map(|s| s.as_str()).collect();
    assert_eq!(joined_args(&kv(&refs)), ["connect=box:7777", "joined=1", "mode=creative", "name=bob", "onscreen=0", "run=play", "seconds=9", "settings=out/x.txt"]);
}

/// The saves under saves/, newest first.
pub(crate) fn list_worlds() -> Vec<String> {
    let mut v: Vec<(std::time::SystemTime, String)> = std::fs::read_dir("saves")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "sav"))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path().display().to_string().replace('\\', "/")))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(WORLDS_SHOWN).map(|(_, p)| p).collect()
}

/// Takes a world out of the list: its save moves to removed/ beside it, under its own name or the first free
/// one after it, so nothing is ever deleted or written over. Says where it went.
pub(crate) fn remove_world(save: &str) -> std::io::Result<std::path::PathBuf> {
    let from = std::path::Path::new(save);
    let dir = from.parent().unwrap_or(std::path::Path::new(".")).join("removed");
    std::fs::create_dir_all(&dir)?;
    let stem = from.file_stem().and_then(|s| s.to_str()).unwrap_or("world");
    let to = (1..).map(|n| dir.join(if n == 1 { format!("{stem}.sav") } else { format!("{stem}-{n}.sav") })).find(|p| !p.exists()).unwrap();
    // everything kept beside it goes with it (its animals, regions, charts, waypoints ...), so the next world of that name
    // starts with none and this one keeps its own
    crate::worlds::move_world(from.parent().unwrap_or(std::path::Path::new(".")), from, &to)?;
    Ok(to)
}

/// `text` over `file`, written beside it first: a crash part-way leaves the old file whole.
pub(crate) fn write_over(file: &str, text: &str) -> std::io::Result<()> {
    let tmp = format!("{file}.tmp");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, file))
}

#[test]
fn a_removed_world_moves_aside_and_never_over_another() {
    let dir = std::env::temp_dir().join(format!("technoape-remove-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let save = dir.join("world-1.sav");
    let marks = dir.join("world-1.sav.waypoints");
    let beside = ["charts", "cuts", "atmos", "ops", "sav.seen"].map(|x| dir.join("world-1").with_extension(x));
    for text in ["first", "second"] {
        for f in [&save, &marks].into_iter().chain(&beside) {
            std::fs::write(f, text).unwrap();
        }
        remove_world(save.to_str().unwrap()).unwrap();
        assert!(!save.exists() && !marks.exists(), "the save and its waypoints both go");
        assert!(beside.iter().all(|f| !f.exists()), "its pieces, charts, air, operators and map go with it");
    }
    assert_eq!(std::fs::read_to_string(dir.join("removed/world-1-2.sav.waypoints")).unwrap(), "second");
    assert_eq!(std::fs::read_to_string(dir.join("removed/world-1.sav")).unwrap(), "first");
    assert_eq!(std::fs::read_to_string(dir.join("removed/world-1-2.sav")).unwrap(), "second");
    assert!(remove_world(save.to_str().unwrap()).is_err(), "a save that is not there");
    // A part that cannot move leaves the world whole: first the save, then its waypoints (a folder in the way).
    let herds = dir.join("world-1.herds");
    for f in [&marks, &herds] {
        std::fs::write(f, "third").unwrap();
    }
    assert!(remove_world(save.to_str().unwrap()).is_err(), "no save to move");
    assert!(marks.exists() && herds.exists(), "its waypoints and animals put back");
    std::fs::write(&save, "third").unwrap();
    std::fs::create_dir_all(dir.join("removed/world-1-3.sav.waypoints/in the way")).unwrap();
    assert!(remove_world(save.to_str().unwrap()).is_err(), "its waypoints cannot move");
    assert!(save.exists() && marks.exists() && herds.exists(), "the world is still there, whole");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// How long ago, in the largest unit that fits: "just now", "5 min ago", "3 h ago", "2 days ago".
pub(crate) fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// What a world of the list is: its seed, its planet's size and when it was last played. A save this build
/// cannot read says so, and is still listed.
/// shortcut: reads the whole save for two numbers, on the frame thread, when the page opens; a header of
/// its own in the save format when saves grow past a few megabytes.
/// What the list says of a save this build cannot read (one of 0.5 m blocks, ADR 0033, or of a broken
/// planet); a click on it says why and starts nothing.
pub(crate) const OLD_WORLD: &str = "an older world, cannot be played";

pub(crate) fn world_note(path: &str) -> String {
    let played = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(String::new(), |d| format!(", played {}", ago(d.as_secs())));
    match server::save::Save::read(std::path::Path::new(path)) {
        Ok(s) => {
            let n = s.bodies[0].0;
            // (a world of a size no longer offered by its radius: 1536 columns a km)
            let size = SIZES.iter().find(|z| z.0 == n).map_or(if n % 1536 == 0 { format!("{} km", n / 1536) } else { format!("{n} columns") }, |z| z.1.to_string());
            format!("seed {}, {size}{played}", s.seed)
        }
        Err(_) => format!("{OLD_WORLD}{played}"),
    }
}

#[test]
fn a_world_s_age_is_told_in_the_largest_unit_that_fits() {
    let told: Vec<String> = [0, 59, 60, 3599, 3600, 86_399, 86_400, 172_800, 30 * 86_400].into_iter().map(ago).collect();
    assert_eq!(told, ["just now", "just now", "1 min ago", "59 min ago", "1 h ago", "23 h ago", "yesterday", "2 days ago", "30 days ago"]);
    assert!(world_note("no/such/file.sav").starts_with(OLD_WORLD));
}

/// What the title says of each world on the disk, newest first (`App::worlds`, `App::world_notes`).
pub(crate) fn read_worlds() -> (Vec<String>, Vec<String>) {
    crate::worlds::finish_move(std::path::Path::new("saves"));
    let worlds = list_worlds();
    let notes = worlds.iter().map(|p| world_note(p)).collect();
    (worlds, notes)
}

/// A save's path as its world's name.
pub(crate) fn world_name(save: &str) -> &str {
    save.trim_start_matches("saves/").trim_end_matches(".sav")
}

/// The title's rows, top to bottom.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TitleRow {
    /// The world played last, at once: world k of the list, none while they are still read. Not there before the first world.
    Continue(Option<usize>),
    Worlds,
    Online,
    Settings,
    Credits,
    Quit,
}

/// Those rows for worlds of these `notes`: an older game's world is not one to go on with. While they are read (`reading`) Continue
/// already stands there, so no row moves from under a click when they are.
pub(crate) fn title_rows(notes: &[String], reading: bool) -> Vec<TitleRow> {
    let last = notes.iter().position(|n| !n.starts_with(OLD_WORLD));
    let last = (reading || last.is_some()).then_some(TitleRow::Continue(last));
    last.into_iter().chain([TitleRow::Worlds, TitleRow::Online, TitleRow::Settings, TitleRow::Credits, TitleRow::Quit]).collect()
}

/// The row that goes on with the last world: its name and when it was played, from its note.
fn continue_row(name: &str, note: &str) -> String {
    format!("Continue:   {name}, {}", note.rsplit(", ").next().unwrap_or(note))
}

#[test]
fn the_title_goes_on_with_the_last_world_that_can_be_played() {
    let notes = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(title_rows(&[], false)[0], TitleRow::Worlds, "no world yet");
    assert_eq!(title_rows(&[], true)[0], TitleRow::Continue(None), "not read yet");
    let old = format!("{OLD_WORLD}, played just now");
    assert_eq!(title_rows(&notes(&[&old, "seed 5, 8 km, played 2 h ago"]), false)[0], TitleRow::Continue(Some(1)));
    assert_eq!(title_rows(&notes(&[&old]), false)[0], TitleRow::Worlds, "only one no longer played");
    assert_eq!(continue_row("my world", "seed 5, 8 km, played 2 h ago"), "Continue:   my world, played 2 h ago");
    assert_eq!(world_name("saves/my world.sav"), "my world");
}

/// The row of the "remove a world?" page that removes: never row `v`, where the pointer still is from the click that
/// asked (both pages have their rows at the same places), so a second click by habit keeps the world.
pub(crate) fn remove_row(v: usize) -> usize {
    (v != 1) as usize
}

#[test]
fn the_removing_row_is_not_under_the_click_that_asked() {
    let list: Vec<String> = [NEW_ROW.to_string()].into_iter().chain((0..6).map(|k| format!("world {k}:   seed 1"))).collect();
    let (from, to) = (hud::card_boxes(1920.0, 1080.0, &list), hud::card_boxes(1920.0, 1080.0, &remove_rows("world", 1)));
    for (v, b) in from.iter().enumerate() {
        let r = to[remove_row(v)];
        assert!(b[1] + b[3] <= r[1] || r[1] + r[3] <= b[1], "row {v}");
    }
}

/// The world list's first row.
const NEW_ROW: &str = "New universe:   choose its seed, its size and its rules";

/// The rows of the "remove a world?" page asked for from row `v` of the list.
pub(crate) fn remove_rows(name: &str, v: usize) -> Vec<String> {
    let mut rows = vec!["Keep it:   back to the list".to_string(), format!("Remove {name}:   it moves to saves/removed/")];
    if remove_row(v) == 0 {
        rows.swap(0, 1);
    }
    rows
}

/// Whether a page's rows are cards (`hud::card_boxes`).
pub(crate) fn as_cards(m: Menu) -> bool {
    matches!(m, Menu::Title | Menu::Worlds | Menu::Remove(..))
}

/// A row of the world list, and of the notes: make one, open number `k`, or go back.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum WayRow {
    New,
    One(usize),
    Back,
}

/// Row `k` of a list of `n` things: 0 makes one, 1..=n open one, n+1 goes back; none past it.
pub(crate) fn list_row(k: usize, n: usize) -> Option<WayRow> {
    match k {
        0 => Some(WayRow::New),
        k if k <= n => Some(WayRow::One(k - 1)),
        k if k == n + 1 => Some(WayRow::Back),
        _ => None,
    }
}

#[test]
fn a_lists_rows_map_to_their_things_and_back() {
    assert_eq!((0..5).map(|k| list_row(k, 2)).collect::<Vec<_>>(), [Some(WayRow::New), Some(WayRow::One(0)), Some(WayRow::One(1)), Some(WayRow::Back), None]);
    assert_eq!((0..3).map(|k| list_row(k, 0)).collect::<Vec<_>>(), [Some(WayRow::New), Some(WayRow::Back), None]);
}

/// The rows over the waypoints in their list: a new one, and whether any are shown.
pub(crate) const WAY_TOP: usize = 2;
/// The waypoint list's row that shows or hides them all (`marks_row`).
const MARKS_ROW: usize = 1;

/// The rows of the waypoint list: one to make one here, `on` whether they show in the world, `list` a row a waypoint, and Back.
pub(crate) fn way_rows(on: bool, list: Vec<String>) -> Vec<String> {
    let shown = format!("Waypoints shown: {}", if on { "on" } else { "off" });
    ["New waypoint here".to_string(), shown].into_iter().chain(list).chain(["Back".into()]).collect()
}

/// Which waypoint of `n` row `k` of their list is.
pub(crate) fn way_at(k: usize, n: usize) -> Option<usize> {
    k.checked_sub(WAY_TOP).filter(|j| *j < n)
}

#[test]
fn the_waypoint_lists_rows_are_what_a_click_on_them_does() {
    let rows = way_rows(false, vec!["Home".into(), "Mine".into()]);
    assert_eq!(rows, ["New waypoint here", "Waypoints shown: off", "Home", "Mine", "Back"]);
    assert_eq!(rows[MARKS_ROW], "Waypoints shown: off");
    assert_eq!((0..5).map(|k| way_at(k, 2)).collect::<Vec<_>>(), [None, None, Some(0), Some(1), None]);
}

/// The menu's pages (ADR 0023): the title's, and the pause menu's.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Menu {
    Title,
    Worlds,
    /// A new world's name, seed, planet and mode, before it is made.
    NewWorld,
    /// World `.0` of the list's own page: its name, a copy of it, its removal (`worlds`).
    World(usize),
    /// The question before world `.0` of the list is removed, asked from the list's visible row `.1`.
    Remove(usize, usize),
    Pause,
    /// All the waypoints, nearest first: make one, open one, hide or show it, go back to where the list was opened.
    Waypoints,
    /// The player's own to-do list of this world (`notes`).
    Notes,
    /// The world's own rules (`rules`).
    Rules,
    /// Waypoint k's own page: its name, colour, icon and where it shows (bugs/2026-11-11_13-15-26).
    Waypoint(usize),
    /// The choices for row `.1` (`nav::COLOUR_ROW` and the two after it) of waypoint `.0`'s page, all drawn; a click takes
    /// one and goes back.
    Pick(usize, usize),
    /// F10: set-ups to look at without typing commands (bugs/2026-11-11_13-12-42).
    Playtest,
    /// Settings screen's pages (`settings::PAGES`, settings_ui.rs), and the keep-it? question after a display change.
    Page(usize),
    Confirm,
    /// The death screen (ADR 0040): how, Respawn, or back to the title. Esc does not close it.
    Dead,
    /// The globe map (M, ADR 0077): drawn by `globe_ui`, its buttons the bodies and Back.
    Globe,
    /// The inventory (ADR 0075, inventory.rs): its own screen of slots, no buttons.
    Inventory,
    /// The journal's book (J, draft ADR journal-book, book.rs): its own screen, no buttons.
    Book,
    /// The blueprints' window (L, blueprint.rs): its own screen, no buttons.
    Prints,
    /// A guide (held G over a thing, ADR 0239, guide.rs): its own screen, no buttons.
    Guide,
    /// F1's console (ADR 0281, console.rs): the game's output, no buttons.
    Console,
    /// The sleep panel (a bed lain on, the developer's queue 2026-11-30): the hours' slider, Sleep, Back.
    Sleep,
    /// The player's own ape (`ape`): its species, its fur, a picture of it.
    Ape,
    /// A prospecting drill's page (ADR 0475): what its hole found, and the button that saves it to the map.
    Drill,
    /// An automatic switch's settings ([draft], `signals`).
    Signal,
    /// What to see over the world: an overlay a row ([draft], `overlays`).
    Overlays,
    /// What a sign says, line by line (`signs`).
    Sign,
    /// A screen's panel ([draft]): its network's power, drawn by `hud::screen`; Back.
    Screen,
    /// A remote server's connection lost (reconnect.rs): tried again on its own; the button goes to the title, and one more tries again once it gave up.
    Lost,
    /// Who made the game and what it is built with (`credits`), from the title; Back.
    Credits,
}

/// The credits page's rows, each with its tone (2 a heading, 3 a line), Back after them. NVIDIA's licence wants DLSS
/// named in a game's credits with its notice (guide 9.5); its marks (logos) need NVIDIA's approval first, so words only.
pub(crate) fn credits(dlss: bool) -> Vec<(&'static str, u8)> {
    let mut rows = vec![("TechnoApe", 2), ("A game by the TechnoApe developer", 3), ("Upscaling", 2)];
    if dlss {
        rows.extend([
            ("NVIDIA DLSS, by NVIDIA's DLSS SDK", 3),
            // (lines short enough for a 1024 wide screen)
            ("NVIDIA and the NVIDIA logo are trademarks and/or", 3),
            ("registered trademarks of NVIDIA Corporation in the", 3),
            ("U.S. and other countries.", 3),
            ("(c) 2018-2020 NVIDIA Corporation.", 3),
            ("All rights reserved.", 3),
            ("Its licence and notices: NVIDIA-DLSS-LICENSE.txt", 3),
        ]);
    }
    rows.extend([
        ("AMD FidelityFX Super Resolution 3, MIT licence", 3),
        ("(c) 2024 Advanced Micro Devices, Inc.", 3),
        ("(c) 2026 the wgpu-ffx developers", 3),
        ("Its licence: FSR3-LICENSE.txt", 3),
    ]);
    rows
}

/// The sleep panel's Sleep: what `/sleep <hours>` sends.
pub(crate) fn sleep_line(hours: u32) -> String {
    format!("/sleep {hours}")
}

/// Window sizes the settings offer, those that fit the monitor.
pub(crate) const RESOLUTIONS: [(u32, u32); 5] = [(1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (3840, 2160)];

/// The window's fullscreen state for `s` on monitor `m`, and the size to render at: exclusive fullscreen
/// takes the monitor's fastest mode of the chosen size, or the whole screen borderless when it has none.
pub(crate) fn fullscreen(s: &Settings, m: Option<winit::monitor::MonitorHandle>) -> (Option<winit::window::Fullscreen>, (u32, u32)) {
    use winit::window::Fullscreen;
    let size = (s.get(S::Width) as u32, s.get(S::Height) as u32);
    let Some(m) = m.filter(|_| s.name(S::Display) != "windowed") else { return (None, size) };
    let screen = (m.size().width, m.size().height);
    let mode = m.video_modes().filter(|v| (v.size().width, v.size().height) == size).max_by_key(|v| v.refresh_rate_millihertz());
    match mode {
        Some(v) if s.name(S::Display) == "fullscreen" => (Some(Fullscreen::Exclusive(v)), size),
        _ => (Some(Fullscreen::Borderless(Some(m))), screen),
    }
}

/// How fast Q and E roll the body out in space (ADR 0024), radians a second.
pub(crate) const ROLL: f64 = 1.5;

/// The value after `cur` in `list` (before it when `back`), wrapping; the nearest when `cur` is absent.
pub(crate) fn cycle<T: Copy + PartialEq>(list: &[T], cur: T, back: bool) -> T {
    let i = list.iter().position(|v| *v == cur).unwrap_or(0);
    list[if back { (i + list.len() - 1) % list.len() } else { (i + 1) % list.len() }]
}

/// Whether a mouse press goes to the open menu: not while a line is written over it (the chat's, the bug report's). A
/// row's own field (`App::edit`) does not hold it back: a click away keeps what was typed (bugs/2026-12-12_09-16-51).
pub(crate) fn takes_press(menu: bool, line: bool) -> bool {
    menu && !line
}

/// Whether a click on row `hit` keeps the field on row `field` open: on itself, unless it is a slider's number.
pub(crate) fn keeps_typing(field: usize, hit: Option<usize>, slider: bool) -> bool {
    hit == Some(field) && !slider
}

#[test]
fn a_click_away_from_a_field_reaches_the_menu_and_one_on_it_goes_on_typing() {
    assert!(takes_press(true, false) && !takes_press(true, true) && !takes_press(false, false));
    assert!(keeps_typing(0, Some(0), false));
    assert!(!keeps_typing(0, Some(1), false) && !keeps_typing(0, None, false) && !keeps_typing(2, Some(2), true));
}

/// The waypoint list's line under its title.
pub(crate) const WAY_HINT: &str = "Nearest first. Click one to change it, the button beside it to hide or show it (or left/right on the row). Right click removes one.";

/// How many characters of a waypoint list's row fit beside its Hide button on a UI `w` wide.
pub(crate) fn way_cols(w: f32) -> usize {
    let b = hud::menu_boxes(w, 600.0, &[String::new()], &[])[0];
    ((w - 16.0 - hud::side_box(b)[0] - hud::side_box(b)[2]) / (hud::ADV * hud::PX * 1.5)).max(0.0) as usize
}

/// Waypoint whose Hide/Show button is under `pointer`: rows' boxes `boxes` on screen from `scroll`, of `n` waypoints.
pub(crate) fn side_under(pointer: (f32, f32), boxes: &[[f32; 4]], scroll: usize, n: usize) -> Option<usize> {
    let (x, y) = pointer;
    let v = boxes.iter().map(|b| hud::side_box(*b)).position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3])?;
    way_at(v + scroll, n)
}

#[test]
fn the_hide_button_beside_a_row_is_found_with_scrolling() {
    let boxes = [[100.0, 40.0, 200.0, 30.0], [100.0, 100.0, 200.0, 30.0]];
    let side = hud::side_box(boxes[1]);
    let on = (side[0] + 5.0, side[1] + 5.0);
    assert_eq!((side_under(on, &boxes, 1, 3), side_under(on, &boxes, 2, 3)), (Some(0), Some(1)));
    assert_eq!(side_under(on, &boxes, 0, 3), None, "the row that shows them all has none");
    assert_eq!(side_under(on, &boxes, 3, 2), None, "past the last waypoint");
    assert_eq!(side_under((5.0, 5.0), &boxes, 1, 3), None, "off the buttons");
    assert_eq!(side_under((110.0, 110.0), &boxes, 1, 3), None, "the row's own box is not its side button");
}

/// How many menu rows fit under a page's title on a UI `h` pixels high.
pub(crate) fn menu_fit(h: f32) -> usize {
    (((h - (h * 0.36).max(200.0) - 76.0) / 60.0) as usize).max(3) // clear of the hotbar
}

/// The main menu's rows.
const PAUSE: [&str; 9] = ["Back to game", "Settings", "Waypoints", "Overlays", "Your ape", "To-do list", "World rules", "Main menu", "Quit game"];

/// How many of the main menu's `n` rows show on a UI `h` pixels high: all where they stand on the screen (no hotbar shows under it), so
/// "Quit game" needs no scrolling at 1280 x 720; else as on any page.
fn pause_fit(h: f32, n: usize) -> usize {
    let all = hud::menu_boxes(1280.0, h, &vec![String::new(); n], &[]);
    if all.last().is_some_and(|b| b[1] + b[3] + 12.0 <= h) { n } else { menu_fit(h) }
}

/// The title's field of view, degrees: narrow, so the small planet stands large beside the menu.
pub(crate) const TITLE_FOV: f64 = 40.0;

/// The title's view of the planet at `c` of radius `r`: from just out of its air (it fades by 1.5 km up), whole and mostly lit
/// from the upper right, right of the middle so the menu does not cover it (2026-12-26: it stood behind the rows). `s` the way
/// to the sun, `q` one square to it, `aspect` the screen's.
fn title_pose(c: DVec3, r: f64, s: DVec3, q: DVec3, aspect: f64) -> Pose {
    // the sun this far from the view into the planet: at 180 the whole disc would be lit, and flat; at 120 the air round it
    // shone so blue that no star was left
    let b = 106f64.to_radians();
    let (ahead, d) = (s * b.cos() + q * b.sin(), r + 1700.0);
    // the sun's way on the screen, 35 degrees over the right
    let e = (s - ahead * ahead.dot(s)).normalize();
    let n = e.cross(ahead);
    let (sin, cos) = 35f64.to_radians().sin_cos();
    let (right, up) = (e * cos - n * sin, e * sin + n * cos);
    // where the planet's middle stands, of half the screen's height: its whole disc on a wide screen, a little low
    let half = (TITLE_FOV / 2.0).to_radians().tan();
    let disc = (r / d).asin().tan() / half;
    let x = (aspect * 0.46).min(aspect - disc - 0.06).max(0.0);
    let fwd = (ahead - right * x * half + up * 0.1 * half).normalize();
    Pose { pos: c - ahead * d, fwd, up: (up - fwd * fwd.dot(up)).normalize() }
}

#[test]
fn the_title_s_planet_stands_whole_and_lit_beside_the_menu() {
    let (c, r) = (DVec3::new(10.0, -4.0, 7.0), 489.0);
    for (s, aspect) in [(DVec3::X, 16.0 / 9.0), (DVec3::new(0.3, -0.8, 0.5).normalize(), 4.0 / 3.0), (DVec3::NEG_Y, 21.0 / 9.0)] {
        let p = title_pose(c, r, s, s.any_orthonormal_vector(), aspect);
        let right = p.fwd.cross(p.up);
        let half = (TITLE_FOV / 2.0).to_radians().tan();
        // a point's place on the screen: 1 its right and upper edge
        let at = |v: DVec3| { let v = v - p.pos; (v.dot(right) / v.dot(p.fwd) / half / aspect, v.dot(p.up) / v.dot(p.fwd) / half) };
        let (x, y) = at(c);
        assert!(x > 0.2 && y < 0.0 && y > -0.2, "{aspect}: the middle at {x} {y}");
        for w in [right, -right, p.up, -p.up] {
            let (x, y) = at(c + w * r);
            assert!(x.abs() < 1.0 && y.abs() < 1.0, "{aspect}: off the screen at {x} {y}");
        }
        // lit from the upper right, and mostly
        assert!(s.dot(right) > 0.4 && s.dot(p.up) > 0.2 && s.dot(p.pos - c) > 0.0, "{aspect}");
        assert!((p.up.dot(p.fwd)).abs() < 1e-9 && (p.pos - c).length() > r + 1500.0);
    }
}

/// How many cards with a line (`hud::card_boxes`) fit there, room under them for the line that says there are more.
pub(crate) fn cards_fit(h: f32) -> usize {
    (((h - (h * 0.36).max(200.0) - 36.0) / (hud::CARD + hud::CARD_GAP)) as usize).max(3)
}

/// A mouse button as a binding.
pub(crate) fn mouse_bind(b: MouseButton) -> Option<Bind> {
    Some(Bind::Mouse(match b {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 3,
        MouseButton::Back => 4,
        MouseButton::Forward => 5,
        _ => return None,
    }))
}

impl App {
    /// The interface's scale, and the screen's size in the interface's own pixels.
    pub(crate) fn ui(&self) -> f32 {
        crate::settings::ui_scale(self.settings.get(S::UiScale), w(), h()) as f32
    }
    pub(crate) fn ui_size(&self) -> (f32, f32) {
        (w() as f32 / self.ui(), h() as f32 / self.ui())
    }

    pub(crate) fn monitors(&self) -> Vec<winit::monitor::MonitorHandle> {
        self.gpu.as_ref().map_or(Vec::new(), |g| g.window.available_monitors().collect())
    }
    /// The settings' monitor, or the one the window is on when there is no such.
    pub(crate) fn monitor(&self) -> Option<winit::monitor::MonitorHandle> {
        let win = &self.gpu.as_ref()?.window;
        let n = self.settings.at(S::Monitor);
        n.checked_sub(1).and_then(|k| win.available_monitors().nth(k)).or_else(|| win.current_monitor())
    }

    /// Row `k` of the open settings page.
    pub(crate) fn page_row(&self, k: usize) -> Option<Row> {
        match self.menu {
            Some(Menu::Page(p)) => self.page_rows(p).get(k).copied(),
            Some(Menu::Sleep) => (k == 0).then_some(Row::Set(S::SleepHours)),
            _ => None,
        }
    }
    /// A settings page's rows, as the search leaves them.
    pub(crate) fn page_rows(&self, p: usize) -> Vec<Row> {
        if self.key_query.is_empty() { self.settings.rows(p, "") } else { self.found_rows.clone() }
    }
    /// The open page's rows' tones for `hud::menu`: a key another action shares red, a heading plain.
    pub(crate) fn menu_tones(&self) -> Vec<u8> {
        if self.menu == Some(Menu::Title) {
            let rows = title_rows(&self.world_notes, self.reading.is_some());
            let first = |k| if k == 0 { hud::ACTION } else { 0 };
            return rows.iter().enumerate().map(|(k, r)| if *r == TitleRow::Online { self.tower.row().1 } else { first(k) }).collect();
        }
        if self.menu == Some(Menu::Worlds) {
            // (a world of an older game with its line in red)
            return [hud::ACTION].into_iter().chain(self.world_notes.iter().map(|n| if n.starts_with(OLD_WORLD) { 3 + 7 } else { 0 })).collect();
        }
        if self.menu == Some(Menu::NewWorld) {
            // a colour per kind of value: the name white, a typed seed yellow, the size by how large, the mode
            let n = &self.new_world;
            return (0..NW_CREATE + 1)
                .map(|k| match k {
                    k if NW_HEADS.contains(&k) => 2,
                    NW_NAME => 3,
                    NW_SEED => if n.seed.trim().is_empty() && self.edit.as_ref().is_none_or(|e| e.0 != NW_SEED) { 4 } else { 5 },
                    NW_SIZE => 3 + SIZE_WORDS[n.size].1,
                    NW_MODE => if n.creative { 6 } else { 9 },
                    NW_LAND => match n.land {
                        Land::Natural => 9,
                        Land::Flat => 4,
                        Land::City => 7,
                    },
                    _ => hud::ACTION,
                })
                .collect();
        }
        if self.menu == Some(Menu::Drill) {
            return self.drill_rows().into_iter().map(|r| r.1).collect();
        }
        if self.menu == Some(Menu::Signal) {
            return self.signal_rows().into_iter().map(|r| r.1).collect();
        }
        if self.menu == Some(Menu::Overlays) {
            return self.overlay_rows().into_iter().map(|r| r.1).collect();
        }
        if self.menu == Some(Menu::Rules) {
            return crate::rules::rows(self.rules).into_iter().map(|r| r.1).collect();
        }
        if self.menu == Some(Menu::Credits) {
            return credits(crate::upscale::DLSS_BUILT).into_iter().map(|r| r.1).collect();
        }
        Vec::new()
    }

    /// The drill's page, each row with its tone: the save button, the ores, the rock, Back; Back alone until the hole is done.
    fn drill_rows(&self) -> Vec<(String, u8)> {
        let Some((_, _, Some(f), saved)) = &self.drill else { return vec![("Back".into(), 0)] };
        let heads = |h: &str, l: Vec<String>| std::iter::once((h.to_string(), 2)).chain(l.into_iter().map(|l| (l, 3))).collect::<Vec<_>>();
        let save = if *saved { ("On the map".into(), 0) } else { ("Save to the map".into(), hud::ACTION) };
        [vec![save], heads("Ore", f.ore_lines()), heads("Rock, from the top down", f.layer_lines()), vec![("Back".into(), 0)]].concat()
    }

    /// The menu's buttons on its open page, all of them: the menu shows as many as fit, from `scroll` on.
    pub(crate) fn menu_items(&self) -> Vec<String> {
        let s = &self.settings;
        match self.menu {
            None | Some(Menu::Inventory) | Some(Menu::Book) | Some(Menu::Guide) | Some(Menu::Prints) | Some(Menu::Console) => Vec::new(),
            Some(Menu::Title) => {
                let rows = title_rows(&self.world_notes, self.reading.is_some()).into_iter().map(|r| match r {
                    TitleRow::Continue(Some(k)) => continue_row(world_name(&self.worlds[k]), &self.world_notes[k]),
                    TitleRow::Continue(None) => "Continue:   looking for your worlds".into(),
                    TitleRow::Worlds if self.worlds.is_empty() && self.reading.is_none() => "Singleplayer:   make your first world".into(),
                    TitleRow::Worlds => "Singleplayer:   your worlds, or a new one".into(),
                    TitleRow::Online => self.tower.row().0,
                    TitleRow::Credits => "Credits".into(),
                    TitleRow::Settings => "Settings".into(),
                    TitleRow::Quit => "Quit game".into(),
                });
                rows.collect()
            }
            Some(Menu::Rules) => crate::rules::rows(self.rules).into_iter().map(|r| r.0).collect(),
            Some(Menu::Credits) => credits(crate::upscale::DLSS_BUILT).into_iter().map(|r| r.0.to_string()).chain(["Back".into()]).collect(),
            Some(Menu::Worlds) => {
                let names = self.worlds.iter().zip(&self.world_notes).map(|(p, n)| format!("{}:   {n}", world_name(p)));
                [NEW_ROW.to_string()].into_iter().chain(names).chain(["Back".into()]).collect()
            }
            Some(Menu::NewWorld) => {
                let n = &self.new_world;
                let typed = |row: usize, text: &str, none: &str| match &self.edit {
                    Some((k, t)) if *k == row => self.field.label(t),
                    _ if text.is_empty() => none.to_string(),
                    _ => text.to_string(),
                };
                let seed = match seed_of(&n.seed) {
                    Some(v) if n.seed.trim() != v.to_string() => format!("{} ({v})", n.seed.trim()),
                    _ => n.seed.clone(),
                };
                let (cols, km) = SIZES[n.size];
                vec![
                    "World".into(),
                    format!("Name:  {}", typed(NW_NAME, &n.name, "")),
                    format!("Seed:  {}", typed(NW_SEED, &seed, &self.prebake.as_ref().map_or("random (click to type a number or words)".into(), |p| p.offer()))),
                    "Planet".into(),
                    format!("Size:  {}, {km} radius, {} km around", SIZE_WORDS[n.size].0, cols * 4 / 1000),
                    "Rules".into(),
                    format!("Mode:  {}", if n.creative { "creative" } else { "survival" }),
                    format!("Land:  {}", match n.land {
                        Land::Natural => "natural",
                        Land::Flat => "flat (smooth layers, nothing in the way: for tests)",
                        Land::City => "Indigenti city (their one lit street: a first look)",
                    }),
                    "Create universe".into(),
                    "Back".into(),
                ]
            }
            Some(Menu::World(k)) => {
                let name = self.worlds.get(k).map_or("", |p| world_name(p));
                let ago: Vec<String> = self.world_backups.iter().map(|b| b.0.clone()).collect();
                crate::worlds::rows(&self.edit.as_ref().map_or(name.to_string(), |e| self.field.label(&e.1)), &ago)
            }
            Some(Menu::Remove(k, v)) => remove_rows(self.worlds.get(k).map_or("", |p| world_name(p)), v),
            Some(Menu::Dead) => vec!["Respawn".into(), "Main menu".into()],
            Some(Menu::Sleep) => std::iter::once(s.row_text(S::SleepHours)).chain(self.sleep_buttons().into_iter().map(|b| b.0)).collect(),
            Some(Menu::Ape) => crate::ape::rows(&self.own_look()),
            // (once it has given up, tried again only when asked; under the other, which so never moves from under a click)
            Some(Menu::Lost) => std::iter::once("Main menu".into()).chain(self.gave_up().then(|| "Try again".into())).collect(),
            Some(Menu::Drill) => self.drill_rows().into_iter().map(|r| r.0).collect(),
            Some(Menu::Signal) => self.signal_rows().into_iter().map(|r| r.0).collect(),
            Some(Menu::Overlays) => self.overlay_rows().into_iter().map(|r| r.0).collect(),
            Some(Menu::Screen) => vec!["Back".into()],
            Some(Menu::Sign) => self.signs.page.as_ref().map_or(vec!["Back".into()], |(_, l)| crate::signs::rows(l, self.edit.as_ref().map(|e| (e.0, self.field.label(&e.1))))),
            Some(Menu::Globe) => self.globe_items(),
            Some(Menu::Pause) => PAUSE.map(String::from).to_vec(),
            Some(Menu::Waypoints) => {
                let rows: Vec<_> = self.waypoints.iter().map(|p| (p.name.clone(), self.waypoint_far(p).map_or("?".into(), nav::far_text), self.world.bodies.get(p.body).map_or("?".into(), |b| b.name.clone()))).collect();
                way_rows(self.settings.on(S::Marks), nav::list_rows(&rows, way_cols(self.ui_size().0)))
            }
            Some(Menu::Notes) => self.notes.rows(self.edit.as_ref().map(|e| (self.field.label(&e.1), self.field.place(&e.1).0)), hud::menu_cols(self.ui_size().0)),
            Some(Menu::Waypoint(k)) => {
                let Some(p) = self.waypoints.get(k) else { return vec!["Back".into()] };
                let name = self.edit.as_ref().map_or(p.name.clone(), |e| self.field.label(&e.1));
                vec![
                    format!("Name: {name}"),
                    format!("Colour: {:pic$}{}", "", nav::COLOUR_NAMES[p.colour % nav::COLOURS.len()], pic = hud::PIC),
                    format!("Icon: {:pic$}{}", "", nav::ICONS[p.icon % nav::ICONS.len()], pic = hud::PIC),
                    format!("Shown: {}", p.view_text()),
                    "Show from anywhere".into(),
                    "Share with friends".into(),
                    "Delete this waypoint".into(),
                    "Done".into(),
                ]
            }
            Some(Menu::Pick(_, row)) => nav::choices(row).into_iter().chain(["Back".into()]).collect(),
            Some(Menu::Playtest) => play::start_rows().chain(play::PLAYTEST.iter().map(|r| r.0.to_string())).chain([play::BIG_METEOR_ROW.to_string(), play::DESTROYER_ROW.to_string()]).chain(play::COMMAND_ROWS.iter().map(|r| r.0.to_string())).chain(["Back to game".to_string()]).collect(),
            Some(Menu::Confirm) => {
                let left = self.revert.as_ref().map_or(0, |r| r.1.saturating_duration_since(Instant::now()).as_secs() + 1);
                vec!["Keep these display settings".into(), format!("Go back ({left} s)")]
            }
            // (drawn by `settings_draw`; these are its rows as words, for the menu's keys and checks)
            Some(Menu::Page(p)) => self
                .page_rows(p)
                .into_iter()
                .map(|r| match (r, crate::settings_ui::row_label(r), self.row_value(r)) {
                    (Row::Key(a), ..) => s.key_text(a),
                    (_, l, v) if v.is_empty() => l.to_string(),
                    (_, l, v) => format!("{l}: {v}"),
                })
                .collect(),
        }
    }

    /// The open page's rows' pictures: a waypoint's icon in its colour, its page's colour and icon.
    pub(crate) fn menu_pics(&self) -> Vec<hud::Pic> {
        let c = |p: &nav::Waypoint, a: f32| { let c = nav::colour(p.colour); [c[0], c[1], c[2], a] };
        match self.menu {
            Some(Menu::Overlays) => self.overlay_rows().into_iter().map(|r| r.2).collect(),
            // (a hidden one's faint)
            Some(Menu::Waypoints) => [None; WAY_TOP].into_iter().chain(self.waypoints.iter().map(|p| Some((0, p.icon, c(p, if p.hidden { 0.3 } else { 1.0 }))))).collect(),
            Some(Menu::Waypoint(j)) => self.waypoints.get(j).map_or(Vec::new(), |p| vec![None, Some(("Colour: ".len(), hud::SWATCH, c(p, 1.0))), Some(("Icon: ".len(), p.icon, c(p, 1.0)))]),
            _ => Vec::new(),
        }
    }

    /// What the waypoint pages draw besides their rows, whose boxes `boxes` are: a Hide/Show button beside each of
    /// the list, a picker's tiles.
    pub(crate) fn waypoint_buttons(&self, p: &mut hud::Paint, boxes: &[[f32; 4]], hover: Option<usize>) {
        match self.menu {
            Some(Menu::Waypoints) => {
                let under = self.side_under(boxes);
                for (k, w) in self.waypoints.iter().enumerate() {
                    if let Some(b) = (k + WAY_TOP).checked_sub(self.scroll).and_then(|v| boxes.get(v)) {
                        hud::button(p, hud::side_box(*b), if w.hidden { "Show" } else { "Hide" }, None, under == Some(k), false);
                    }
                }
            }
            Some(Menu::Pick(j, row)) => {
                let Some(w) = self.waypoints.get(j) else { return };
                let (names, now, c) = (self.menu_items(), w.chosen(row), nav::colour(w.colour));
                for (k, (b, name)) in boxes.iter().zip(&names).enumerate() {
                    let picture = match row {
                        _ if k + 1 == names.len() => None,
                        nav::COLOUR_ROW => { let c = nav::colour(k); Some((hud::SWATCH, [c[0], c[1], c[2], 1.0])) }
                        nav::ICON_ROW => Some((k, [c[0], c[1], c[2], 1.0])),
                        _ => None,
                    };
                    hud::button(p, *b, name, picture, hover == Some(k), now == Some(k));
                }
            }
            _ => {}
        }
    }

    /// Whether a mouse press is the open menu's (`takes_press`).
    pub(crate) fn menu_takes_press(&self) -> bool {
        takes_press(self.menu.is_some(), self.typing.is_some() || self.bug.is_some() || self.bug_grab)
    }

    /// How many rows fit under the page's title (a picker's tiles all do).
    pub(crate) fn menu_fit(&self) -> usize {
        match self.menu {
            Some(Menu::Pick(..) | Menu::Title) => usize::MAX,
            Some(Menu::Worlds) => cards_fit(self.ui_size().1),
            Some(Menu::Page(_)) => crate::settings_ui::layout(self.ui_size().0, self.ui_size().1).fit,
            Some(Menu::Pause) => pause_fit(self.ui_size().1, self.menu_items().len()),
            _ => menu_fit(self.ui_size().1),
        }
    }

    /// The open page's sliders, row by row.
    pub(crate) fn menu_sliders(&self) -> Vec<hud::Slider> {
        (0..self.menu_items().len())
            .map(|k| {
                let Some(Row::Set(s)) = self.page_row(k) else { return None };
                let (at, text) = self.settings.slider(s)?;
                let typing = self.edit.as_ref().filter(|e| e.0 == k);
                Some((at, typing.map_or(text, |e| e.1.clone()), typing.is_some()))
            })
            .collect()
    }

    /// A left or right click at the pointer in the menu: on a slider's track it drags the slider, on its number
    /// it starts typing one; anywhere else on a button it presses it.
    pub(crate) fn menu_click(&mut self, back: bool) {
        if self.menu == Some(Menu::Inventory) {
            return self.inv_click(back, self.shift);
        }
        if self.menu == Some(Menu::Book) {
            return self.book_click(back);
        }
        if self.menu == Some(Menu::Prints) {
            return self.prints_click();
        }
        if self.menu == Some(Menu::Console) {
            return;
        }
        if self.menu == Some(Menu::Guide) {
            return self.guide_click();
        }
        if back && self.menu == Some(Menu::Globe) && self.alarm_drop() {
            return;
        }
        let (x, y) = self.pointer;
        // while a world is made or fetched the one button is the loading screen's Quit (its bake's file is written
        // whole or not at all)
        if self.loading.is_some() {
            if self.menu_boxes.first().is_some_and(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]) {
                self.finish();
            }
            return;
        }
        // the settings screen's tabs and Done
        if matches!(self.menu, Some(Menu::Page(_))) && self.settings_head_click() {
            return;
        }
        // (the last drawn is on top: the map's Edit and Delete may lie over its other buttons)
        let v = self.menu_boxes.iter().rposition(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]);
        // a click anywhere but on the row typed into keeps what was typed, as Enter does
        if let Some(e) = self.edit.as_ref().map(|e| e.0) {
            if keeps_typing(e, v.map(|v| v + self.scroll), self.menu_sliders().get(e).is_some_and(|s| s.is_some())) {
                return;
            }
            // (a note kept moves the rows down: the click only ends the typing, or it would tick or remove another one)
            let notes = (self.menu == Some(Menu::Notes)).then_some(self.notes.list.len());
            self.submit();
            if let Some(n) = notes {
                if v.is_some_and(|v| matches!(list_row(v + self.scroll, n), Some(WayRow::Back))) {
                    self.set_menu(Some(Menu::Pause));
                }
                return;
            }
        }
        let Some(v) = v else {
            if let Some(k) = self.side_under(&self.menu_boxes).filter(|_| self.menu == Some(Menu::Waypoints)) {
                return self.hide_waypoint(k);
            }
            if self.menu == Some(Menu::Globe) && !back {
                self.globe_press();
            }
            return;
        };
        let k = v + self.scroll;
        if self.menu_sliders().get(k).is_some_and(|s| s.is_some()) {
            let (t, n) = self.slider_parts(v, k);
            if x >= n[0] - 12.0 {
                self.edit = Some((k, String::new()));
                return;
            }
            if x >= t[0] - 12.0 && !back {
                self.drag = Some(k);
                self.slide();
                return;
            }
        }
        // on the settings screen a choice's left arrow and a key row's second key go the other way
        let back = back || matches!(self.menu, Some(Menu::Page(_))) && self.page_row(k).is_some_and(|r| crate::settings_ui::backward(r, self.menu_boxes[v], x));
        self.menu_press(k, back);
    }

    /// Shown row `v` (row `k`) of a slider's track and number: the settings screen's, or the other menus'.
    fn slider_parts(&self, v: usize, k: usize) -> ([f32; 4], [f32; 4]) {
        if matches!(self.menu, Some(Menu::Page(_))) { crate::settings_ui::slider_parts(self.menu_boxes[v]) } else { hud::slider_parts(self.menu_boxes[v], &self.menu_items()[k]) }
    }

    /// The dragged slider follows the pointer along its track.
    pub(crate) fn slide(&mut self) {
        self.cutter_slide();
        // the item viewer's grip (bugs/2026-11-26_15-02-59): its width follows the pointer
        if self.dock_drag {
            let l = self.inv_layout();
            let cols = inventory::viewer_cols(self.ui_size().0 / l.k, self.pointer.0 / l.k);
            // no more than fit beside the window, so the setting is what is drawn (the review)
            self.settings.set(S::ViewerCols, 12.0);
            let fit = self.inv_layout().cols as f64;
            self.settings.set(S::ViewerCols, cols.min(fit));
            return;
        }
        let Some(k) = self.drag else { return };
        let (Some(Row::Set(s)), Some(v)) = (self.page_row(k), k.checked_sub(self.scroll).filter(|v| *v < self.menu_boxes.len())) else { return };
        let (t, _) = self.slider_parts(v, k);
        self.settings.slide(s, ((self.pointer.0 - t[0]) / t[2]) as f64);
        // (the crosshair and the chat follow the drag)
        hud::set_look(&self.settings);
    }

    /// Keeps the settings in their file.
    pub(crate) fn save_settings(&mut self) {
        if self.revert.is_some() {
            return; // a display change nobody has kept yet stays out of the file
        }
        if let Err(e) = write_over(&self.settings_file, &self.settings.text()) {
            self.note(format!("the settings could not be saved to {}: {e}", self.settings_file));
        }
    }

    /// The keyboard's place in the menu moves by `d` rows; the window of rows follows it.
    pub(crate) fn select(&mut self, d: i32) {
        // (the map shows no row lit and all its buttons at once: a scroll here would move what a click hits)
        if self.menu == Some(Menu::Globe) {
            return;
        }
        let n = self.menu_items().len();
        if n == 0 {
            return;
        }
        // (a picker's up and down go a row of tiles)
        let d = match self.menu {
            Some(Menu::Pick(..)) => d * hud::TILE_COLS as i32,
            _ => d,
        };
        let k = self.sel.map_or(0, |k| (k as i32 + d).clamp(0, n as i32 - 1) as usize);
        self.sel = Some(k);
        self.scroll = self.scroll.clamp((k + 1).saturating_sub(self.menu_fit()), k);
    }

    /// The window of rows moves by `d` (the wheel).
    pub(crate) fn scroll_by(&mut self, d: i32) {
        if self.menu == Some(Menu::Inventory) {
            // the recipe window's rows under the pointer
            if let Some(fit) = self.pointer_on_win() {
                return self.recipe_view.scroll(d as isize, fit);
            }
            // the cutter's presets and designs (ADR 0420)
            let most = self.cutter_rows().len().saturating_sub(inventory::CUT_ROWS);
            if let Some(c) = self.cutter.as_mut() {
                c.scroll = (c.scroll as i32 + d).clamp(0, most as i32) as usize;
                return;
            }
            // creative's viewer scrolls apart from its grid, by the pointer over it
            if !self.crafting() && self.pointer_on_dock() {
                let l = self.inv_layout();
                let most = self.dock_items().len().div_ceil(l.cols).saturating_sub(l.vrows);
                self.dock_scroll = (self.dock_scroll as i32 + d).clamp(0, most as i32) as usize;
                return;
            }
            if self.inv_wheel(d) {
                return;
            }
            self.inv_scroll = (self.inv_scroll as i32 + d).clamp(0, self.inv_scroll_most() as i32) as usize;
            return;
        }
        if self.menu == Some(Menu::Book) {
            return self.book_scroll(d);
        }
        if self.menu == Some(Menu::Prints) {
            return self.prints_scroll(d);
        }
        if self.menu == Some(Menu::Console) {
            // (`scroll` counts lines up from the newest: the wheel up shows older ones)
            self.scroll = (self.scroll as i32 - d * 3).clamp(0, crate::console::lines().len() as i32) as usize;
            return;
        }
        if self.menu == Some(Menu::Guide) {
            return self.guide_wheel(d);
        }
        // a screen's panel, by the pointer off the buttons; how far it goes is held as it is drawn (`hud::screen`)
        if self.menu == Some(Menu::Screen) && self.pointer.0 > self.menu_boxes.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max) {
            self.dock_scroll = (self.dock_scroll as i32 + d).max(0) as usize;
            return;
        }
        let most = self.menu_items().len().saturating_sub(self.menu_fit());
        self.scroll = (self.scroll as i32 + d).clamp(0, most as i32) as usize;
    }

    /// Left and right on the keyboard's row: a slider a step, any other row its value before or after.
    pub(crate) fn nudge(&mut self, back: bool) {
        match (self.menu, self.sel) {
            (Some(Menu::Pick(..)), k) => {
                let k = k.map_or(0, |k| if back { k.saturating_sub(1) } else { k + 1 });
                self.sel = Some(k.min(self.menu_items().len() - 1));
                return;
            }
            (Some(Menu::Waypoints), Some(MARKS_ROW)) => return self.show_marks(),
            (Some(Menu::Waypoints), Some(k)) if way_at(k, self.waypoints.len()).is_some() => return self.hide_waypoint(k - WAY_TOP),
            (Some(Menu::Worlds), Some(k)) => return self.world_page(k),
            (Some(Menu::Ape), Some(k)) if k <= crate::ape::FUR => return self.ape_press(k, back),
            _ => {}
        }
        let Some(k) = self.sel.filter(|_| matches!(self.menu, Some(Menu::Page(_) | Menu::Sleep))) else { return };
        if let Some(Row::Set(s)) = self.page_row(k) {
            if let settings::Kind::Slider { step, .. } = settings::DEFS[s as usize].kind {
                let before = self.settings.clone();
                self.settings.set(s, self.settings.get(s) + if back { -step } else { step });
                self.apply_settings(&before);
                return;
            }
        }
        if self.page_row(k).is_some_and(arrows_turn) {
            self.menu_press(k, back);
        }
    }

    /// The new world's page, a free name filled in.
    fn new_world_page(&mut self) {
        if self.new_world.name.is_empty() {
            let n = (1..).find(|n| crate::worlds::free(std::path::Path::new(&format!("saves/world-{n}.sav")))).unwrap();
            self.new_world.name = format!("world-{n}");
        }
        self.set_menu(Some(Menu::NewWorld));
    }

    /// Asks whether to remove the world on row `k` of the list, if one is there.
    pub(crate) fn ask_remove(&mut self, k: usize) {
        if let Some(WayRow::One(w)) = list_row(k, self.worlds.len()) {
            self.set_menu(Some(Menu::Remove(w, k.saturating_sub(self.scroll))));
        }
    }

    /// Button `k` of the open page pressed (`back`: with the right button, a value goes the other way).
    pub(crate) fn menu_press(&mut self, k: usize, back: bool) {
        // while a world is made only the loading screen's Quit answers (`menu_click`)
        if self.loading.is_some() {
            return;
        }
        self.audio.play("ui.click", None, 1.0, 1.0, false);
        self.world_told.clear();
        match (self.menu, k) {
            (Some(Menu::Globe), k) => self.globe_button(k),
            (Some(Menu::Title), k) => match title_rows(&self.world_notes, self.reading.is_some()).get(k) {
                Some(TitleRow::Continue(None)) => {}
                Some(TitleRow::Continue(Some(w))) => self.start_again(vec![format!("save={}", self.worlds[*w])]),
                Some(TitleRow::Worlds) => if self.worlds.is_empty() && self.reading.is_none() { self.new_world_page() } else { self.set_menu(Some(Menu::Worlds)) },
                // a connect= run: the title downloads the server's map first when it is not kept (`join_args`)
                Some(TitleRow::Online) => {
                    let name = self.args.0.get("name").cloned().or_else(|| std::env::var("USERNAME").ok()).unwrap_or("player".into());
                    self.start_again(vec![format!("connect={TOWER}"), format!("name={name}")]);
                }
                Some(TitleRow::Credits) => self.set_menu(Some(Menu::Credits)),
                Some(TitleRow::Settings) => self.set_menu(Some(Menu::Page(0))),
                Some(TitleRow::Quit) => self.finish(),
                None => {}
            },
            // the settings open straight on their first page (2026-12-18)
            (Some(Menu::Pause), 1) => self.set_menu(Some(Menu::Page(0))),
            (Some(Menu::Credits), k) if k == credits(crate::upscale::DLSS_BUILT).len() => self.set_menu(Some(self.home())),
            (Some(Menu::Credits), _) => {}
            (Some(Menu::Pause), 8) => self.finish(),
            (Some(Menu::Pause), 2) => {
                self.waypoints_back = Menu::Pause;
                self.set_menu(Some(Menu::Waypoints));
            }
            // the waypoint list: make one here, open one, or go back to where it was opened from
            (Some(Menu::Waypoints), MARKS_ROW) if !back => self.show_marks(),
            (Some(Menu::Waypoints), k) => match way_at(k, self.waypoints.len()) {
                None if k == 0 && !back => {
                    let at = self.me.pos;
                    let body = self.world.frame_at(at);
                    if body == engine::world::INERTIAL {
                        self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "waypoint", "No waypoints in space", "Land somewhere first"));
                    } else {
                        let n = self.waypoints.len();
                        self.drop_waypoint(body, at - self.world.bodies[body].centre);
                        if let Some(name) = self.waypoints.get(n).map(|w| w.name.clone()) {
                            self.waypoint_from_list = true;
                            self.set_menu(Some(Menu::Waypoint(n)));
                            self.edit = Some((0, name));
                            self.act("key:all");
                        }
                    }
                }
                None if k < WAY_TOP => {}
                Some(j) => {
                    if back {
                        self.remove_waypoint(j);
                    } else {
                        self.waypoint_from_list = true;
                        self.set_menu(Some(Menu::Waypoint(j)));
                    }
                }
                None => self.set_menu(Some(self.waypoints_back)),
            },
            // a waypoint's page: the name is typed (Enter or a click away keeps it), the next rows open their picker
            (Some(Menu::Waypoint(j)), 0) if j < self.waypoints.len() => self.edit = Some((0, self.waypoints[j].name.clone())),
            (Some(Menu::Waypoint(j)), row) if j < self.waypoints.len() && row <= nav::VIEW_ROW => self.set_menu(Some(Menu::Pick(j, row))),
            (Some(Menu::Pick(j, row)), k) => {
                if let Some(w) = self.waypoints.get_mut(j).filter(|_| k < nav::choices(row).len()) {
                    w.choose(row, k);
                    self.save_waypoints();
                }
                self.set_menu(Some(Menu::Waypoint(j)));
            }
            (Some(Menu::Waypoint(j)), 4) if j < self.waypoints.len() => {
                let p = &mut self.waypoints[j];
                p.hidden = false;
                p.view = nav::View::Always;
                self.save_waypoints();
            }
            (Some(Menu::Waypoint(j)), 5) if j < self.waypoints.len() => self.share_waypoint(j),
            (Some(Menu::Waypoint(j)), 6) => {
                self.remove_waypoint(j);
                self.set_menu(Some(self.waypoint_back()));
            }
            (Some(Menu::Waypoint(_)), _) => self.set_menu(Some(self.waypoint_back())),
            (Some(Menu::Playtest), k) if k < engine::starts::STARTS.len() => {
                self.link.send(ToServer::Chat(format!("/start {}", engine::starts::STARTS[k].name)));
                self.set_menu(None);
            }
            (Some(Menu::Playtest), k) if k - engine::starts::STARTS.len() <= play::PLAYTEST.len() + 1 + play::COMMAND_ROWS.len() => {
                self.playtest(k - engine::starts::STARTS.len());
                self.set_menu(None);
            }
            (Some(Menu::Playtest), _) => self.set_menu(None),
            (Some(Menu::Drill), k) if k + 1 == self.drill_rows().len() => self.set_menu(None),
            (Some(Menu::Signal), k) => self.signal_press(k, back),
            (Some(Menu::Overlays), k) => self.overlay_press(k),
            (Some(Menu::Screen), _) => self.set_menu(None),
            (Some(Menu::Sign), k) => self.sign_press(k),
            (Some(Menu::Drill), 0) => {
                if let Some((at, _, _, saved @ false)) = &mut self.drill {
                    *saved = true;
                    self.link.send(ToServer::Survey(*at));
                }
            }
            // the right button on a world opens its own page
            (Some(Menu::Worlds), k) if back => self.world_page(k),
            (Some(Menu::World(_)), _) if back => {}
            (Some(Menu::World(w)), k) => self.world_press(w, k),
            (Some(Menu::Remove(k, v)), row) if row == remove_row(v) && !back => {
                if self.copy_waits() {
                    return;
                }
                if let Some(save) = self.worlds.get(k).cloned() {
                    match remove_world(&save) {
                        Ok(to) => {
                            self.worlds.remove(k);
                            self.world_notes.remove(k);
                            self.world_tell(format!("{save} moved to {}", to.display().to_string().replace('\\', "/")));
                        }
                        Err(e) => self.world_tell(format!("{save} could not be removed: {e}")),
                    }
                }
                self.set_menu(Some(Menu::Worlds));
            }
            (Some(Menu::Remove(..)), _) => self.set_menu(Some(Menu::Worlds)),
            (Some(Menu::Worlds), k) => match list_row(k, self.worlds.len()) {
                Some(WayRow::New) => self.new_world_page(),
                Some(WayRow::One(w)) if self.world_notes.get(w).is_some_and(|n| n.starts_with(OLD_WORLD)) => {
                    if let Err(e) = server::save::Save::read(std::path::Path::new(&self.worlds[w])) {
                        self.world_tell(e);
                    }
                }
                Some(WayRow::One(w)) => self.start_again(vec![format!("save={}", self.worlds[w])]),
                Some(WayRow::Back) | None => self.set_menu(Some(Menu::Title)),
            },
            (Some(Menu::NewWorld), row) => {
                self.submit(); // a row still typed into is kept, Enter or not
                let n = &mut self.new_world;
                match row {
                    NW_NAME => self.edit = Some((NW_NAME, n.name.clone())),
                    NW_SEED => self.edit = Some((NW_SEED, n.seed.clone())),
                    NW_SIZE => n.size = cycle(&[0, 1], n.size, back),
                    NW_MODE => n.creative = !n.creative,
                    NW_LAND => {
                        let all = [Land::Natural, Land::Flat, Land::City];
                        n.land = all[(all.iter().position(|l| *l == n.land).unwrap_or(0) + if back { 2 } else { 1 }) % 3];
                    }
                    k if NW_HEADS.contains(&k) => {}
                    NW_CREATE => {
                        // the server makes the file; a seed from the clock when none was typed
                        let clock = self.prebake.as_ref().map_or_else(clock_seed, |p| p.key.0);
                        let args = new_world_args(&self.new_world, clock, |p| !crate::worlds::free(std::path::Path::new(p)));
                        self.bake_then(args);
                    }
                    _ => self.set_menu(Some(Menu::Worlds)),
                }
            }
            (Some(Menu::Pause), 0) => self.set_menu(None),
            // the server answers a respawn with full health, which closes this page (`vitals_in`)
            (Some(Menu::Dead), 0) => self.link.send(ToServer::Respawn),
            // the sleep panel (`sleep`): a button with hours sends the command, Back closes it
            (Some(Menu::Sleep), 0) => {}
            (Some(Menu::Sleep), k) => {
                if let Some(h) = self.sleep_buttons().get(k - 1).and_then(|b| b.1) {
                    self.link.send(ToServer::Chat(sleep_line(h)));
                    self.save_settings();
                }
                self.set_menu(None);
            }
            (Some(Menu::Lost), 1) => {
                if self.gave_up() {
                    let again = self.reconnect.take().map(|(r, _)| crate::reconnect::Reconnect::new(r.addr, 0));
                    (self.reconnect, self.rejoin_used) = (again.map(|r| (r, std::time::Instant::now())), 0);
                }
            }
            (Some(Menu::Lost), _) => self.start_again(TITLE_ARGS[2..].iter().map(|s| s.to_string()).collect()),
            (Some(Menu::Dead), 1) => self.start_again(TITLE_ARGS[2..].iter().map(|s| s.to_string()).collect()),
            (Some(Menu::Pause), 3) => self.set_menu(Some(Menu::Overlays)),
            (Some(Menu::Pause), 4) => self.set_menu(Some(Menu::Ape)),
            (Some(Menu::Ape), k) => self.ape_press(k, back),
            (Some(Menu::Pause), 5) => self.set_menu(Some(Menu::Notes)),
            (Some(Menu::Notes), k) => self.notes_press(k, back),
            (Some(Menu::Pause), 6) => self.set_menu(Some(Menu::Rules)),
            (Some(Menu::Rules), k) => self.rules_press(k),
            (Some(Menu::Pause), 7) => self.start_again(TITLE_ARGS[2..].iter().map(|s| s.to_string()).collect()),
            (Some(Menu::Confirm), 0) => {
                self.revert = None;
                self.save_settings();
                self.set_menu(Some(Menu::Page(0)));
            }
            (Some(Menu::Confirm), _) => self.undo_display(),
            (Some(Menu::Page(_)), k) => match self.page_row(k) {
                Some(row) => self.change(row, back),
                // (past the last row is nothing now: Done and Esc leave)
                None => {}
            },
            _ => {}
        }
    }

    /// A settings row pressed: its next value (the one before when `back`), applied at once.
    pub(crate) fn change(&mut self, row: Row, back: bool) {
        let before = self.settings.clone();
        match row {
            Row::Resolution if self.settings.name(S::Display) == "windowed fullscreen" => {}
            Row::Resolution => {
                // a window fits the screen; exclusive fullscreen takes the sizes the screen can switch to
                let mon = self.monitor();
                let exclusive = self.settings.name(S::Display) == "fullscreen";
                let fits: Vec<(u32, u32)> = RESOLUTIONS
                    .iter()
                    .copied()
                    .filter(|r| match &mon {
                        None => true,
                        Some(m) if exclusive => m.video_modes().any(|v| (v.size().width, v.size().height) == *r),
                        Some(m) => r.0 <= m.size().width && r.1 <= m.size().height,
                    })
                    .collect();
                let cur = (self.settings.get(S::Width) as u32, self.settings.get(S::Height) as u32);
                let (nw, nh) = cycle(if fits.is_empty() { &RESOLUTIONS[..1] } else { &fits }, cur, back);
                self.settings.set(S::Width, nw as f64);
                self.settings.set(S::Height, nh as f64);
            }
            Row::Preset => {
                // from Custom to High, the default
                let n = match (self.settings.preset(), back) {
                    (None, _) => 2,
                    (Some(i), false) => (i + 1) % 4,
                    (Some(i), true) => (i + 3) % 4,
                };
                self.settings.set_preset(n);
            }
            Row::AutoPreset => {
                let (vram, threads) = crate::sys::pc_specs();
                self.settings.set_preset(settings::preset_for(vram, threads));
            }
            Row::Set(S::SoundDevice) => {
                // 0 (the default), then each output the card's thread found
                // (never fewer than the one set: a list not yet read, or unread, must not reset it to the default)
                let n = self.audio.stats.devices.lock().unwrap().len().max(self.settings.at(S::SoundDevice)) + 1;
                let i = self.settings.at(S::SoundDevice).min(n - 1);
                self.settings.set(S::SoundDevice, ((i + if back { n - 1 } else { 1 }) % n) as f64);
            }
            Row::Set(S::Monitor) => {
                // 0 (the window's own), then each screen
                let n = self.monitors().len() + 1;
                let i = self.settings.at(S::Monitor).min(n - 1);
                self.settings.set(S::Monitor, ((i + if back { n - 1 } else { 1 }) % n) as f64);
            }
            Row::Set(s) => self.settings.cycle(s, back),
            Row::Key(a) => {
                // the row waits for its key: the first with the left button, the second with the right
                self.rebind = Some((a, back as usize));
                return;
            }
            Row::KeyDefaults => self.settings.default_binds(),
            // the search row (always the first) takes what is typed; the rows under it follow each key
            Row::Search => {
                self.edit = Some((0, self.key_query.clone()));
                return;
            }
            // a heading only names its group (no group folds since the settings screen, 2026-12-18)
            Row::Group(_) => return,
        }
        self.apply_settings(&before);
    }

    /// Does what a change of the settings from `before` needs, and keeps the file. A change that could lose the
    /// picture is kept only once the player says so (docs/design/settings.md): it goes back after 10 s.
    pub(crate) fn apply_settings(&mut self, before: &Settings) {
        self.streamer.set_detail(self.settings.get(S::Detail));
        hud::set_look(&self.settings);
        if [S::Vsync, S::LowLatency].iter().any(|s| self.settings.get(*s) != before.get(*s)) {
            self.apply_present();
        }
        if settings::RISKY.iter().any(|s| self.settings.get(*s) != before.get(*s)) {
            self.apply_display();
            // off screen there is no picture to lose; confirm=1 asks all the same, for scripted checks
            if self.onscreen || self.args.get("confirm", 0) == 1 {
                if self.revert.is_none() {
                    self.revert = Some((before.clone(), Instant::now() + Duration::from_secs(10)));
                }
                self.set_menu(Some(Menu::Confirm));
                return;
            }
        }
        if self.revert.is_none() {
            self.save_settings();
        }
    }

    /// The surface waits for the display, and for how many frames, as the settings say.
    pub(crate) fn apply_present(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else { return };
        gpu.config.present_mode = crate::gpu::present_mode(self.settings.at(S::Vsync), gpu.mailbox);
        gpu.config.desired_maximum_frame_latency = if self.settings.on(S::LowLatency) { 1 } else { 2 };
        gpu.surface.configure(&gpu.device, &gpu.config);
    }

    /// The display settings from before the change nobody kept.
    pub(crate) fn undo_display(&mut self) {
        let Some((old, _)) = self.revert.take() else { return };
        self.settings = old;
        self.apply_display();
        self.save_settings();
        self.set_menu(Some(Menu::Page(0)));
    }

    /// Longitude zero: the spawn's on the first body; on a moon, its planet-facing middle (-x, `engine::sky`).
    pub(crate) fn meridian(&self, body: usize) -> DVec3 {
        if body == 0 { self.world.bodies[0].spawn_point() - self.world.bodies[0].centre } else { -DVec3::X }
    }

    /// The chat's line for a new waypoint: where it is in numbers only in creative (ADR 0077).
    pub(crate) fn waypoint_line(&self, name: &str, rel: DVec3, body: usize) -> String {
        let on = &self.world.bodies[body].name;
        if self.creative { format!("{name} at {} on {on}", nav::geo_text(nav::geo(rel, self.meridian(body)))) } else { format!("{name} dropped on {on}") }
    }

    /// A new waypoint at `rel` from `body`'s centre, with the first free name and colour.
    pub(crate) fn drop_waypoint(&mut self, body: usize, rel: DVec3) {
        let name = nav::next_name(&self.waypoints);
        let line = self.waypoint_line(&name, rel, body);
        self.waypoints.push(nav::Waypoint::new(name, body, rel, nav::next_colour(&self.waypoints)));
        self.note(line);
        self.save_waypoints();
        // (all of them hidden by K, the new one would not be seen: bugs/2026-12-26_15-01-04)
        if !self.settings.on(S::Marks) {
            self.show_marks();
        }
    }

    /// How far a waypoint is from the player, its body where it is now; None on a body this world has not.
    pub(crate) fn waypoint_far(&self, p: &nav::Waypoint) -> Option<f64> {
        self.far_from(p.body, p.rel)
    }

    /// How far `rel` from body `body`'s centre is from the player.
    pub(crate) fn far_from(&self, body: usize, rel: DVec3) -> Option<f64> {
        let (w, me) = (&self.world, self.me.pos);
        (body < w.bodies.len()).then(|| {
            let (rot, off) = w.place(body, w.frame_at(me));
            (rot * rel + off).distance(me)
        })
    }

    /// The waypoint whose Hide/Show button in the list is under the pointer, the rows' boxes being `boxes`.
    fn side_under(&self, boxes: &[[f32; 4]]) -> Option<usize> {
        side_under(self.pointer, boxes, self.scroll, self.waypoints.len())
    }

    /// The line under a waypoint's page's title: where it is, in numbers only in creative (ADR 0077).
    pub(crate) fn waypoint_hint(&self, j: usize) -> String {
        let Some((p, far)) = self.waypoints.get(j).and_then(|p| Some((p, self.waypoint_far(p)?))) else { return String::new() };
        let at = if self.creative { format!(", {}", nav::geo_text(nav::geo(p.rel, self.meridian(p.body)))) } else { String::new() };
        let how = if self.edit.is_some() { "Enter or a click elsewhere keeps the name, Esc the old one." } else { "Click a row to change it." };
        format!("On {}, {} away{at}. {how}", self.world.bodies[p.body].name, nav::far_text(far))
    }

    /// Shows the waypoints in the world and on the compass, or hides them all; kept with the settings.
    pub(crate) fn show_marks(&mut self) {
        self.settings.set(S::Marks, !self.settings.on(S::Marks) as u8 as f64);
        self.save_settings();
    }

    /// Hides waypoint `k` everywhere, or shows it again; keeps it so.
    pub(crate) fn hide_waypoint(&mut self, k: usize) {
        if let Some(w) = self.waypoints.get_mut(k) {
            w.hidden = !w.hidden;
            self.audio.play("ui.click", None, 1.0, 1.0, false);
            self.save_waypoints();
        }
    }

    /// Where the open waypoint's page goes back to: the list it was opened from, else the map.
    pub(crate) fn waypoint_back(&self) -> Menu {
        if self.waypoint_from_list { Menu::Waypoints } else { Menu::Globe }
    }

    /// Keeps the waypoints in their file, when the world has one.
    pub(crate) fn save_waypoints(&mut self) {
        if let Some(f) = self.waypoint_file.clone() {
            if let Err(e) = write_over(&f, &(nav::text(&self.waypoints) + &nav::home_text(self.home))) {
                self.note(format!("the waypoints could not be saved to {f}: {e}"));
            }
        }
    }

    pub(crate) fn remove_waypoint(&mut self, k: usize) {
        if k < self.waypoints.len() {
            let w = self.waypoints.remove(k);
            // (the next one has its place in the list now)
            self.globe.picked = None;
            self.notice(engine::notice::Notice::new(engine::notice::Tone::Info, "waypoint", format!("{} removed", w.name), ""));
            self.save_waypoints();
        }
    }

    /// The key or button for the key row that waits for one; None clears it.
    pub(crate) fn bind_to(&mut self, b: Option<Bind>) {
        if let Some((a, slot)) = self.rebind.take() {
            self.settings.binds[a as usize][slot] = b;
            self.save_settings();
        }
    }

    /// A key or button went down or up: the inputs of the actions bound to it. A key held repeats nothing.
    /// `fire` false only holds the key down.
    pub(crate) fn bind_event(&mut self, b: Bind, down: bool, fire: bool) {
        let changed = if down { self.keys.insert(b) } else { self.keys.remove(&b) };
        if !changed || !fire {
            return;
        }
        for a in self.settings.acts_of(b).collect::<Vec<_>>() {
            let d = &settings::ACTS[a as usize];
            let input = if down { d.press } else { d.release };
            if !input.is_empty() {
                self.act(input);
            }
        }
    }

    /// Frames a second play is held to on screen (the settings' cap; in the background its own), None for no
    /// cap. Benchmarks and off-screen runs have none.
    pub(crate) fn cap_hz(&self) -> Option<f64> {
        if self.run != "play" || !self.onscreen {
            return None;
        }
        let refresh = self.gpu.as_ref()?.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).filter(|m| *m >= 10_000).map_or(60.0, |m| m as f64 / 1000.0);
        let cap = match self.settings.at(S::FrameCap) {
            0 => Some(refresh),
            1 => Some(refresh / 2.0),
            7 => None,
            _ => self.settings.name(S::FrameCap).parse().ok(),
        }
        .filter(|hz: &f64| *hz >= 1.0);
        if !self.focused && self.settings.at(S::BackCap) == 0 {
            return Some(cap.unwrap_or(30.0).min(30.0));
        }
        cap
    }

    /// The graphics rows the shaders read, a bit each (`g.opt.x`): sharp sun shadows, no reflections, flat
    /// block colours, no stars, the water's quality (2 bits). The defaults are 0, today's picture.
    pub(crate) fn gfx_bits(&self) -> u32 {
        crate::settings::gfx_bits(&self.settings)
    }

    /// The title menu's view (`title_pose`), drifting slowly around the line to the sun while the planet turns under it.
    pub(crate) fn title_view(&self, t: f64) -> Pose {
        let w = &self.world;
        let (c, r) = (w.bodies[0].centre, w.bodies[0].radius);
        let s = (w.from_inertial(0, w.sky.sun(w.time)) - c).normalize();
        title_pose(c, r, s, DQuat::from_axis_angle(s, t * 0.01) * s.any_orthonormal_vector(), crate::w() as f64 / crate::h().max(1) as f64)
    }

    /// The page the settings go back to: the title's in the title menu, else the pause menu.
    pub(crate) fn home(&self) -> Menu {
        if self.args.get("title", 0) == 1 { Menu::Title } else { Menu::Pause }
    }

    /// Closes this world (the local server saves as it stops) and starts the game again with `more` after
    /// play on screen: a fresh process per world, so nothing of the old one carries over.
    pub(crate) fn start_again(&mut self, more: Vec<String>) {
        if self.copy_waits() {
            return;
        }
        self.next = Some(self.again_args(more));
        self.finish();
    }

    /// The arguments `start_again` starts the game with.
    pub(crate) fn again_args(&self, more: Vec<String>) -> Vec<String> {
        let mut a: Vec<String> = TITLE_ARGS[..2].iter().map(|s| s.to_string()).collect();
        a[1] = format!("onscreen={}", self.args.get("onscreen", 0));
        // scripted checks keep their length and settings file in the next world too
        a.extend(["seconds", "settings"].iter().filter_map(|k| self.args.0.get(*k).map(|v| format!("{k}={v}"))));
        a.extend(more);
        a
    }

    /// A new world: its bodies baked here on a worker thread first when it is not kept yet (ADR 0043), the
    /// title screen drawing the bar, then the game starts again with `then`.
    pub(crate) fn bake_then(&mut self, then: Vec<String>) {
        if self.copy_waits() {
            return;
        }
        // the pre-bake of this very world goes on as its bake; of another, it stops (dropped)
        let pre = self.prebake.take();
        match world_bakes(&then) {
            Some((gen, todo)) if todo.iter().any(|(b, seed, k)| !b.file_at(*seed, *k, gen).exists()) => {
                if let Some(p) = pre.filter(|p| todo.first().is_some_and(|t| p.key == (t.1, t.2, gen))) {
                    self.loading = Some(p.adopt(self.again_args(then)));
                    return;
                }
                self.loading = Some(Loading::start(self.again_args(then), "Making the universe", move || {
                    drop(engine::bodies::get_all(todo, gen));
                    Ok(())
                }));
            }
            _ => self.start_again(then),
        }
    }

    /// Each frame: a finished bake or download restarts the game; a failed one says why. On the title's pages (or
    /// `prebake=1`; `prebake=0` never) with nothing loading, the New World seed is baked meanwhile (`Prebake`).
    pub(crate) fn poll_loading(&mut self) {
        self.poll_copying();
        // the worlds read since the start (`read_worlds`): the title's Continue
        if self.reading.as_ref().is_some_and(|r| r.is_finished()) {
            if let Some(Ok(w)) = self.reading.take().map(|r| r.join()) {
                (self.worlds, self.world_notes) = w;
            }
        }
        let title = matches!(self.menu, Some(Menu::Title | Menu::Worlds | Menu::NewWorld)) && self.next.is_none() && !self.done;
        // stopped by a seed typed (or being typed), another size, or its child failing; another size gets its own
        let typed = !self.new_world.seed.trim().is_empty() || matches!(self.edit, Some((NW_SEED, _)));
        let n = SIZES[self.new_world.size.min(SIZES.len() - 1)].0;
        if self.prebake.as_ref().is_some_and(|p| typed || p.key.1 != n || p.failed()) {
            self.prebake = None;
        }
        let want = self.args.get("prebake", self.args.get("onscreen", 0)) == 1 && self.prebake_tried != Some(self.new_world.size);
        if title && want && !typed && self.prebake.is_none() && self.loading.is_none() {
            self.prebake_tried = Some(self.new_world.size);
            self.prebake = Prebake::start(new_world_args(&NewWorld { size: self.new_world.size, ..NewWorld::default() }, clock_seed(), |_| false));
        }
        if !self.loading.as_ref().is_some_and(|l| l.work.is_finished()) {
            return;
        }
        let l = self.loading.take().unwrap();
        match l.work.join() {
            Ok(Ok(())) => {
                self.next = Some(l.then);
                self.finish();
            }
            Ok(Err(e)) => {
                self.title_note = Some(e.clone());
                self.note(e);
            }
            Err(_) => self.note("the world could not be made (see the log)".into()),
        }
    }

    /// Opens a menu page or closes the menu: the pointer is free while it is open.
    pub(crate) fn set_menu(&mut self, m: Option<Menu>) {
        let m = kept_page(self.dead.is_some(), self.reconnect.is_some(), m);
        if m == Some(Menu::Notes) && m != self.menu {
            self.notes.sort();
        }
        if m == Some(Menu::Waypoints) && m != self.menu {
            // sorted as the page opens, not while it is open: a row does not move from under the pointer
            let far: Vec<f64> = self.waypoints.iter().map(|p| self.waypoint_far(p).unwrap_or(f64::INFINITY)).collect();
            self.waypoints = nav::nearest_first(&far).into_iter().map(|k| self.waypoints[k].clone()).collect();
            // (the map's picked one is an index, and the order just changed)
            self.globe.picked = None;
        }
        if m != self.menu {
            // a press held in the inventory ends with it, as the journal's map held
            (self.inv_drag, self.inv_sweep) = (None, None);
            self.book.drag = None;
            // the inventory and the block windows open and close with a swish (2026-11-28)
            match (self.menu == Some(Menu::Inventory), m == Some(Menu::Inventory)) {
                (false, true) => _ = self.audio.play("ui.open", None, 1.0, 1.0, false),
                (true, false) => _ = self.audio.play("ui.close", None, 1.0, 1.0, false),
                _ => {}
            }
            self.scroll = 0;
            // the viewer shares this with creative's grid: a block's window opened after scrolling there began
            // rows down its list (ADR 0143's review)
            (self.inv_scroll, self.dock_scroll) = (0, 0);
            self.menu_since = Instant::now();
            self.key_query.clear();
            self.edit = None;
        }
        (self.sel, self.rebind) = (None, None);
        // a screen's panel closing stops its readings ([draft])
        if self.menu == Some(Menu::Screen) && m != Some(Menu::Screen) {
            self.link.send(ToServer::Close);
            self.screen = None;
        }
        // (a switch's page closing: the server tells of it no more)
        if self.menu == Some(Menu::Signal) && m != Some(Menu::Signal) {
            self.link.send(ToServer::Close);
        }
        // Inventory closing puts the crafting grid away on the server and closes a workbench (draft ADR crafting-grid).
        if self.menu == Some(Menu::Inventory) && m != Some(Menu::Inventory) {
            // (a name being typed is given before the chest is shut)
            self.chest_named();
            self.link.send(ToServer::Close);
            // (what a fire tool then finds in it: `play::strikes`)
            self.fire_seen = self.furnace.take().or(self.fire_seen.take());
            (self.bench, self.furnace, self.chest, self.store, self.lack) = (None, None, None, None, Vec::new());
            self.store_aboard = None;
            self.cutter = None;
            self.recipe_view.close();
        }
        // (what a search takes ends with its page)
        self.search_on &= m == self.menu;
        // F1's console types a command line, the chat's (bugs/2026-11-28_22-34-37); the title has no world to send it to
        if m != self.menu && (m == Some(Menu::Console) || self.menu == Some(Menu::Console)) {
            self.typing = (m == Some(Menu::Console) && self.home() != Menu::Title).then(String::new);
            (self.recall, self.pick, self.chat_scroll) = (None, None, 0);
        }
        self.menu = m;
        (self.held, self.dig_on, self.mouse, self.globe.drag) = (None, None, (0.0, 0.0), None);
        // (a page takes the button's release: a ship's block dug by hand went on being dug after it closed)
        if m.is_some() {
            self.hands_off();
        }
        self.keys.clear();
        self.zoomed &= self.settings.at(S::ZoomMode) == 1;
        // (set again on every page change, as before: a window may have lost its hold)
        self.cursor_free = None;
        self.sync_cursor();
    }

    /// The pointer free and shown over a menu, over the report's form and while the chat is open
    /// (bugs/2026-11-25_19-51-24: to scroll and click its lines), else held in the window and hidden; asked every frame, it acts on a change only.
    pub(crate) fn sync_cursor(&mut self) {
        let free = self.menu.is_some() || self.typing.is_some() || self.bug.is_some() || self.watched_id().is_some();
        if !self.onscreen || self.cursor_free == Some(free) {
            return;
        }
        let Some(gpu) = self.gpu.as_ref() else { return };
        let win = &gpu.window;
        if free {
            let _ = win.set_cursor_grab(CursorGrabMode::None);
        } else {
            let _ = win.set_cursor_grab(CursorGrabMode::Confined).or_else(|_| win.set_cursor_grab(CursorGrabMode::Locked));
        }
        win.set_cursor_visible(free);
        self.cursor_free = Some(free);
    }

    /// The window as the settings say: fullscreen at the screen's size, or a window of the chosen size.
    pub(crate) fn apply_display(&mut self) {
        if !self.onscreen {
            self.resize(self.settings.get(S::Width) as u32, self.settings.get(S::Height) as u32);
            return;
        }
        let win = self.gpu.as_ref().unwrap().window.clone();
        let mon = self.monitor();
        let (fs, (nw, nh)) = fullscreen(&self.settings, mon.clone());
        let windowed = fs.is_none();
        win.set_fullscreen(fs);
        win.set_decorations(windowed);
        win.set_resizable(windowed);
        if windowed {
            // a window moves to the settings' monitor when it is on another
            if let Some(m) = mon.filter(|m| self.settings.at(S::Monitor) > 0 && Some(m) != win.current_monitor().as_ref()) {
                win.set_outer_position(m.position());
            }
            let _ = win.request_inner_size(winit::dpi::PhysicalSize::new(nw, nh));
        }
        self.resize(nw, nh);
    }

    /// A new render size remakes the surface, depth buffer, capture buffer and bounce-light targets.
    pub(crate) fn resize(&mut self, nw: u32, nh: u32) {
        if nw == 0 || nh == 0 || (nw, nh) == (w(), h()) {
            return; // minimised, or no change
        }
        let ui = self.ui();
        SIZE.store((nw as u64) << 32 | nh as u64, Ordering::Relaxed);
        // the pointer is kept in the UI's pixels: it stays over the same window pixel at the new scale
        let k = ui / self.ui();
        self.pointer = (self.pointer.0 * k, self.pointer.1 * k);
        // and a guide's drag, kept in the same pixels (the review: the camera jumped once)
        if let Some(d) = self.guide.open.as_mut().and_then(|o| o.drag.as_mut()) {
            *d = (d.0 * k, d.1 * k);
        }
        if let Some(d) = self.globe.drag.as_mut() {
            d.0 = (d.0 .0 * k, d.0 .1 * k);
        }
        let gpu = self.gpu.as_mut().unwrap();
        (gpu.config.width, gpu.config.height) = (nw, nh);
        gpu.surface.configure(&gpu.device, &gpu.config);
        if gpu.capture.is_some() {
            gpu.capture = Some(capture_buf(&gpu.device));
        }
        self.scene_targets();
    }

    /// Scene targets remade at the new size or scale (ADR 0272): depth, bounce-light and upscale.
    pub(crate) fn scene_targets(&mut self) {
        let t0 = std::time::Instant::now();
        let gpu = self.gpu.as_mut().unwrap();
        gpu.depth = depth_view(&gpu.device);
        gpu.sea_cull.resize(&gpu.device, &gpu.indirect, &gpu.depth);
        gpu.sk_buf = crate::gpu::sk_buffer(&gpu.device);
        gpu.sk_asks = crate::gpu::sk_asks(&gpu.device);
        gpu.grown = true;
        gpu.up = crate::upscale::Upscale::new(&gpu.maker, gpu.config.format, gpu.pipes.as_ref());
        let rt = self.rt.as_ref().unwrap();
        let mut gi = gi::Gi::new(&gpu.maker, &gpu.shader, gpu.shared(&rt.tlas), (&gpu.sky_view, &gpu.sky_samp, &gpu.cloud_noise), &gpu.air, gpu.config.format, sw(), sh(), gpu.pipes.as_ref(), &gpu.bgl);
        gi.set_rebuild(&gpu.maker, &gpu.queue, &gpu.depth, gpu.up.as_ref(), &gpu.fsr, &gpu.dlss, gpu.pipes.as_ref());
        self.gi = Some(gi);
        eprintln!("[technoape] the render size is {}x{}, the scene {}x{} (made in {:.1} ms)", w(), h(), sw(), sh(), t0.elapsed().as_secs_f64() * 1000.0);
    }
}


/// A seed from the clock, for a new world none was typed for.
fn clock_seed() -> i32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() as i32 & 0x3fff_ffff)
}

/// Title pre-bake (the overseer's idea, 2026-11-29): while its pages are open, the New World seed is baked by a child
/// process (`bake_only=1`, below-normal priority) into saves/bakes/. Create World on that seed and size adopts it
/// part-way (`adopt`) or finds it kept; any other world or size, or a game starting, kills it. (A process, not a
/// thread: builds abort on panic.)
pub(crate) struct Prebake {
    /// (seed, planet columns, generation)
    pub(crate) key: (i32, i32, u8),
    progress: Arc<engine::bake::Progress>,
    child: Arc<std::sync::Mutex<std::process::Child>>,
    work: Option<std::thread::JoinHandle<Result<(), String>>>,
}

impl Prebake {
    /// Starts the bake of the new world `args` (`new_world_args`); None if every body is kept or the child won't start.
    fn start(args: Vec<String>) -> Option<Prebake> {
        let (gen, todo) = world_bakes(&args)?;
        let key = todo.first().map(|t| (t.1, t.2, gen))?;
        if todo.iter().all(|(b, seed, k)| b.file_at(*seed, *k, gen).exists()) {
            return None;
        }
        clear_tmps(std::path::Path::new(engine::bake::DIR), sys::alive);
        let mut cmd = std::process::Command::new(std::env::current_exe().ok()?);
        // (its stdin is this process's to hold: when this one goes, however, the child reads its end and stops)
        cmd.args(&args).arg("bake_only=1").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // BELOW_NORMAL_PRIORITY_CLASS: every thread of it, the moons' too
            cmd.creation_flags(0x4000);
        }
        let mut child = cmd.spawn().map_err(|e| eprintln!("[technoape] the pre-bake did not start: {e}")).ok()?;
        let out = child.stdout.take()?;
        let child = Arc::new(std::sync::Mutex::new(child));
        let progress = Arc::new(engine::bake::Progress::default());
        let (p, c) = (progress.clone(), child.clone());
        let work = std::thread::spawn(move || {
            use std::io::BufRead;
            // its lines: "<fraction>\t<stage>"; a stage's name kept once (a bake has 15)
            let mut names: Vec<&'static str> = Vec::new();
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                let Some((f, stage)) = line.split_once('\t') else { continue };
                let name = match names.iter().find(|n| **n == stage) {
                    Some(n) => *n,
                    None => {
                        names.push(Box::leak(stage.to_string().into_boxed_str()));
                        names[names.len() - 1]
                    }
                };
                p.set(name, f.parse().unwrap_or(0.0));
            }
            let done = c.lock().unwrap().wait().map_err(|e| e.to_string())?;
            if done.success() { Ok(()) } else { Err(format!("the world could not be made ({done})")) }
        });
        Some(Prebake { key, progress, child, work: Some(work) })
    }
    /// Its child ended short of the bake's end (it failed, or was killed from outside).
    fn failed(&self) -> bool {
        self.work.as_ref().is_some_and(|w| w.is_finished()) && self.progress.get().1 < 1.0
    }
    /// The New World page's seed row with none typed: the seed offered and how far it is made.
    fn offer(&self) -> String {
        if self.work.as_ref().is_some_and(|w| w.is_finished()) && self.progress.get().1 >= 1.0 {
            format!("{} (random, made: click to type another)", self.key.0)
        } else {
            format!("{} (random, being made {:.0} %: click to type another)", self.key.0, self.progress.get().1 * 100.0)
        }
    }
    /// Its bake as the world's (`App::bake_then`).
    fn adopt(mut self, then: Vec<String>) -> Loading {
        let work = self.work.take().expect("adopted once");
        Loading { progress: self.progress.clone(), work, then, what: "Making the universe" }
    }
}

impl Drop for Prebake {
    fn drop(&mut self) {
        // (held by the reader's `wait` only once the child closed its output: it is ending then anyway)
        if let (Some(_), Ok(mut c)) = (&self.work, self.child.try_lock()) {
            let _ = c.kill();
        }
    }
}

/// Deletes the temporary files a bake killed part-way left in `dir` (`<map>.<pid>.tmp`, `bake::write`) whose process
/// is not `alive`; how many.
fn clear_tmps(dir: &std::path::Path, alive: impl Fn(u32) -> bool) -> usize {
    let Ok(files) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for f in files.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        // (only a bake's: a map's name, then the pid)
        let Some(pid) = name.strip_suffix(".tmp").and_then(|r| r.rsplit_once('.')).filter(|(m, _)| m.starts_with("seed-")).and_then(|(_, p)| p.parse::<u32>().ok()) else { continue };
        if !alive(pid) && std::fs::remove_file(f.path()).is_ok() {
            n += 1;
        }
    }
    n
}

/// A bake killed part-way leaves its `<map>.<pid>.tmp`: the next pre-bake's start deletes those whose process is
/// gone, and keeps a live one's and every map.
#[test]
fn a_killed_bakes_temporary_files_are_cleared_and_a_live_ones_kept() {
    let dir = std::env::temp_dir().join(format!("technoape-tmps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let names = ["seed-1-planet-768-v15.111.tmp", "seed-1-planet-192-v102.222.tmp", "seed-1-planet-768-v15.map", "notes.tmp"];
    for n in names {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    assert_eq!(clear_tmps(&dir, |pid| pid == 222), 1);
    let left: Vec<bool> = names.iter().map(|n| dir.join(n).exists()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(left, [false, true, true, true], "the dead one's gone; a live one's, a map and a file of no bake's kept");
    assert!(sys::alive(std::process::id()) && !sys::alive(0xFFFF_FFF0), "this process lives, no process has that id");
}

/// A pre-bake's one bar from its two parts: the maps' bake, `MAPS` of it (some 28 s of the 8 km world's 38), then the world
/// built once on them (its caves' walk).
fn prebake_bar(maps: (&'static str, f32), world: (&'static str, f32)) -> (&'static str, f32) {
    const MAPS: f32 = 0.75;
    (if world.1 > 0.0 { world.0 } else { maps.0 }, MAPS * maps.1 + (1.0 - MAPS) * world.1)
}

#[test]
fn a_pre_bakes_bar_runs_through_its_maps_and_then_its_caves() {
    let at = |maps: f32, world: f32| prebake_bar(("biomes", maps), ("the caves", world));
    assert_eq!(at(0.5, 0.0), ("biomes", 0.375));
    assert_eq!(at(1.0, 0.0), ("biomes", 0.75), "the maps done, the caves still to walk: not yet made");
    assert_eq!(at(1.0, 0.5).0, "the caves");
    assert!(at(1.0, 0.5).1 > 0.75 && at(1.0, 1.0).1 == 1.0);
}

/// `bake_only=1` (the title's pre-bake, `Prebake`): the bodies of the new world the other arguments name, baked and
/// kept, then its caves walked and kept, the progress a line "<fraction>\t<stage>" on stdout as it moves; the exit code.
pub fn bake_only(args: &[String]) -> i32 {
    let Some((gen, todo)) = world_bakes(args) else { return 2 };
    let (p, world) = (Arc::new(engine::bake::Progress::default()), Arc::new(engine::bake::Progress::default()));
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (q, qw, d) = (p.clone(), world.clone(), done.clone());
    // the title gone (its end of stdin closed, however it went): this bake is no one's
    std::thread::spawn(|| {
        use std::io::Read;
        let _ = std::io::stdin().read(&mut [0u8; 1]);
        std::process::exit(1);
    });
    let tell = std::thread::spawn(move || {
        use std::io::Write;
        let mut last = ("", -1.0);
        while !d.load(std::sync::atomic::Ordering::Relaxed) {
            let now = prebake_bar(q.get(), qw.get());
            if now != last {
                last = now;
                // (the title gone: its pipe closed, so this bake is no one's)
                if writeln!(std::io::stdout(), "{}\t{}", now.1, now.0).is_err() {
                    std::process::exit(1);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    });
    engine::bake::reporting(p.clone(), || drop(engine::bodies::get_all(todo, gen)));
    // the world built once as a new game's load builds it (`Server::baked_warp`) and let go: its caves' walk, most of
    // a first load, is kept beside the maps (`caves::make_cached`), so the load after Create World reads them
    let num = |k: &str| args.iter().find_map(|a| a.strip_prefix(k)?.strip_prefix('=')?.parse::<i32>().ok());
    if let (Some(seed), Some(n), false) = (num("seed"), num("planet"), matches!(gen, engine::world::FLAT | engine::world::CITY)) {
        let moon = num("moon").unwrap_or(engine::bodies::moon_columns(n));
        engine::bake::reporting(world.clone(), || drop(engine::world::World::baked_lazy(n, moon, seed, 0.0, gen, true)));
    } else {
        world.set("done", 1.0);
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = tell.join();
    println!("1\tdone");
    0
}

/// A bake or a map's download under way on a worker thread, and what the game starts again with after it.
pub(crate) struct Loading {
    pub(crate) progress: Arc<engine::bake::Progress>,
    pub(crate) work: std::thread::JoinHandle<Result<(), String>>,
    /// The game's arguments once it is done.
    pub(crate) then: Vec<String>,
    /// What the bar says it is for.
    pub(crate) what: &'static str,
}

impl Loading {
    pub(crate) fn start(then: Vec<String>, what: &'static str, f: impl FnOnce() -> Result<(), String> + Send + 'static) -> Loading {
        let progress = Arc::new(engine::bake::Progress::default());
        let p = progress.clone();
        let work = std::thread::spawn(move || {
            // below the frame thread, as the workers are (ADR 0012)
            sys::below_normal();
            engine::bake::reporting(p, f)
        });
        Loading { progress, work, then, what }
    }

    /// join=host:port on the title screen: the server's map is fetched here (a connect= run that lacked it
    /// started the title for this), then the game joins with `then` (`joined_args`).
    pub(crate) fn join(addr: String, name: String, then: Vec<String>) -> Loading {
        Loading::start(then, "Joining the server", move || {
            engine::bake::report("connecting", 0.0);
            let mut link: Link<ToServer, ToClient> = net::join(std::net::TcpStream::connect(&addr).map_err(|e| format!("{addr}: {e}"))?).map_err(|e| format!("{addr}: {e}"))?;
            link.send(ToServer::hello(name));
            // (a server whose rows were reloaded sends them first, ADR 0134: the joining run takes them)
            let mut first = link.rx.recv_timeout(Duration::from_secs(10));
            if let Ok(ToClient::Defs { .. }) = first {
                first = link.rx.recv_timeout(Duration::from_secs(10));
            }
            match first {
                Ok(ToClient::Welcome { version, .. }) if version != net::PROTOCOL => Err(net::other_version(version, net::PROTOCOL).unwrap_or_default()),
                Ok(ToClient::Welcome { seed, bodies, gen, .. }) if bodies.first().is_some_and(|b| b.1.is_some()) => {
                    // (a world no longer played, or newer than this build, before any map: `file_at` has no version for it)
                    engine::world::known_generation(gen)?;
                    engine::bake::report(engine::net::DOWNLOAD, 0.0);
                    // (a map that could not be written would send the joining run back here, round and round)
                    let mut files = Vec::new();
                    for (i, (&(n, h), row)) in bodies.iter().zip(engine::bodies::BODIES.iter()).enumerate() {
                        let (Some(h), Some(b)) = (h.filter(|h| *h != engine::world::UNMADE), &row.bake) else { continue };
                        engine::net::fetch_map(&mut link, i, seed, n, h)?;
                        // (kept under its generation's version: an older world's map is not today's file)
                        files.push(b.file_at(seed, n, gen));
                    }
                    match files.iter().find(|f| !f.exists()) {
                        Some(f) => Err(format!("the server's map could not be kept in {}", f.display())),
                        None => Ok(()),
                    }
                }
                Ok(ToClient::Welcome { .. }) => Ok(()),
                other => Err(format!("{addr}: no welcome from the server ({other:?})")),
            }
        })
    }
}

/// Joining a server of a world no longer played (ADR 0470: an older build's, generation 26) says so before any map is
/// fetched; `file_at` has no version for it.
#[test]
fn joining_a_world_of_a_dropped_generation_is_refused_with_words() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let link: Link<ToClient, ToServer> = net::tcp(l.accept().unwrap().0).unwrap();
        let _hello = link.rx.recv_timeout(Duration::from_secs(5));
        let bodies = vec![(256, Some(0x5eed)), (64, None)];
        link.send(ToClient::Welcome { version: net::PROTOCOL, id: 1, seed: 3, bodies, blocks: engine::blocks::BLOCKS.hash, items: engine::items::ITEMS.hash, gen: engine::world::OLDEST - 1 });
        // (held open until the client hangs up or asks a map)
        let _ = link.rx.recv_timeout(Duration::from_secs(5));
    });
    let got = Loading::join(addr, "ape".into(), Vec::new()).work.join().expect("no panic");
    server.join().unwrap();
    assert_eq!(got, Err(format!("made by an older build: generation {} is no longer played", engine::world::OLDEST - 1)));
}

#[test]
fn the_title_stands_on_the_small_planet() {
    // a first start bakes the title's world behind the loading screen: the 500 m planet in seconds, not the 8 km one
    // in minutes (2026-11-28); a world started from the title does not take it along (`again_args`)
    assert!(TITLE_ARGS.contains(&"planet=768"));
    assert!(!TITLE_ARGS[..2].iter().any(|a| a.starts_with("planet=")));
}

impl App {
    /// Whether the lost server is no longer tried by itself.
    fn gave_up(&self) -> bool {
        self.reconnect.as_ref().is_some_and(|r| r.0.gave_up)
    }
}

/// The page a change of menu to `to` really opens. The death screen stays while the player is dead, and "Connection
/// lost" while a server is tried again, whatever asks for another page: a display change nobody kept goes back after
/// 10 s, a drone's or the console's page closes by itself, and any of them left a dead player with no way to respawn.
pub(crate) fn kept_page(dead: bool, lost: bool, to: Option<Menu>) -> Option<Menu> {
    if lost {
        // (the console may be read over it, and closes back onto it)
        Some(if to == Some(Menu::Console) { Menu::Console } else { Menu::Lost })
    } else if dead {
        Some(Menu::Dead)
    } else {
        to
    }
}

/// Whether the left and right arrows act on a page's row: only on one with a value to step through. A row that does
/// something (all keys back to the defaults, a key waiting for its new one) takes Enter or a click.
fn arrows_turn(r: Row) -> bool {
    matches!(r, Row::Set(_) | Row::Resolution | Row::Preset)
}

/// A key that acts once each time it is pressed, however long it is held: it opens and closes pages, and its repeats
/// would shut the page it opened, open it again and so on.
pub(crate) fn once(code: KeyCode) -> bool {
    matches!(code, KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::F3 | KeyCode::F7 | KeyCode::F9 | KeyCode::F10)
}

#[test]
fn nothing_takes_the_death_screen_or_a_lost_connection_away() {
    assert_eq!(kept_page(false, true, Some(Menu::Console)), Some(Menu::Console), "why the server went is read there");
    for to in [None, Some(Menu::Page(0)), Some(Menu::Pause), Some(Menu::Inventory)] {
        assert_eq!(kept_page(true, false, to), Some(Menu::Dead), "dead, asked for {to:?}");
        assert_eq!(kept_page(false, true, to), Some(Menu::Lost), "no server, asked for {to:?}");
        assert_eq!(kept_page(false, false, to), to);
    }
    assert_eq!(kept_page(true, true, Some(Menu::Lost)), Some(Menu::Lost), "a dead player's server is lost: that is said");
}

#[test]
fn the_arrows_only_turn_a_rows_value() {
    use crate::settings::Act;
    for r in [Row::Set(S::Vsync), Row::Resolution, Row::Preset] {
        assert!(arrows_turn(r), "{r:?}");
    }
    for r in [Row::KeyDefaults, Row::Key(Act::Jump), Row::AutoPreset, Row::Search, Row::Group("Moving")] {
        assert!(!arrows_turn(r), "{r:?}: an arrow must not press it");
    }
}

#[test]
fn a_key_that_opens_and_closes_a_page_acts_once_however_long_it_is_held() {
    for c in [KeyCode::Escape, KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::F3, KeyCode::F9, KeyCode::F10] {
        assert!(once(c), "{c:?}");
    }
    for c in [KeyCode::ArrowDown, KeyCode::Backspace, KeyCode::KeyW, KeyCode::Delete] {
        assert!(!once(c), "{c:?} repeats");
    }
}
