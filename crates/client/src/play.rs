//! run=play: building, digging and the bucket, `acts=` scripted input, chat and commands, F3 and F9, reconciling with the server (ADR 0025 L: moved out of main.rs).
use super::*;

/// Seconds a heartbeat, as `heartbeat`'s loop in data/sounds.toml: the hurt screen edge beats with it.
pub(crate) const HEART_S: f32 = 0.9;

/// F10 playtest rows (ADR 0202): a name and its sight, found in the world's orbits (`sights::find`): the clock goes to
/// that moment and the player to a place it is seen from, looking at it. No annular eclipse row: from no ground on
/// Terra does Luna look smaller than Sol (sights.rs test).
pub(crate) const PLAYTEST: &[(&str, sights::Event)] = {
    use sights::{Cover::*, Event::*};
    &[
        ("Total eclipse of the sun, from Terra", Solar { body: 0, kind: Total }),
        ("Partial eclipse of the sun, from Terra", Solar { body: 0, kind: Partial }),
        ("Total eclipse of Luna: wholly in Terra's shadow", Lunar { kind: Total }),
        ("Partial eclipse of Luna: in part in the shadow", Lunar { kind: Partial }),
        ("From Luna: Terra in front of the sun", FromMoon),
        ("At the gas giant: its moon in front of the sun", Solar { body: GIANT, kind: Total }),
        ("Luna new", Phase(0)),
        ("Luna a waxing crescent", Phase(1)),
        ("Luna at first quarter", Phase(2)),
        ("Luna waxing gibbous", Phase(3)),
        ("Luna full", Phase(4)),
        ("Luna waning gibbous", Phase(5)),
        ("Luna at last quarter", Phase(6)),
        ("Luna a waning crescent", Phase(7)),
        ("A comet, the next bright one", Comet),
        ("A night of shooting stars", Shower),
    ]
};

/// The playtest menu's row after the sky's sights (bugs/2026-11-29_15-27-54: "I cannot even see it arrive on the
/// moon"; the small one 60 m ahead gone, ADR 0338): 6 m of iron, slow, watched from the side of its
/// path, so it is seen crossing the sky to its strike (`acts="4:playtest:14"`, `run=impact`).
pub(crate) const BIG_METEOR_ROW: &str = "Big meteorite: watched from 300 m off its path";
/// The row after it (ADR 0338): the planet destroyer, past this body's binding energy (`/meteor ahead destroyer`),
/// its surface melted; watched from ten times as far (`run=impact destroyer=1`).
pub(crate) const DESTROYER_ROW: &str = "Planet destroyer: melts the world you stand on";
/// How much further than the big meteorite's the planet destroyer is watched from (`side_view`): 3 km off its
/// path, 1.2 km over its strike, out of its crater (1.2 km from its middle on the 8 km planet), its fire front to come.
const DESTROYER_FAR: f64 = 10.0;
/// How far from a machine's interface its plan still shows with a piece of it in hand, m.
const PLAN_M: f64 = 16.0;
/// The big one: size m, speed m/s, degrees over the ground (`/meteor`'s own arguments).
pub(crate) const BIG_METEOR: (f64, f64, f64) = (6.0, 400.0, 20.0);

/// The playtest menu's rows after the meteorite: a name and the chat command it runs (the server's own replies say
/// what came of it; the eruption's names the crater, a click on it goes there).
pub(crate) const COMMAND_ROWS: &[(&str, &str)] = &[
    ("Volcano: the nearest live one erupts now", "/erupt"),
    ("Weather: clear", "/weather clear"),
    ("Weather: cloudy", "/weather cloudy"),
    ("Weather: rain", "/weather rain"),
    ("Weather: storm", "/weather storm"),
    ("Weather: snow", "/weather snow"),
    ("Weather: the air's own again", "/weather auto"),
    ("Sea: it rises 3 m", "/sea 3"),
    ("Sea: back to where it stood", "/sea 0"),
    ("Dust: the sky over you goes dark", "/dust 1e7"),
    ("Fire: what burns within 8 m is set alight", "/ignite 8"),
    ("Give: dev laser", "/give dev laser 1"),
    ("Give: dev heat gun", "/give dev heat gun 1"),
    ("Give: space suit", "/give space suit 1"),
    ("Give: lunar armour", "/give lunar armour 1"),
    ("Give: oxygen tank", "/give oxygen tank 1"),
    ("Give: portable boiler", "/give portable boiler 1"),
    ("Give: steel boiler interface", "/give steel boiler interface 1"),
    ("Give: step gear", "/give step gear 4"),
    ("Give: clutch", "/give clutch 2"),
    ("Give: flywheel", "/give flywheel 1"),
    ("Give: conveyors", "/give conveyor 16"),
    ("Give: prospecting drill", "/give prospecting drill 1"),
    ("Give: steel drill bits", "/give steel drill bit 4"),
    ("Give: rails", "/give rail 64"),
    ("Give: driven rails", "/give driven rail 16"),
    ("Give: minecart", "/give minecart 1"),
    ("Give: ore cart", "/give ore cart 1"),
    ("Give: dynamo", "/give dynamo 1"),
    ("Give: copper cables", "/give copper cable 32"),
    ("Give: electric lamps", "/give electric lamp 8"),
    ("Give: vacuum pump", "/give vacuum pump 1"),
    ("Give: open tubes", "/give open tube 8"),
    ("Give: boiler casings", "/give boiler casing 26"),
    ("Give: safety valve", "/give safety valve 1"),
    ("Give: pump", "/give pump 1"),
    ("Go to Luna (survival: space suit on first)", "/goto luna"),
    ("Go to Mars (survival: space suit on first)", "/goto mars"),
    ("Give: hard suit", "/give hard suit 1"),
    ("Go to Venus (survival: hard suit on first)", "/goto venus"),
    ("Go to Mercury (survival: space suit on first)", "/goto mercury"),
    ("Go home to the spawn", "/goto home"),
];

/// The playtest menu's first rows ([draft]): a start of `data/starts.toml` each, `/start` run by a click.
pub(crate) fn start_rows() -> impl Iterator<Item = String> {
    engine::starts::STARTS.iter().map(|s| format!("Start: {}", s.title))
}

/// Stands for the first gas body in `PLAYTEST` (the rows are made before the world is): `playtest` looks it up.
pub(crate) const GIANT: usize = usize::MAX;

/// What the look-at panel shows (draft 2026-11-24, "Felt temperature"): its target, the name and the note under it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Looked {
    pub(crate) what: edit::Look,
    pub(crate) name: String,
    pub(crate) note: String,
    /// A pick-up or plant aimed at (bugs/2026-11-28_22-26-44): the item it gives, drawn as that item's look.
    pub(crate) item: Option<u16>,
    /// The model a thing aimed at is drawn by, when it has its own (reeds, flowers, wild crops): the panel shows its
    /// picture, not its item's block (bugs/2026-12-06_15-01-30).
    pub(crate) model: Option<String>,
}

/// Seconds between two workings-out of the felt temperature and the look-at panel's lines (sooner when the aimed
/// cell or its block changes).
pub(crate) const SENSE_S: f64 = 0.25;

/// What the eye senses (draft 2026-11-24, "Felt temperature"): the felt temperature's rays, marched a few a frame
/// (`World::march`), the last whole set, the value worked out from it, and the look-at panel's lines.
#[derive(Default)]
pub(crate) struct Sensed {
    /// The set being marched, and where it began.
    rays: Option<(DVec3, engine::world::Rays)>,
    /// The last whole set, and where it began.
    done: Option<(DVec3, engine::world::Rays)>,
    pub(crate) felt: Option<engine::world::Felt>,
    pub(crate) looked: Option<Looked>,
    /// When the value and the lines were made, and for which aimed cell and its block.
    pub(crate) at: Option<(Instant, (Option<(Block, u16)>, Option<(Block, usize)>, Option<(Block, u16, u16)>))>,
    /// The eye and where it looks, every frame of every run: the run's last line works its felt temperature and
    /// lines out from it once.
    pub(crate) eye: Option<(DVec3, DVec3)>,
    /// The cable cell the server was last told this player looks at (`ToServer::Look`, ADR 0443).
    pub(crate) cable: Option<Block>,
    /// The pole line it was last told ([draft], `ToServer::LookSpan`): `cable` is then its first pole.
    pub(crate) span: Option<(Block, Block)>,
}

/// Where the felt temperature is taken for an eye at `eye`, `eye_h` over the feet (`App::eye_h`: crouched, seated, lying):
/// `world::FELT_AT` over the feet (ADR 0471), as the server takes it.
fn felt_point(w: &World, eye: DVec3, eye_h: f64) -> DVec3 {
    eye - engine::phys::up(w, eye) * (eye_h - engine::world::FELT_AT)
}

/// A set of rays begun farther than this from the eye, m, is begun again; a whole set from farther than `FORGET_M`
/// is forgotten (a teleport: the air's alone until a set is whole).
const RESTART_M: f64 = 8.0;
const FORGET_M: f64 = 32.0;

/// A block this hot or hotter, or freezing, tells its heat on the look-at panel, °C.
const HOT_TO_TOUCH: f64 = 50.0;
const FREEZING: f64 = 0.0;

/// The name of the item block `m` was placed from, or of the one a turned twin is like.
fn placed_as(m: u16) -> String {
    BLOCKS.get(edit::turned_of(m)).and_then(|d| BLOCKS.get(d.alike.unwrap_or(d.id))).map_or("?".to_string(), |d| d.name.clone())
}

/// The look-at panel's lines for pole line `(a, b)` ([draft]): what the server read of its span (`ToServer::LookSpan`) and its
/// metres.
fn line_looked(w: &World, (a, b): (Block, Block)) -> Looked {
    let m = w.block_centre(a).distance(w.block_centre(b));
    let read = w.told_cable.filter(|c| c.0 == a).map_or(String::new(), |t| format!("Flow {:.0}/{:.0} W, Loss {:.0} W, ", t.1, t.2, t.3));
    let note = format!("{read}{m:.0} m");
    Looked { what: edit::Look::Block(a), name: "Power line".into(), note, item: None, model: None }
}

/// Look-at lines for target `look` (`live`: the weather's air at the eye): a block's name, temperature, hardness, the
/// tool it wants; a fluid's name (sea water by its salt), temperature and depth.
pub(crate) fn looked(w: &World, look: edit::Look, live: Option<f64>) -> Looked {
    // Snow, ice or rock in eighths on the aimed block or fluid cell (ADR 0189): named first; how deep it lies one sees.
    let (b, on) = match look {
        edit::Look::Block(b) => (b, 1),
        edit::Look::Fluid(b, _) => (b, 0),
    };
    if let Some(s) = w.snow.seen.get(&World::col(b)).filter(|s| s.z == b.pos.z + on) {
        let name = BLOCKS.get(s.block).map_or("?".to_string(), |d| capital(&d.name));
        return Looked { what: look, name, note: String::new(), item: None, model: None };
    }
    match look {
        edit::Look::Block(b) => {
            // (any cell of a steel boiler is the boiler, but its generator, which tells its own power, ADR 0434)
            let m = w.block(b);
            let generator = engine::power::MACHINES.of(m).is_some_and(|p| matches!(p.kind, engine::power::Kind::Dynamo { .. }));
            let b = if generator { b } else { engine::multiblocks::of(w, b).unwrap_or(b) };
            let m = w.block(b);
            let Some(_) = BLOCKS.get(m) else { return Looked { what: look, name: "?".into(), note: String::new(), item: None, model: None } };
            let wants = still_wants(w, b);
            let told_needs = w.told_needs.filter(|n| n.0 == look_cell(look) && wants.is_empty());
            // (a boiler without an intake: no pipe brings it water)
            let dry = engine::boiler::formed(m) && boiler_water(w, b).is_none();
            let told_needs = told_needs.filter(|n| !(dry && n.1 == engine::factory::Why::NoWater));
            // (a shaft's engine or machine: its power, and that a shaft carries it, not a wire, ADR 0398)
            // (a windmill gives what its wind does: its row's figures are only the limit its hub holds)
            let power = match engine::shaft::SHAFTS.of(m).filter(|p| p.block != BLOCKS.id("windmill bearing")).map(|p| p.kind) {
                // (its torque falls evenly to nothing at `speed`, so it gives most at half of it)
                Some(engine::shaft::Kind::Engine { torque, speed }) => format!("Shaft +{:.0} W, ", torque * speed / 4.0),
                Some(engine::shaft::Kind::Load { torque, speed, .. }) => format!("Shaft -{:.0} W, ", torque * speed),
                _ => String::new(),
            };
            // (and what a wire carries from it or to it, ADR 0402)
            // (with the multimeter in hand, [draft]: a machine's watts now of its rating, the server's reading)
            let told = w.told_cable.filter(|c| c.0 == b);
            let metered = told.filter(|_| w.meter);
            // (a space elevator takes what its stage does, its row's watts at the last: its desk and the meter say how much)
            let wire = match engine::power::MACHINES.of(m).map(|p| p.kind).filter(|_| metered.is_some() || !engine::tether::is_elevator(m)) {
                Some(engine::power::Kind::Dynamo { watts }) => metered.map_or(format!("Wire +{watts:.0} W, "), |t| format!("Wire +{:.0}/{:.0} W, ", t.1, t.2)),
                Some(engine::power::Kind::Use { watts, .. }) => metered.map_or(format!("Wire -{watts:.0} W, "), |t| format!("Wire -{:.0}/{:.0} W, ", t.1, t.2)),
                Some(engine::power::Kind::Store { .. } | engine::power::Kind::Panel { .. }) => metered.map_or(String::new(), |t| format!("Wire {:.0}/{:.0} W, ", t.1, t.2)),
                // (a cable: what can be seen of it, its smoke and a short's fizz; with the meter its reading, ADR 0443)
                Some(engine::power::Kind::Wire { carries, .. }) => {
                    let (heat, leak) = told.map_or((0, 0.0), |t| (t.4, t.5));
                    let seen = format!("{}{}", if leak as f64 >= engine::power::SHORT_W / 2.0 { "Short, " } else { "" }, if heat >= 50 { "Smoking, " } else if heat > 0 && metered.is_some() { "Warm, " } else { "" });
                    match metered {
                        Some((_, flow, limit, loss, ..)) => format!("Flow {flow:.0}/{limit:.0} W, Loss {loss:.0} W, {}{seen}", if leak > 0.0 { format!("Leak {leak:.0} W, ") } else { String::new() }),
                        None => format!("Cable {carries:.0} W, {seen}"),
                    }
                }
                _ => String::new(),
            };
            // (a boiler with steam up: its pressure, and whether it can burst, ADR 0402)
            let hot = w.told_heat.get(&b).map_or(0.0, |h| *h as f32);
            let steam = if (engine::boiler::formed(m) || !power.is_empty()) && hot >= 100.0 { format!("Steam {:.0} bar, ", engine::boiler::bar(hot)) } else { String::new() };
            let risk = if engine::boiler::formed(m) && !engine::boiler::safe(w, b) { format!("Needs a safety valve: bursts at {:.0} bar, ", engine::boiler::bar(engine::boiler::burst(w, b))) } else { String::new() };
            // (a pipe: how full of water it is and its pressure over the air's, ADR 0418)
            let water = if engine::pipes::is_cell(m) {
                let (fill, bar, steam, temp, _, kind) = w.told_pipes.get(&b).copied().unwrap_or_default();
                // (its liquid by name, [draft]; its steam, ADR 0425, its burst, ADR 0427, and its water's temperature, ADR 0445)
                pipe_note(&liquid_name(kind), fill as u32, bar as f32 / 100.0, temp as f64, steam as f32 / 100.0, engine::pipes::burst(m) as f32 / 100.0)
            } else if engine::boiler::formed(m) {
                // (a steel boiler: its water, and what holds it back, ADR 0430, unless the server told what it needs)
                let holds = Some(boiler_holds(w, b, true)).filter(|s| !s.is_empty() && told_needs.is_none()).map_or(String::new(), |s| s + ", ");
                boiler_water(w, b).map_or("Needs a boiler intake, ".to_string(), |n| format!("Water {n}%, ")) + &holds
            } else {
                String::new()
            };
            // one word a value, live readings only (the developer, 2026-12-18): what a block is made of, its tool and its
            // tip are the item's, not the aim's; its heat only when it is hot to the touch
            // (what it needs first, before any number: why it stands still, as the server told it; an unfinished one wants its blocks first)
            let needs = told_needs.map_or(String::new(), |(_, why, item)| {
                let needs = if why == engine::factory::Why::NoSun { engine::power::no_sun(w, b) } else { why.needs((item != 0).then(|| engine::items::ITEMS.name(item))) };
                needs + ", "
            });
            let mut note = format!("{wants}{needs}{power}{wire}{steam}{risk}{water}");
            // (a machine's reading, [draft]: its casing's heat and how it slows it, its vacuum, a chip fab's air)
            let gauge = w.told_gauge.filter(|g| g.0 == look_cell(look)).map(|g| g.1);
            let heat = gauge.map_or_else(|| w.block_temp(b, live), |g| g.heat as f64);
            // (a pipe has told its water's: this is the air's round it)
            if !engine::pipes::is_cell(m) && (heat >= HOT_TO_TOUCH || heat <= FREEZING) {
                note += &format!("Heat {heat:.0} °C, ");
            }
            if let Some(g) = gauge {
                note += &gauge_note(&g);
            }
            // (a chest: what is in it)
            if let Some((_, inside)) = w.told_inside.as_ref().filter(|n| n.0 == look_cell(look) && engine::stores::is_chest(m)) {
                note += &inside.room();
            }
            // a dial (ADR 0614): its number in words
            if let Some((k, v)) = engine::dials::of(m).zip(w.told_dials.walls.get(&b)) {
                note += &engine::dials::words(k, v.0);
                if let Some(r) = engine::dials::rule(k, v.1) {
                    note += &format!(", {}", r.words(k));
                }
            }
            // a crop (ADR 0285): how far it has grown, what air it waits for, and out of its best seasons which those are
            if let Some((_, stage, c)) = engine::farm::crop_of(m) {
                let ripe = stage + 1 == c.stages.len();
                let air = w.block_temp(b, live) as f32;
                note += if ripe { "" } else if air < c.air[0] { "Needs warmer weather to grow, " } else if air > c.air[1] { "Needs cooler weather to grow, " } else { "" };
                note += &if ripe { "Ripe, ".to_string() } else { format!("Stage {}/{}, ", stage + 1, c.stages.len()) };
                let seasons: Vec<&str> = engine::sky::SEASONS.iter().enumerate().filter(|(k, _)| c.seasons >> k & 1 == 1).map(|(_, s)| *s).collect();
                // (near the equator it has no seasons, so no best ones)
                let up = w.bodies[b.body as usize].dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
                if engine::farm::season(up, w.time, w.sky.year).is_some_and(|q| !ripe && c.seasons >> q & 1 == 0) {
                    note += &format!("Grows best in {}, ", seasons.join(" or "));
                }
            }
            let note = note.trim_end_matches(", ").to_string();
            // (a turned twin, a laid log, by the name of the item it was placed from)
            let name = if generator { placed_as(m) } else { engine::multiblocks::formed(m).map_or_else(|| placed_as(m), |p| capital(&p.name)) };
            Looked { what: look, name, note, item: None, model: None }
        }
        edit::Look::Fluid(b, k) => {
            let row = engine::fluids::FLUIDS.now().get(k).clone();
            let name = if k == engine::fluids::WATER && w.salt(b) { "Sea water".to_string() } else { capital(&row.name) };
            let deep = w.fluid_depth(b, k).map(|d| format!("Depth {d:.1} m"));
            // (as a block's: only hot to the touch or freezing)
            let heat = Some(w.fluid_temp(b, k, live)).filter(|t| *t >= HOT_TO_TOUCH || *t <= FREEZING).map(|t| format!("Heat {t:.0} °C"));
            Looked { what: look, name, note: heat.into_iter().chain(deep).collect::<Vec<_>>().join(", "), item: None, model: None }
        }
    }
}

/// The cell a look is at.
fn look_cell(look: edit::Look) -> Block {
    match look {
        edit::Look::Block(b) | edit::Look::Fluid(b, _) => b,
    }
}

/// A pipe's reading, one word a value: what it holds; the rest only while it says something: its pressure over the air's, its heat when it is
/// hot to the touch or freezes, its steam, and what it stands (bar) once it is close to
/// bursting (`overlay::TIGHT`, over what a safety valve lets by).
fn pipe_note(liquid: &str, fill: u32, bar: f32, temp: f64, steam: f32, burst: f32) -> String {
    let mut s = if fill > 0 { format!("{liquid} {fill}%, ") } else if steam >= 0.05 { String::new() } else { "Empty, ".into() };
    if bar >= 0.05 {
        s += &format!("Pressure {bar:.1} bar, ");
    }
    if fill > 0 && (temp >= HOT_TO_TOUCH || temp <= FREEZING) {
        s += &format!("Heat {temp:.0} °C, ");
    }
    if steam >= 0.05 {
        s += &format!("Steam {steam:.1} bar, ");
    }
    if steam.max(bar) >= burst * engine::overlay::TIGHT as f32 {
        s += &format!("Bursts {burst:.0} bar, ");
    }
    s
}

/// A machine's reading past its heat ([draft]), one word a value: its speed while its heat slows it, its vacuum, a chip fab's air and its good
/// chips.
fn gauge_note(g: &engine::cooling::Gauge) -> String {
    let mut s = String::new();
    if g.speed < 1.0 {
        s += &format!("Speed {:.0}%, ", g.speed * 100.0);
    }
    if let Some(p) = g.pa {
        s += &if p >= 1000.0 { format!("Vacuum {:.0} kPa, ", p / 1000.0) } else if p >= 1.0 { format!("Vacuum {p:.0} Pa, ") } else { format!("Vacuum {p:.2} Pa, ") };
    }
    if let Some((iso, good)) = g.air {
        s += &format!("Air ISO {iso:.0}, Good {:.0}%, ", good * 100.0);
    }
    s
}

/// The colour of a planned cell's outline: blue still empty, green a piece that fits, red what must go first.
fn plan_colour(h: engine::multiblocks::Holds) -> [u8; 4] {
    match h {
        engine::multiblocks::Holds::Nothing => [110, 190, 255, 255],
        engine::multiblocks::Holds::Fits => [70, 235, 90, 255],
        engine::multiblocks::Holds::Wrong => [255, 60, 45, 255],
    }
}

/// What the machine of the interface at `b` still wants (ADR 0455): so many of each block, and the cells in the way; "" for any other block.
fn still_wants(w: &World, b: Block) -> String {
    use engine::multiblocks::Holds;
    let plan = engine::multiblocks::plan(w, b, w.block(b));
    let mut wants: Vec<(u16, usize)> = Vec::new();
    for (_, m, _) in plan.iter().filter(|c| c.2 != Holds::Fits) {
        match wants.iter_mut().find(|x| x.0 == *m) {
            Some(x) => x.1 += 1,
            None => wants.push((*m, 1)),
        }
    }
    let wrong = plan.iter().filter(|c| c.2 == Holds::Wrong).count();
    // (an elevator's anchor holds together without them, but has no list of what it takes and no way up)
    let anchor = engine::multiblocks::heart(w.block(b)).is_some_and(|h| h.0.name == "space elevator");
    if let Some(k) = Some(()).filter(|_| anchor).and_then(|_| wants.iter().position(|x| x.0 == BLOCKS.id("anchor footing"))) {
        for part in ["elevator desk", "elevator cabin"].map(|n| BLOCKS.id(n)) {
            if wants[k].1 > 0 && !plan.iter().any(|c| w.block(c.0) == part) {
                wants[k].1 -= 1;
                wants.push((part, 1));
            }
        }
        wants.retain(|x| x.1 > 0);
    }
    let list = wants.iter().map(|&(m, n)| format!("{n} {}", placed_as(m))).collect::<Vec<_>>().join(" and ");
    let way = if wrong > 0 { format!("Blocked {wrong}, ") } else { String::new() };
    // (an elevator's anchor where no tether can hang: said by its interface alone, before 146 footings stand round it for nothing)
    if let Some(why) = Some(b).filter(|_| anchor && !wants.is_empty()).and_then(|b| engine::tether::stands(w, b).err()) {
        return format!("Can't stand here: {why}, ");
    }
    if wants.is_empty() { String::new() } else { format!("Needs {list}, {way}") }
}

/// The water the steel boiler at `b` holds (ADR 0430): percent of its inlets' room (another liquid counts as none), as the server told their fill (`ToClient::Pipes`);
/// none with no intake.
pub fn boiler_water(w: &World, b: Block) -> Option<u32> {
    let inlets = engine::boiler::inlets(w, b);
    (!inlets.is_empty()).then(|| inlets.iter().map(|c| w.told_pipes.get(c).filter(|p| p.5 == engine::fluids::WATER).map_or(0, |p| p.0 as u32)).sum::<u32>() / inlets.len() as u32)
}

/// The fill of its inlets, percent, from which a steel boiler does not want for water: a second's boiling is 2 or 3 of it.
const BOILER_WET: u32 = 5;

/// What holds the steel boiler at `b` back (ADR 0430, `boiler::holds`): fire (out or under 100 C), water, or demand,
/// the least of them; "At full power" when none does; `short` for the panel, which says nothing of that, nor of a fire that is out (the server tells what it needs).
pub fn boiler_holds(w: &World, b: Block, short: bool) -> String {
    let lit = w.fires.contains(&b);
    let hot = lit && w.told_heat.get(&b).is_some_and(|h| *h as f32 >= 100.0);
    let (water, used) = w.told_boilers.get(&b).copied().unwrap_or((100, 100));
    let says = match (engine::boiler::holds([hot as u8 as f32, water as f32 / 100.0, used as f32 / 100.0]), short) {
        (None, true) => String::new(),
        (None, false) => "at full power".to_string(),
        (Some((0, _)), true) => if lit { "Heating up" } else { "" }.into(),
        (Some((0, _)), false) => (if lit { "the fire is still heating up" } else { "the fire is out" }).into(),
        // (`water` is its share of steam left for the shaft: with water in its intakes, turbines and pipes took the rest)
        (Some((1, _)), true) => if boiler_water(w, b).is_none_or(|n| n < BOILER_WET) { "Needs more water" } else { "" }.into(),
        (Some((1, _)), false) if boiler_water(w, b).is_some_and(|n| n >= BOILER_WET) => format!("shaft gets {water} % of the steam"),
        (Some((1, _)), false) => format!("too little water: {water} % power"),
        (Some(_), true) => format!("{used}% of its power used"),
        (Some(_), false) => format!("only {used} % of its power is used"),
    };
    if short { says } else { capital(&says) }
}

/// Look-at lines for clutter `th` aimed in cell `b` (bugs/2026-11-28_22-26-44): its row's name and what a click gives.
/// The pile the ray from `eye` along `fwd` meets within `AIM_REACH` before a solid block (`App::piles`): its cell and
/// first stack, where the ray passes the cell's lowest 0.4 m (bugs/2026-11-30_19-15-13).
pub(crate) fn pile_aimed(world: &World, piles: &std::collections::HashMap<Block, Vec<engine::items::Slot>>, eye: DVec3, fwd: DVec3) -> Option<(Block, engine::items::Stack)> {
    if piles.is_empty() {
        return None;
    }
    let mut s = 0.0;
    while s < AIM_REACH {
        let at = eye + fwd * s;
        let b = world.block_at(at);
        if b.pos.z >= 0 && BLOCKS.solid(world.block(b)) {
            return None;
        }
        if let Some(st) = piles.get(&b).and_then(|v| v.iter().flatten().next()) {
            let up = phys::up(world, at);
            if (at - (world.block_centre(b) - up * 0.5)).dot(up) < 0.4 {
                return Some((b, *st));
            }
        }
        s += 0.05;
    }
    None
}

/// The boxes a block with a model of its own is drawn in, in the cell of a one-cell shape (bugs/2026-12-06_15-05-21:
/// the outline of an aimed coal torch was its whole cell, fifteen times the torch): a BlockCutter's piece its shape's
/// boxes (`piece_boxes`), any other model its bounds at rest, the cell's own box past them (bugs/2026-12-09_19-17-37: a
/// piece's and a decoration's outline did not fit it), with the cell whose model it is (`drawn_by`). None for a multi-cell shape or a model that is its cell's box.
fn drawn_box(world: &World, models: &crate::models::Models, s: &Shape) -> Option<(Block, Vec<[glam::Vec3; 2]>)> {
    if s.min != s.max {
        return None;
    }
    let b = Block { body: s.body, face: s.face, pos: s.min };
    let b = drawn_by(world, models, b).unwrap_or(b);
    let id = world.models.get(&b).copied()?;
    if let Some(boxes) = piece_boxes(world, id) {
        return Some((b, boxes));
    }
    let [lo, hi] = model_box(world, models, b)?;
    // (within a twentieth of the cell's own on every side: the cell's box)
    (lo.abs().max_element().max((hi - glam::Vec3::ONE).abs().max_element()) > 0.05).then(|| (b, vec![[lo, hi]]))
}

/// The bounds of the model block `b` is drawn as, in its cell's metres.
fn model_box(world: &World, models: &crate::models::Models, b: Block) -> Option<[glam::Vec3; 2]> {
    models.bounds(BLOCKS.get(world.models.get(&b).copied()?)?.model.as_deref()?)
}

/// The cell whose model draws the machine of many blocks that `b` is a piece of (bugs/2026-12-23_19-45-26: a chip fab's outline was the
/// speck its body's cells are drawn as); None for a block drawn by its own model.
fn drawn_by(world: &World, models: &crate::models::Models, b: Block) -> Option<Block> {
    let big = |h: &Block| model_box(world, models, *h).is_some_and(|[lo, hi]| (hi - lo).max_element() > 1.6);
    if BLOCKS.get(world.block(b)).is_none_or(|d| d.name != "chip fab body") {
        return engine::multiblocks::of(world, b).filter(|h| *h != b && big(h));
    }
    let fab = BLOCKS.id("chip fab");
    let cells = (-4..=0).flat_map(|z| (-4..=4).flat_map(move |y| (-4..=4).map(move |x| glam::IVec3::new(x, y, z))));
    cells.map(|d| Block { pos: b.pos + d, ..b }).filter(|h| world.models.get(h) == Some(&fab)).find(|h| {
        let [o, sx, sy, sz] = crate::models::cell_axes(world, *h);
        let d = world.block_centre(b) - o;
        let at = glam::DVec3::new(d.dot(sx) / sx.length_squared(), d.dot(sy) / sy.length_squared(), d.dot(sz) / sz.length_squared()).as_vec3();
        let at = crate::models::lean(world, *h).inverse().transform_point3(at);
        model_box(world, models, *h).is_some_and(|[lo, hi]| at.cmpge(lo).all() && at.cmple(hi).all())
    })
}

/// A BlockCutter's piece's boxes in its cell (ADR 0420): its shape turned as it lies, in small cubes of a sixteenth;
/// None for any other block or a piece not in the world's table.
fn piece_boxes(world: &World, id: u16) -> Option<Vec<[glam::Vec3; 2]>> {
    let c = world.cuts.get(id).filter(|_| engine::cut::is(id))?;
    let n = engine::cut::N as f32;
    Some(c.shape.turned(c.turn).boxes().into_iter().map(|(at, size)| { let at = glam::Vec3::from(at.map(f32::from)); [at / n, (at + glam::Vec3::from(size.map(f32::from))) / n] }).collect())
}

/// Whether block `name` in hand is the HUD's flat cube: only one with neither model nor painting (models.rs
/// `held_block`); a painted one never is, hand hidden or not.
fn flat_in_hand(name: &str, model: bool, painted: bool) -> bool {
    !model && !(painted && crate::models::block_in_hand(name))
}

/// The panel's lines of clutter thing `th` at `b`; `alts`: how many models its row has, so a poppy shows as a poppy.
pub(crate) fn thing_looked(b: Block, th: &engine::clutter::Thing, alts: usize) -> Looked {
    let row = &engine::clutter::CLUTTER[th.row];
    let item = row.item().map(|i| i.0);
    // (its name alone: what it gives is the item's tip, the developer, 2026-12-18)
    let note = String::new();
    // (what hangs from a cave's roof is called as what stands on its floor)
    let name = row.cave.as_ref().and_then(|c| c.model.as_ref()).unwrap_or(&row.name);
    let model = match th.shape(alts).0 {
        0 => name.clone(),
        k => format!("{name}.{k}"),
    };
    Looked { what: edit::Look::Block(b), name: name.clone(), note, item, model: Some(model) }
}

/// A creature's health left (bugs/2026-11-26_14-58-51) from `net::Animal::hurt`, the share of its `max` taken
/// rounded up (`net::hurt_share`): exact for any max up to 255, so the wire needs no number of its own.
pub(crate) fn creature_health(hurt: u8, max: u8) -> u8 {
    max - (hurt as u32 * max as u32 / 255) as u8
}

/// `s` with its first letter a capital.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The folders a chat line may name and have opened: our own (a bug report's `bugs/<time>/`, a save's `saves/...`, a
/// clip's `clips/...`). Nothing else is ever opened.
const OPEN_FOLDERS: [&str; 5] = ["bugs/", "saves/", "out/", "clips/", "data/"];

/// The first word of `line` that names one of `OPEN_FOLDERS`, with its byte range in `line`: what the chat colours
/// as a link, and what a click opens.
pub(crate) fn folder_word(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let w = &line[start..i];
        if OPEN_FOLDERS.iter().any(|f| w.starts_with(f)) {
            return Some((start, i - start));
        }
    }
    None
}

/// Whether `line` names one of `OPEN_FOLDERS` (the chat colours it as a link, without touching the disk each frame).
pub(crate) fn opens_a_folder(line: &str) -> bool {
    folder_word(line).is_some()
}

/// The folder a chat line names, if it names one of ours: a word that starts with one of `OPEN_FOLDERS` (a bug
/// report's `bugs/<time>/`, a save's `saves/...`), resolved against the working folder, that exists and lies inside
/// it -- a line from another player can name any path, so nothing outside our own folders is ever opened. The
/// developer (bugs/2026-12-06_14-08-21): "make it so u can click the save location in chat and it opens it up in
/// explorer".
fn openable_path(line: &str) -> Option<std::path::PathBuf> {
    let (at, len) = folder_word(line)?;
    // (a full stop after a path is part of a sentence, but a path's own `..` is a step up: only the other marks
    // are trimmed, and the prefix check below refuses one that climbs out)
    let word = line[at..at + len].trim_end_matches([',', ';', ')', ']', '"', '\'']);
    let here = std::env::current_dir().ok()?.canonicalize().ok()?;
    let path = here.join(word).canonicalize().ok()?;
    // (back on the plain working folder: the shell does not open the `\\?\` paths `canonicalize` gives on Windows)
    Some(std::env::current_dir().ok()?.join(path.strip_prefix(&here).ok()?))
}

/// What a hotbar slot shows over its stack: how many (creative too, bugs/2026-12-06_15-01-16), or a tool's wear.
fn slot_shown(s: engine::items::Stack) -> hud::Slot {
    hud::Slot { count: Some(s.n as u32), wear: wear(s) }
}

/// Opens `path`'s location in the file manager (a folder as itself, a file as its folder), best effort. Windows uses
/// `ShellExecuteW`, as a double-click does: a spawned `explorer` failed with 0xc0000142 (bugs/2026-12-06_14-08-21), and
/// `cmd /C start` reads an `&` in a folder name as a second command.
fn open_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    let folder = if path.is_dir() { path.to_path_buf() } else { path.parent().map_or_else(|| path.to_path_buf(), std::path::Path::to_path_buf) };
    #[cfg(target_os = "windows")]
    {
        use windows::{core::{w, HSTRING, PCWSTR}, Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}};
        let dir = HSTRING::from(folder.as_os_str());
        // (the shell's extensions want COM on the thread that calls them; the thread ends after this)
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
        // (over 32 is a success, as its documentation has it)
        let r = unsafe { ShellExecuteW(None, w!("open"), &dir, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) }.0 as isize;
        if r > 32 { Ok(()) } else { Err(format!("the shell's error {r}")) }
    }
    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "macos")]
        let cmd = "open";
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let cmd = "xdg-open";
        std::process::Command::new(cmd).arg(&folder).spawn().map(|_| ()).map_err(|e| format!("{cmd}: {e}"))
    }
}

/// How far a sign's text is drawn, m (ADR 0419, family 4).
const SIGN_FAR: f64 = 16.0;

impl App {
    /// Felt temperature at the eye and look-at lines (run=play, HUD): rays a few a frame under `FRAME_PROBES` cells,
    /// the value from the last whole set; lines again when the aimed cell or block changes, else every `SENSE_S`, with
    /// the fluid test (`edit::look`), so a name and its note match one target.
    pub(crate) fn sense(&mut self, p: &Pose) {
        if self.world.bodies.is_empty() {
            return;
        }
        // (the server sends the live air of the body the player is on, None where it has none)
        let live = self.air.map(|a| a.temp as f64);
        let pile = pile_aimed(&self.world, &self.piles, p.pos, p.fwd);
        let body = felt_point(&self.world, p.pos, self.eye_h());
        // (a rover's own two look at the way ahead, not at what they pass)
        let pile = pile.filter(|_| self.rover_in().is_none());
        let rides = self.rover_in().is_some();
        let reach = self.own().reach();
        let s = &mut self.sensed;
        if s.rays.is_some_and(|(at, _)| at.distance(body) > RESTART_M) {
            s.rays = None;
        }
        if s.done.is_some_and(|(at, _)| at.distance(body) > FORGET_M) {
            s.done = None;
        }
        let (at, r) = s.rays.get_or_insert((body, engine::world::Rays::default()));
        self.world.march(body, r, engine::world::FRAME_PROBES);
        if r.done == engine::world::RAYS {
            s.done = Some((*at, *r));
            s.rays = None;
        }
        // the cable cell aimed at, sent as it changes (ADR 0443); with the multimeter in hand any machine ([draft]); a reading of
        // another cell forgotten
        self.world.meter = self.inv.get(self.slot).copied().flatten().is_some_and(|s| engine::items::ITEMS.named("multimeter") == Some(s.item));
        let meter = self.world.meter;
        // (and a machine's own reading, [draft]: its casing's heat, its vacuum, a chip fab's air; a fab's body reads as the fab)
        let cable = self.aim.map(|(b, _)| b).filter(|b| engine::factory::asks(self.world.block(*b)) || engine::power::MACHINES.of(self.world.block(*b)).is_some_and(|m| meter || matches!(m.kind, engine::power::Kind::Wire { .. })));
        // (a pole line, [draft]: read as its own span, the reading told at its first pole)
        let cable = self.aim_line.map(|l| l.0).or(cable);
        if (cable, self.aim_line) != (s.cable, s.span) {
            // (a reading told at a span's first pole is the span's, not the pole's or another span's: forgotten as the span changes)
            let other = self.aim_line != s.span;
            (s.cable, s.span) = (cable, self.aim_line);
            self.link.send(match self.aim_line {
                Some((a, b)) => ToServer::LookSpan(a, b),
                None => ToServer::Look(cable),
            });
            if other || self.world.told_cable.is_some_and(|c| Some(c.0) != cable) {
                self.world.told_cable = None;
            }
            if self.world.told_gauge.is_some_and(|c| Some(c.0) != cable) {
                self.world.told_gauge = None;
            }
            if self.world.told_needs.is_some_and(|c| Some(c.0) != cable) {
                self.world.told_needs = None;
            }
            if self.world.told_inside.as_ref().is_some_and(|c| Some(c.0) != cable) {
                self.world.told_inside = None;
            }
        }
        let key = (self.aim.map(|(b, _)| (b, self.world.block(b))), self.aim_thing.map(|(b, th)| (b, th.row)), pile.map(|(b, s)| (b, s.item, s.n)));
        if s.at.is_none_or(|(t, k)| k != key || t.elapsed().as_secs_f64() >= SENSE_S) {
            s.felt = Some(self.world.felt_of(body, live, &s.done.map(|d| d.1).unwrap_or_default()));
            // a pick-up the click would take is what is looked at, not the block under it (bugs/2026-11-28_22-26-44)
            s.looked = match self.aim_thing.filter(|_| !self.spectator) {
                Some((b, th)) => Some(thing_looked(b, &th, self.gpu.as_ref().map_or(1, |g| g.still.rows[th.row].len()))),
                // a pole line ([draft]): its reading, its voltage and its length
                None if self.aim_line.is_some() => self.aim_line.map(|l| line_looked(&self.world, l)),
                // a pile on the ground (bugs/2026-11-30_19-15-13: it could not be aimed at)
                None if pile.is_some() && !self.spectator => pile.map(|(b, st)| Looked {
                    what: edit::Look::Block(b),
                    name: engine::items::ITEMS.name(st.item).to_string(),
                    note: format!("{}, walk over to pick up", st.n),
                    item: Some(st.item),
                    model: None,
                }),
                None => edit::look(&self.world, p.pos, p.fwd, reach).filter(|_| !self.spectator && self.helm.is_none() && !rides).map(|l| {
                    let mut on = looked(&self.world, l, live);
                    if matches!(l, edit::Look::Block(b) if self.signals.holds(&self.world, b)) && ![engine::factory::Why::Jammed, engine::factory::Why::Eaten].iter().any(|w| on.note.contains(&w.needs(None))) {
                        on.note = format!("Waits: a switch stops it{}{}", if on.note.is_empty() { "" } else { ", " }, on.note);
                    }
                    on
                }),
            };
            s.at = Some((Instant::now(), key));
        }
    }

    /// The felt temperature and the look-at panel's lines at the run's last eye, all rays at once: the run's JSON,
    /// off the measured frames.
    pub(crate) fn sensed_at_end(&self) -> (Option<engine::world::Felt>, Option<Looked>) {
        let Some((pos, fwd)) = self.sensed.eye.filter(|_| !self.world.bodies.is_empty()) else { return (None, None) };
        let live = self.air.map(|a| a.temp as f64);
        let thing = self.thing_aimed(pos, fwd).filter(|(_, th)| self.fits(th));
        (Some(self.world.felt(felt_point(&self.world, pos, self.eye_h()), live)), thing.map(|(b, th)| thing_looked(b, &th, self.gpu.as_ref().map_or(1, |g| g.still.rows[th.row].len()))).or_else(|| edit::look(&self.world, pos, fwd, self.own().reach()).map(|l| looked(&self.world, l, live))))
    }
}

/// acts="2:C,2.5:c,3:R,3.5:r": (seconds after load, action), sorted so the soonest is last. A comma not followed by
/// `seconds:` stays in its act (`1:say:/goto 0.1,0.8,0.5`).
pub(crate) fn parse_acts(s: &str) -> Vec<(f64, String)> {
    let mut v: Vec<(f64, String)> = Vec::new();
    for e in s.split(',') {
        match e.trim().split_once(':').and_then(|(t, a)| Some((t.parse::<f64>().ok()?, a))) {
            Some((t, a)) => v.push((t, a.to_string())),
            None => {
                if let Some(last) = v.last_mut() {
                    last.1 = format!("{},{e}", last.1);
                }
            }
        }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v
}

/// How long an F10 row's tilt waits for its jump to land (`App::sight_pitch`): a later teleport is level.
const SIGHT_S: f64 = 3.0;

/// One predicted step as the server takes it (ADR 0118): sprint refused at the floor by the carried `hunger`, the step,
/// then its drain (`drains`: the share of it that these upgrades leave, none for one that does not hunger); true when it sprinted. A spectator (`ghost`) steps as `phys::ghost_at` (draft ADR
/// spectator-and-sky), draining nothing; seated (`seat`, ADR 0216) as `phys::sit`.
pub(crate) fn predict(world: &mut World, me: &mut phys::Player, hunger: &mut f64, (creative, ghost): (bool, bool), drains: f64, inp: &Input, seat: &mut Option<(DVec3, DVec3)>) -> bool {
    if ghost {
        phys::ghost_at(world, me, inp, phys::DT);
        return false;
    }
    let g = engine::vitals::gate(*inp, *hunger, creative);
    let sprinted = match *seat {
        Some(s) => {
            if phys::sit(world, me, s, &g) {
                *seat = None;
            }
            false
        }
        None => {
            let sprinted = phys::step_at(world, me, &g, phys::DT);
            // (out of whom it walked into, as the server does: `tick::bumped`)
            engine::bump::shove(world, me, engine::bump::Who::Player(world.bumps_me), (engine::bump::APE, phys::HEIGHT), phys::DT);
            sprinted
        }
    };
    if drains > 0.0 {
        *hunger = engine::vitals::drained(*hunger, engine::vitals::rate(&g, sprinted) * drains);
    }
    sprinted
}

/// Where unanswered steps take a player from the server's last word (ADR 0019), and the hunger they leave (`(hunger,
/// creative, drains)` as `predict` takes them); `seat`: the server's word on whether it sits; `drone`: the robot stations that hold the
/// player drone worked through.
pub(crate) fn replay(world: &mut World, server: phys::Player, (mut hunger, creative, drains): (f64, (bool, bool), f64), steps: &VecDeque<(u32, Input)>, mut seat: Option<(DVec3, DVec3)>, drone: Option<&[DVec3]>) -> (phys::Player, f64) {
    let mut me = server;
    for (_, inp) in steps {
        let was = me.pos;
        // (a step from before the drone was taken over is taken as the drone's, as the server does)
        let inp = if drone.is_some() { engine::avatar::steer(*inp) } else { *inp };
        predict(world, &mut me, &mut hunger, creative, drains, &inp, &mut seat);
        if let Some(posts) = drone {
            engine::avatar::hold(world, posts, was, &mut me);
        }
    }
    (me, hunger)
}

/// Whether a correction of `off` metres of a player at `speed` m/s is a jump (a teleport, a respawn) rather
/// than a prediction put right: a few lost steps at flight speed are tens of metres (F9 2026-11-28_22-39-29,
/// flying at 763 m/s), and are eased out like any other, the look left alone.
pub(crate) fn is_jump(off: f64, speed: f64) -> bool {
    off >= 2.0 + speed * 0.25
}

/// The turn, tilt and roll (radians, about the body's up, right and look as a step takes them) that take a
/// body facing `from` (look, up) to face `to`. A correction moves the body to the server's facing; what it
/// differs by is left for the next steps to turn, so the view does not move (F9 2026-11-28_22-39-29).
pub(crate) fn turn_between(from: (DVec3, DVec3), to: (DVec3, DVec3)) -> (f64, f64, f64) {
    // in the step's own order: the turn about the up, then the tilt about the turned right, then the roll about the
    // tilted look, each the angle left of the rotation from `from` to `to`
    let ((f, u), (f2, u2)) = (from, to);
    let about = |axis: DVec3, a: DVec3, b: DVec3| {
        let (a, b) = (a - axis * a.dot(axis), b - axis * b.dot(axis));
        if a.length_squared() < 1e-18 || b.length_squared() < 1e-18 { 0.0 } else { a.cross(b).dot(axis).atan2(a.dot(b)) }
    };
    let turn = about(u, f, f2);
    let f1 = DQuat::from_axis_angle(u, turn) * f;
    let r = f1.cross(u).normalize();
    let tilt = about(r, f1, f2);
    let q = DQuat::from_axis_angle(r, tilt);
    let (f1, u1) = (q * f1, q * u);
    (turn, tilt, about(f1, u1, u2))
}

#[test]
fn a_correction_leaves_the_look_where_it_was() {
    let turned = |axis: DVec3, a: f64, v: DVec3| DQuat::from_axis_angle(axis, a) * v;
    let (f, u) = (DVec3::new(0.6, 0.0, 0.8), DVec3::Y);
    for (t, ti, ro) in [(0.3, 0.0, 0.0), (-0.05, 0.0, 0.0), (0.02, 0.01, -0.03), (0.0, 0.0, 0.0), (0.5, 0.3, 0.2), (-1.2, -0.4, 0.6)] {
        // as a step turns the body: about its up, then its right, then its look
        let f2 = turned(u, t, f);
        let r = f2.cross(u).normalize();
        let (u2, f2) = (turned(r, ti, u), turned(r, ti, f2));
        let u2 = turned(f2, ro, u2);
        let got = turn_between((f, u), (f2, u2));
        assert!((got.0 - t).abs() < 1e-9 && (got.1 - ti).abs() < 1e-9 && (got.2 - ro).abs() < 1e-9, "{:?} for {:?}", got, (t, ti, ro));
    }
    // a few lost steps in flight are no jump; a /goto is
    assert!(!is_jump(38.0, 763.0) && !is_jump(0.5, 0.0) && is_jump(2.5, 0.0) && is_jump(3.5, 4.3) && is_jump(5000.0, 763.0));
}

/// Answers in a row from before this player's last edit that are left out (half a second at TICK_HZ): edits
/// faster than the round trip would else leave every one out.
pub(crate) const SKIPS_MAX: u32 = 10;

/// Whether the server's answer for `step` moves the player (ADR 0019): `off` the move, `skipped` the answers
/// in a row not taken.
pub(crate) fn takes_answer(step: u32, edit_after: u32, off: f64, skipped: u32) -> bool {
    // (one from before the last edit replays pre-edit steps in the edited world, so it is left out, unless it is
    // a teleport or a respawn, or too many in a row were)
    (step.wrapping_sub(edit_after) as i32) >= 0 || off >= 2.0 || skipped >= SKIPS_MAX
}

#[test]
fn an_answer_from_before_an_edit_moves_the_player_only_when_it_must() {
    // past the edit, or exactly at it: taken
    assert!(takes_answer(100, 100, 0.3, 0) && takes_answer(101, 100, 0.3, 0));
    // from before it: its replay would run pre-edit steps in the edited world
    assert!(!takes_answer(97, 100, 0.3, 0));
    // a teleport or a respawn is never left out
    assert!(takes_answer(97, 100, 50.0, 0));
    // edits faster than the round trip: every answer is from before the last one, so after a while one goes through
    let mut skipped = 0;
    let mut taken = false;
    for k in 0..100u32 {
        if takes_answer(100 + k * 5, 103 + k * 5, 0.3, skipped) {
            taken = true;
            break;
        }
        skipped += 1;
    }
    assert!(taken && skipped <= SKIPS_MAX, "{skipped} answers in a row left out");
}

/// Sprint widens the view this much, degrees, eased in and out over SPRINT_EASE seconds (ADR 0118).
pub(crate) const SPRINT_FOV: f64 = 8.0;
const SPRINT_EASE: f64 = 0.15;

/// Sprint's widening `dt` seconds on from `cur`, towards SPRINT_FOV while `on`, else none.
pub(crate) fn sprint_fov(cur: f64, on: bool, dt: f64) -> f64 {
    let (want, most) = (if on { SPRINT_FOV } else { 0.0 }, SPRINT_FOV * dt / SPRINT_EASE);
    cur + (want - cur).clamp(-most, most)
}

/// Whether the ape sprints: the key held, or under the Sprint setting's "press once" the latch its press set, which
/// a stop (no walk ahead) lets go, as most games do.
pub(crate) fn sprinting(press_once: bool, held: bool, latch: &mut bool, ahead: bool) -> bool {
    *latch &= press_once && ahead;
    if press_once { *latch } else { held }
}

#[test]
fn a_pressed_sprint_lasts_until_the_walk_ahead_stops() {
    let mut latch = false;
    assert!(sprinting(false, true, &mut latch, true), "held");
    assert!(!sprinting(false, false, &mut latch, true));
    latch = true;
    assert!(sprinting(true, false, &mut latch, true), "pressed once, key let go");
    assert!(!sprinting(true, false, &mut latch, false), "the walk stopped");
    assert!(!sprinting(true, false, &mut latch, true), "and it stays off");
    latch = true;
    assert!(!sprinting(false, false, &mut latch, true) && !latch, "back to hold drops the latch");
}

#[test]
fn the_sprint_view_eases_to_eight_degrees_and_back() {
    let run = |mut v: f64, on: bool, n: usize| {
        for _ in 0..n {
            v = sprint_fov(v, on, 1.0 / 120.0);
        }
        v
    };
    assert!((run(0.0, true, 9) - 4.0).abs() < 1e-9, "half way at 0.075 s: {}", run(0.0, true, 9));
    assert!((run(0.0, true, 18) - 8.0).abs() < 1e-9, "all of it at 0.15 s: {}", run(0.0, true, 18));
    assert_eq!(run(8.0, true, 100), 8.0, "and no further");
    assert!((run(8.0, false, 18)).abs() < 1e-9, "back in 0.15 s: {}", run(8.0, false, 18));
}

/// How much of a tool's life is left, 0..1, for the bar on its slot (ADR 0110); None for any other stack.
pub(crate) fn wear(s: engine::items::Stack) -> Option<f32> {
    let uses = engine::items::tool(Some(s))?.uses;
    Some(engine::items::left(Some(s))? as f32 / uses as f32)
}

/// A battery pack's or a suit's charge left, 0..1, for the bar on its slot ([draft]); None for any other stack.
pub(crate) fn charge(s: engine::items::Stack) -> Option<f32> {
    Some(engine::items::battery_share(s)? as f32)
}

/// The next of `all` after `set`, or the one before (`back`), round by None (any ore).
pub(crate) fn seek_next(all: &[usize], set: Option<usize>, back: bool) -> Option<usize> {
    let n = all.len() + 1;
    let at = set.and_then(|k| all.iter().position(|a| *a == k)).map_or(0, |k| k + 1);
    ((at + if back { n - 1 } else { 1 }) % n).checked_sub(1).map(|k| all[k])
}

#[test]
fn the_ores_to_look_for_step_round_by_any() {
    let all = [0, 2, 5];
    let mut set = None;
    let round: Vec<_> = (0..4).map(|_| { set = seek_next(&all, set, false); set }).collect();
    assert_eq!(round, [Some(0), Some(2), Some(5), None]);
    assert_eq!((seek_next(&all, None, true), seek_next(&all, Some(0), true), seek_next(&[], None, false)), (Some(5), None, None));
    // one the tool in hand cannot look for counts as any
    assert_eq!(seek_next(&all, Some(9), false), Some(0));
}

/// The hotbar slot (0 to 8) the wheel turns to from `slot`: on to the next when it turns down, round the end.
pub(crate) fn wheel_slot(slot: usize, down: bool) -> usize {
    (slot + if down { 1 } else { 8 }) % 9
}

#[test]
fn the_playtest_rows_are_the_sky_s_eclipses_and_every_phase() {
    let names: std::collections::HashSet<&str> = PLAYTEST.iter().map(|r| r.0).collect();
    assert_eq!(names.len(), PLAYTEST.len(), "every row its own name");
    for k in 0..8 {
        assert!(PLAYTEST.iter().any(|r| r.1 == sights::Event::Phase(k)), "phase {k}");
    }
    assert!(PLAYTEST.iter().all(|r| !matches!(r.1, sights::Event::Solar { body: 0, kind: sights::Cover::Annular })), "no annular row");
}

/// Every command row runs a command /help has, with a word it completes to or an item there is.
#[test]
fn the_playtest_command_rows_name_what_the_game_has() {
    for (row, cmd) in COMMAND_ROWS {
        let (verb, rest) = cmd[1..].split_once(' ').unwrap_or((&cmd[1..], ""));
        assert!(engine::net::complete("/").1.iter().any(|c| c == verb), "{row}: {cmd}");
        match verb {
            "give" => assert!(engine::items::ITEMS.named(rest.trim_end_matches(|c: char| c == ' ' || c.is_ascii_digit())).is_some(), "{row}: {cmd}"),
            "weather" | "goto" => assert!(engine::net::complete(&format!("/{verb} ")).1.iter().any(|o| o == rest), "{row}: {cmd}"),
            _ => {}
        }
    }
}

/// Whether press `a` acts on the aimed thing (ADR 0144, ADR 0147): dig always (a plant is cut); place only on a pick-up
/// with the hand empty, so a place, strike or window keeps its button.
pub(crate) fn on_thing(a: &str, aimed: bool, plant: bool, hand_empty: bool) -> bool {
    aimed && (a == "L" || a == "R" && hand_empty && !plant)
}

/// Whether a dig or a pick-up at `now` leaves the arm in the swing it is in: held on and swept over plants and blocks, each new one
/// started it over (bugs/2026-12-25_06-36-20).
fn swings_on(last: (engine::hand::Swing, f64), kind: engine::hand::Swing, now: f64) -> bool {
    use engine::hand::Swing::{Dig, Drill, Take};
    let digs = |k| matches!(k, Dig | Drill | Take);
    // (a little under a swing: creative's repeat is as long as one, give or take a frame)
    digs(last.0) && digs(kind) && (0.0..0.8 * HIT_S).contains(&(now - last.1))
}

#[test]
fn a_dig_swept_over_blocks_and_plants_swings_the_arm_at_its_own_pace() {
    use engine::hand::Swing::{Dig, Place, Strike, Take};
    // a second of a new block or plant every 40 ms
    let (mut last, mut n) = ((Dig, -10.0), 0);
    for k in 0..25 {
        let (kind, now) = (if k % 2 == 0 { Dig } else { Take }, k as f64 * 0.04);
        if !swings_on(last, kind, now) {
            (last, n) = ((kind, now), n + 1);
        }
    }
    assert!((4..=5).contains(&n), "{n} swings in a second");
    assert!(!swings_on((Dig, 1.0), Dig, 1.0 + CREATIVE_REPEAT_S - 0.016), "creative's next block, a frame early, swings");
    assert!(!swings_on((Dig, 1.0), Place, 1.05) && !swings_on((Dig, 1.0), Strike, 1.05), "another action shows at once");
}

/// What the dig button held on does next in survival, `since` seconds after it last took a plant or broke a block at once
/// (bugs/2026-12-23_13-59-11, 14-25-13): the plant looked at (true), even off a block being dug (`digging`); else, digging
/// nothing, the block aimed at (false), a little later, so a click on a plant is not also one on the ground behind it.
fn dig_next(since: f64, plant: bool, digging: bool) -> Option<bool> {
    if plant {
        (since >= PLANT_AGAIN_S).then_some(true)
    } else {
        (!digging && since >= BLOCK_AGAIN_S).then_some(false)
    }
}

const PLANT_AGAIN_S: f64 = 0.12;
const BLOCK_AGAIN_S: f64 = 0.25;

#[test]
fn a_held_dig_goes_from_plant_to_plant_and_block_to_block() {
    assert_eq!(dig_next(0.05, true, false), None, "one plant a while");
    assert_eq!(dig_next(0.15, true, false), Some(true));
    assert_eq!(dig_next(f64::INFINITY, true, true), Some(true), "a plant looked at while a block is dug");
    assert_eq!(dig_next(0.15, false, false), None, "a click on grass does not dig the ground");
    assert_eq!(dig_next(0.3, false, false), Some(false));
    assert_eq!(dig_next(f64::INFINITY, false, false), Some(false), "the next block at once, however long the look was off any");
    assert_eq!(dig_next(f64::INFINITY, false, true), None, "that block goes on");
}

/// Whether place takes a pick-up with `held` in hand (bugs/2026-11-28_22-27-27): with nothing, or a non-block
/// non-bucket item (flint, stick, tool, food); a block places, a bucket fills or pours, as ever.
pub(crate) fn picks_with(held: Option<engine::items::Stack>) -> bool {
    // (a bucket, empty or full, keeps its click for the water: the review of ADR 0288)
    held.is_none_or(|s| BLOCKS.get(s.item).is_none() && engine::items::ITEMS.get(s.item).is_none_or(|d| d.melts.is_none() && d.full.is_none()))
}

/// A placed block grows into place as a cube (ADR 0031) only when it is drawn as one: a plant or a model is
/// shown by its own shape at once (bugs/2026-11-29_15-23-21: a planted sprout filled its cell for a second).
pub(crate) fn grows(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.solid && d.model.is_none())
}

/// The move F makes (ADR 0321): the stack in hand `k` to the offhand (a swap when it holds another), or with the
/// hand empty the offhand's back into it. None: both empty.
pub(crate) fn offhand_swap(k: usize, inv: &[engine::items::Slot]) -> Option<(usize, usize, u16)> {
    let off = engine::items::OFFHAND;
    match (inv.get(k).copied().flatten(), inv.get(off).copied().flatten()) {
        (Some(s), _) => Some((k, off, s.n)),
        (None, Some(s)) => Some((off, k, s.n)),
        _ => None,
    }
}

#[test]
fn f_swaps_the_hand_and_the_offhand() {
    use engine::items::{ape, Stack, OFFHAND};
    let mut inv = ape();
    assert_eq!(offhand_swap(2, &inv), None);
    inv[OFFHAND] = Some(Stack::new(engine::items::ITEMS.named("torch").unwrap(), 5));
    assert_eq!(offhand_swap(2, &inv), Some((OFFHAND, 2, 5)), "into an empty hand");
    inv[2] = Some(Stack::new(engine::items::ITEMS.named("stick").unwrap(), 3));
    assert_eq!(offhand_swap(2, &inv), Some((2, OFFHAND, 3)), "the hand's whole stack: a swap");
}

/// How many of the stack in hand Q drops (bugs/2026-11-29_15-07-59): one, or with Sprint's key (Ctrl) held the whole
/// stack; nothing in hand, dead, or out in free flight (where Q rolls) none.
pub(crate) fn drops(held: Option<engine::items::Stack>, all: bool, free: bool) -> u16 {
    match held {
        Some(st) if !free => if all { st.n } else { 1 },
        _ => 0,
    }
}

#[test]
fn q_drops_one_and_ctrl_q_the_stack() {
    let st = Some(engine::items::Stack::new(engine::items::ITEMS.named("flint").unwrap(), 5));
    assert_eq!((drops(st, false, false), drops(st, true, false)), (1, 5));
    assert_eq!((drops(None, false, false), drops(st, false, true)), (0, 0), "nothing in hand; free flight rolls");
}

/// F3's few numbers, out of all its `sections`.
fn brief(sections: Vec<hud::Section>) -> hud::Section {
    const ROWS: [(&str, &str); 8] = [("Performance", "Frame"), ("Performance", "Worst 1%"), ("Simulation", "Tick"), ("Position", "XYZ"), ("Position", "Where"), ("Position", "Looking at"), ("Ground", "Biome"), ("Sky", "Here")];
    let rows = sections.into_iter().flat_map(|s| s.rows.into_iter().filter(move |r| ROWS.contains(&(s.title, r.0)))).collect();
    hud::Section { title: "Shift+F3: all", rows, graph: None }
}

#[test]
fn f3_shows_a_few_rows_of_its_many() {
    let s = |title, rows: &[&'static str]| hud::Section { title, rows: rows.iter().map(|r| (*r, String::new(), 0)).collect(), graph: None };
    let b = brief(vec![s("Performance", &["Frame", "GPU"]), s("World", &["Size"]), s("Sky", &["Time", "Here"])]);
    assert_eq!(b.rows.iter().map(|r| r.0).collect::<Vec<_>>(), ["Frame", "Here"]);
}

#[test]
fn only_a_cube_grows_into_place() {
    assert!(grows(BLOCKS.id("granite")) && grows(BLOCKS.id("oak log")));
    assert!(!grows(BLOCKS.id("carrot sprout")) && !grows(BLOCKS.id("chest")) && !grows(AIR));
}

#[test]
fn the_place_button_picks_up_with_an_item_in_hand_but_not_a_block() {
    let st = |n: &str| Some(engine::items::Stack::new(engine::items::ITEMS.named(n).unwrap(), 1));
    assert!(picks_with(None) && picks_with(st("flint")) && picks_with(st("flint axe")) && picks_with(st("berries")));
    assert!(!picks_with(st("granite")) && !picks_with(st("dirt")));
    // a bucket keeps its click for the water a pick-up lies by (the review of ADR 0288)
    assert!(!picks_with(st("bucket")) && !picks_with(st("water bucket")));
}

/// Place held on a pick-up (ADR 0144): `picking` (cell, clock at the press) at clock `now`, aim `aim`: let go if the
/// aim left or the hand took something; the cell is taken once held `PICK_HOLD`, else kept.
pub(crate) fn pick_step(picking: Option<(Block, f64)>, aim: Option<Block>, hand_empty: bool, now: f64) -> (Option<(Block, f64)>, Option<Block>) {
    match picking {
        Some((b, _)) if aim != Some(b) || !hand_empty => (None, None),
        Some((b, t0)) if now - t0 >= PICK_HOLD => (None, Some(b)),
        p => (p, None),
    }
}

/// Seconds food is held at the mouth when eaten.
pub(crate) const EAT_S: f64 = 0.9;

/// Whether a held place button eats the next one: `since` seconds after the last, `hunger` points under full.
fn eats_on(since: f64, hunger: u8) -> bool {
    since >= EAT_S && hunger < engine::vitals::MAX
}

#[test]
fn held_food_is_eaten_one_after_another_until_full() {
    let full = engine::vitals::MAX;
    assert!(!eats_on(EAT_S * 0.5, full - 5), "still chewing");
    assert!(eats_on(EAT_S, full - 5));
    assert!(!eats_on(EAT_S * 9.0, full), "full: no more");
}

/// How far the hand is lifted to the mouth (0 not, 1 there) at clock `now`: food eaten at `ate_at` rises in a
/// fifth of EAT_S, is chewed and comes down in the last fifth.
pub(crate) fn mouth(now: f64, ate_at: f64) -> f32 {
    let t = (now - ate_at) / EAT_S;
    let e = if (0.0..=1.0).contains(&t) { (t / 0.2).min((1.0 - t) / 0.2).min(1.0) } else { 0.0 };
    (e * (1.0 + 0.08 * (now * 15.0).sin())) as f32
}

#[test]
fn the_hand_goes_to_the_mouth_while_eating_and_comes_back() {
    let at = |now: f64| mouth(now, 10.0);
    assert_eq!((at(9.9), at(10.0), at(10.0 + EAT_S + 0.01)), (0.0, 0.0, 0.0), "not before, from rest, back after");
    assert!(at(10.0 + EAT_S * 0.5) > 0.9, "at the mouth half way");
    assert!(at(10.0 + EAT_S * 0.1) < at(10.0 + EAT_S * 0.3), "rising");
    assert_eq!(mouth(50.0, f64::NEG_INFINITY), 0.0);
}

/// What the place button does with a bucket in hand (ADR 0432): `Some(true)` scoops, `Some(false)`
/// pours, None nothing. Right click scoops (held, again and again) into an empty or part full bucket; only shift and
/// right click pours, so a full bucket is never emptied by a click meant to scoop. `units` what it holds (`liquid::U` full).
pub(crate) fn bucket_press(shift: bool, empty: bool, units: i64) -> Option<bool> {
    if shift {
        (!empty && units > 0).then_some(false)
    } else {
        (empty || units < engine::liquid::U).then_some(true)
    }
}

/// The first cell of a body `d` cells big in which a door, hatch or switch has swung from `old` to `new`, and its sound row.
fn swung_aboard(d: IVec3, old: &[u16], new: &[u16]) -> Option<(IVec3, String)> {
    let (k, m) = old.iter().zip(new).enumerate().find(|(_, (a, b))| a != b && engine::edit::swings(**a, **b)).map(|(k, (_, m))| (k as i32, *m))?;
    Some((IVec3::new(k % d.x, k / d.x % d.y, k / (d.x * d.y)), engine::edit::swing_sound(m)?))
}

#[test]
fn a_door_aboard_is_heard_where_it_swings() {
    let (door, d, at) = (BLOCKS.id("iron door"), IVec3::new(3, 2, 4), 2 + 3 * (1 + 2 * 3));
    let mut old = vec![BLOCKS.id("stone"); 24];
    old[at] = door;
    let mut new = old.clone();
    assert_eq!(swung_aboard(d, &old, &new), None);
    new[0] = AIR;
    assert_eq!(swung_aboard(d, &old, &new), None, "a block gone is no door");
    new[at] = BLOCKS.get(door).unwrap().opens.unwrap();
    assert_eq!(swung_aboard(d, &old, &new), Some((IVec3::new(2, 1, 3), "open.iron".to_string())));
    assert_eq!(swung_aboard(d, &new, &old), Some((IVec3::new(2, 1, 3), "close.iron".to_string())));
}

/// The sound a bucket makes, and its pitch: what is hot enough to glow (lava, molten metal) is thick, and falls slow and deep.
fn bucket_sound(fill: bool, fluid: Option<u8>) -> (&'static str, f32) {
    let thick = fluid.is_some_and(|k| engine::fluids::FLUIDS.get(k).heat.as_ref().is_some_and(|h| h.pour > 150.0));
    (if fill { "bucket.scoop" } else { "bucket.pour" }, if thick { 0.55 } else { 1.0 })
}

#[test]
fn lava_leaves_a_bucket_deeper_than_water() {
    let kind = |name: &str| engine::fluids::FLUIDS.now().kind(name);
    assert_eq!(bucket_sound(true, kind("water")), ("bucket.scoop", 1.0));
    assert_eq!(bucket_sound(true, None), ("bucket.scoop", 1.0));
    assert_eq!(bucket_sound(false, kind("liquid nitrogen")), ("bucket.pour", 1.0));
    assert_eq!(bucket_sound(false, kind("lava")), ("bucket.pour", 0.55));
    assert_eq!(bucket_sound(false, kind("molten steel")), ("bucket.pour", 0.55));
}

#[test]
fn the_bucket_scoops_on_right_click_and_pours_only_with_shift() {
    let u = engine::liquid::U;
    assert_eq!(bucket_press(false, true, 0), Some(true), "empty: scoops");
    assert_eq!(bucket_press(false, false, u / 3), Some(true), "part full: scoops more");
    assert_eq!(bucket_press(false, false, u), None, "full: right click alone never pours");
    assert_eq!(bucket_press(true, false, u), Some(false), "shift pours");
    assert_eq!(bucket_press(true, false, u / 3), Some(false), "a part full one too");
    assert_eq!(bucket_press(true, true, 0), None, "nothing to pour");
}

/// Where a place goes when the aim is on a shaft or a rail (the developer, 2026-12-09): thin models whose cell the look
/// mostly enters from the top, so `edit::aim`'s cell before is the one over it (a rail there, held by nothing, the server
/// refused after the client had shown it). A place aimed in through its top goes in the cell beside it on the side the
/// look comes from instead, as one aimed at its side does; any other aim is `before` as ever.
pub(crate) fn beside_line(world: &World, hit: Block, before: Block, fwd: DVec3) -> Block {
    let id = world.block(hit);
    // (a lying shaft or a rail only: a gearbox, an upright shaft or a machine takes a place on its top, the review)
    let lying = engine::shaft::SHAFTS.of(id).is_some_and(|p| matches!(p.kind, engine::shaft::Kind::Shaft)) && engine::shaft::axis(id).is_some_and(|a| a.z == 0);
    let line = lying || engine::rail::ends(id).is_some();
    if !line || before.pos != hit.pos + glam::IVec3::Z || before.face != hit.face {
        return before;
    }
    let c = world.block_centre(hit);
    let side = |v: glam::IVec3| Block { pos: hit.pos + v, ..hit };
    // (the neighbour whose way from the cell points most back along the look)
    let best = [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y]
        .map(side)
        .into_iter()
        .filter(|n| Shape::one(*n).fits(world))
        .max_by(|a, b| (world.block_centre(*a) - c).dot(-fwd).total_cmp(&(world.block_centre(*b) - c).dot(-fwd)));
    // (looking nearly straight down no side is the look's: the cell over it, as ever; nor one that is not free)
    best.filter(|n| (world.block_centre(*n) - c).normalize().dot(-fwd) > 0.25 && world.block(*n) == AIR).unwrap_or(before)
}

#[test]
fn a_place_aimed_at_a_shaft_or_rail_from_above_goes_beside_it() {
    let mut w = World::new(768, 256, 1);
    let b = w.air_over_ground(0, w.bodies[0].spawn);
    let c = w.block_centre(b);
    let at = |v: glam::IVec3| Block { pos: b.pos + v, ..b };
    let over = at(glam::IVec3::Z);
    for name in ["wooden shaft", "rail"] {
        w.set_block(b, BLOCKS.id(name));
        // looking along the grid's +i from the cell before it (and down onto it): the piece goes in that cell, -i
        let fwd = (c - w.block_centre(at(-glam::IVec3::X))).normalize() - (w.block_centre(over) - c).normalize() * 0.8;
        assert_eq!(beside_line(&w, b, over, fwd.normalize()), at(-glam::IVec3::X), "{name}");
        let fwd = (c - w.block_centre(at(glam::IVec3::Y))).normalize() - (w.block_centre(over) - c).normalize() * 0.8;
        assert_eq!(beside_line(&w, b, over, fwd.normalize()), at(glam::IVec3::Y), "{name}");
        // aimed at its side, the cell before stays
        assert_eq!(beside_line(&w, b, at(glam::IVec3::X), fwd.normalize()), at(glam::IVec3::X), "{name}");
    }
    // straight down onto it: the cell over it, as ever
    let down = (c - w.block_centre(over)).normalize();
    assert_eq!(beside_line(&w, b, over, down), over, "straight down");
    // a gearbox (or an upright shaft, a machine) takes a place on its top
    w.set_block(b, BLOCKS.id("gearbox"));
    let fwd = (c - w.block_centre(at(-glam::IVec3::X))).normalize() - (w.block_centre(over) - c).normalize() * 0.8;
    assert_eq!(beside_line(&w, b, over, fwd.normalize()), over, "a gearbox");
    // another block: as ever
    w.set_block(b, BLOCKS.id("stone"));
    assert_eq!(beside_line(&w, b, over, DVec3::X), over);
}

/// Whether a place of block `m` over shape `s` is one the server takes as far as this client can tell (`engine::fall::hangs_unheld`:
/// a hanging block where nothing holds it, or in water): one it would refuse is not shown, so it never flashes in and out
/// (the developer, 2026-12-09: a rail over a rail).
pub(crate) fn place_holds(world: &World, s: &Shape, m: u16) -> bool {
    !s.cells().any(|b| world.block(b) == AIR && engine::fall::hangs_unheld(world, b, m))
}

#[test]
fn a_rail_where_nothing_holds_it_is_not_shown() {
    let mut w = World::new(768, 256, 1);
    let b = w.air_over_ground(0, w.bodies[0].spawn);
    let rail = BLOCKS.id("rail");
    assert!(place_holds(&w, &Shape::one(b), rail), "on the ground");
    w.set_block(b, rail);
    let over = Block { pos: b.pos + glam::IVec3::Z, ..b };
    assert!(!place_holds(&w, &Shape::one(over), rail), "over a rail, held by nothing");
    assert!(place_holds(&w, &Shape::one(over), BLOCKS.id("wooden shaft")), "a shaft needs no hold");
}

/// Whether the place button with a fire tool in hand strikes at an unlit furnace, or opens its window: by whether it was `ready` for a spark when its
/// window was last open (None: not known), and whether the tool has what makes its spark (`tinder`). Ready without tinder it strikes too: the server's
/// card says what is missing, where the window would only say to light it.
fn strikes(ready: Option<bool>, tinder: bool) -> bool {
    ready.unwrap_or(tinder)
}

#[test]
fn a_bow_drill_strikes_where_it_can_or_the_card_helps_and_else_opens_the_window() {
    assert!(strikes(Some(true), true) && strikes(Some(true), false), "laid ready: lit, or told of the tinder");
    assert!(!strikes(Some(false), true), "no fuel or no work in it: its window, to put some in");
    assert!(strikes(None, true) && !strikes(None, false), "not looked into yet");
}

/// Whether the place button claims the aimed bed (draft death's cost): only when no window (checked before) and
/// no pick-up takes the press, so a thing lying on a bed before leaves keeps its button.
pub(crate) fn claims(thing_aimed: bool, bed: bool) -> bool {
    bed && !thing_aimed
}

#[test]
fn a_bed_is_claimed_only_when_no_pick_up_takes_the_button() {
    assert!(!claims(true, true), "a thing lying on the bed is picked up");
    assert!(claims(false, true) && !claims(false, false));
    assert!(on_thing("R", true, false, true), "and the pick-up still has it");
}

/// Dev telescope (bugs/2026-11-29_15-30-09, docs/design/telescope.md): `reach` metres from the eye to the zoomed point,
/// fixed as it comes up; `zoom` 1 and up. At zoom z the drawing eye stands on the line of sight at `reach / z`
/// (`scope_eye`): the player stays, the stream loads the fine land there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scope {
    pub(crate) reach: f64,
    pub(crate) zoom: f64,
}

/// A wheel notch's zoom factor; the farthest a point is looked for along the view.
pub(crate) const SCOPE_STEP: f64 = 1.25;
const SCOPE_AIM: f64 = 2000.0;
/// How high over the foot of the view the words on what a prospecting tool looks for stand, px.
const SOUGHT_UP: f32 = 177.0;

/// Those words, how to change it, and where they begin across a view `lw` px wide: they end with the hotbar.
fn sought(lw: f32, set: Option<usize>, seeks: &[String]) -> (String, &'static str, f32) {
    let what = match set {
        // (a tool that finds a few kinds alone names them: other ore may lie near)
        _ if !seeks.is_empty() => crate::notices::sought_name(set.map_or("", |k| &engine::ore::SOUGHT[k].gives), seeks),
        Some(k) => engine::ore::SOUGHT[k].name.clone(),
        None => "Any ore".into(),
    };
    let (s, how) = (format!("Prospecting: {what}"), "  Shift + wheel");
    let x = lw / 2.0 + 268.0 - (s.len() + how.len()) as f32 * hud::ADV * hud::SMALL;
    (s, how, x)
}

/// How high over the foot of the view a note over the hotbar's right end stands: clear of survival's `bars`, and of what a tool looks for (`seeks`).
fn over_bars(bars: bool, seeks: bool) -> f32 {
    match (bars, seeks) {
        (_, true) => SOUGHT_UP + 24.0,
        (true, false) => SOUGHT_UP,
        (false, false) => 112.0,
    }
}

/// A note over the hotbar's right end, whose pane ends 268 px right of the middle, on a pane of its own as it is read over any ground.
fn right_note(p: &mut hud::Paint, y: f32, s: &str) {
    let x = p.w / 2.0 + 268.0 - s.len() as f32 * hud::ADV * hud::SMALL;
    p.rect(x - 8.0, y - 4.0, p.w / 2.0 + 276.0 - x, 22.0, [0.03, 0.06, 0.09, 0.8], 0);
    p.text_px(x, y, s, [1.0, 1.0, 1.0, 0.9], hud::SMALL);
}

/// The drawing eye within this many metres of the point: the server is sent it as the watch point, so the live
/// things there come (players, animals and events within `SEE`; the developer's call 3: by themselves).
pub(crate) const SCOPE_LIVE: f64 = 150.0;

/// The telescope item's zoom when first looked through (bugs/2026-11-30_19-20-07), and its least and most: the
/// player's own view narrowed, wherever it looks (the sky too), the wheel a step of `SCOPE_STEP`.
pub(crate) const GLASS: f64 = 8.0;
const GLASS_RANGE: (f64, f64) = (2.0, 64.0);
/// The telescope's zoom a wheel notch up (or down) from `z`, within `GLASS_RANGE`.
pub(crate) fn glass_step(z: f64, up: bool) -> f64 {
    (z * if up { SCOPE_STEP } else { 1.0 / SCOPE_STEP }).clamp(GLASS_RANGE.0, GLASS_RANGE.1)
}

/// The telescope's drawing eye for the eye `eye`: on its line of sight, `reach / zoom` short of the point.
pub(crate) fn scope_eye(eye: &Pose, s: Scope) -> Pose {
    Pose { pos: eye.pos + eye.fwd * s.reach * (1.0 - 1.0 / s.zoom), ..*eye }
}

/// The watch point to send for the eye `eye`: the point zoomed on, once the drawing eye is within `SCOPE_LIVE`.
pub(crate) fn scope_watch(eye: &Pose, s: Scope) -> Option<DVec3> {
    (s.reach / s.zoom <= SCOPE_LIVE).then(|| eye.pos + eye.fwd * s.reach)
}

/// How far the third-person camera sits from the head (ADR 0208), and how far short of a block in the way it
/// stops, so the near plane stays out of it.
pub(crate) const CAM_REACH: f64 = 4.0;
const CAM_GAP: f64 = 0.25;

/// On the way between two worlds the camera behind the helm rises this far over the ship, and goes this much further back, in ships' lengths, over some
/// `RISE_S` seconds: the pilot looks over the ship at the world ahead, which it hid.
const OVER: (f64, f64) = (0.62, 0.7);
pub(crate) const RISE_S: f64 = 1.5;

/// The camera `cam` behind a ship `long` m from corner to corner, risen by `share` of `OVER`; its look stays as it is. (Square to the look, however far up or
/// down that goes: halfway round the way the world ahead lies under the floor.)
fn over_ship(cam: Pose, long: f64, share: f64) -> Pose {
    let s = share * share * (3.0 - 2.0 * share);
    let up = (cam.up - cam.fwd * cam.fwd.dot(cam.up)).normalize_or_zero();
    Pose { pos: cam.pos + (up * OVER.0 - cam.fwd * OVER.1) * long * s, ..cam }
}

/// Third-person camera for `eye` (ADR 0208): `person` 1 behind the head looking where the player looks, 2 ahead looking
/// back; `reach` away along the look, or short of the first solid point, never through ground. Up is the eye's.
// shortcut: one ray in 5 cm steps, as `edit::aim`; a wall grazed beside the ray can cut the near plane: sweep a box when it shows
pub(crate) fn third_person(solid: impl Fn(DVec3) -> bool, eye: &Pose, person: u8, reach: f64) -> Pose {
    let dir = if person == 2 { eye.fwd } else { -eye.fwd };
    let hit = (0..).map(|k| k as f64 * 0.05).take_while(|t| *t <= reach).find(|t| solid(eye.pos + dir * *t));
    Pose { pos: eye.pos + dir * hit.map_or(reach, |t| (t - CAM_GAP).max(0.0)), fwd: -dir, up: eye.up }
}

impl App {
    /// Up from a ship's helm or out of a rover or diving craft. A press while the camera, a drone or a page has the keys is not for the seat.
    fn get_out(&mut self) {
        if self.menu.is_some() || self.texting() || self.drone.is_some() || self.photo.is_some() || self.avatar.is_some() || self.mount.is_some() {
            return;
        }
        if self.rover_in().is_some() {
            self.rover_out();
        } else if let Some(h) = self.helm.filter(|h| !h.mate) {
            // (a copilot gets up by the key held, as from any seat aboard: `Input::down`)
            // (the server takes the same word for sitting down: a second press before its answer would sit down again)
            if self.got_up.is_none_or(|t| t.elapsed().as_secs_f64() > 0.5) {
                self.got_up = Some(Instant::now());
                self.link.send(ToServer::Touch { id: h.body, at: DVec3::from_array(h.seat).floor().as_ivec3().to_array() });
            }
        }
    }

    /// Whether the view is from outside the player (F5, ADR 0208; photo mode): in play, not as a spectator (no body, ADR 0202).
    pub(crate) fn third(&self) -> bool {
        self.run == "play" && (self.person != 0 || self.photo.is_some()) && !self.spectator && self.drone.is_none() && self.avatar.is_none()
    }

    /// The camera for the eye `eye`: the eye itself, or in third person behind or ahead of the head. Aiming,
    /// digging and placing stay the eye's.
    pub(crate) fn camera(&self, eye: &Pose) -> Pose {
        if let Some(s) = self.scope {
            return scope_eye(eye, s);
        }
        if let Some(p) = &self.photo {
            return p.pose(eye);
        }
        if !self.third() {
            return *eye;
        }
        // (from a ship's helm the whole ship is in view, [draft])
        let cam = third_person(self.solid_to_camera(), eye, self.person, self.camera_reach(CAM_REACH));
        over_ship(cam, self.risen_over(), self.risen)
    }

    /// How long the ship is that the camera rises over between two worlds, m; none: 0. (A small ship on a huge one's clamp sees that one's hull round it.)
    fn risen_over(&self) -> f64 {
        let ship = self.helm.filter(|h| self.person == 1 && self.risen > 0.0 && h.dock == engine::ship::Dock::Away).and_then(|h| self.world.rigid.get(h.body));
        ship.map_or(0.0, |b| b.dims.as_dvec3().length())
    }

    /// How much further from the head than `camera_reach` the camera may be for that, m: photo mode begins where it is.
    pub(crate) fn risen_by(&self) -> f64 {
        self.risen_over() * (OVER.0 + OVER.1) * self.risen
    }
}

#[test]
fn the_telescope_moves_the_eye_along_the_look_and_watches_once_near() {
    let eye = Pose { pos: DVec3::new(0.0, 0.0, 100.0), fwd: DVec3::X, up: DVec3::Z };
    let s = |zoom| Scope { reach: 3000.0, zoom };
    // 1x: the eye itself; 10x: 300 m short of the point; no top: a million times, 3 mm short; the look and up kept
    assert_eq!(scope_eye(&eye, s(1.0)).pos, eye.pos);
    assert!((scope_eye(&eye, s(10.0)).pos - DVec3::new(2700.0, 0.0, 100.0)).length() < 1e-9);
    let deep = scope_eye(&eye, s(1e6));
    assert!((DVec3::new(3000.0, 0.0, 100.0) - deep.pos).length() < 0.01 && deep.fwd == eye.fwd && deep.up == eye.up);
    // the watch point: none while the eye is far, the point itself once within SCOPE_LIVE
    assert_eq!(scope_watch(&eye, s(10.0)), None);
    // the telescope item's zoom: a notch is a step, held within its range
    assert_eq!(glass_step(GLASS, true), GLASS * SCOPE_STEP);
    assert_eq!(glass_step(GLASS_RANGE.1, true), GLASS_RANGE.1);
    assert_eq!(glass_step(GLASS_RANGE.0, false), GLASS_RANGE.0);
    assert_eq!(scope_watch(&eye, s(3000.0 / SCOPE_LIVE)), Some(DVec3::new(3000.0, 0.0, 100.0)));
}

/// Between two worlds what lies ahead is seen past the ship: from the risen camera no line within some degrees of its look meets the hull, which stays in the
/// picture under it; before it rises it is the camera it was.
#[test]
fn the_camera_rises_over_a_ship_between_two_worlds() {
    // (as long as high, the most it hides; the ready-made ship is slimmer)
    let half = DVec3::new(4.0, 4.0, 10.0);
    let long = 2.0 * half.length();
    for look in [0.0f64, 45.0, -45.0, 60.0, -60.0, 88.0, -88.0] {
        let (sin, cos) = look.to_radians().sin_cos();
        let eye = Pose { pos: DVec3::ZERO, fwd: DVec3::new(cos, 0.0, sin), up: DVec3::Z };
        let cam = third_person(|_| false, &eye, 1, long * 1.6 + CAM_REACH);
        assert_eq!(over_ship(cam, long, 0.0).pos, cam.pos);
        let cam = over_ship(cam, long, 1.0);
        assert!(cam.fwd == eye.fwd && cam.up == eye.up);
        let up = DVec3::new(-sin, 0.0, cos);
        let down = |c: DVec3| {
            let d = c - cam.pos;
            (-d.dot(up)).atan2(d.dot(cam.fwd)).to_degrees()
        };
        let side = |k: usize, b: usize, r: f64| if k & b == 0 { r } else { -r };
        let all = (0..8).map(|k| down(DVec3::new(side(k, 1, half.x), side(k, 2, half.y), side(k, 4, half.z))));
        let (top, foot) = all.fold((f64::MAX, f64::MIN), |(a, b), d| (a.min(d), b.max(d)));
        assert!(top > 2.0 && foot < 33.0, "looking {look} up: {top} to {foot} degrees under the look");
    }
}

#[test]
fn the_third_person_camera_sits_behind_or_ahead_and_stops_at_a_block() {
    let eye = Pose { pos: DVec3::new(10.0, 20.0, 30.0), fwd: DVec3::X, up: DVec3::Z };
    // open air: 4 m behind looking the player's way, 4 m ahead looking back, the up kept
    let back = third_person(|_| false, &eye, 1, CAM_REACH);
    assert_eq!((back.pos, back.fwd, back.up), (eye.pos - DVec3::X * CAM_REACH, DVec3::X, DVec3::Z));
    let front = third_person(|_| false, &eye, 2, CAM_REACH);
    assert_eq!((front.pos, front.fwd, front.up), (eye.pos + DVec3::X * CAM_REACH, -DVec3::X, DVec3::Z));
    // a wall 2 m behind: the camera stops short of it, in the air, still looking the player's way
    let wall = |p: DVec3| p.x <= 8.0;
    let back = third_person(wall, &eye, 1, CAM_REACH);
    assert!(!wall(back.pos) && (back.pos.x - (8.0 + CAM_GAP)).abs() < 0.06, "at {}", back.pos.x);
    assert_eq!(back.fwd, DVec3::X);
    // the wall is not in the way of the view from the front
    assert_eq!(third_person(wall, &eye, 2, CAM_REACH).pos, front.pos);
    // a buried eye: the camera stays in the head, never behind it in the rock
    assert_eq!(third_person(|_| true, &eye, 1, CAM_REACH).pos, eye.pos);
}

#[test]
fn a_held_place_button_picks_a_thing_up_once_with_the_hand_empty() {
    let b = Block { body: 0, face: 2, pos: IVec3::new(5, 6, 7) };
    let other = Block { pos: IVec3::new(6, 6, 7), ..b };
    assert!(on_thing("L", true, false, false) && on_thing("L", true, false, true), "the dig button takes it whatever is in hand");
    assert!(on_thing("R", true, false, true) && !on_thing("R", true, false, false), "the place button only with the hand empty");
    assert!(!on_thing("L", false, false, true) && !on_thing("R", false, false, true), "nothing aimed at");
    assert!(on_thing("L", true, true, false) && on_thing("L", true, true, true), "a plant is cut by the dig button");
    assert!(!on_thing("R", true, true, true), "the place button does not pick a plant");
    // held: nothing before PICK_HOLD, the take once at it, then nothing more
    let p = Some((b, 10.0));
    assert_eq!(pick_step(p, Some(b), true, 10.0 + PICK_HOLD * 0.5), (p, None));
    let (p2, took) = pick_step(p, Some(b), true, 10.0 + PICK_HOLD);
    assert_eq!((p2, took), (None, Some(b)));
    assert_eq!(pick_step(p2, Some(b), true, 11.0), (None, None), "once");
    // the aim left it, or the hand took something: let go, even past the time
    assert_eq!(pick_step(p, Some(other), true, 12.0), (None, None));
    assert_eq!(pick_step(p, None, true, 12.0), (None, None));
    assert_eq!(pick_step(p, Some(b), false, 12.0), (None, None));
}

#[test]
fn the_wheel_steps_through_the_hotbar_round_its_ends() {
    // bugs/2026-11-11_13-14-13
    assert_eq!((wheel_slot(0, true), wheel_slot(4, true), wheel_slot(8, true)), (1, 5, 0));
    assert_eq!((wheel_slot(0, false), wheel_slot(5, false)), (8, 4));
}

impl App {
    /// One input of run=play's building, from keyboard, mouse or acts=: L/R press and l/r release dig and place; h
    /// hammer, b bucket, q cycles box/cylinder/cone; up/down a cylinder's or cone's height; C and c zoom; 1-9 hotbar
    /// slot; m:dx:dy turns the look.
    pub(crate) fn act(&mut self, a: &str) {
        // a camera drone flown ([draft]) takes the buttons and the wheel
        if self.drone_act(a) || self.photo_act(a) || self.gesture_act(a) || self.print_act(a) || self.signal_act(a) {
            return;
        }
        // (a rover sat in or looked at, ADR 0627: `rovers`)
        if self.rover_act(a) {
            return;
        }
        match a {
            // a star telescope looked through ([draft], `telescope`): the place button or Esc leaves it, the dig button
            // held maps Luna's ground where it looks
            "R" | "esc" if self.mount.is_some() && self.menu.is_none() => self.mount_leave(),
            "L" | "l" if self.mount.is_some() => {
                if let Some(m) = self.mount.as_mut() {
                    m.held = (a == "L").then(Instant::now);
                    if let Some((id, c)) = m.aboard {
                        self.link.send(ToServer::Sight((a == "L").then_some((id, c.to_array()))));
                    }
                }
            }
            // a copilot has the picture of the ship on it, whatever is in hand (`shipcheck`; on the ground it stands there anyway)
            "R" if self.is_mate() && self.menu.is_none() => {
                if self.helm.as_ref().is_some_and(|h| !crate::shipcheck::stands(h)) {
                    self.shipcheck.on = !self.shipcheck.on;
                }
            }
            // the star telescope under the feet, or up to 3 m under a flyer's, looked through (off-screen films:
            // `say:/place star telescope` first)
            // the look turned to the nearest block of that name in the ship one is in, for films: `aboard:sleeping pod`, then `R`
            a if a.starts_with("aboard:") => self.look_aboard(&a[7..]),
            "mount" => {
                let up = phys::up(&self.world, self.me.pos);
                let tele = BLOCKS.id("star telescope");
                if let Some(b) = (0..4).map(|k| self.world.block_at(self.me.pos - up * (0.5 + k as f64))).find(|b| self.world.block(*b) == tele) {
                    self.mount_use(b);
                }
            }
            // a dev tool in hand (ADR draft-dev-tools, `devtools`): either button held fires it, the wheel sets its
            // power, `devpower:<p>` too (off-screen films)
            "L" | "R" if self.dev_tool().is_some() => self.dev.firing = true,
            // Shift and the wheel with a prospecting tool in hand: the ore it looks for, `seek:up` and `seek:down` too (films)
            "up" | "down" if self.shift && !self.flying && self.scope.is_none() && !self.looking && self.seeker().is_some() => self.seek_step(a == "up"),
            "seek:up" | "seek:down" => self.seek_step(a == "seek:up"),
            "up" | "down" if self.dev.wheel(self.dev_tool(), a == "up") => {}
            a if a.starts_with("devpower:") => {
                if let (Some(k), Ok(p)) = (self.dev_tool(), a[9..].parse::<f32>()) {
                    self.dev.power[k] = p.clamp(engine::net::DEV_POWER.0, engine::net::DEV_POWER.1);
                }
            }
            // the telescope in hand (bugs/2026-11-30_19-20-07): the place button held looks through it, a
            // spectator's too; the wheel zooms it while looking, `glass:<zoom>` sets it (off-screen films)
            "R" if self.telescope_in_hand() => self.looking = true,
            // (a door, a chest or a seat looked at is used, whatever is in hand)
            "R" if !self.spectator && !self.hammer && !self.flying && self.use_target().is_none() && self.aim_cart.is_none() && engine::items::grapple_at(&self.inv, self.slot) => self.fire_hook(),
            "up" | "down" if self.looking => self.glass = glass_step(self.glass, a == "up"),
            a if a.starts_with("glass:") => {
                if let Ok(z) = a[6..].parse::<f64>() {
                    self.glass = z.clamp(GLASS_RANGE.0, GLASS_RANGE.1);
                }
            }
            // a spectator acts on nothing and always flies (ADR 0202): no dig, place, pick-up or use, no landing
            "L" | "R" | "fly" if self.spectator => {}
            // a pole line aimed at with the line coil or a pick in hand ([draft]): that one span comes down
            "R" if self.aim_line.is_some() && self.takes_lines() => {
                let (a, b) = self.aim_line.unwrap();
                self.link.send(ToServer::UseSpan(a, b));
                self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
            }
            // a rigid body aimed at (bugs/2026-11-26_14-51-04): the dig button breaks its block, the place button
            // puts the block in hand on it; the server judges both and sends the body again
            // (survival's break is held for the block's dig time: `body_dig_step`)
            // the crouch key pressed in a seat ([draft]; a chair, a cart and a bed go by the key held, `phys::sit`)
            "getout" => self.get_out(),
            // at a ship's helm (ADR 0608): the map key shows where it can fly (`globe_ui`), and a number picks a body without it; the number
            // again flies by hand
            // (on its way between two worlds the ship flies itself: the place button goes to a drone at a base, `drone`)
            "R" if self.helm.is_some() && self.crosses() && self.drone_waits() => self.link.send(ToServer::Drone(engine::drone::Order::Call)),
            "L" | "R" if self.helm.is_some() => {}
            // (flown by hand they pick what the computer holds, `attitude`)
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if self.steers() && self.flies() => {
                if let Some(h) = engine::attitude::HOLDS.get(a.parse::<usize>().unwrap() - 1) {
                    self.link.send(ToServer::Steer(Some(*h)));
                }
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if self.goes_places() && self.flies() => {
                let to = a.parse::<u16>().unwrap() - 1;
                if (to as usize) < self.world.bodies.len() {
                    let again = self.helm.unwrap().to.is_some_and(|t| engine::ship::Goal::of(t).body() == Some(to));
                    self.link.send(ToServer::Bound((!again).then_some(to)));
                }
            }
            // (a nav table aboard, ADR 0614)
            "R" if self.aim_body.is_some_and(|(id, _, hit, _)| self.world.rigid.get(id).and_then(|b| BLOCKS.get(b.cell(hit))).is_some_and(|d| d.window.as_deref() == Some("map"))) => self.act("map"),
            // a building plan in hand used on a yard in orbit (ADR 0626): on a cockpit it draws the ship, on the berth its cranes build it
            "R" if self.yard_plan().is_some() => {
                let (id, hit) = self.yard_plan().unwrap();
                if self.hand_sent != Some(self.slot) {
                    self.link.send(ToServer::Hand(self.slot as u8));
                    self.hand_sent = Some(self.slot);
                }
                self.link.send(ToServer::Touch { id, at: hit.to_array() });
                self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
                self.audio.play("ui.pick", None, 1.0, 1.0, false);
            }
            // the star telescope of a ship in flight, looked through as one on the ground
            "R" if self.scope_aboard().is_some() => {
                let (id, hit) = self.scope_aboard().unwrap();
                self.mount_aboard(id, hit);
            }
            // (and a hole a meteoroid made in its hull or what broke in it, `dangers`; a seat, a bed and a garden bed aboard, `voyage`)
            "R" if self.aim_body.is_some_and(|(id, _, hit, _)| self.holed(id, hit) || self.used_aboard(id, hit).is_some() || self.world.rigid.get(id).and_then(|b| BLOCKS.get(b.cell(hit))).is_some_and(|d| engine::ship::is_helm(d.id) || d.opens.is_some() || engine::airship::is_fed(d.id) || engine::ship::is_yards(d.id) || !self.shift && (self.rigid.get(&id).is_some_and(|s| s.yard) && engine::recipes::RECIPES.furnace(d.id).is_some() || self.world.rigid.decks.contains(&id) && (matches!(d.window.as_deref(), Some("chest" | "workbench")) || engine::recipes::RECIPES.furnace(d.id).is_some() || engine::multiblocks::formed(d.id).is_some())) || d.dial.is_some_and(|k| !engine::dials::rules(k).is_empty()))) => {
                let (id, _, hit, _) = self.aim_body.unwrap();
                let hit = self.used_aboard(id, hit).unwrap_or(hit);
                if self.hand_sent != Some(self.slot) {
                    self.link.send(ToServer::Hand(self.slot as u8));
                    self.hand_sent = Some(self.slot);
                }
                self.link.send(ToServer::Touch { id, at: hit.to_array() });
                self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
            }
            "L" if self.aim_body.is_some() && !self.creative => self.body_held = true,
            "L" | "R" if self.aim_body.is_some() => {
                let (id, _, hit, before) = self.aim_body.unwrap();
                let (at, material) = if a == "L" { (hit, AIR) } else { (before, self.slot_block(self.slot).unwrap_or(AIR)) };
                if a == "L" || material != AIR {
                    self.link.send(ToServer::Body { seq: self.pred.fresh(), id, at: at.to_array(), material });
                    self.swung(self.start.elapsed().as_secs_f64(), if a == "L" { engine::hand::Swing::Dig } else { engine::hand::Swing::Place });
                }
            }
            // one of the Indigenti looked at: spoken to, whatever is in hand (`people`)
            "R" if self.aim_animal.is_some_and(|id| engine::people::of(id).is_some()) => self.link.send(ToServer::Talk(self.aim_animal.unwrap())),
            "L" if self.aim_animal.is_some_and(|id| engine::people::of(id).is_some()) => {}
            // a cart looked at (ADR 0402): taken up, or ridden or opened; one in hand put on the rail looked at
            "L" | "R" if self.aim_cart.is_some() => self.use_cart(self.aim_cart.unwrap(), a == "L"),
            "R" if self.cart_goes().is_some() => self.put_cart(self.cart_goes().unwrap()),
            // a plan for the builder robots in hand: used on any block, a chest too ([draft])
            "R" if self.plan_target().is_some() => self.use_plan(self.plan_target().unwrap()),
            // A block with a window (a workbench, ADR 0140): place uses it, whatever is in hand, before a pick-up,
            // pour, strike or place against it; a fire tool on a furnace lights it (ADR 0283) before its window opens.
            "R" if self.kindle_target().is_some() => self.strike(),
            // a hoe on dirt or grass tills it, a potato or a carrot on farmland plants it (simple farming)
            "R" if self.farm_target().is_some() => self.strike(),
            // a copper wrench on a pipe segment makes it clear, or a clear one solid again
            "R" if self.wrench_target().is_some() => {
                let pipe = self.wrench_target().unwrap();
                self.link.send(ToServer::Wrench(pipe));
                // (the server's change of the pipe is no edit and plays nothing)
                self.audio.play("wrench.turn", Some(self.world.block_centre(pipe)), 1.0, 1.0, true);
                self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
            }
            "R" if self.use_target().is_some() => self.use_block(),
            "R" if self.rover_goes().is_some() => self.put_rover(self.rover_goes().unwrap()),
            // an animal aimed at: the dig button hits it (ADR 0211); the server judges reach and the wait
            "L" if self.aim_animal.is_some() => {
                let id = self.aim_animal.unwrap();
                self.link.send(ToServer::Hit(id));
                // (its wound goes where this look meets it)
                let now = std::time::Instant::now();
                if let Some(feet) = self.animal_at(id, now) {
                    self.blows.retain(|_, b| now.duration_since(b.2).as_secs_f32() < crate::frame::BLOW_S);
                    self.blows.insert(id, (self.aim_from.0 - feet, self.aim_from.1, now));
                }
                self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Strike);
            }
            // a pick-up aimed at by its own faces (ADR 0144): the dig button takes it at once (it has
            // no dig rule), the place button held `PICK_HOLD` with no block in hand picks it up (`picks_with`)
            "L" | "R" if on_thing(a, self.aim_thing.is_some(), self.aim_plant(), self.hand_picks()) => {
                let b = self.aim_thing.unwrap().0;
                if a == "L" {
                    self.take(b);
                    // (held on, the next plant looked at goes too, then the block: `dig_next`)
                    let now = self.start.elapsed().as_secs_f64();
                    if self.creative {
                        self.repeat = Some((true, now + CREATIVE_REPEAT_S));
                    } else {
                        self.dig_on = Some(now);
                    }
                } else {
                    self.picking = Some((b, self.start.elapsed().as_secs_f64()));
                }
            }
            // a sleeping place claimed (draft death's cost): last of the uses, the server answers in chat
            "R" if claims(self.aim_thing.is_some() && !self.aim_plant(), self.bed_target().is_some()) => {
                self.link.send(ToServer::Use(self.bed_target().unwrap()));
            }
            // clothes, armour, a pack or steam gear in hand: the place button puts it on, what was worn there comes into
            // the hand (bugs/2026-12-08_21-01-40)
            "R" if !self.hammer && self.wears_at().is_some() => {
                let to = self.wears_at().unwrap() as u16;
                self.send_items((engine::items::Holder::Ape, self.slot as u16), (engine::items::Holder::Ape, to), 1);
            }
            // a food in hand: the place button eats one (ADR 0210); the server says whether it was
            "R" if self.food_in_hand() => {
                self.eat_once();
                self.eating = true;
            }
            // a bucket in hand (ADR 0217): right click scoops the fluid aimed at, again every SCOOP_S while held;
            // shift and right click pours it out before the face aimed at (`bucket_press`); the server judges each.
            // In creative too (bugs/2026-11-29_15-13-57)
            "R" if self.bucket_in_hand().is_some() => {
                if self.bucket_once() == Some(true) {
                    self.scoop = Some(self.start.elapsed().as_secs_f64() + SCOOP_S);
                }
            }
            // a prospecting tool on hard rock strikes it (ADR 0138)
            "R" if self.prospect_target().is_some() => self.strike(),
            // a knife on a rubber tree's log taps its latex (the developer, 2026-12-09)
            "R" if self.tap_target().is_some() => self.strike(),
            // creative's bare hands (bugs/2026-11-25_20-01-46): a block goes or comes at the press, and again every
            // CREATIVE_REPEAT_S while held, with no held ghost; the hammer keeps its drag
            "L" | "R" if self.creative && !self.hammer && !(a == "R" && self.lays_belts()) => {
                let dig = a == "L";
                self.creative_hit(dig);
                self.repeat = Some((dig, self.start.elapsed().as_secs_f64() + CREATIVE_REPEAT_S));
            }
            // a hammer on soft ground hears no ore: said, not left a press that does nothing
            "R" if self.seeker().is_some() && self.aim.is_some_and(|(hit, _)| BLOCKS.solid(self.world.block(hit))) => {
                self.notice(crate::notices::no_rock());
            }
            "L" | "R" => {
                let dig = a == "L";
                if dig && !self.creative {
                    self.dig_on = Some(f64::NEG_INFINITY);
                }
                if let Some(at) = self.aim.map(|(hit, before)| self.anchor(hit, before, dig)) {
                    self.held = Some((dig, at, at));
                    self.belt_left = self.inv.get(self.slot).copied().flatten().map_or(0, |s| s.n as u32);
                    // (a belt put on another's front runs on as it does)
                    self.belt_way = self.aim.and_then(|(hit, _)| Some((hit, engine::belt::runs(self.world.block(hit))?))).filter(|(hit, d)| hit.pos + *d == at.pos).map(|h| h.1);
                } else if dig {
                    // a swing at the air (bugs/2026-11-29_15-07-10): every left click is seen
                    self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Dig);
                }
            }
            "l" | "r" => {
                self.dev.firing = false;
                if a == "r" {
                    self.picking = None;
                    self.looking = false;
                    self.let_go();
                } else {
                    (self.body_held, self.body_dig) = (false, None);
                }
                self.repeat = self.repeat.filter(|r| r.0 != (a == "l"));
                if a == "r" {
                    (self.scoop, self.eating) = (None, false);
                }
                if a == "l" {
                    self.dig_on = None;
                }
                // a survival dig goes once held for its time (`dig_step`), not on letting go (ADR 0034)
                if let Some((dig, at, end)) = self.held.take().filter(|h| h.0 == (a == "l") && !(h.0 && !self.creative)) {
                    if !dig && self.lays_belts() {
                        // (let go on a chest or machine beside the last belt: it runs into that)
                        let into = self.aim.filter(|(hit, _)| (hit.body, hit.face) == (at.body, at.face) && BLOCKS.get(self.world.block(*hit)).is_some_and(|d| d.window.is_some())).map(|(hit, _)| hit.pos - at.pos);
                        let into = into.filter(|d| d.z == 0 && d.x.abs() + d.y.abs() == 1 && self.belt_way.is_none_or(|w| *d != -w));
                        self.lay_belt(at, into.or(self.belt_way));
                    } else if let Some(s) = self.shape(dig, at, end) {
                        self.apply(&s, dig, None);
                    }
                }
            }
            // (put away its shape stays: a stray press changed what it would build next, unseen)
            "b" if !self.hammer => {}
            "b" => {
                self.tool.kind = match self.tool.kind {
                    Kind::Box => Kind::Cylinder,
                    Kind::Cylinder => Kind::Cone,
                    Kind::Cone => Kind::Box,
                }
            }
            // C held zooms (it is read from the held keys); acts press it with C, let go with c
            "C" => self.zoomed = true,
            "c" => self.zoomed = false,
            // the zoom's key: held, or pressed once to stay (the settings' choice)
            "zoom" => self.zoomed = self.settings.at(S::ZoomMode) == 0 || !self.zoomed,
            "unzoom" => self.zoomed &= self.settings.at(S::ZoomMode) == 1,
            "sprint" => self.sprint_latch = !self.sprint_latch,
            "autorun" => self.strides.press(self.sprint_latch || self.settings.held(&self.keys, Act::Sprint)),
            // Menu by keys: next and prev move the rows, go presses one (a slider types its number), nudge+ and nudge-
            // change a value; scroll:n moves the rows' window; bind:name gives a waiting key row its key (bind:none
            // clears it); remove: the world under the row, asked first (Delete).
            "remove" => {
                let (x, y) = self.pointer;
                let under = self.menu_boxes.iter().position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]).map(|v| v + self.scroll);
                match (self.menu, self.sel.or(under)) {
                    (Some(Menu::Worlds), Some(k)) => self.ask_remove(k),
                    (Some(Menu::Waypoints), Some(k)) if crate::menu::way_at(k, self.waypoints.len()).is_some() => self.remove_waypoint(k - crate::menu::WAY_TOP),
                    (Some(Menu::Notes), Some(k)) if k > 0 && self.edit.is_none() => self.notes_remove(k - 1),
                    _ => {}
                }
            }
            "next" => self.select(1),
            "prev" => self.select(-1),
            "go" => {
                if let Some(k) = self.sel {
                    if self.menu_sliders().get(k).is_some_and(|s| s.is_some()) {
                        self.edit = Some((k, String::new()));
                    } else {
                        self.menu_press(k, false);
                    }
                }
            }
            "nudge+" | "nudge-" if self.menu == Some(Menu::Guide) => self.guide_step(if a == "nudge+" { 1 } else { -1 }),
            "esc" if self.menu == Some(Menu::Guide) => self.guide_close(),
            // a tap of the guide's key: a craft's keys or a blueprint's shown or folded
            "keys" => self.keys_shown.tap(),
            // a guide by script (ADR 0239): guide:<name> opens one, guide:next|back|pause|again|close|turn:<deg>|zoom:<x>
            a if a.starts_with("guide:") => self.guide_act(&a[6..]),
            "nudge+" | "nudge-" => self.nudge(a == "nudge-"),
            // pitch:deg looks up or down, a scripted shot's aim (the mouse's look)
            a if a.starts_with("pitch:") => self.pitch = a[6..].parse::<f64>().map_or(self.pitch, |d| d.to_radians().clamp(-1.55, 1.55)),
            // the body turned by that many degrees (to the left), as the mouse turns it: a filmed walk aimed (ADR 0266)
            "deep one" => self.ocean.film = true,
            a if a.starts_with("yaw:") => self.turn += a[4..].parse::<f64>().map_or(0.0, f64::to_radians),
            a if a.starts_with("scroll:") => self.scroll_by(a[7..].parse().unwrap_or(0)),
            a if a.starts_with("bind:") => self.bind_to(Bind::parse(&a[5..])),
            // the settings screen's pages: tab:<k>, tab:next, tab:prev (Q and E)
            a if a.starts_with("tab:") => self.settings_tab(&a[4..]),
            // key+:name and key-:name press and let go of a key or button itself (KeyW, Mouse1), through the
            // settings' bindings as the keyboard does
            a if a.starts_with("key+:") || a.starts_with("key-:") => {
                if let Some(b) = Bind::parse(&a[5..]) {
                    self.bind_event(b, a.starts_with("key+"), true);
                }
            }
            // The wheel (bugs/2026-11-11_13-14-13): a cylinder's or cone's height while the hammer holds one, else
            // flight speed while flying, else the hotbar slot. Dev telescope (bugs/2026-11-29_15-30-09): Z raises or
            // lowers it, the wheel zooms, `scope:<zoom>` sets it (off-screen films).
            "telescope" => self.telescope(),
            "up" | "down" if self.scope.is_some() => {
                let s = self.scope.as_mut().unwrap();
                s.zoom = (s.zoom * if a == "up" { SCOPE_STEP } else { 1.0 / SCOPE_STEP }).clamp(1.0, 1e9);
            }
            a if a.starts_with("scope:") && self.scope.is_some() => {
                if let Ok(z) = a[6..].parse::<f64>() {
                    self.scope.as_mut().unwrap().zoom = z.clamp(1.0, 1e9);
                }
            }
            "up" | "down" if self.hammer && self.tool.kind != Kind::Box => {
                self.tool.height = (self.tool.height + if a == "up" { 1 } else { -1 }).clamp(1, edit::MAX_SIDE);
            }
            "up" | "down" if self.flying && self.avatar.is_none() => {
                let f = if a == "up" { 1.25 } else { 1.0 / 1.25 };
                self.fly_speed = (self.fly_speed * f).clamp(1.0, phys::FLY_MAX);
            }
            "up" | "down" => self.act(&(wheel_slot(self.slot, a == "down") + 1).to_string()),
            // the waypoints' marks on and off (bugs/2026-11-11_13-16-39), kept in the settings
            // the globe map (ADR 0077): M, and its acts= inputs
            a if a == "map" || a.starts_with("globe:") => self.globe_act(a),
            // P: the map on its Factory view (ADR 0592)
            "factory" => self.toggle_factory(),
            a if a.starts_with("alarm:") => self.alarm_shown(&a[6..]),
            a if a.starts_with("factory:") => self.factory_page(&a[8..]),
            // F7: the overlays' page ([draft], `overlays`), and the overlays themselves by name (acts=)
            "overlays" => {
                let shut = self.menu == Some(Menu::Overlays);
                if shut || self.menu.is_none() {
                    self.set_menu((!shut).then_some(Menu::Overlays));
                }
            }
            "gas" => self.overlay_act("gases"),
            a if a.starts_with("overlay:") => self.overlay_act(&a[8..]),
            // mirror building: through the aimed block, then between it and the next, then off
            "mirror" if self.menu.is_none() && !self.texting() && !self.hands_away() => {
                // (while it is on, its panel says what it does and what the key does next: `blueprint::mirror_words`)
                let say = match (self.mirror, self.aim) {
                    (None, None) => Some("Mirror: look at the block in the middle of what you build"),
                    (None, Some((hit, _))) => {
                        self.mirror = Some(engine::mirror::Mirror::along(hit, edit::look_turn(&self.world, hit, self.me.fwd)));
                        None
                    }
                    (Some(m), _) if !m.between => {
                        self.mirror = Some(engine::mirror::Mirror { between: true, ..m });
                        None
                    }
                    _ => {
                        self.mirror = None;
                        Some("Mirror off")
                    }
                };
                if let Some(say) = say {
                    self.notice(engine::notice::Notice::told(engine::notice::Tone::Info, "mirror", say));
                }
                self.link.send(ToServer::Mirror(self.mirror));
            }
            // at a ship's helm: stand still beside what is looked at (the server finds what)
            "manual" if self.goes_places() && self.flies() && self.menu.is_none() && !self.texting() => {
                let on = self.steers();
                self.link.send(ToServer::Steer((!on).then(Default::default)));
            }
            "match" if self.avatar.is_some() && self.menu.is_none() && !self.texting() => self.link.send(ToServer::Drone(engine::drone::Order::Leave)),
            "match" if self.flies() && self.menu.is_none() && !self.texting() => self.link.send(ToServer::Match),
            "ping" => self.ping_due = self.menu.is_none() && !self.texting(),
            "waypoints" => {
                self.show_marks();
                let on = self.settings.on(S::Marks);
                self.notice(engine::notice::Notice::new(engine::notice::Tone::Info, "waypoints", if on { "Waypoints shown" } else { "Waypoints hidden" }, crate::guide::keyed(if on { "" } else { "{waypoint_overlay}: show them again" }, &self.settings)));
            }
            // F10: the playtest menu, opened or closed (bugs/2026-11-11_13-12-42)
            "f10" if !self.texting() => self.set_menu(match self.menu {
                None => Some(Menu::Playtest),
                Some(Menu::Playtest) => None,
                m => m,
            }),
            // off-screen films: what the hotbar holds of clothes and gear, put on
            "wear" => {
                for k in 0..engine::items::HOTBAR {
                    if let Some(to) = self.inv[k].and_then(|s| self.worn_in(s.item)).filter(|&to| self.inv[to].is_none()) {
                        self.send_items((engine::items::Holder::Ape, k as u16), (engine::items::Holder::Ape, to as u16), 1);
                    }
                }
            }
            // space twice within FLY_TAP seconds takes off or lands (creative, ADR 0023)
            "space" => {
                let now = Instant::now();
                if self.space_at.is_some_and(|t| (now - t).as_secs_f64() < self.settings.get(S::FlyTap)) {
                    self.space_at = None;
                    self.act("fly");
                } else {
                    self.space_at = Some(now);
                }
            }
            "fly" if self.avatar.is_some() => {}
            "fly" if self.creative => self.flying = !self.flying,
            "fly" if engine::items::drives(&self.inv).is_some() => self.flying = !self.flying && !self.me.on_ground,
            "fly" if engine::items::suit_worn(&self.inv).is_some_and(|(_, s)| s.drive.is_some()) => self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "armour", "Out of helium-3", "Use some from your hand to fill the lunar armour")),
            // (without either, two quick jumps are just that: a line about flying in the chat was noise)
            "fly" => {}
            // Q drops one of the stack in hand on the ground, Ctrl+Q all of it (bugs/2026-11-29_15-07-59), as the
            // inventory's throw; `dropall` all of it by script
            "drop" | "dropall" if self.dead.is_none() && !self.spectator => {
                // (a menu open hears no held keys: Ctrl is asked of the keyboard, bugs/2026-12-23_14-27-54)
                let all = a == "dropall" || self.ctrl || self.settings.held(&self.keys, Act::Sprint);
                // (the inventory open: the ape's slot under the pointer, as Minecraft's Q)
                let open = self.menu == Some(Menu::Inventory);
                let Some(slot) = (if open { self.hovered_ape_slot() } else { Some(self.slot) }) else { return };
                let n = drops(self.inv.get(slot).copied().flatten(), all, !open && (self.steers() || phys::free(&self.world, &self.me, self.flying)));
                if n > 0 {
                    self.send_items((engine::items::Holder::Ape, slot as u16), (engine::items::Holder::Ground, 0), n);
                    self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Drop);
                }
            }
            // the best fitting food of the pack, whatever is in hand (E rolls out in free flight)
            "meal" if self.menu.is_none() && !self.meal_rolls() => self.meal(),
            // the pack's next row into the hotbar, with Shift the last one
            "row" | "row-" if self.menu.is_none() && self.dead.is_none() && !self.spectator => {
                self.link.send(ToServer::Rows { back: a == "row-" || self.shift });
                self.audio.play("ui.tick", None, 1.0, 1.0, false);
            }
            // F swaps the hand's stack and the offhand's (ADR 0321)
            "offhand" if self.dead.is_none() && !self.spectator => {
                if let Some((from, to, n)) = offhand_swap(self.slot, &self.inv) {
                    let ape = engine::items::Holder::Ape;
                    self.send_items((ape, from as u16), (ape, to as u16), n);
                }
            }
            // (creative's alone: the server takes no shape from survival, and up it hid the hand and shut off half the uses,
            // bugs/2026-12-25_06-57-24)
            "h" => self.hammer = self.creative && !self.spectator && !self.hammer,
            // the chat and the bug report (ADR 0023): t opens the chat, / opens it on a command, type:x writes,
            // back takes a character, enter sends or saves, cancel closes; say:x sends a line at once
            "t" | "/" if !self.texting() => {
                self.typing = Some(if a == "/" { "/".into() } else { String::new() });
                // the up arrow first recalls the lines sent before; typing shows the completions
                (self.recall, self.pick, self.chat_scroll) = (None, None, 0);
                // (the last hundred are kept to recall)
                self.sent.drain(..self.sent.len().saturating_sub(100));
                self.mouse = (0.0, 0.0);
                self.keys.clear();
                self.zoomed &= self.settings.at(S::ZoomMode) == 1;
                self.hands_off();
            }
            // the few numbers; with Shift (act `f3all`) all of them (bugs/2026-12-08_21-04-32)
            // (Shift over the few opens them all, it does not close them)
            f @ ("f3" | "f3all") => {
                let all = self.shift || f == "f3all";
                (self.f3, self.f3_all) = (!self.f3 || (all && !self.f3_all), all);
            }
            // the last 30 s to clips/<UTC time>.gif (ADR 0228); the chat says when it is written
            "f8" => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                if self.clips.as_ref().is_some_and(|c| !c.save(format!("clips/{}.gif", sys::utc_stamp(now)))) {
                    self.notice(engine::notice::Notice::new(engine::notice::Tone::Info, "clip", "A clip is still being saved", "Wait a moment"));
                }
            }
            // the screen as it is to screenshots/, and the camera to walk round with first (ADR 0625, `photo`)
            "screenshot" => self.photo_grab = true,
            "photo" => self.photo_start(),
            // first person, from behind, from the front (ADR 0208)
            // (a spectator and a player drone see with their own eyes only: ADR 0208)
            "f5" if self.spectator || self.avatar.is_some() => {}
            "f5" => {
                self.person = (self.person + 1) % 3;
                let (name, next) = [("Your own eyes", ""), ("Seen from behind", "{person}: seen from the front"), ("Seen from the front", "{person}: back to your own eyes")][self.person as usize];
                self.notice(engine::notice::Notice::new(engine::notice::Tone::Info, "view", name, crate::guide::keyed(next, &self.settings)));
            }
            // . and , step the time warp ten times up or down (the server's /timewarp answers)
            "warp+" | "warp-" => self.link.send(ToServer::Chat(format!("/timewarp {}", if a == "warp+" { "up" } else { "down" }))),
            "f9" if !self.texting() => {
                self.bug_grab = true;
                self.mouse = (0.0, 0.0);
                self.keys.clear();
                self.zoomed &= self.settings.at(S::ZoomMode) == 1;
                self.hands_off();
            }
            // a sign's lines are typed one after the other
            "enter" | "tab" | "later" | "earlier" if self.menu == Some(Menu::Sign) && self.edit.is_some() && self.bug.is_none() => self.sign_next(a != "earlier", a == "enter"),
            "enter" => {
                self.submit();
                // the console's line stays open for the next command
                if self.menu == Some(Menu::Console) && self.typing.is_none() && self.home() != Menu::Title {
                    self.typing = Some(String::new());
                }
            }
            // the menu (ADR 0023): esc opens it, goes back a page or closes it; click:k and rclick:k press button k
            "esc" if self.menu == Some(Menu::Confirm) => self.undo_display(),
            // Esc closes the recipe window back onto the inventory, not the inventory
            "esc" if self.menu == Some(Menu::Inventory) && self.recipe_view.open => {
                // opened from a page of the journal's book: back to that page (ADR 0403)
                let lent = self.recipe_view.lent;
                self.recipe_view.close();
                if lent {
                    self.set_menu(Some(Menu::Book));
                }
            }
            // the item list's search lets the keys go (Enter, Esc)
            // (or the name of the chest)
            "unfocus" => {
                self.chest_named();
                self.search_on = false;
            }
            // the open chest's Name button (`labels`)
            "name" => {
                if !self.chest_named() {
                    self.name_chest();
                }
            }
            // the inventory (ADR 0075): its key, a pick in the world, the screen's clicks
            "inventory" => self.toggle_inventory(),
            // the journal's book (draft ADR journal-book): its key; entry:<name> chooses an entry in it (acts=)
            "journal" => self.toggle_book(),
            // the sleep panel, as a bed's right click opens it (off-screen: its look; `/sleep` needs a bed lain on)
            "sleep" => self.set_menu(Some(Menu::Sleep)),
            "ape" => self.set_menu(Some(Menu::Ape)),
            "console" => self.toggle_console(),
            a if a.starts_with("entry:") && self.menu == Some(Menu::Book) => {
                if let Some(k) = engine::journal::JOURNAL.index(&a[6..]) {
                    self.book_go(k);
                }
            }
            "pick" if self.menu.is_none() => self.pick_block(),
            "sclick" if self.menu == Some(Menu::Inventory) => self.inv_tap(false, true),
            "rclick" if self.menu == Some(Menu::Inventory) => self.inv_tap(true, false),
            // the recipe viewer by script (ADR 0140, JEI's since 2026-11-26): view:<item> shows its recipes,
            // uses:<item> its uses, turn:1 / turn:-1 the next card or the one before, viewback goes back; fill presses Fill
            a if (a.starts_with("view:") || a.starts_with("uses:")) && self.menu == Some(Menu::Inventory) => {
                let (uses, name) = a.split_once(':').map(|(k, n)| (k == "uses", n)).unwrap_or_default();
                if let Some(i) = engine::items::ITEMS.named(&name.replace('_', " ")) {
                    self.recipe_view.show(i, uses);
                }
                self.lack.clear();
            }
            a if a.starts_with("turn:") && self.menu == Some(Menu::Inventory) => {
                let fit = self.inv_layout().fit;
                self.recipe_view.turn(a[5..].parse().unwrap_or(1), fit);
                self.lack.clear();
            }
            // the recipe window's tab k (cat:k), its rows scrolled (wheel:n), JEI's keys over the pointer
            a if a.starts_with("cat:") && self.menu == Some(Menu::Inventory) => self.recipe_view.choose(a[4..].parse().unwrap_or(0)),
            a if a.starts_with("wheel:") && self.menu == Some(Menu::Inventory) => self.scroll_by(a[6..].parse().unwrap_or(1)),
            "recipes" | "uses" | "favourite" | "pin" | "find" if self.menu == Some(Menu::Inventory) => self.screen_key(a),
            // the recipe window's Plan, and its amount up and down
            "plan" if self.menu == Some(Menu::Inventory) => self.recipe_view.show_plan(),
            "plan+" | "plan-" if self.menu == Some(Menu::Inventory) => self.recipe_view.plan_by(if a == "plan+" { 1 } else { -1 }),
            // the item list: recipes, or what the chests hold
            "stored" if self.menu == Some(Menu::Inventory) && self.crafting() => self.stores_turn(),
            "viewback" if self.menu == Some(Menu::Inventory) => {
                self.recipe_view.back();
                self.lack.clear();
            }
            "fill" if self.menu == Some(Menu::Inventory) => self.fill(),
            // (as with Shift held)
            "fillmost" if self.menu == Some(Menu::Inventory) => {
                let was = std::mem::replace(&mut self.shift, true);
                self.fill();
                self.shift = was;
            }
            "sort" if self.menu == Some(Menu::Inventory) => self.sort_key(),
            // a held press by script (2026-11-30): point_slot:k puts the pointer on the ape's slot k (a held press
            // drags over it), press presses the left button there, rpress the right, release lets go
            a if a.starts_with("point_slot:") && self.menu == Some(Menu::Inventory) => {
                let l = self.inv_layout();
                if let Some(b) = a[11..].parse::<u16>().ok().and_then(|k| l.spots.iter().find(|s| (s.0, s.1) == (engine::items::Holder::Ape, k))) {
                    self.pointer = ((b.2[0] + 8.0) * l.k, (b.2[1] + 8.0) * l.k);
                    self.inv_drag_over();
                }
            }
            a if a.starts_with("swap:") && self.menu == Some(Menu::Inventory) => self.swap_hotbar(a[5..].parse().unwrap_or(9)),
            "press" | "rpress" if self.menu == Some(Menu::Inventory) => self.inv_click(a == "rpress", false),
            "release" => self.inv_release(),
            "stack" if self.menu == Some(Menu::Inventory) => self.quick_stack(),
            "bin" if self.menu == Some(Menu::Inventory) => self.bin_key(),
            "lock" if self.menu == Some(Menu::Inventory) => self.lock_key(),
            "stash" if self.menu == Some(Menu::Inventory) => self.stash(),
            // the cutter by script (ADR 0420): cutter:<button> (Turn Y, Flip X, Craft, ...), cutter:cube:x y z,
            // cutter:row:k, each the pointer put there and clicked; cutter:name:<text>, cutter:look:yaw,pitch
            a if a.starts_with("cutter:") && self.menu == Some(Menu::Inventory) => self.cutter_act(&a[7..]),
            // a furnace by script (ADR 0141): sslot:k shift-clicks the ape's slot k (into the furnace open)
            a if a.starts_with("sslot:") && self.menu == Some(Menu::Inventory) => {
                let l = self.inv_layout();
                if let Some(b) = a[6..].parse::<u16>().ok().and_then(|k| l.spots.iter().find(|s| (s.0, s.1) == (engine::items::Holder::Ape, k))) {
                    self.pointer = ((b.2[0] + 8.0) * l.k, (b.2[1] + 8.0) * l.k);
                    self.inv_tap(false, true);
                }
            }
            "esc" if self.menu == Some(Menu::Prints) && self.lay_choosing() => self.lay_back(None),
            "esc" => self.set_menu(match self.menu {
                None => Some(Menu::Pause),
                Some(Menu::Inventory) | Some(Menu::Book) | Some(Menu::Prints) | Some(Menu::Guide) | Some(Menu::Sleep) | Some(Menu::Drill) | Some(Menu::Signal) | Some(Menu::Overlays) | Some(Menu::Screen) | Some(Menu::Sign) => None,
                Some(Menu::Console) => (self.home() == Menu::Title).then_some(Menu::Title),
                Some(Menu::Pause) | Some(Menu::Confirm) => None,
                Some(Menu::Page(_) | Menu::Credits | Menu::Ape | Menu::Notes | Menu::Rules) => Some(self.home()),
                Some(Menu::Title | Menu::Worlds) => Some(Menu::Title),
                Some(Menu::World(_) | Menu::Remove(..) | Menu::NewWorld) => Some(Menu::Worlds),
                Some(Menu::Waypoints) => Some(self.waypoints_back),
                Some(Menu::Waypoint(_)) => Some(self.waypoint_back()),
                Some(Menu::Pick(j, _)) => Some(Menu::Waypoint(j)),
                Some(Menu::Playtest) | Some(Menu::Globe) => None,
                Some(Menu::Dead) => Some(Menu::Dead),
                Some(Menu::Lost) => Some(Menu::Lost),
            }),
            // point:x:y puts the pointer there (pixels), to see a button lit
            a if a.starts_with("point:") => {
                if let Some((x, y)) = a[6..].split_once(':').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) {
                    self.pointer = (x, y);
                }
            }
            a if a.starts_with("click:") || a.starts_with("rclick:") => {
                if let Some(k) = a.split(':').nth(1).and_then(|k| k.parse().ok()) {
                    self.menu_press(k, a.starts_with('r'));
                }
            }
            // with the completions shown, the arrows move along them and Tab takes one (ADR 0023)
            "earlier" | "later" if self.pick.is_some() && !self.hints().is_empty() => {
                let (n, k) = (self.hints().len(), self.pick.unwrap_or(0));
                self.pick = Some(if a == "earlier" { (k + n - 1) % n } else { (k + 1) % n });
            }
            // what the report is about: Tab the next, Shift+Tab the one before, about:<name> that one, a click its box
            "tab" if self.bug.is_some() => {
                let n = crate::report::ABOUT.len();
                self.bug_about = (self.bug_about + if self.shift { n - 1 } else { 1 }) % n;
            }
            a if a.starts_with("about:") && self.bug.is_some() => {
                if let Some(k) = crate::report::ABOUT.iter().position(|b| b.name.eq_ignore_ascii_case(&a[6..])) {
                    self.bug_about = k;
                }
            }
            "bugclick" if self.bug.is_some() => {
                let ((w, h), (x, y)) = (self.ui_size(), self.pointer);
                if let Some(k) = hud::about_boxes(w, h).iter().position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]) {
                    self.bug_about = k;
                    self.audio.play("ui.click", None, 1.0, 1.0, false);
                }
            }
            "tab" => {
                let Some(t) = self.typing.clone() else { return };
                let (at, hints) = complete(&t);
                if let Some(h) = hints.get(self.pick.unwrap_or(0).min(hints.len().saturating_sub(1))) {
                    let mut line = format!("{}{h}", &t[..at]);
                    // on to the next word when there is one to pick
                    if !complete(&format!("{line} ")).1.is_empty() {
                        line.push(' ');
                    }
                    self.typing = Some(line);
                }
                self.pick = Some(0);
            }
            // the chat's up and down arrows: the lines sent before, newest first, then back to an empty line
            "earlier" | "later" if self.typing.is_some() => {
                let n = self.sent.len();
                let at = match (a, self.recall) {
                    ("earlier", None) => n.checked_sub(1),
                    ("earlier", Some(k)) => Some(k.saturating_sub(1)),
                    (_, Some(k)) if k + 1 < n => Some(k + 1),
                    _ => None,
                };
                if at.is_some() || self.recall.is_some() {
                    self.typing = Some(at.map_or(String::new(), |k| self.sent[k].clone()));
                }
                (self.recall, self.pick) = (at, None);
            }
            // The open chat (bugs/2026-11-25_19-51-24): chatwheel:<n> scrolls n rows back (under 0: forward); chatclick
            // on a line with a place (x,y,z) in creative does /goto there (bugs/2026-11-25_20-15-07).
            a if a.starts_with("chatwheel:") && self.typing.is_some() => {
                let n = a[10..].parse::<i64>().unwrap_or(0);
                self.chat_scroll = (self.chat_scroll as i64 + n).max(0) as usize;
            }
            // a vote's Yes or No (bugs/2026-11-30_20-11-03): clicked with the pointer free, or vote:yes|no
            a if a.starts_with("vote:") || (a == "chatclick" && self.typing.is_some() && self.vote_hit().is_some()) => {
                let yes = a.strip_prefix("vote:").map_or(self.vote_hit() == Some(0), |v| v == "yes");
                if self.vote.take().is_some() {
                    self.audio.play("ui.click", None, 1.0, 1.0, false);
                    if yes {
                        self.link.send(ToServer::Chat("/sleep yes".into()));
                    }
                    self.typing = None;
                }
            }
            // (chatclick:<k> clicks the k-th row drawn, 0 the newest: a script's)
            a if a.starts_with("chatclick") && self.typing.is_some() => {
                let (x, y) = self.pointer;
                let line = match a.strip_prefix("chatclick:").and_then(|k| k.parse::<usize>().ok()) {
                    Some(k) => self.chat_rows.get(k).map(|r| r.1),
                    None => self.chat_rows.iter().find(|(b, _)| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]).map(|r| r.1),
                };
                let text = line.and_then(|k| self.chat.get(k)).map(|l| l.1.clone());
                if let Some(d) = text.as_deref().and_then(engine::net::place_in) {
                    self.audio.play("ui.click", None, 1.0, 1.0, false);
                    // the server says why not in survival
                    self.link.send(ToServer::Chat(format!("/goto {:.4},{:.4},{:.4}", d.x, d.y, d.z)));
                    self.typing = None;
                } else if let Some(p) = text.as_deref().and_then(openable_path) {
                    // a line that names a folder of ours (a bug report's, a save's, a clip's): a click opens it in
                    // the file manager (the developer, bugs/2026-12-06_14-08-21)
                    self.audio.play("ui.click", None, 1.0, 1.0, false);
                    // (on a thread of its own: the shell may take its time, principle 8)
                    let said = self.bug_said.0.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = open_in_file_manager(&p) {
                            let _ = said.send(format!("could not open {}: {e}", p.display()));
                        }
                    });
                    self.typing = None;
                }
            }
            // (Esc in the console's line closes the console)
            "cancel" if self.menu == Some(Menu::Console) && self.typing.is_some() => self.toggle_console(),
            // (and in a sign's line the sign, as it was)
            "cancel" if self.menu == Some(Menu::Sign) && self.bug.is_none() && self.typing.is_none() => self.set_menu(None),
            // (Esc in the settings' search empties it: the page's own rows are back)
            "cancel" if self.edit.as_ref().is_some_and(|e| e.0 == 0) && self.page_row(0) == Some(Row::Search) && self.bug.is_none() && self.typing.is_none() => {
                self.edit = None;
                self.key_query.clear();
            }
            "cancel" => (self.typing, self.bug, self.bug_shot, self.edit) = (None, None, None, None),
            // lclick: a left click at the pointer in the menu, let go at once (a slider jumps there); as the mouse's
            // own, only where the menu takes one
            "lclick" => {
                if self.menu_takes_press() {
                    self.menu_click(false);
                }
                self.inv_release();
                if self.drag.take().is_some() | std::mem::take(&mut self.dock_drag) {
                    self.save_settings();
                }
            }
            // the focused text field: type:<text> types, key:[ctrl+][shift+]<name> its keys (`textedit`; back is
            // Backspace)
            a if a.starts_with("type:") || crate::textedit::parse_act(a).is_some() => self.field_act(a),
            a if a.starts_with("say:") => self.link.send(ToServer::Chat(a[4..].to_string())),
            // hear:<line> takes a chat line as if the server sent it (a vote filmed alone)
            a if a.starts_with("hear:") => self.chat_line(a[5..].to_string()),
            // playtest:<k>: F10's row k, as a click on it does (off-screen shots of the sky's sights)
            a if a.starts_with("playtest:") => {
                if let Some(k) = a[9..].parse::<usize>().ok().filter(|k| *k <= PLAYTEST.len() + 1 + COMMAND_ROWS.len()) {
                    self.playtest(k);
                }
            }
            // size:<w>:<h>: the window resized to w x h, as a drag of its edge does (ADR 0279; off-screen checks)
            a if a.starts_with("size:") => {
                if let Some((nw, nh)) = a[5..].split_once(':').and_then(|(x, y)| Some((x.parse::<u32>().ok()?, y.parse::<u32>().ok()?))) {
                    let (nw, nh) = (nw.clamp(64, 7680), nh.clamp(64, 4320));
                    // the window itself too, off-screen as well: a surface of another size than its window is
                    // outdated every frame
                    let _ = self.gpu.as_ref().unwrap().window.request_inner_size(winit::dpi::PhysicalSize::new(nw, nh));
                    self.resize(nw, nh);
                }
            }
            // the forward or the jump key held, and let go
            "walk" | "jump" | "halt" => (self.act_walk, self.act_jump) = (a == "walk", a == "jump"),
            // fly:<m/s> as the playtest menu's step: flying at that speed, for scripted flights (ADR 0073)
            a if a.starts_with("fly:") => (self.flying, self.fly_speed) = (true, a[4..].parse::<f64>().unwrap_or(250.0).clamp(1.0, phys::FLY_MAX)),
            _ => {
                if let Ok(d) = a.parse::<usize>() {
                    if self.slot != d.clamp(1, 9) - 1 {
                        self.audio.play("ui.tick", None, 1.0, 1.0, false);
                    }
                    self.slot = d.clamp(1, 9) - 1;
                } else if let Some((x, y)) = a.strip_prefix("m:").and_then(|r| r.split_once(':')) {
                    self.mouse.0 += x.parse().unwrap_or(0.0);
                    self.mouse.1 += y.parse().unwrap_or(0.0);
                } else if !crate::settings::ACTS.iter().any(|k| k.press == a || k.release == a) {
                    // (a key with nothing to do here, as Manual flight's away from a helm, is only ignored)
                    self.note(format!("unknown act {a:?}"));
                }
            }
        }
    }

    /// Typed text or keys go to the text field with focus (bugs/2026-11-29_15-21-22): the one opened last first (bug
    /// report form, then chat line, a menu's field, the recipe list's search).
    fn field_act(&mut self, a: &str) {
        use crate::textedit::Key;
        // a slider's number takes digits and a point only; the settings' search and a waypoint's name take words
        let search = self.page_row(0) == Some(Row::Search) && self.edit.as_ref().is_some_and(|e| e.0 == 0);
        let notes = self.menu == Some(Menu::Notes);
        let words = matches!(self.menu, Some(Menu::Waypoint(_) | Menu::NewWorld | Menu::World(_))) || search || notes;
        let sign = self.menu == Some(Menu::Sign);
        let any: fn(char) -> bool = |_| true;
        let number: fn(char) -> bool = |c| c.is_ascii_digit() || c == '.';
        let plain: fn(char) -> bool = |c| (' '..='~').contains(&c);
        // the chat's line and the form are held to what a person writes (a pasted megabyte would be sent, wrapped
        // every frame and kept for undo)
        let (of, t, max, ok) = if let Some(t) = self.bug.as_mut() {
            (1, t, 10_000, any)
        } else if let Some(t) = self.typing.as_mut() {
            (2, t, 1000, any)
        } else if let Some((k, t)) = self.edit.as_mut() {
            (4 + *k, t, if sign { engine::signs::WIDTH } else if notes { crate::notes::WIDTH } else if words { 32 } else { 6 }, if sign { crate::signs::takes } else if words { any } else { number })
        } else if let Some(c) = self.cutter.as_mut().filter(|c| c.naming && self.search_on && self.menu == Some(Menu::Inventory)) {
            (9, &mut c.name, engine::cut::NAME, any)
        } else if let Some(t) = self.naming.as_mut().filter(|_| self.search_on && self.menu == Some(Menu::Inventory)) {
            (13, &mut t.0, engine::stores::NAME, plain)
        } else if self.search_on && self.menu == Some(Menu::Inventory) {
            (3, &mut self.inv_query, 24, any)
        } else if self.search_on && self.menu == Some(Menu::Book) {
            self.book.found_from = 0;
            (10, &mut self.book.find, 24, any)
        } else if self.search_on && self.menu == Some(Menu::Prints) {
            let Some(t) = self.blue.field() else { return };
            (12, t, engine::blueprint::NAME, any)
        } else if self.search_on && self.menu == Some(Menu::Guide) {
            self.guide.scroll = 0.0;
            (11, &mut self.guide.find, 24, any)
        } else {
            return;
        };
        let f = &mut self.field;
        f.sync(of, t);
        if let Some(s) = a.strip_prefix("type:") {
            f.insert(t, s, max, ok);
        } else if let Some((k, shift, ctrl)) = crate::textedit::parse_act(a) {
            let paste = if k == Key::Paste { crate::textedit::clipboard() } else { None };
            if let Some(s) = f.key(t, k, shift, ctrl, paste.as_deref(), max, ok) {
                crate::textedit::set_clipboard(&s);
            }
        }
        f.left(t);
        if of == 3 {
            (self.inv_scroll, self.dock_scroll) = (0, 0);
        }
        self.pick = Some(0);
        self.follow_search();
    }

    /// While the settings' search is typed into, the rows under it follow each key.
    fn follow_search(&mut self) {
        if let (Some((0, t)), Some(Row::Search)) = (&self.edit, self.page_row(0)) {
            self.key_query = t.clone();
            self.found_rows = self.settings.rows(if let Some(Menu::Page(p)) = self.menu { p } else { 0 }, t);
            (self.sel, self.scroll) = (None, 0);
        }
    }

    /// A row of the playtest menu (F10, ADR 0202): the next time from now the world's own orbits give its sight
    /// (`sights::find`), the clock set there (a total eclipse of the sun 20 s before, so the shadow comes over), the
    /// player stood where it is seen and turned to it, and a line saying what and when. Nothing is posed by hand.
    pub(crate) fn playtest(&mut self, k: usize) {
        if k == PLAYTEST.len() {
            return self.big_meteor_row(false);
        }
        if k == PLAYTEST.len() + 1 {
            return self.big_meteor_row(true);
        }
        if let Some(&(_, cmd)) = COMMAND_ROWS.get(k.wrapping_sub(PLAYTEST.len() + 2)) {
            return self.link.send(ToServer::Chat(cmd.into()));
        }
        let (name, e) = PLAYTEST[k];
        // (the review) a dead player's click would move everyone's clock and nobody
        if self.dead.is_some() {
            return self.note(format!("{name}: you are dead, respawn first"));
        }
        let e = match e {
            sights::Event::Solar { body: GIANT, kind } => match (0..self.world.bodies.len()).find(|&b| self.world.bodies[b].gas) {
                Some(g) => sights::Event::Solar { body: g, kind },
                None => return self.note("This world has no gas giant".into()),
            },
            e => e,
        };
        let w = &self.world;
        // the giant's moon may look the smaller from its cloud tops: then its eclipse is a ring
        let found = sights::find(w, w.time, e).or_else(|| match e {
            sights::Event::Solar { body, kind: sights::Cover::Total } if body != 0 => sights::find(w, w.time, sights::Event::Solar { body, kind: sights::Cover::Annular }),
            _ => None,
        });
        let Some(s) = found else {
            return self.note(format!("{name}: the orbits give none in the next {:.0} years", sights::YEARS));
        };
        let b = &w.bodies[s.body];
        // a spectator or a creative flyer hovers 40 m over the ground or the sea (a gas body's cloud tops), over the
        // trees that would hide the sky; an eclipse's eye on the shadow's axis at that height (`sights::stand`)
        let (feet, eye, share) = sights::stand(w, &s);
        let (pose, d) = (w.pose(s.body, s.t), (feet - b.centre).normalize());
        let look = pose.rot.inverse() * (s.look - eye).normalize();
        let (up_deg, bearing) = (look.dot(d).clamp(-1.0, 1.0).asin().to_degrees(), nav::bearing(d, look));
        let lead = if e == (sights::Event::Solar { body: 0, kind: sights::Cover::Total }) { 20.0 } else { 0.0 };
        let what = match e {
            sights::Event::Phase(_) => format!("{:.0}% lit", s.share * 100.0),
            sights::Event::Comet => engine::comets::brightest(&w.sky, w.pose(0, s.t).centre, DVec3::ZERO, s.t).map_or(String::new(), |c| engine::comets::COMETS[c.row].name.clone()),
            sights::Event::Shower => "they come from where you look".into(),
            sights::Event::Lunar { .. } => format!("{:.0} of 5 points of her disc in the umbra", s.share * 5.0),
            _ => format!("{:.1}% of Sol hidden from the eye", share * 100.0),
        };
        let (day, h) = engine::sky::clock(s.t);
        let m = (h * 60.0).round() as u32 % (24 * 60);
        let line = format!(
            "{name}: {what}, day {day} {:02}:{:02} at the spawn (world time {:.0} s{}); look {up_deg:.0} degrees up, bearing {bearing:.0}, from {} on {}",
            m / 60,
            m % 60,
            s.t,
            if lead > 0.0 { format!(", set {lead:.0} s before") } else { String::new() },
            nav::geo_text(nav::geo(d, self.meridian(s.body))),
            b.name
        );
        self.link.send(ToServer::Chat(format!("/time set {:.2}", s.t - lead)));
        // a survival player watches as a spectator: hovering there, not sinking into the sea or drowning; put in it
        // before the jump, so that leaving it lands it where it was (the server's `landing`)
        if !self.creative && !self.spectator {
            self.link.send(ToServer::Chat("/playmode spectator".into()));
        }
        self.link.send(ToServer::Move { pos: feet.to_array(), fwd: look.as_vec3().to_array(), pitch: 0.0 });
        // the server turns the body to the bearing; the head tilts up to the sight when the jump lands (a jump
        // too short to be seen as one tilts it now); a pitch the jump never took is dropped after a few seconds
        let pitch = up_deg.to_radians().clamp(-1.55, 1.55);
        if s.body == self.world.frame_at(self.me.pos) && (feet - self.me.pos).length() < 2.0 {
            self.pitch = pitch;
        } else {
            self.sight_pitch = Some((pitch, Instant::now()));
        }
        self.flying |= self.creative;
        self.note(line);
    }

    /// Dev telescope up or down (docs/design/telescope.md): a spectator's, or creative's while flying; up, the zoomed
    /// point is the open cell before the land the view's middle meets within `SCOPE_AIM`, so the deepest zoom ends in
    /// the air before its face.
    pub(crate) fn telescope(&mut self) {
        if self.scope.take().is_some() {
            return self.note("Telescope down".into());
        }
        if !self.spectator && !(self.creative && self.flying) {
            let (title, how) = match (self.telescope_in_hand(), self.creative) {
                (true, _) => ("A telescope in hand", "Hold {place}: look through it"),
                (_, true) => ("Fly first", "This looks far while you fly"),
                _ => ("No telescope in hand", "Make one at a workbench. In hand, hold {place}"),
            };
            return self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "telescope", title, crate::guide::keyed(how, &self.settings)));
        }
        let Some((pos, fwd)) = self.sensed.eye else { return };
        let w = &self.world;
        // shortcut: land only; a body in the sky (Luna from Terra) needs its place in this frame and the eye moved into
        // its frame (World::place), and the point stays at its distance as the view pans: re-aim when wanted
        let Some(reach) = edit::aim(w, pos, fwd, SCOPE_AIM).map(|(_, before)| w.block_centre(before).distance(pos)) else {
            return self.note(format!("Telescope: no land within {SCOPE_AIM:.0} m in the middle of the view"));
        };
        self.scope = Some(Scope { reach, zoom: 1.0 });
        self.note(format!("Telescope up: {reach:.0} m to the point; the wheel zooms, Z puts it down"));
    }

    /// Each frame with the eye `eye`: the telescope put down unless a spectator or flying in creative, and the server sent
    /// the watch point when it comes, goes or moves over 4 m.
    pub(crate) fn scope_frame(&mut self, eye: &Pose) {
        if !self.spectator && !(self.creative && self.flying) {
            self.scope = None;
        }
        let want = self.scope.and_then(|s| scope_watch(eye, s)).or(self.watched_at());
        let moved = match (want, self.watch_sent) {
            (Some(a), Some(b)) => a.distance(b) > 4.0,
            (a, b) => a.is_some() != b.is_some(),
        };
        if moved {
            self.watch_sent = want;
            self.link.send(ToServer::Watch(want.map(|p| p.to_array())));
        }
    }

    /// F10's big meteorite (bugs/2026-11-29_15-27-54): `/meteor ahead` with `BIG_METEOR`, the strike 60 m ahead; the
    /// player stands 300 m to the side as a spectator, turned to the strike and the path's last seconds (`side_view`),
    /// so it crosses the sky. `ERUPT_SEEN` tells the fireball's reach. `destroyer`: the planet destroyer (ADR 0338),
    /// watched `DESTROYER_FAR` times as far.
    pub(crate) fn big_meteor_row(&mut self, destroyer: bool) {
        let row = if destroyer { DESTROYER_ROW } else { BIG_METEOR_ROW };
        if self.dead.is_some() {
            return self.note(format!("{row}: you are dead, respawn first"));
        }
        // where the server's `ahead` strikes: the ground 60 m before the player, looked for from 100 m over it
        let w = &self.world;
        let up = phys::up(w, self.me.pos);
        let flat = phys::tangent(self.me.fwd, up, self.me.fwd);
        let Some((hit, _)) = edit::aim(w, self.me.pos + flat * 60.0 + up * 100.0, -up, 400.0) else {
            return self.note(format!("{row}: no ground 60 m ahead"));
        };
        let t = w.block_centre(hit);
        let far = if destroyer { DESTROYER_FAR } else { 1.0 };
        let angle = if destroyer { engine::impact::destroyer(1.0).angle } else { BIG_METEOR.2 };
        let (eye, at) = side_view(t, phys::up(w, t), flat, angle, far);
        // 120 m over the strike's level, which on a small body's curve sees down onto it (40 m over the
        // ground there hid it behind Luna's); a hill there that stands higher lifts it to 40 m over the hill
        let up_e = phys::up(w, eye);
        let eye = match edit::aim(w, eye + up_e * 300.0 * far, -up_e, 600.0 * far) {
            Some((g, _)) if (w.block_centre(g) + up_e * 40.0 - eye).dot(up_e) > 0.0 => w.block_centre(g) + up_e * 40.0,
            _ => eye,
        };
        let look = (at - eye).normalize();
        if !self.creative && !self.spectator {
            self.link.send(ToServer::Chat("/playmode spectator".into()));
        }
        let (size, speed, angle) = BIG_METEOR;
        self.link.send(ToServer::Chat(if destroyer { "/meteor ahead destroyer".into() } else { format!("/meteor ahead {size} {speed} {angle}") }));
        let feet = eye - up_e * phys::EYE;
        self.link.send(ToServer::Move { pos: feet.to_array(), fwd: look.as_vec3().to_array(), pitch: 0.0 });
        self.sight_pitch = Some((look.dot(up_e).clamp(-1.0, 1.0).asin(), Instant::now()));
        self.flying |= self.creative;
    }

    /// The meteorites on their way (ADR 0230): each frame a burst of its fireball and a puff of smoke where it
    /// is, on its path by gravity (ADR 0343), a point a tick; gone when it has struck.
    pub(crate) fn meteor_trails(&mut self) {
        let now = Instant::now();
        // the speed under which a meteor glows not at all, m/s (its air's heating, as the square of its speed, too faint)
        const GLOW_V: f64 = 300.0;
        let fx = &mut self.fx;
        self.meteors.retain(|m| {
            let on = now.duration_since(m.0).as_secs_f64() < m.3;
            if let Some(h) = m.4.filter(|_| !on) {
                fx.stop(h);
            }
            on
        });
        for m in self.meteors.iter_mut() {
            let at = m.1;
            let x = now.duration_since(m.0).as_secs_f64() * engine::net::TICK_HZ;
            let k = (x as usize).min(m.2.len().saturating_sub(2));
            let c = self.world.bodies[at.body as usize].centre;
            let p = m.2[k].lerp(m.2[(k + 1).min(m.2.len() - 1)], (x - k as f64).min(1.0)) - c;
            // a rock slower than `GLOW_V` heats no air round it (ADR 0345: one dropped or thrown): no fireball, no trail.
            // shortcut: nothing drawn in its flight, until it meets the ground as a body
            if m.2.len() > 1 && (m.2[k + 1] - m.2[k]).length() * engine::net::TICK_HZ < GLOW_V {
                continue;
            }
            let here = fx::At::point(at.body, p, DVec3::ZERO, 0.0);
            // (its head where it is: drawn 300 m before the eye on its line of sight, it went along with whoever moved and
            // hung before the clouds, bugs/2026-12-08_21-04-14)
            self.fx.play_scaled("meteor fireball", &here, head_scale(m.5, (c + p).distance(self.cam.0)));
            // (no smoke hangs where there is no air: it glows from what it was, a light to see it by)
            if self.world.rows.get(at.body as usize).is_none_or(|r| r.air) {
                self.fx.play_scaled("meteor smoke", &here, (m.5 / 1.9).clamp(1.0, 60.0) as f32);
            }
            // its light on what it passes over, where it really is
            match m.4 {
                Some(h) => self.fx.moved(h, &here),
                None => m.4 = self.fx.start("meteor glow", &here),
            }
        }
    }

    /// The front of a strike that melts the whole body under the camera (`world::Melt`): a wall of fire along it, where it
    /// is near enough to be seen.
    pub(crate) fn fire_front(&mut self) {
        const SEEN_M: f64 = 4000.0;
        // (by the clock, not the frame: 90 a second at any rate)
        let due = (self.world.time * 90.0) as u32;
        let n = due.wrapping_sub(self.front_n).min(4);
        self.front_n = due;
        let i = self.world.frame_at(self.cam.0);
        let Some(b) = self.world.bodies.get(i) else { return };
        for m in b.melts().iter().filter(|m| m.end > m.reach) {
            let eye = (self.cam.0 - b.centre).normalize();
            let run = m.front(self.world.time, b.radius);
            let side = m.dir.cross(eye).normalize_or(m.dir.any_orthonormal_vector());
            if (eye.angle_between(m.dir) * b.radius - run).abs() > SEEN_M {
                continue;
            }
            // the front's nearest point to the eye, and a stretch of it either way
            let mid = glam::DQuat::from_axis_angle(side, run / b.radius) * m.dir;
            for k in 0..n {
                // (golden steps fill the stretch evenly)
                let a = (due.wrapping_sub(k) as f64 * 0.618_034).fract() * 2.0 - 1.0;
                let round = a * SEEN_M / 2.0 / (b.radius * (run / b.radius).sin().abs().max(0.05));
                let d = glam::DQuat::from_axis_angle(m.dir, round) * mid;
                let ground = b.height(d);
                self.fx.play_named("fire front", &fx::At::point(i as u16, d * (ground + 10.0), DVec3::ZERO, ground));
            }
        }
    }

    /// The server's core body temperature (ADR 0296), tenths of a degree; a new level flashes the sign.
    pub(crate) fn core_in(&mut self, core: i16) {
        let level = |c: i16| crate::hud::core_level(c as f32 / 10.0);
        if level(core) != level(self.core.0) {
            self.core.1 = Some(Instant::now());
        }
        self.core.0 = core;
    }

    /// The server's health and hunger for this player (ADR 0040): a drop flashes and health's is heard;
    /// death opens the death screen, the respawn closes it.
    pub(crate) fn vitals_in(&mut self, health: u8, hunger: u8, dead: Option<String>) {
        let now = Instant::now();
        if health < self.vitals.0 {
            self.flash[0] = (now, self.vitals.0);
            self.audio.play("hurt", None, 1.0, 1.0, true);
        }
        if hunger < self.vitals.1 {
            self.flash[1] = (now, self.vitals.1);
        }
        (self.vitals, self.health_min) = ((health, hunger), self.health_min.min(health));
        match dead {
            Some(cause) if self.dead.is_none() => {
                eprintln!("[technoape] {cause}");
                (self.dead, self.flying) = (Some(cause), false);
                self.set_menu(Some(Menu::Dead));
            }
            None if self.dead.is_some() => {
                self.dead = None;
                self.pickups = Default::default();
                if self.menu == Some(Menu::Dead) {
                    self.set_menu(None);
                }
            }
            _ => {}
        }
    }

    /// The completions of the command being typed.
    pub(crate) fn hints(&self) -> Vec<String> {
        self.typing.as_deref().map_or(Vec::new(), |t| complete(t).1)
    }

    /// The field of view drawn now, in degrees: the setting's, widened by a sprint, narrowed by the zoom.
    pub(crate) fn fov(&self) -> f64 {
        if self.home() == Menu::Title {
            return crate::menu::TITLE_FOV;
        }
        2.0 * (((self.settings.get(S::Fov) + self.sprint_fov).to_radians() / 2.0).tan() / (self.zoom * self.photo.as_ref().map_or(1.0, |p| p.zoom))).atan().to_degrees()
    }

    /// A text is being written (the chat or the bug report's form), or F9 waits for its frame: keys and the
    /// mouse go there, not to the player.
    pub(crate) fn texting(&self) -> bool {
        self.typing.is_some() || self.bug.is_some() || self.bug_grab || self.edit.is_some()
    }

    /// A line of this client's own for the chat, and the log.
    pub(crate) fn note(&mut self, line: String) {
        if !crate::console::captured() {
            eprintln!("[technoape] {line}");
        }
        self.chat_line(line);
    }

    /// The vote's button under the pointer: 0 Yes, 1 No.
    fn vote_hit(&self) -> Option<usize> {
        let (x, y) = self.pointer;
        self.vote.as_ref()?;
        self.vote_btns.iter().position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3])
    }

    pub(crate) fn chat_line(&mut self, line: String) {
        // F1's console shows the chat too: a command typed there answers there
        crate::console::push_line(line.clone());
        if let Some(q) = hud::vote_of(&line) {
            self.vote = Some((q, Instant::now()));
        }
        // the sleep begun: the vote is over (the review: the pane stayed for its minute)
        if line.starts_with("sleeping ") || line.starts_with("no sleep to vote on") {
            self.vote = None;
        }
        self.push_line(line, false);
    }

    /// A line only the opened chat, F1's console and the log show: a card said it (`notices`).
    pub(crate) fn kept_line(&mut self, line: String) {
        if !crate::console::captured() {
            eprintln!("[notice] {line}");
        }
        crate::console::push_line(line.clone());
        self.push_line(line, true);
    }

    fn push_line(&mut self, line: String, kept: bool) {
        self.chat.push((Instant::now(), line, kept));
        if self.chat.len() > 200 {
            self.chat.remove(0);
        }
    }

    /// Enter: the chat's line goes to the server (it runs the commands), the bug report to bugs/.
    pub(crate) fn submit(&mut self) {
        if let (Some((_, t)), Some(Menu::Waypoint(j))) = (&self.edit, self.menu) {
            // a waypoint's new name; an empty one keeps the old
            let name = t.trim().to_string();
            self.edit = None;
            if let Some(w) = self.waypoints.get_mut(j).filter(|_| !name.is_empty()) {
                w.name = name;
                self.save_waypoints();
            }
            return;
        }
        if let (Some((_, t)), Some(Menu::Notes)) = (&self.edit, self.menu) {
            let t = t.clone();
            self.edit = None;
            return self.notes_add(&t);
        }
        if let (Some((k, t)), Some((_, lines)), Some(Menu::Sign)) = (&self.edit, &mut self.signs.page, self.menu) {
            if let Some(l) = lines.get_mut(*k) {
                *l = t.trim_end().to_string();
            }
            self.edit = None;
            return;
        }
        if let (Some((_, t)), Some(Menu::World(w))) = (&self.edit, self.menu) {
            let t = t.clone();
            self.edit = None;
            return self.world_named(w, &t);
        }
        if let (Some((k, t)), Some(Menu::NewWorld)) = (&self.edit, self.menu) {
            // a new world's name (an empty one keeps the old) or its seed (an empty one is a new seed)
            match (*k, menu::safe_name(t)) {
                (menu::NW_NAME, name) if !name.is_empty() => self.new_world.name = name,
                (menu::NW_SEED, _) => self.new_world.seed = t.trim().to_string(),
                _ => {}
            }
            self.edit = None;
            return;
        }
        if let Some((k, t)) = self.edit.take() {
            if let (Ok(v), Some(Row::Set(s))) = (t.parse::<f64>(), self.page_row(k)) {
                let before = self.settings.clone();
                self.settings.set(s, v);
                self.apply_settings(&before);
            }
            return;
        }
        if let Some(line) = self.typing.take() {
            let line = line.trim().to_string();
            self.recall = None;
            if !line.is_empty() && self.sent.last() != Some(&line) {
                self.sent.push(line.clone());
            }
            if line.starts_with('/') {
                self.chat_line(format!("> {line}"));
            }
            // /guide [name] opens a guide (ADR 0239), alone the last one, its list beside it
            if let Some(n) = line.strip_prefix("/guide").filter(|n| n.is_empty() || n.starts_with(' ')) {
                self.guide_open(&n.trim().to_string());
                return;
            }
            // /sound <name> plays a row of data/sounds.toml here, for the developer's ears
            if let Some(n) = line.strip_prefix("/sound") {
                let n = n.trim();
                if self.audio.has(n) {
                    self.audio.play(n, None, 1.0, 1.0, true);
                } else {
                    self.note(format!("No sound '{n}'. Try dig.stone, step.grass, place.metal, ui.click."));
                }
                return;
            }
            // /music [track] plays a track of data/music.toml now (alone: this world's), for the developer's ears
            if let Some(n) = line.strip_prefix("/music").filter(|n| n.is_empty() || n.starts_with(' ')) {
                let said = self.audio.music_now(n.trim(), crate::audio::music::Place::of(&self.world, self.me.pos));
                self.note(said);
                return;
            }
            // /spawn <creature>[:speed] stands a row of data/creatures.toml walking in place three metres ahead
            // (the way the body faces), in the first air there: the developer's preview (ADR 0053)
            // (`/spawn <creature> live` is the server's: a real one)
            if let Some(n) = line.strip_prefix("/spawn").filter(|n| (n.is_empty() || n.starts_with(' ')) && !n.trim_end().ends_with(" live")) {
                let mut cell = self.world.block_at(self.me.pos + self.me.fwd * 3.0);
                for _ in 0..8 {
                    if !Shape::one(cell).fits(&self.world) || !BLOCKS.solid(self.world.block(cell)) {
                        break;
                    }
                    cell.pos.z += 1;
                }
                let said = self.models.spawn(n.trim(), cell).unwrap_or_else(|e| e);
                self.note(said);
                return;
            }
            // nothing stands under the sun: a creative player flies there
            if line.eq_ignore_ascii_case("/goto sun") && self.creative {
                self.flying = true;
            }
            if !line.is_empty() {
                self.link.send(ToServer::Chat(line));
            }
        } else if let Some(text) = self.bug.take() {
            self.report_bug(text.trim().to_string());
        }
    }

    /// The F3 overlay's lines (ADR 0023), left and right column; a bug report carries them too.
    pub(crate) fn debug_lines(&self) -> (Vec<String>, Vec<String>) {
        // F3's groups as plain lines, for the bug report
        let text = |v: Vec<hud::Section>| -> Vec<String> {
            v.into_iter().flat_map(|s| std::iter::once(format!("[{}]", s.title)).chain(s.rows.into_iter().map(|r| format!("{}: {}", r.0, r.1)))).collect()
        };
        let (l, r) = self.debug_sections();
        (text(l), text(r))
    }

    /// F3's numbers in groups (ADR 0023; regrouped 2026-11-11): game cost, simulation keeping up, player position,
    /// world, player; then drawn, machine, session. Values are coloured against their limit (ADR 0004).
    pub(crate) fn debug_sections(&self) -> (Vec<hud::Section>, Vec<hud::Section>) {
        let (pos, fwd, _) = self.cam;
        let w = &self.world;
        let space = w.frame_at(pos) == engine::world::INERTIAL;
        let bi = if space { 0 } else { w.frame_at(pos) };
        let b = &w.bodies[bi];
        let rel = pos - b.centre;
        let (r, up) = (rel.length(), rel.normalize());
        let feet = if self.run == "play" { self.me.pos } else { pos - up * 1.7 };
        let blk = w.block_at(feet);
        let x = w.to_inertial(pos);
        let (to_sun, to_planet) = ((x - w.sky.sun(w.time)).length(), (x - w.sky.planet(w.time).centre).length());
        let mut ms: Vec<f32> = self.recent.iter().copied().collect();
        let avg = ms.iter().sum::<f32>() / ms.len().max(1) as f32;
        let p99 = pct(&mut ms, 0.99);
        let (day, h) = engine::sky::clock(w.time);
        let m = (h * 60.0).round() as u32 % (24 * 60);
        let body = b.name.as_str();
        // the ground's air (ADR 0055, W3): the baked year's mean where the map keeps it (the biome's band on an
        // older map), the season and the hour on top
        let (face, fi, fj) = (blk.face as usize, blk.pos.x as f64 + 0.5, blk.pos.y as f64 + 0.5);
        let ap = engine::bake::air::Params::default();
        let over_sea = b.over_sea(feet).unwrap_or(0.0);
        let air = match if space || bi != 0 { None } else { b.biome_at(face, fi, fj, up) } {
            // over the air's top layer there is no air to read (the lapse would pass absolute zero)
            Some(_) if over_sea > ap.tops[ap.tops.len() - 1] as f64 => format!("none, {:.0} m over the air's top", over_sea - ap.tops[ap.tops.len() - 1] as f64),
            Some(bio) => {
                let (mean, swing) = match b.climate_at(face, fi, fj) {
                    Some((theta, swing, _)) => ((theta - ap.cool(over_sea as f32)) as f64, swing as f64),
                    None => engine::sky::biome_climate(bio),
                };
                // the live air (W3) where the server runs it, else the baked year with the season and hour on top
                let c = match self.air {
                    Some(a) => a.temp as f64,
                    None => {
                        let lag = engine::sky::season_lag(b.sea_share(face, fi, fj).unwrap_or(0.0) as f64, w.sky.year);
                        engine::sky::temperature(mean, swing, up.z.clamp(-1.0, 1.0).asin(), w.sky.declination(w.time - lag), w.sky.hour_angle(w.time, up))
                    }
                };
                format!("{c:.1} °C, the year's mean here {mean:.0} °C")
            }
            None => "no air reading here".into(),
        };
        let sea = b.over_sea(pos).map_or(String::new(), |h| format!(", {h:.1} m over the sea"));
        let look = match &self.sensed.looked {
            Some(l) => {
                let (edit::Look::Block(hit) | edit::Look::Fluid(hit, _)) = l.what;
                format!("{}: {} (face {}, {} {}, layer {})", l.name, l.note, hit.face, hit.pos.x, hit.pos.y, hit.pos.z)
            }
            None => "nothing in reach".into(),
        };
        let felt = self.sensed.felt.map_or("not yet".into(), |f| format!("{:.1} °C: the air {:.1} °C, mean radiant {:.1} °C", f.temp, f.air, f.mrt));
        let (yaw, pitch) = stand_angles(w.up_at(pos), fwd);
        let tool = if self.hammer { "build hammer" } else { "hands" };
        let tool = if self.flying { format!("{tool}, flying {:.0} m/s", self.fly_speed) } else { tool.to_string() };
        let block = self.slot_block(self.slot).and_then(|m| BLOCKS.get(m)).map_or("-", |d| d.name.as_str());
        let d = &self.drawn;
        let gpu = self.gpu.as_ref().unwrap();
        // good, near the limit (three quarters of it), over it
        let tone = |v: f64, limit: f64| if v > limit { 3 } else if v > limit * 0.75 { 2 } else { 1 };
        let section = |title, rows| hud::Section { title, rows, graph: None };
        // the server's last ticks (a local server's; a remote one's times stay there)
        let tick_ms = 1000.0 / TICK_HZ;
        let mut ticks: Vec<f32> = self.ticks.iter().map(|t| t.1).collect();
        let bars: Vec<f32> = ticks.iter().map(|ms| ms / tick_ms as f32).collect();
        let since = Instant::now() - Duration::from_secs(2);
        let rate = self.ticks.iter().filter(|t| t.0 >= since).count() as f64 / 2.0;
        let simulation = if self.tick_log.is_none() {
            vec![("Tick", "the server is remote: its times stay there".into(), 0)]
        } else if ticks.is_empty() {
            vec![("Tick", "no tick yet".into(), 0)]
        } else {
            let worst = ticks.iter().copied().fold(0.0, f32::max) as f64;
            let p50 = pct(&mut ticks, 0.5);
            vec![
                // ADR 0004: a tick's p99 within half its time; the line across the graph is that half
                ("Tick", format!("{p50:.1} ms typical, {worst:.1} ms worst, of {tick_ms:.0}"), if worst > tick_ms { 3 } else if worst > tick_ms / 2.0 { 2 } else { 1 }),
                ("Speed", format!("{rate:.1} of {TICK_HZ:.0} ticks a second"), if (ticks.len() as f64) < 2.0 * TICK_HZ { 0 } else if rate < TICK_HZ * 0.75 { 3 } else if rate < TICK_HZ - 1.0 { 2 } else { 1 }),
            ]
        };
        let left = vec![
            section(
                "Performance",
                vec![
                    ("Frame", format!("{:.0} fps, {avg:.2} ms average", 1000.0 / avg.max(0.01)), 0),
                    ("Worst 1%", format!("{p99:.2} ms of {:.1}", crate::bench::FRAME_MS), tone(p99 as f64, crate::bench::FRAME_MS as f64)),
                    ("GPU", format!("{:.2} ms", self.gpu_last), 0),
                    ("Memory", format!("RAM {:.0} MB, VRAM {:.0} MB", self.mem.0, self.mem.1), tone(self.mem.0 as f64, 8000.0).max(tone(self.mem.1 as f64, 6000.0))),
                ],
            ),
            hud::Section {
                title: "Simulation",
                rows: simulation
                    .into_iter()
                    .chain([
                        ("Players", format!("{}", self.players), 0),
                        ("Corrections", format!("{}", self.snaps), 0),
                        ("Warp", self.clock.map_or("1x".into(), |c| format!("{}x", c.1)), 0),
                    ])
                    .collect(),
                graph: (!bars.is_empty()).then_some((bars, 0.5)),
            },
            section(
                "Position",
                vec![
                    ("On", if space { "nothing: in space".into() } else { body.to_string() }, 0),
                    if space {
                        ("Away", format!("{:.1} km from Sol's centre, {:.1} km from {}'s", to_sun / 1000.0, to_planet / 1000.0, w.bodies[0].name), 0)
                    } else {
                        ("XYZ", format!("{:.2} / {:.2} / {:.2} from the centre", rel.x, rel.y, rel.z), 0)
                    },
                    ("Height", if space { "no ground under you".into() } else { format!("{:.1} m over the ground{sea}", r - b.top(up)) }, 0),
                    ("Feet in", if space { "no block".into() } else if b.gas { self.world.deep_at(feet).map_or("gas: no blocks".into(), |a| format!("gas: {:.1} bar, {:.0} \u{b0}C, wind {:.0} m/s", a.pa / 1e5, a.t, (a.vel - DVec3::Z.cross(feet - b.centre) * w.gas_turn(bi).0).length())) } else { format!("face {} at {} {}, layer {}", blk.face, blk.pos.x, blk.pos.y, blk.pos.z) }, 0),
                    ("Facing", format!("yaw {yaw:.1}, pitch {pitch:.1}"), 0),
                    ("Looking at", look, 0),
                    ("Where", if space { "no latitude out here".into() } else { format!("{}, {:.0} m up", nav::geo_text(nav::geo(rel, self.meridian(bi))), r - b.radius) }, 0),
                ],
            ),
            section(
                "Ground",
                if space || b.gas {
                    vec![("Ground", if space { "none: in space".into() } else { "gas: no ground, no biome".into() }, 0)]
                } else {
                    let name = |v: Option<&str>| v.unwrap_or("none on this map").to_string();
                    let (i, j) = (blk.pos.x, blk.pos.y);
                    let biome = b.biome_at(face, fi, fj, b.dir(face, fi, fj)).and_then(|k| engine::biomes::ROWS.biomes.get(k as usize)).map(|r| r.name.as_str());
                    // the rock's own heat at the feet's layer (the geotherm under the year's air, ADR 0197)
                    let rock = b.heat(blk.face, i, j, blk.pos.z as f64 + 0.5).map_or("no map's rock here".into(), |c| format!("{c:.1} °C at layer {}, the ground's top at {:.0}", blk.pos.z, b.col_height(blk.face, i, j) - b.radius));
                    let fluids = engine::fluids::FLUIDS.now();
                    let wet = |p: DVec3| w.fluid_at(p).map_or("none".to_string(), |k| fluids.get(k).name.clone());
                    vec![
                        ("Biome", name(biome), 0),
                        ("Province", name(nav::province_name(b, blk.face, i, j)), 0),
                        ("Rock heat", rock, 0),
                        ("Fluid", format!("{} at the feet, {} at the eye", wet(feet + up * 0.1), wet(pos)), 0),
                        // what lies in eighths on this column (ADR 0189), as the server last sent it
                        ("Snow", w.snow.seen.get(&World::col(blk)).map_or("none".into(), |s| format!("{} eighths of {} on layer {}", s.eighths, BLOCKS.get(s.block).map_or("?", |d| d.name.as_str()), s.z)), 0),
                        ("Generation", format!("{} (map version {})", b.gen, b.map().map_or("none".into(), |m| m.version.to_string())), 0),
                    ]
                },
            ),
            section(
                "Sky",
                {
                    let mut rows = vec![("Time", format!("day {day}, {:02}:{:02} at the spawn, {:.0} s", m / 60, m % 60, w.time), 0)];
                    if bi == 0 && !space {
                        let lh = nav::local_hour(w, w.time, up);
                        let lm = (lh * 60.0).round() as u32 % (24 * 60);
                        // (past a polar circle in its winter or summer the hour says nothing of the light: it is said)
                        rows.push(("Here", format!("{:02}:{:02} local sun time, {} ({}){}", lm / 60, lm % 60, nav::season_tag(up, w.time, w.sky.year).0, if up.z >= 0.0 { "north" } else { "south" }, nav::polar(up, w.sky.declination(w.time))), 0));
                    }
                    // Luna's height over this horizon, and her phase by her elongation from Sol
                    let moon_up = if space { None } else { Some(w.up_at(pos).dot((w.from_inertial(bi, w.sky.moon(w.time).centre) - pos).normalize()).clamp(-1.0, 1.0).asin().to_degrees()) };
                    let e = nav::elongation(&w.sky, w.time);
                    rows.push(("Sol", format!("{:.1} degrees over the horizon", d.sun_deg), 0));
                    rows.push((
                        "Moon",
                        format!("{} {}, {:.0}% lit, elongation {e:.0}{}", w.bodies.get(w.moon).map_or("none", |b| b.name.as_str()), nav::phase_name(e), d.moon_lit * 100.0, moon_up.map_or(String::new(), |a| format!(", {a:.1} degrees up"))),
                        0,
                    ));
                    rows
                },
            ),
            section(
                "World",
                vec![
                    ("Air", air, 0),
                    ("Weather", self.air.map_or("no live air here (a remote or airless world)".into(), |a| format!("rain {:.2} mm/h, cloud {:.0} %, wind {:.1} m/s", a.rain, a.cover * 100.0, a.wind[0].hypot(a.wind[1]))), 0),
                    ("Felt", felt, 0),
                    ("Field", {
                        // the home's magnetic field, `field=` scaling it for the run, and its aurora (0164-magnetic-field)
                        let f = w.field(0) * crate::frame::field_scale(&self.args);
                        let a = engine::sky::aurora(f);
                        let aurora = if a.bright > 0.0 { format!("aurora at {:.0} degrees latitude, {:.0} % bright", 90.0 - a.colat.to_degrees(), a.bright * 100.0) } else { "no aurora".into() };
                        format!("{f:.3} of {}'s at the start, {aurora}", w.bodies[0].name)
                    }, 0),
                    ("Moon", format!("{} {:.0}% lit", w.bodies.get(w.moon).map_or("none", |b| b.name.as_str()), d.moon_lit * 100.0), 0),
                    ("Seed", format!("{}", self.seed), 0),
                    // (a gas body has no columns: its radius, step 6a)
                    ("Size", w.bodies.iter().map(|b| if b.gas { format!("{} gas {:.0} km", b.name, b.radius / 1000.0) } else { format!("{} {}", b.name, b.n) }).collect::<Vec<_>>().join(", ") + " columns a face", 0),
                ],
            ),
            section(
                "Player",
                {
                    // ADR 0040: points of 20, two to a segment; creative has neither
                    let (hp, food) = self.vitals;
                    let of = |v: u8, low: bool| if self.creative { ("none in creative".to_string(), 0) } else { (format!("{v} of 20"), if v == 0 { 3 } else if low { 2 } else { 1 }) };
                    let ((h, ht), (f, ft)) = (of(hp, hp <= 4), of(food, food <= 4));
                    let h = match &self.dead {
                        Some(c) => format!("dead: {c}"),
                        None if !self.creative => format!("{h}, lowest {}", self.health_min),
                        None => h,
                    };
                    vec![
                        ("Mode", if self.spectator { "spectator" } else if self.creative { "creative" } else { "survival" }.into(), 0),
                        ("Health", h, ht),
                        ("Hunger", f, ft),
                        ("Breath", format!("{} of 20", self.breath), if self.breath == 0 { 3 } else if self.breath < 20 { 2 } else { 0 }),
                        ("Tool", tool, 0),
                        ("Slot", format!("{}: {block}", self.slot + 1), 0),
                    ]
                },
            ),
        ];
        let right = vec![
            section(
                "Drawn",
                vec![
                    ("Chunks", format!("{} of {} kept", d.chunks, self.streamer.slot_count()), 0),
                    ("Quads", format!("{}", d.quads), 0),
                    ("Traced", format!("{} builds waiting", d.rt_pending), 0),
                    ("Missing", format!("{} chunks, {} holes", d.streaming.0, d.streaming.1), if d.streaming.1 > 0 { 2 } else { 0 }),
                    ("Loading", format!("{} requests, {} jobs running", d.streaming.2, d.streaming.3), 0),
                    ("Lamps", format!("{} near", self.lamps.len()), 0),
                    ("Signal lights", { let [g, a, r, far] = self.glints.counts(); format!("{g} at work, {a} wait, {r} stuck; {far} far lights drawn") }, 0),
                    ("Water", format!("{} quads", self.wquad_n), 0),
                    ("Edits", format!("{} applied", self.edits_applied), 0),
                ],
            ),
            section(
                "Machine",
                vec![
                    ("GPU", gpu.adapter_name.clone(), 0),
                    ("Backend", format!("{} with ray queries", gpu.backend), 0),
                    ("Screen", format!("{}x{}", gpu.config.width, gpu.config.height), 0),
                    ("CPU", format!("{} workers", rayon::current_num_threads()), 0),
                    ("Build", format!("{BUILD} ({})", if cfg!(debug_assertions) { "debug" } else { "release" }), 0),
                ],
            ),
            section(
                "Session",
                vec![
                    ("Server", self.server_at.clone(), 0),
                    ("Save", self.save_path.clone().unwrap_or("none".into()), 0),
                    ("Recording", self.rec_path.clone().unwrap_or("none".into()), 0),
                ],
            ),
        ];
        (left, right)
    }

    /// F9's report (ADR 0023): bugs/<UTC time>/ gets report.md (what it is about, text, a line at the same spot, F3's
    /// lines, chat, arguments), screen.png (the frame at F9) and, where the world itself may be wrong, world.sav (a save
    /// copy), written on a thread; bugs/reports.md gets its line.
    pub(crate) fn report_bug(&mut self, text: String) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let stamp = sys::utc_stamp(now);
        let dir = format!("bugs/{stamp}");
        let about = &crate::report::ABOUT[self.bug_about];
        let (left, right) = self.debug_lines();
        let w = &self.world;
        let (pos, fwd, _) = self.cam;
        let bi = w.frame_at(pos);
        let stand = crate::report::stand(w, bi, pos, fwd, self.seed);
        let mut args: Vec<String> = self.args.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        args.sort();
        let chat: Vec<String> =
            self.chat.iter().rev().take(50).rev().map(|(at, l, _)| format!("- {:.0} s ago: {l}", at.elapsed().as_secs_f64())).collect();
        let inv: Vec<String> = self.inv.iter().enumerate().filter_map(|(k, s)| s.map(|s| format!("{k}: {} {}", engine::items::ITEMS.name(s.item), s.n))).collect();
        let report = format!(
            "# {} report {}\n\n{}\n\n## To look at it again\n\n- The view, without the session's edits: `{stand}`\n- The world: {}\n- The session: {}\n\n## State (F3)\n\n{}\n\n{}\n\nInventory: {}; bucket {} units\n\n## Chat and messages\n\n{}\n\n## Arguments\n\n`{}`\n",
            about.name,
            stamp,
            if text.is_empty() { "(no text)" } else { &text },
            if !about.world {
                "not copied for a report of this kind"
            } else if self.save_path.as_ref().is_some_and(|s| std::path::Path::new(s).exists()) {
                "`world.sav` here is the save as it was (up to 30 s old); play a copy with `technoape.exe run=play onscreen=1 save=<copy>`"
            } else {
                "no save yet (play saves every 30 s), only what the view line shows"
            },
            self.rec_path.as_ref().map_or("not recorded".to_string(), |r| format!("recorded to `{r}`; `technoape-server replay={r}` runs it again")),
            left.iter().filter(|l| !l.is_empty() && !l.starts_with("F3 ")).map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"),
            right.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"),
            if inv.is_empty() { "nothing".into() } else { inv.join(", ") },
            self.bucket_water,
            if chat.is_empty() { "(none)".into() } else { chat.join("\n") },
            args.join(" ")
        );
        let (shot, save, said) = (self.bug_shot.take(), self.save_path.clone().filter(|_| about.world), self.bug_said.0.clone());
        let line = crate::report::line(&stamp, about.name, self.world.bodies.get(bi).map_or("space", |b| b.name.as_str()), &text);
        std::thread::spawn(move || {
            let out = (|| -> Result<(), String> {
                let d = std::path::Path::new(&dir);
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                std::fs::write(d.join("report.md"), report).map_err(|e| e.to_string())?;
                // (listed before the slow parts: a game closed right after still has it)
                let listed = crate::report::list(std::path::Path::new("bugs"), &line);
                if let Some(img) = shot {
                    img.save(d.join("screen.png")).map_err(|e| e.to_string())?;
                }
                if let Some(s) = save.filter(|s| std::path::Path::new(s).exists()) {
                    // a region save is a header and a folder: the report keeps the world as one file, whole on its own
                    // (read twice: an autosave may sweep a region file between the header and its read)
                    let p = std::path::Path::new(&s);
                    let w = server::save::Save::read(p).or_else(|_| server::save::Save::read(p))?;
                    w.write(&d.join("world.sav")).map_err(|e| e.to_string())?;
                }
                // (a list that could not be written, open in an editor say, costs the picture and the world nothing)
                listed.map_err(|e| format!("bugs/reports.md: {e}"))
            })();
            let _ = said.send(match out {
                Ok(()) => format!("{} report saved to {dir}/", about.name),
                Err(e) => format!("the report in {dir}/ is not whole: {e}"),
            });
        });
    }

    /// Where a press starts: digging takes the aimed block, placing the cell in front of it.
    /// Takes the pick-up in air cell `at` (ADR 0082): one call, the server answers; until it refuses, or the
    /// thing is gone, the cell is not aimed at again, so one click sends one take.
    pub(crate) fn take(&mut self, at: Block) {
        // its own seq: a refused item move's `Done` of a shared one would clear `taking`
        let seq = self.pred.fresh();
        self.link.send(ToServer::Take { seq, at });
        // A plant cut or leaves scattered is heard at the click (the server's delta is air to air, which `heard` passes
        // over); what enters the slots is heard then (`picked_up`).
        if self.aim_plant() || self.aim_thing.is_some_and(|(_, th)| engine::clutter::CLUTTER[th.row].gives.is_none()) {
            self.audio.play("dig.plant", Some(self.world.block_centre(at)), 1.0, 1.0, true);
        }
        self.taking = Some((at, seq));
        self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Take);
    }

    /// No hammer, no bucket, nothing to place in the hand's slot: place takes a pick-up (`picks_with`).
    pub(crate) fn hand_picks(&self) -> bool {
        !self.hammer && picks_with(self.inv.get(self.slot).copied().flatten())
    }

    /// Nothing in the hotbar slot in hand, no hammer and no bucket (ADR 0144).
    pub(crate) fn hand_empty(&self) -> bool {
        !self.hammer && self.inv.get(self.slot).copied().flatten().is_none()
    }

    /// Whether all that taking or cutting `th` gives fits in the slots (ADR 0082, ADR 0147): else a click
    /// does what it does on the block behind. A pick-up that gives nothing (fallen leaves) always fits.
    pub(crate) fn fits(&self, th: &engine::clutter::Thing) -> bool {
        let row = &engine::clutter::CLUTTER[th.row];
        // (what a cut plant gives falls to the ground: bugs/2026-12-12_09-01-06)
        !row.cave.as_ref().is_some_and(|c| c.rooted) && (row.kind == engine::clutter::Kind::Plant && row.item().is_some() || row.item().map_or(row.gives.is_none(), |(item, n)| {
            let mut slots = self.inv.clone();
            !engine::items::stacks(item, n as u32).any(|st| engine::items::give(&mut slots, st) > 0)
        }))
    }

    /// A bucket in the hotbar slot in hand (ADR 0217): Some(true) an empty one, Some(false) a full one.
    pub(crate) fn bucket_in_hand(&self) -> Option<bool> {
        let st = self.inv.get(self.slot).copied().flatten()?;
        let d = engine::items::ITEMS.get(st.item)?;
        if d.melts.is_some() {
            // (a bucket kind holding a fluid in its payload is a full one, [draft])
            Some(engine::items::ITEMS.held_fluid(st).is_none())
        } else {
            d.full.as_ref().map(|_| false)
        }
    }

    /// The eye's height over the feet: lower seated (ADR 0216), just over the mattress lain on a bed, a little lower
    /// crouched (ADR 0307).
    pub(crate) fn eye_h(&self) -> f64 {
        match self.berth.filter(|_| self.seat.is_some()) {
            Some(b) => b.lie.map_or(phys::SEAT_EYE, |_| phys::LIE_EYE),
            None => self.seat.map_or(phys::EYE - self.crouch_eye - self.gestures.low, |(s, _)| phys::seat_eye(&self.world, s)),
        }
    }

    /// Lain on a bed: the way from its head to its feet (`phys::lie_dir`).
    pub(crate) fn lies(&self) -> Option<DVec3> {
        if let Some(b) = self.berth {
            return Some(self.world.rigid.get(b.body)?.rot * DVec3::from_array(b.lie?));
        }
        self.seat.and_then(|(s, _)| phys::lie_dir(&self.world, self.world.block_at(s)))
    }

    /// The clutter thing on the line from `eye` along `fwd` within reach, as drawn (taken ones and the season's
    /// gone left out), whether or not a click could take it.
    pub(crate) fn thing_aimed(&self, eye: DVec3, fwd: DVec3) -> Option<(Block, engine::clutter::Thing)> {
        let t = self.world.time;
        let still = &self.gpu.as_ref()?.still;
        let lies = |b: Block, th: &engine::clutter::Thing| engine::clutter::lies(&engine::clutter::CLUTTER[th.row], self.streamer.taken.get(&b).copied(), engine::clutter::year(t, self.world.sky.year));
        let vegetation = engine::clutter::VEGETATION[self.vegetation()];
        engine::clutter::aim_thing(&self.world, still, eye, fwd, self.own().reach(), t, vegetation, lies)
    }

    /// The aimed thing is a plant (ADR 0147).
    pub(crate) fn aim_plant(&self) -> bool {
        self.aim_thing.is_some_and(|(_, th)| engine::clutter::CLUTTER[th.row].kind == engine::clutter::Kind::Plant)
    }

    /// Creative's one block at the aim now: dug, or the slot's block placed against it.
    pub(crate) fn creative_hit(&mut self, dig: bool) {
        if let Some((b, _)) = self.aim_thing.filter(|_| dig && self.aim_plant()) {
            return self.take(b);
        }
        if let Some(s) = self.aim.and_then(|(hit, before)| self.shape(dig, hit, self.anchor(hit, before, dig))) {
            self.apply(&s, dig, None);
            self.swung(self.start.elapsed().as_secs_f64(), if dig { engine::hand::Swing::Dig } else { engine::hand::Swing::Place });
        }
    }

    /// One press of the place button with a bucket in hand (`bucket_press`), told to the server: what it asked
    /// (`Some(true)` a scoop), None when there was nothing to ask.
    fn bucket_once(&mut self) -> Option<bool> {
        let (_, before) = self.aim?;
        let units = self.inv.get(self.slot).copied().flatten().and_then(|s| engine::items::ITEMS.held_fluid(s)).map_or(0, |h| h.1);
        let fill = bucket_press(self.shift, self.bucket_in_hand()?, units)?;
        let seq = self.pred.fresh();
        self.link.send(ToServer::Bucket { seq, at: before, fill });
        self.bucket_asked.push((seq, before, bucket_sound(fill, self.fluid_of_bucket(before, fill))));
        // a pour is seen falling at its real speed, as the server lands it (`land_pours`)
        if !fill && units > 0 {
            self.fx.play(fx::id("pour"), &fx::At::cell(&self.world, before, AIR));
        }
        Some(fill)
    }

    /// What a bucket press at `at` moves: what the bucket holds, else what lies there, else what a pipe or tank beside it was told to hold.
    fn fluid_of_bucket(&self, at: Block, fill: bool) -> Option<u8> {
        let held = self.inv.get(self.slot).copied().flatten().and_then(|s| engine::items::ITEMS.held_fluid(s)).map(|h| h.0);
        let lies = || {
            let g = engine::world::Solid::at(&self.world.bodies, &self.world.edits, self.world.time);
            let beside = || engine::pipes::FACES.iter().find_map(|d| self.world.told_pipes.get(&Block { pos: at.pos + *d, ..at })).map(|t| t.5);
            self.world.water.kind_in(&g, World::col(at), at.pos.z).or_else(beside)
        };
        held.or_else(|| fill.then(lies).flatten())
    }

    /// The server's answer to `seq`: a bucket it let scoop or pour is heard there, one it refused is not.
    pub(crate) fn bucket_done(&mut self, seq: u32, ok: bool) {
        // (a quick second press goes out before the first is answered: each keeps its own)
        let Some(k) = self.bucket_asked.iter().position(|a| a.0 == seq) else { return };
        let (_, at, (row, pitch)) = self.bucket_asked.remove(k);
        if ok {
            self.audio.play(row, Some(self.world.block_centre(at)), 1.0, pitch, true);
        }
    }

    /// Each frame: the place button held with a bucket scoops on once a SCOOP_S (`scoop`) until it is full, let go,
    /// or put away; a menu or the chat lets go.
    pub(crate) fn scoop_repeat(&mut self, now: f64) {
        if self.menu.is_some() || self.texting() || self.shift || self.bucket_in_hand().is_none() {
            self.scoop = None;
        }
        if let Some(at) = self.scoop.filter(|at| now >= *at) {
            // (a late frame does not bunch the scoops up; a full bucket asks nothing and waits)
            self.scoop = Some(at.max(now - SCOOP_S) + SCOOP_S);
            self.bucket_once();
        }
    }

    /// One of the food in hand eaten: told to the server, the food to the mouth and a few chews (bugs/2026-11-29_08-19-37).
    fn eat_once(&mut self) {
        self.crumbs_start();
        self.link.send(ToServer::Eat);
        self.ate_at = self.start.elapsed().as_secs_f64();
        self.audio.play("eat", None, 1.0, 1.0, false);
    }

    /// Each frame: the place button held with food eats on, one an EAT_S, until full, let go or put away
    /// (bugs/2026-12-12_09-28-24); a menu or the chat lets go.
    pub(crate) fn eat_repeat(&mut self, now: f64) {
        if self.menu.is_some() || self.texting() || self.dead.is_some() || !self.food_in_hand() {
            self.eating = false;
        }
        if self.eating && eats_on(now - self.ate_at, self.vitals.1) {
            self.eat_once();
        }
    }

    /// Each frame: creative's button held goes on digging or placing once a CREATIVE_REPEAT_S (`repeat`).
    pub(crate) fn creative_repeat(&mut self, now: f64) {
        // a menu, the chat or a change of mode or tool lets go (its release may never come)
        if !self.creative || self.hammer || self.menu.is_some() || self.texting() {
            self.repeat = None;
        }
        if let Some((dig, at)) = self.repeat.filter(|r| now >= r.1) {
            self.creative_hit(dig);
            // (a late frame does not bunch the repeats up)
            self.repeat = Some((dig, at.max(now - CREATIVE_REPEAT_S) + CREATIVE_REPEAT_S));
        }
    }

    /// The machine still to build that shows now (ADR 0455): of the interface aimed at, or near the aim with a piece of it in hand; of an
    /// interface in hand, where a click would place it; else of the one last shown while a piece of it is in hand and it is near.
    fn build_plan(&mut self) -> Vec<(Block, u16, engine::multiblocks::Holds)> {
        use engine::multiblocks as mb;
        let held = self.inv.get(self.slot).copied().flatten().map(|s| s.item).filter(|_| !self.hammer);
        let at = self.aim.map_or(Vec::new(), |(hit, into)| vec![hit, into]);
        if let Some(h) = mb::site(&self.world, held, &at) {
            self.ghost_site = Some(h);
            return mb::plan(&self.world, h, self.world.block(h));
        }
        let Some(m) = held else { return Vec::new() };
        if let Some((hit, before)) = self.aim.filter(|_| mb::heart(m).is_some()) {
            let b = self.anchor(hit, before, false);
            let side = (before.pos == b.pos && hit.face == before.face && hit != before).then(|| before.pos - hit.pos);
            let m = edit::facing(&self.world, b, m, self.me.fwd, side);
            let mut plan = mb::plan(&self.world, b, m);
            plan.push((b, m, mb::Holds::Nothing));
            return plan;
        }
        let near = |h: &Block| self.world.block_centre(*h).distance(self.me.pos) < PLAN_M && mb::heart(self.world.block(*h)).is_some_and(|p| p.0.takes(m));
        self.ghost_site.filter(near).map_or(Vec::new(), |h| mb::plan(&self.world, h, self.world.block(h)))
    }

    pub(crate) fn anchor(&self, hit: Block, before: Block, dig: bool) -> Block {
        // (a belt aimed at from above goes on the line's front, not on top of it, ADR 0559)
        let tunnel = !self.hammer && self.slot_block(self.slot).is_some_and(|m| engine::belt::tunnel(m).is_some());
        let front = engine::belt::runs(self.world.block(hit)).map(|d| Block { pos: hit.pos + d, ..hit }).filter(|f| !dig && (self.lays_belts() || tunnel) && before.pos == hit.pos + glam::IVec3::Z && Shape::one(*f).fits(&self.world) && self.world.block(*f) == AIR);
        if let Some(f) = front {
            return f;
        }
        if dig { hit } else { beside_line(&self.world, hit, before, self.me.fwd) }
    }

    /// What a press at `at` released at `end` does (ADR 0017): bare hands dig and place one block where released; the
    /// build hammer places the tool's shape over the drag. shortcut: digging stays one block until mining tools.
    pub(crate) fn shape(&self, dig: bool, at: Block, end: Block) -> Option<Shape> {
        if dig || !self.hammer {
            return Some(Shape::one(end));
        }
        self.tool.shape(&self.world, at, end, false)
    }

    /// Whether the hand holds conveyors, laid as a line while the place button is held (ADR 0559). (Not a belt tunnel's ends: one goes down a press.)
    pub(crate) fn lays_belts(&self) -> bool {
        !self.hammer && self.slot_block(self.slot).is_some_and(|m| engine::belt::runs(m).is_some() && engine::belt::tunnel(m).is_none() && BLOCKS.get(m).is_some_and(|d| d.shows.is_empty()))
    }

    /// Lays one belt in `b` running `way`, or by the look with none.
    fn lay_belt(&mut self, b: Block, way: Option<glam::IVec3>) {
        let base = self.slot_block(self.slot).map(edit::turned_of);
        let m = way.and_then(|w| BLOCKS.placeable().find(|d| Some(edit::turned_of(d.id)) == base && engine::belt::runs(d.id) == Some(w))).map(|d| d.id);
        self.apply(&Shape::one(b), false, m);
    }

    /// The place button held with conveyors, the aim over cell `to`: the line laid after it, its last cell kept back until its way on is known.
    fn lay_line(&mut self, mut p: Block, to: Block) -> Block {
        // (a hand swept far in one frame goes on in the next)
        for _ in 0..8 {
            let Some(d) = engine::belt::lay(p.pos, self.belt_way, to.pos).filter(|_| (p.body, p.face) == (to.body, to.face)) else { break };
            let next = Block { pos: p.pos + d, ..p };
            // (it runs into what stands there, a chest or another belt, and ends; nor past the last belt in hand)
            let more = self.creative || self.belt_left > 1;
            if !Shape::one(next).fits(&self.world) || self.world.block(next) != AIR || !more {
                self.belt_way = Some(d);
                break;
            }
            // (a cell the player stands in, or a pole line crosses, waits: no gap in the line)
            let Some(m) = self.slot_block(self.slot) else { break };
            if edit::changes(&self.world, &Shape::one(p), m, |c| phys::holds(&self.world, &self.me, c)).is_empty() {
                break;
            }
            self.lay_belt(p, Some(d));
            self.belt_left = self.belt_left.saturating_sub(1);
            (p, self.belt_way) = (next, Some(d));
        }
        p
    }

    /// The block in hotbar slot `k` (ADR 0074): what its stack holds, when that is a block one can place.
    pub(crate) fn slot_block(&self, k: usize) -> Option<u16> {
        self.inv.get(k).copied().flatten().map(|s| s.item).filter(|&m| m != AIR && BLOCKS.get(m).is_some())
    }


    /// The tool in hand, in survival (ADR 0110): what a dig's time comes from, as the server's does.
    pub(crate) fn hand_tool(&self) -> Option<&'static engine::items::Tool> {
        engine::items::tool_at(&self.inv, self.slot).filter(|_| !self.creative)
    }

    /// The nearest animal the look from `eye` along `fwd` meets within `herds::HIT_REACH`, before the aimed
    /// block (ADR 0211): its body a sphere as the server's `Herds::body`.
    fn animal_aimed(&self, eye: DVec3, fwd: DVec3) -> Option<u32> {
        let now = std::time::Instant::now();
        let block = self.aim.map_or(f64::MAX, |(hit, _)| (self.world.block_centre(hit) - eye).length() - 0.5);
        // a pick-up in front of it keeps its click (the review of 0211)
        let thing = self.aim_thing.map_or(f64::MAX, |(b, _)| (self.world.block_centre(b) - eye).length());
        let reach = engine::herds::HIT_REACH.min(block).min(thing);
        self.animals.iter().filter_map(|(id, (a, _, _))| {
            let feet = self.animal_at(*id, now)?;
            // (one of the Indigenti stands tall, and is spoken to from a little farther)
            if engine::people::of(*id).is_some() {
                let up = engine::phys::up(&self.world, feet);
                let d = [0.5, 1.1, 1.7].into_iter().filter_map(|h| engine::herds::ray_hit(eye, fwd, feet + up * h, 0.42)).min_by(f64::total_cmp)?;
                return (d <= engine::people::NEAR.min(block).min(thing)).then_some((d, *id));
            }
            let s = self.kinds.get(a.kind as usize).cloned().flatten().map_or(1.0, |k| k.2 as f64);
            let c = feet + engine::phys::up(&self.world, feet) * 0.45 * s;
            let d = engine::herds::ray_hit(eye, fwd, c, 0.5 * s)?;
            (d <= reach).then_some((d, *id))
        }).min_by(|x, y| x.0.total_cmp(&y.0)).map(|x| x.1)
    }

    /// The line coil or a pick in hand ([draft]): what takes a pole line down.
    pub(crate) fn takes_lines(&self) -> bool {
        let st = self.inv.get(self.slot).copied().flatten();
        !self.hammer && (st.is_some_and(|s| engine::items::ITEMS.named(engine::power::COIL) == Some(s.item)) || engine::items::tool(st).is_some_and(|t| t.kind.as_deref() == Some("pick")))
    }

    /// Whether the hand holds the telescope (bugs/2026-11-30_19-20-07), the build hammer not up.
    pub(crate) fn telescope_in_hand(&self) -> bool {
        let st = self.inv.get(self.slot).copied().flatten();
        !self.hammer && st.and_then(|s| engine::items::ITEMS.get(s.item)).is_some_and(|d| d.name == "telescope")
    }

    /// The slot the thing in hand is worn in, if it is worn.
    fn wears_at(&self) -> Option<usize> {
        self.inv.get(self.slot).copied().flatten().and_then(|s| self.worn_in(s.item))
    }

    /// The slot `item` is worn in: through a player drone a pack alone, it has no body to dress.
    pub(crate) fn worn_in(&self, item: u16) -> Option<usize> {
        engine::items::worn_at(item).filter(|&k| self.avatar.is_none() || k == engine::items::WORN)
    }

    /// Whether the hand holds a food (an item whose row `feeds`, ADR 0210), in survival.
    /// (Food only while the hunger bar is not full: bugs/2026-12-23_14-09-51.)
    pub(crate) fn food_in_hand(&self) -> bool {
        let st = self.inv.get(self.slot).copied().flatten();
        // (and an oxygen tank while it can fill the suit worn: the same button and test as the server's `items::refill`)
        let tank = || engine::items::refill(&mut self.inv.clone(), self.slot).is_some();
        // (helium-3 while the suit's drive takes some, `items::refuel`)
        let fuel = || engine::items::refuel(&mut self.inv.clone(), self.slot).is_some();
        !self.creative && !self.hammer && st.and_then(|s| engine::items::ITEMS.get(s.item)).is_some_and(|d| d.feeds > 0 && self.vitals.1 < engine::vitals::MAX || d.breathes.is_some() && tank() || d.name == "helium-3" && fuel())
    }

    /// The hard rock aimed at while a prospecting tool is in hand (ADR 0138), in creative too (bugs/2026-12-23_14-36-46).
    pub(crate) fn prospect_target(&self) -> Option<Block> {
        let (hit, _) = self.aim?;
        let rock = BLOCKS.get(self.world.block(hit)).is_some_and(engine::items::hard_rock);
        (rock && !self.hammer && engine::items::tool_at(&self.inv, self.slot)?.prospects().is_some()).then_some(hit)
    }

    /// The prospecting tool in hand (`Tool::prospects`), with the build hammer down.
    pub(crate) fn seeker(&self) -> Option<&'static engine::items::Tool> {
        engine::items::tool_at(&self.inv, self.slot).filter(|t| !self.hammer && !self.spectator && t.prospects().is_some())
    }

    /// The only kinds of ore body the tool in hand finds (`Tool::seeks`); empty: every one.
    fn seeks(&self) -> &'static [String] {
        self.seeker().map_or(&[], |t| &t.seeks)
    }

    /// What the prospecting tool in hand can look for where the player stands (`ore::choices`), and which it is set to: a place in
    /// `ore::SOUGHT`, None any (also where the ore last chosen does not form, or the tool in hand is too weak for it).
    pub(crate) fn seeking(&self) -> Option<(Vec<usize>, Option<usize>)> {
        let tool = self.seeker()?;
        let all = self.world.bodies.get(self.world.frame_at(self.me.pos)).map_or(Vec::new(), |b| engine::ore::choices(b, tool.prospects().unwrap_or(0.0), &tool.seeks));
        let set = (self.settings.get(S::SeekOre) as usize).checked_sub(1).filter(|k| all.contains(k));
        Some((all, set))
    }

    /// The next ore, or the one before, round by "Any"; kept in the settings.
    pub(crate) fn seek_step(&mut self, back: bool) {
        let Some((all, set)) = self.seeking() else { return };
        let to = seek_next(&all, set, back);
        self.settings.set(S::SeekOre, to.map_or(0.0, |k| k as f64 + 1.0));
        if self.revert.is_none() {
            let _ = crate::menu::write_over(&self.settings_file, &self.settings.text());
        }
    }

    /// The pipe aimed at with a copper wrench in hand, within `REACH` (the server's `wrench`).
    pub(crate) fn wrench_target(&self) -> Option<Block> {
        let st = self.inv.get(self.slot).copied().flatten()?;
        let wrench = engine::items::ITEMS.get(st.item).is_some_and(|d| d.name == "copper wrench");
        let (hit, _) = self.aim.filter(|_| !self.hammer && self.dead.is_none())?;
        let m = self.world.block(hit);
        let clear = engine::pipes::is_clear(m);
        let pipe = m == BLOCKS.id("copper pipe") || clear;
        let near = self.world.block_centre(hit).distance(self.me.pos) <= engine::items::BENCH_REACH;
        (wrench && pipe && near).then_some(hit)
    }

    /// The rubber log aimed at within `REACH` that the knife in hand taps for latex (the server's `tap`).
    pub(crate) fn tap_target(&self) -> Option<Block> {
        let (hit, _) = self.aim.filter(|_| !self.hammer && self.dead.is_none())?;
        let log = BLOCKS.get(self.world.block(hit)).is_some_and(|d| d.name == "rubber log");
        let near = self.world.block_centre(hit).distance(self.me.pos) <= engine::net::REACH;
        (log && near && self.hand_tool()?.kind.as_deref() == Some("knife")).then_some(hit)
    }

    /// The block the held thing farms (`farm`): dirt or grass a hoe tills, or farmland a crop's item is planted on; the
    /// cell over it open, within `REACH`. A potato on farmland is planted, else eaten.
    pub(crate) fn farm_target(&self) -> Option<Block> {
        let st = self.inv.get(self.slot).copied().flatten()?;
        let (hit, _) = self.aim.filter(|_| !self.hammer && self.dead.is_none())?;
        let m = self.world.block(hit);
        let fits = if engine::items::tool(Some(st)).is_some_and(|t| t.tills()) {
            engine::farm::tillable(m)
        } else {
            engine::items::ITEMS.get(st.item)?.crop.is_some() && engine::farm::is_soil(m)
        };
        let near = self.world.block_centre(hit).distance(self.me.pos) <= engine::net::REACH;
        let open = self.world.block(Block { pos: hit.pos + glam::IVec3::Z, ..hit }) == AIR;
        (fits && near && open).then_some(hit)
    }

    /// The furnace aimed at within `BENCH_REACH` that the fire tool in hand (bow drill) would light (ADR 0283): not burning (`World::fires`), and
    /// ready for a spark or not known not to be (`strikes`). Else place opens its window.
    pub(crate) fn kindle_target(&self) -> Option<Block> {
        let (hit, _) = self.aim.filter(|_| !self.hammer && self.dead.is_none())?;
        let hit = engine::multiblocks::of(&self.world, hit).unwrap_or(hit);
        let near = self.world.block_centre(hit).distance(self.me.pos) <= engine::items::BENCH_REACH;
        let drill = engine::items::tool(self.inv.get(self.slot).copied().flatten()).is_some_and(|t| t.kindles());
        let seen = self.fire_seen.as_ref().filter(|f| f.0 == hit).and_then(|f| Some(f.1.kindles(engine::recipes::RECIPES.furnace(self.world.block(hit))?, &engine::recipes::RECIPES)));
        let ready = !self.world.fires.contains(&hit) && strikes(seen, self.sparks_ready());
        // (a furnace, or anything that burns: fire that spreads, ADR 0286)
        let m = self.world.block(hit);
        // (not a chest, a door or a bed the place button uses: the review)
        let burns = engine::fire::catches(m) > 0.0 && self.use_target().is_none();
        (near && drill && ready && (engine::recipes::RECIPES.furnace(m).is_some() || burns)).then_some(hit)
    }

    /// Whether the fire tool in hand can make fire: it sparks by itself, or there is tinder for it.
    fn sparks_ready(&self) -> bool {
        let sparks = engine::items::tool(self.inv.get(self.slot).copied().flatten()).is_some_and(|t| t.sparks());
        sparks || engine::items::ITEMS.named(engine::items::TINDER).is_some_and(|t| self.held_count(t) > 0)
    }

    /// A strike of the tool in hand on the aimed block (a prospect, a light, a till, a tap): told to the server; heard
    /// and seen here at once. No more than one every `items::STRIKE_WAIT_S` (a prospect `PROSPECT_WAIT_S`) and a
    /// tick, so a strike shown is never one the server's own wait drops for jitter.
    fn strike(&mut self) {
        let now = self.start.elapsed().as_secs_f64();
        // or of a prospecting tool (ADR 0138): the server's answer brings its knock
        let prospect = self.prospect_target();
        let tap = self.tap_target();
        let wait = if prospect.is_some() { engine::items::PROSPECT_WAIT_S } else if tap.is_some() { engine::items::TAP_WAIT_S } else { engine::items::STRIKE_WAIT_S };
        let (kindle, farm) = (self.kindle_target(), self.farm_target());
        let Some(hit) = prospect.or(kindle).or(farm).or(tap).filter(|_| now - self.struck >= wait + 1.0 / engine::net::TICK_HZ) else { return };
        self.struck = now;
        // (what was seen of a fire is spent by one strike. One that should have caught and did not lacks something, and one without tinder has been
        // told so: the next press opens its window, `strikes`)
        if kindle == Some(hit) {
            self.fire_seen = self.sparks_ready().then(|| (hit, Default::default()));
        }
        // the slot in hand first: a press in the same frame as a change of slot strikes with the new one
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        // (a prospecting tool set to one ore asks about that)
        let ore = prospect.and_then(|_| self.seeking()?.1);
        self.link.send(ore.map_or(ToServer::Strike(hit), |k| ToServer::Seek(hit, engine::ore::SOUGHT[k].gives.clone())));
        let m = self.world.block(hit);
        // the drill's light: sparks (the fire itself comes with the server's word); a till or a plant: a puff of the soil
        self.fx.play(fx::id(if kindle.is_some() { "sparks" } else if prospect.is_none() && farm.is_some() { "place" } else { "knap" }), &fx::At::cell(&self.world, hit, m));
        self.struck_at = self.world.block_centre(hit);
        self.struck_for = self.seeks();
        // (a till or a plant is heard as the server's edit)
        if prospect.is_none() && farm.is_none() {
            let spark = kindle.is_some() && engine::items::tool(self.inv.get(self.slot).copied().flatten()).is_some_and(|t| t.sparks());
            self.audio.play(if spark { "flint.strike" } else { "knap" }, Some(self.struck_at), 1.0, 1.0, false);
        }
        self.swung(now, engine::hand::Swing::Strike);
    }

    /// A steam drill in hand with steam worn, or a battery tool with a charged pack ([draft]), on a block it digs (ADR 0402).
    fn drills(&self, m: u16) -> bool {
        self.hand_tool().zip(BLOCKS.get(m)).is_some_and(|(t, d)| t.powered() && t.fits(d))
    }

    /// Lets go of what the mouse buttons hold, whose release will not be seen: creative's held dig or place would go on every quarter second.
    pub(crate) fn hands_off(&mut self) {
        (self.repeat, self.scoop, self.eating) = (None, None, false);
        (self.dig_on, self.held, self.looking, self.picking) = (None, None, false, None);
        self.let_go();
        self.blue.let_go();
        self.dev.firing = false;
        (self.body_held, self.body_dig) = (false, None);
        // (a ship's star telescope searches for ores while the button is held)
        if self.mount.as_mut().is_some_and(|m| m.held.take().is_some() && m.aboard.is_some()) {
            self.link.send(ToServer::Sight(None));
        }
    }

    /// One swing of the hand (ADR 0115): a dig, a place, a strike, a pick-up, a drop, each hit of a held dig; the
    /// action's own numbers are `data/hand.toml`'s (a place pushes, a strike chops quick, a drop flicks out), and
    /// the block drawn in hand dips on it too (ADR 0031, the HUD's fallback cube). A new one starts it over.
    pub(crate) fn swung(&mut self, now: f64, kind: engine::hand::Swing) {
        // (a drill pushes at whatever it is held to, and never chops)
        let drills = kind == engine::hand::Swing::Dig && engine::items::tool_at(&self.inv, self.slot).is_some_and(|t| t.powered());
        let kind = if drills { engine::hand::Swing::Drill } else { kind };
        self.gestures.hands();
        if swings_on(self.swing, kind, now) {
            return;
        }
        self.swing = (kind, now);
        self.dip = fx::Track { tween: fx::Tween::new(now, engine::hand::HAND.motion(kind).seconds, fx::Curve::Pulse), from: [0.0; 2], to: [-46.0, 60.0] };
    }

    pub(crate) fn held_count(&self, m: u16) -> u32 {
        engine::items::count(&self.inv, m)
    }

    /// Digs or places a shape: predicted here at once (ADR 0015), sent to the server. A survival place this
    /// player cannot pay for is not sent, so it never flickers in and out. `turned`: the turn it goes down in, else by the look.
    pub(crate) fn apply(&mut self, s: &Shape, dig: bool, turned: Option<u16>) {
        let m = if dig {
            AIR
        } else {
            match self.slot_block(self.slot) {
                Some(m) => m,
                None => return,
            }
        };
        if !s.fits(&self.world) || !dig && !place_holds(&self.world, s, m) {
            return;
        }
        if !dig && !self.creative {
            let me = &self.me;
            let need = edit::changes(&self.world, s, m, |c| phys::holds(&self.world, me, c)).len() as u32;
            if need > self.held_count(m) {
                return;
            }
        }
        // what the player sees of it at once (ADR 0031): the hand dips, the cells break or place with their effects
        let now = self.start.elapsed().as_secs_f64();
        self.swung(now, if dig { engine::hand::Swing::Dig } else { engine::hand::Swing::Place });
        // Cell deltas as the server's (frame/messages.rs): each its effect, the first its sound, heard the click's frame
        // (fundamentals.md). A block that turns goes down by the look and side clicked (`edit::facing`), and the server
        // is told which (a bed's head comes in its answer).
        let item = m;
        let side = self.aim.filter(|(hit, before)| before.pos == s.min && hit.face == before.face && hit != before).map(|(hit, before)| before.pos - hit.pos);
        let laid = if dig || s.min != s.max { None } else { self.plan_at(Block { body: s.body, face: s.face, pos: s.min }, m) };
        let m = if let Some(t) = turned.or(laid) { t } else if !dig && s.min == s.max { edit::facing(&self.world, Block { body: s.body, face: s.face, pos: s.min }, m, self.me.fwd, side) } else { m };
        let me = &self.me;
        let olds = edit::changes(&self.world, s, m, |c| phys::holds(&self.world, me, c));
        let (seq, cells) = self.pred.edit(&mut self.world, s, m, !self.creative, |w, c| phys::holds(w, me, c));
        for &(b, was) in &olds {
            fx::changed(&mut self.fx, &self.world, b, was, self.world.block(b));
        }
        if let Some(&(b, was)) = olds.first() {
            self.heard(b, was, self.world.block(b), true);
        }
        if self.fx.on && !dig && cells.len() == 1 && grows(m) {
            // the effect draws it this frame, so the click shows at once
            self.grow(cells[0], m);
            if keeps_frames(&self.run, &self.args) {
                self.shown.push((0, 0.0));
            }
        } else {
            for c in &cells {
                self.streamer.touch_block(&self.world, *c);
            }
            if !cells.is_empty() {
                self.clicks.push((self.streamer.frame, Instant::now(), cells));
            }
        }
        // the steps taken so far go first: the server takes every step sent before an edit before it, so the
        // edit falls after step `edit_after` there as here (ADR 0015, 0019)
        self.send_steps();
        self.edit_after = self.next_step.wrapping_sub(1);
        self.link.send(ToServer::Edit { seq, shape: *s, material: item, put: (!dig).then_some(m) });
        if !dig && s.min == s.max && turned.is_none() {
            self.sign_put(Block { body: s.body, face: s.face, pos: s.min }, m);
        }
    }

    /// The survival dig (ADR 0034): the held dig gathers time on its shape (`edit::Hold`, as the server
    /// counts it), hits every `HIT_S`, and goes once it has its `edit::dig_time`; held on, the block under the
    /// aim is next.
    /// A survival break of a rigid body's block, held (bugs/2026-11-26_14-51-04): begun at the press, sent again
    /// once held for the block's dig time (`edit::block_time`, as the server counts it), then the next block under
    /// the aim; let go or aimed elsewhere, begun again.
    /// The bodies' news into the physics' copy, and the player carried by the one it stands on as the server
    /// carries it (`phys::carried`): the server's `You` of a tick is sent before its bodies move, these after, so
    /// the next `You` has this carry in it and the replay agrees.
    pub(crate) fn carry_news(&mut self, full: &[engine::rigid::Rigid], poses: &[(u32, [f64; 3], [f64; 4])], gone: &[u32]) {
        let p = self.me.pos;
        let on: Vec<_> = if self.spectator || !self.spawned {
            Vec::new()
        } else {
            // (the smallest first: a ship that stands on another takes its own along, `server::carried`)
            let mut near: Vec<_> = poses.iter().filter_map(|(id, _, _)| self.world.rigid.get(*id)).collect();
            near.sort_by_key(|b| b.cells.len());
            near.into_iter().map(|b| (b.id, b.to_local(p), b.rot.inverse() * self.me.fwd)).collect()
        };
        // (a ship's door or switch is told as the ship anew, by no edit; from the ear by where both stand now, for the ear is a frame old and a
        // ship under way hundreds of metres on)
        for new in full {
            let Some(old) = self.world.rigid.get(new.id).filter(|b| b.dims == new.dims) else { continue };
            if let Some((c, row)) = swung_aboard(old.dims, &old.cells, &new.cells) {
                let at = self.audio.ear[0] + (old.to_world(c.as_dvec3() + 0.5) - p);
                self.audio.play(&row, Some(at), 1.0, 1.0, false);
            }
        }
        let was = self.helm.and_then(|h| self.world.rigid.get(h.body)).map(|b| b.rot);
        // (floating beside a ship over the air one goes along with it, as on the server)
        let by = self.me.beside.filter(|id| !self.spectator && self.seat.is_none() && poses.iter().any(|x| x.0 == *id));
        let by = by.and_then(|id| self.world.rigid.get(id)).map(|b| (b.id, (b.pos, b.rot)));
        self.world.rigid.news(full, poses, gone);
        if let Some((id, at, b)) = by.and_then(|(id, at)| Some((id, at, self.world.rigid.get(id)?))) {
            phys::along(&mut self.me, at, b);
            self.beside = Some((id, Instant::now()));
            self.prev += self.me.pos - p;
            return;
        }
        // the pilot is where its ship's seat is now ([draft]), and who sits or lies in another seat of it (`voyage`); the look is its own
        let mine = self.helm.map(|h| (h.body, h.seat)).or(self.berth.map(|b| (b.body, b.seat)));
        if let Some(seat) = mine.filter(|_| self.seat.is_some()).and_then(|(id, seat)| Some((id, self.world.rigid.get(id)?.to_world(DVec3::from_array(seat))))) {
            let (id, to) = seat;
            // (flown by hand, the look goes round with the ship, as on the server)
            if let (true, Some(was), Some(b)) = (self.steers(), was, self.world.rigid.get(id)) {
                self.me.fwd = phys::tangent(b.rot * was.inverse() * self.me.fwd, b.rot * DVec3::Z, self.me.fwd);
            }
            self.aboard = Some((id, Instant::now()));
            (self.me.pos, self.prev, self.smooth) = (to, to, DVec3::ZERO);
            self.seat = Some((to, DVec3::INFINITY));
            self.seat_told = self.seat;
            return;
        }
        if let Some(&(id, ..)) = on.iter().find(|o| self.world.rigid.decks.contains(&o.0) && self.world.rigid.get(o.0).is_some_and(|b| phys::carried(&self.world, b, p, o.1, o.2, self.me.fwd).is_some())) {
            self.aboard = Some((id, Instant::now()));
        }
        if let Some((to, fwd)) = on.iter().find_map(|&(id, feet, look)| phys::carried(&self.world, self.world.rigid.get(id)?, p, feet, look, self.me.fwd)) {
            self.prev += to - p;
            (self.me.pos, self.me.fwd) = (to, fwd);
        }
    }

    /// A tool that will not do for blocks `cells` says so as the dig begins, not when a block is gone for nothing: a loss before slow work, that
    /// one once for each kind of tool, and no card twice in `WARN_S`.
    fn warn_tool(&mut self, cells: &[u16], now: f64) {
        const WARN_S: f64 = 10.0;
        let held = engine::items::tool(self.inv.get(self.slot).copied().flatten());
        let defs = || cells.iter().filter_map(|m| BLOCKS.get(*m));
        let spent = engine::items::spent(&self.inv, self.slot).filter(|_| defs().any(|d| held.is_some_and(|t| t.fits(d))));
        let n = spent.or_else(|| defs().filter_map(|d| engine::edit::wrong_tool(d, self.hand_tool())).min_by_key(|n| n.tone != engine::notice::Tone::Care));
        let Some(n) = n else { return };
        let last = self.tool_told.insert(n.title.clone(), now);
        if last.is_none_or(|t| n.tone == engine::notice::Tone::Care && now - t > WARN_S) {
            self.notice(n);
        }
    }

    /// The upgrades that count now (`boosts`): its own; none for the drone it works through.
    pub(crate) fn own(&self) -> engine::boosts::Boosts {
        self.book.boosts.filter(|_| self.avatar.is_none()).unwrap_or_default()
    }

    /// The share of a step's hunger it drains now; 0: none.
    pub(crate) fn drains(&self) -> f64 {
        if self.creative || self.spectator || self.avatar.is_some() || self.dead.is_some() { 0.0 } else { self.own().hunger() }
    }

    pub(crate) fn body_dig_step(&mut self, now: f64) {
        let Some((id, _, hit, _)) = self.aim_body.filter(|_| self.body_held && !self.creative) else {
            self.body_dig = None;
            return;
        };
        let need = self.world.rigid.get(id).and_then(|b| BLOCKS.get(b.cell(hit))).map_or(0.0, |d| self.own().dig(engine::edit::block_time(d, self.hand_tool())) as f64);
        let begun = self.body_dig.filter(|&(i, c, _)| (i, c) == (id, hit)).map(|(_, _, t0)| t0);
        if begun.is_some_and(|t0| now - t0 < need) {
            return;
        }
        let seq = self.pred.fresh();
        self.link.send(ToServer::Body { seq, id, at: hit.to_array(), material: AIR });
        // (finished, or at once when shorter than the network's allowance: nothing more until the aim moves on)
        let done = begun.is_some() || need <= engine::edit::DIG_LAG_S as f64;
        if !done {
            let m = self.world.rigid.get(id).map_or(AIR, |b| b.cell(hit));
            self.warn_tool(&[m], now);
        }
        self.body_dig = Some((id, hit, if done { f64::INFINITY } else { now }));
        self.swung(now, engine::hand::Swing::Dig);
    }

    pub(crate) fn dig_step(&mut self, now: f64) {
        // the slot in hand, for the server's tool (ADR 0110)
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        let plant = self.aim_thing.filter(|_| self.aim_plant() && !self.hammer).map(|t| t.0);
        match self.dig_on.filter(|_| !self.creative).and_then(|since| dig_next(now - since, plant.is_some(), self.held.is_some())) {
            Some(true) => {
                self.take(plant.unwrap());
                (self.held, self.dig_on) = (None, Some(now));
            }
            Some(false) => {
                if let Some((hit, before)) = self.aim {
                    let a = self.anchor(hit, before, true);
                    self.held = Some((true, a, a));
                }
            }
            None => {}
        }
        // a block with no dig time (a torch, ADR 0117) goes at the click in survival too, as itself
        if let Some((true, at, end)) = self.held.filter(|_| !self.creative && self.aim.is_some()) {
            if let Some(s) = self.shape(true, at, end).filter(|s| s.fits(&self.world) && edit::dig_time(&self.world, s) == 0.0 && s.cells().any(|c| self.world.block(c) != AIR)) {
                self.apply(&s, true, None);
                self.swung(now, engine::hand::Swing::Dig);
                (self.held, self.dig_on) = (None, self.dig_on.map(|_| now));
                return;
            }
        }
        let want = match self.held {
            Some((true, at, end)) if !self.creative && self.aim.is_some() => self.shape(true, at, end).filter(|s| s.fits(&self.world) && edit::dig_time(&self.world, s) > 0.0),
            _ => None,
        };
        if self.hold.on(want, now) {
            // the Pick the tool setting (2026-11-30): each new shape a held dig takes (the next block of a held
            // dig too) puts the hotbar's fastest tool for it in hand, told before the dig; a slot chosen while the
            // same shape is dug stays
            if let Some(s) = want.as_ref().filter(|_| self.settings.on(S::AutoTool)) {
                self.slot = engine::items::best_tool(&self.inv, self.slot, |t| edit::dig_time_with(&self.world, s, t));
                if self.hand_sent != Some(self.slot) {
                    self.link.send(ToServer::Hand(self.slot as u8));
                    self.hand_sent = Some(self.slot);
                }
            }
            self.link.send(ToServer::Dig(want));
            if let Some(s) = want {
                let cells: Vec<u16> = s.cells().map(|c| self.world.block(c)).collect();
                self.warn_tool(&cells, now);
            }
        }
        let Some(s) = want else { return };
        if now - self.dig_hit >= HIT_S {
            self.dig_hit = now;
            self.hit(&s);
            self.swung(now, engine::hand::Swing::Dig);
        }
        if self.hold.held(&s, now) >= self.own().dig(edit::dig_time_with(&self.world, &s, self.hand_tool())) {
            self.hold.done();
            self.apply(&s, true, None);
            self.held = None;
        }
    }

    /// A hit of a dig on shape `s`: chips off its nearest solid cell and the dig's sound, softer and higher.
    fn hit(&mut self, s: &Shape) {
        let eye = self.me.pos;
        let near = |c: &Block| self.world.block_centre(*c).distance_squared(eye);
        let Some(c) = s.cells().filter(|c| BLOCKS.solid(self.world.block(*c))).min_by(|a, b| near(a).total_cmp(&near(b))) else { return };
        let m = self.world.block(c);
        self.fx.play(fx::id("chip"), &fx::At::cell(&self.world, c, m));
        if let Some(d) = BLOCKS.get(m) {
            self.audio.play(&format!("dig.{}", d.sound), Some(self.world.block_centre(c)), HIT_GAIN, HIT_PITCH, false);
        }
        if self.drills(m) {
            self.audio.play("drill", None, 1.0, 1.0, false);
            // (steam's puff; a battery tool's motor gives none)
            if self.hand_tool().is_some_and(|t| t.draws > 0.0) {
                self.fx.play_named("breath", &fx::At::cell(&self.world, c, 0));
            }
        }
    }

    /// Cracks over cells being dug this frame (ADR 0034): this player's dig, shapes left half dug while they keep their
    /// time, and other players' digs run on from the server's word, with their hits.
    pub(crate) fn cracks(&mut self, now: f64) {
        let (tool, own) = (self.hand_tool(), self.own());
        let (world, fx, models) = (&self.world, &mut self.fx, &mut self.models);
        models.cracks.clear();
        let share = |s: &Shape, held: f32| (held / own.dig(edit::dig_time_with(world, s, tool)).max(1e-3)).min(1.0);
        let mut draw = |s: &Shape, k: f32| {
            for c in s.cells().filter(|c| world.models.contains_key(c) || BLOCKS.solid(world.block(*c))).take(fx::CRACKS) {
                // a block drawn as a model cracks on the model itself, not on its whole cell (bugs/2026-12-12_09-12-53)
                if world.models.contains_key(&c) {
                    models.cracks.insert(c, k);
                } else {
                    fx.crack(world, c, k);
                }
            }
        };
        if let Some(s) = self.hold.shape() {
            draw(&s, share(&s, self.hold.held(&s, now)));
        }
        for (s, held) in self.hold.kept(now) {
            draw(&s, share(&s, held));
        }
        // a dig the server stopped telling of (its player left) ends on its own
        self.digs.retain(|d| now - d.4 < 60.0);
        for &(_, s, done, rate, since, _) in &self.digs {
            draw(&s, (done + rate * (now - since) as f32).min(1.0));
        }
        for k in 0..self.digs.len() {
            if now - self.digs[k].5 >= HIT_S {
                self.digs[k].5 = now;
                let s = self.digs[k].1;
                self.hit(&s);
            }
        }
    }

    /// A cell's delta heard (docs/design/sound.md): a dig in the sound of what was there, a place in the new
    /// block's; whether it played.
    pub(crate) fn heard(&mut self, b: Block, was: u16, now: u16, touch: bool) -> bool {
        // a door's swing plays its place sound, not a dig (ADR 0213); a gate's or a hatch's its own (ADR 0419)
        if engine::edit::swings(was, now) {
            return engine::edit::swing_sound(now).is_some_and(|row| self.audio.play(&row, Some(self.world.block_centre(b)), 1.0, 1.0, touch));
        }
        let (what, id) = if now == AIR || engine::edit::breaks(was, now) { ("dig", was) } else { ("place", now) };
        match BLOCKS.get(id).filter(|_| was != now) {
            Some(d) => {
                // a torch placed catches with a whoosh over its place sound (ADR 0447)
                if crate::ambience::lit(was, now) && !self.world.flame_out(b) {
                    self.audio.play("torch.light", Some(self.world.block_centre(b)), 1.0, 1.0, touch);
                }
                self.audio.play(&format!("{what}.{}", d.sound), Some(self.world.block_centre(b)), 1.0, 1.0, touch)
            }
            None => false,
        }
    }

    /// A loose block the server moved from `from` to `to` (ADR 0101): it glides there, the terrain meshing `to` as
    /// air meanwhile, and sheds grains of itself; a block already gliding into `from` carries on.
    pub(crate) fn glide(&mut self, from: Block, to: Block, m: u16) {
        let now = self.start.elapsed().as_secs_f64();
        if let Some((g, shown)) = self.glides.iter_mut().find(|(g, _)| g.to == from && g.block == m) {
            self.streamer.gliding.retain(|b| *b != from);
            g.chain(to, now);
            *shown = None;
        } else {
            self.glides.push((fx::Glide::new(from, to, m, now), None));
        }
        self.streamer.gliding.push(to);
        self.fx.play(fx::id("grains"), &fx::At::cell(&self.world, from, m));
    }

    /// A placed block grows into place over its cell (ADR 0031); its mesh waits until the grow is done (frame.rs).
    pub(crate) fn grow(&mut self, b: Block, m: u16) {
        let tag = self.fx.play(fx::id("grow"), &fx::At::cell(&self.world, b, m));
        self.growing.push((self.start.elapsed().as_secs_f64() + GROW_S, b, m, tag, false));
    }

    /// In-game loading bar fill: the share of the most chunks seen missing that have arrived, never below what it
    /// showed. `seen`: that most and that fill. (Against the first frame's count alone it stood at 0; 2026-12-06.)
    fn load_fill(missing: u32, seen: &mut (u32, f32)) -> f32 {
        seen.0 = seen.0.max(missing);
        if seen.0 > 0 {
            seen.1 = seen.1.max(1.0 - missing as f32 / seen.0 as f32);
        }
        seen.1
    }

    /// Until the world is in (ADR 0073): the loading screen over it in the same window, its bar the chunks
    /// still missing against the most it saw missing (the bake's own bar is the title's, ADR 0057).
    pub(crate) fn loading_screen(&mut self) {
        let (lw, lh) = self.ui_size();
        let missing = self.drawn.streaming.0;
        let f = Self::load_fill(missing, &mut self.load_peak);
        let mut paint = hud::Paint::new(lw, lh);
        let secs = self.start.elapsed().as_secs_f32();
        hud::night(&mut paint, secs);
        let (what, stage) = if self.home() == Menu::Title { ("Starting the game", String::new()) } else { ("Loading the universe", if missing > 0 { format!("{missing} chunks to go") } else { String::new() }) };
        hud::loading(&mut paint, what, &stage, f, false);
        let n = paint.out.len().min(hud::RECTS_MAX);
        let gpu = self.gpu.as_ref().unwrap();
        gpu.write_verts(&gpu.ui_buf, bytemuck::cast_slice(&paint.out[..n]));
        self.ui_n = n as u32;
    }

    /// Each frame of run=play: scripted acts that are due, the aim, the ghost and the 2D layer.
    pub(crate) fn build(&mut self, p: &Pose, t: f64) {
        while self.acts.last().is_some_and(|(at, _)| *at <= t) {
            let (_, a) = self.acts.pop().unwrap();
            self.act(&a);
        }
        self.globe_frame();
        self.factory_frame();
        self.stores_frame();
        self.tally_frame();
        self.alarms_frame();
        self.launches_frame();
        // lines=stdin: each line as if typed and sent; a line being typed, the place in lines sent before, and those
        // lines are kept. A field being edited (a waypoint's name) makes lines wait; four a frame at most.
        for _ in 0..4 {
            if self.edit.is_some() {
                break;
            }
            let Some(l) = self.lines.as_ref().and_then(|r| r.try_recv().ok()) else { break };
            let l: String = l.trim().chars().filter(|c| !c.is_control()).take(200).collect();
            if !l.is_empty() {
                let (was, recall, sent) = (self.typing.replace(l), self.recall, self.sent.len());
                self.submit();
                (self.typing, self.recall) = (was, recall);
                self.sent.truncate(sent);
            }
        }
        while let Ok(l) = self.bug_said.1.try_recv() {
            self.note(l);
        }
        self.photo_told();
        // the state a crash's report shows, once a second: F3's lines and the chat's tail
        let now = self.start.elapsed().as_secs_f64();
        if now - self.crash_noted >= 1.0 {
            self.crash_noted = now;
            let (left, right) = self.debug_lines();
            let chat: Vec<String> = self.chat.iter().rev().take(20).rev().map(|(at, l, _)| format!("- {:.0} s ago: {l}", at.elapsed().as_secs_f64())).collect();
            let menu = format!("Menu: {:?}; typing: {:?}; bug form: {:?}; edit: {:?}", self.menu, self.typing, self.bug, self.edit);
            engine::crash::note(format!("{menu}

{}

## Chat

{}", left.into_iter().chain(right).map(|l| format!("- {l}")).collect::<Vec<_>>().join("
"), chat.join("
")));
        }
        // a spectator aims at nothing: no outline, no look-at panel (it passes through blocks, ADR 0202)
        // (nor does a camera drone's pilot, whose hands are on the console)
        // (nor a ship's pilot, whose hands are on the sticks, [draft])
        // (nor the dead: the outline stood behind the death screen; nor in photo mode)
        self.print_frame(p.pos, p.fwd);
        let idle = self.blue.busy() || self.hands_away();
        if std::mem::take(&mut self.ping_due) && !idle {
            self.ping(p.pos, p.fwd);
        }
        self.aim = if idle { None } else { edit::aim(&self.world, p.pos, p.fwd, if self.hammer { AIM_REACH } else { self.own().reach() }) };
        // (the hammer's shapes are up to 16 blocks wide, and no cell may lie past `net::REACH`)
        // a rigid body in front of the aimed block takes the aim (bugs/2026-11-26_14-51-04); shortcut: no outline of
        // its cell yet, the planet's outline goes instead
        self.aim_body = self.aim_bodies(p.pos, p.fwd, self.own().reach()).filter(|b| !idle && self.aim.is_none_or(|(hit, _)| b.1 < (self.world.block_centre(hit) - p.pos).length() - 0.5));
        if self.aim_body.is_some() {
            self.aim = None;
        }
        // a pole line nearer than the aimed block takes the aim ([draft]): highlighted, read, taken down with a coil or a pick
        let line = self.world.lines.ray(p.pos, p.fwd, self.own().reach()).filter(|(_, t)| self.aim.is_none_or(|(hit, _)| *t < (self.world.block_centre(hit) - p.pos).length() - 0.5));
        self.aim_line = line.filter(|_| !idle && self.aim_body.is_none()).map(|l| l.0);
        if self.aim_line.is_some() {
            self.aim = None;
        }
        self.aim_from = (p.pos, p.fwd);
        self.aim_animal = if idle || self.creative && self.hammer { None } else { self.animal_aimed(p.pos, p.fwd) };
        self.rover_aimed(p.pos, p.fwd, idle);
        self.aim_cart = if idle { None } else { self.cart_aimed(p.pos, p.fwd) };
        // only one a click would take (not with the bucket, not when it does not fit, not one being taken): else
        // the click, and the outline, are the block's behind it
        let thing = if self.blue.busy() || self.rover_in().is_some() && !self.dives() || self.photo.is_some() || self.drone.is_some() || self.helm.is_some() || self.dead.is_some() { None } else { self.thing_aimed(p.pos, p.fwd) };
        self.aim_thing = thing.filter(|(b, th)| self.taking.is_none_or(|k| k.0 != *b) && self.fits(th));
        // the place button held on one pick-up picks it up; looking off it lets go
        let (picking, take) = pick_step(self.picking, self.aim_thing.map(|a| a.0), self.hand_picks(), self.start.elapsed().as_secs_f64());
        self.picking = picking;
        if let Some(b) = take {
            self.take(b);
        }
        self.sign_frame();
        // a workbench gone or left out of reach closes its screen (ADR 0140)
        if self.menu == Some(Menu::Inventory) && self.bench_left() {
            self.set_menu(None);
        }
        // the ghost: red what a held dig of a shape takes, the plain outline what a held place fills; when nothing is held, white
        // around the aimed block, or with the hammer where its shape would go
        // (one block about to be placed leaves the outline on the block looked at, bugs/2026-12-23_13-42-10)
        let still = matches!(self.held, Some((false, ..))) && !self.hammer && !self.lays_belts();
        let ghost = match (self.held, self.aim) {
            (Some((false, at, _)), Some((_, before))) if self.lays_belts() => {
                let at = self.lay_line(at, before);
                self.held = Some((false, at, at));
                Some((Shape::one(at), false, true))
            }
            (Some((dig, at, _)), Some((hit, before))) => {
                let end = self.anchor(hit, before, dig);
                self.held = Some((dig, at, end));
                if still { Some((Shape::one(hit), true, false)) } else { self.shape(dig, at, end).map(|s| (s, dig, true)) }
            }
            (Some(_), None) if still => None,
            (Some((dig, at, end)), None) => self.shape(dig, at, end).map(|s| (s, dig, true)),
            (None, Some((_, before))) if self.hammer => self.shape(false, before, before).map(|s| (s, false, false)),
            (None, Some((hit, _))) => Some((Shape::one(hit), true, false)),
            (None, None) => None,
        };
        self.dig_step(self.start.elapsed().as_secs_f64());
        self.body_dig_step(self.start.elapsed().as_secs_f64());
        self.creative_repeat(self.start.elapsed().as_secs_f64());
        self.scoop_repeat(self.start.elapsed().as_secs_f64());
        self.eat_repeat(self.start.elapsed().as_secs_f64());
        self.crumbs(p, self.start.elapsed().as_secs_f64());
        // the guide's time and the hold of its key (ADR 0239)
        self.guide_update();
        let ghost = ghost.filter(|(s, ..)| s.fits(&self.world)).map(|(s, dig, held)| {
            // a held place keeps the plain outline (bugs/2026-11-29_08-15-42: the green box was unwanted)
            // red only over a shape of more than one block: one being mined keeps it plain (bugs/2026-12-12_08-59-41)
            let colour = if held && dig && s.min != s.max { [255, 90, 60, 230] } else { crate::settings::outline_colour(&self.settings) };
            (s, colour)
        });
        // a pick-up a click would take, nothing held: the white outline is on the thing (ADR 0144)
        let thing = self.aim_thing.filter(|_| self.held.is_none() || still);
        let ghost = ghost.filter(|_| thing.is_none());
        let mut plan = self.build_plan();
        // a mirror left where nothing in reach can lie in it any more is off, not standing there unseen
        if self.mirror.is_some_and(|m| m.left(&self.world, self.me.pos)) {
            self.mirror = None;
            self.notice(engine::notice::Notice::new(engine::notice::Tone::Info, "mirror", "Mirror off", "You left it behind"));
            self.link.send(ToServer::Mirror(None));
        }
        // the mirror's other half of what a place would put down
        if let (Some(m), Some((hit, before)), Some(item)) = (self.mirror, self.aim, self.slot_block(self.slot).filter(|_| !self.hammer)) {
            let side = (hit != before && hit.face == before.face).then(|| before.pos - hit.pos);
            let other = m.shape(&Shape::one(before)).map(|s| Block { pos: s.min, ..before }).filter(|b| self.world.block(*b) == AIR);
            plan.extend(other.map(|b| (b, m.block(self.plan_at(before, item).unwrap_or_else(|| edit::facing(&self.world, before, item, self.me.fwd, side))), engine::multiblocks::Holds::Nothing)));
        }
        let mirror = self.mirror_shown();
        let prints = self.print_lines();
        let lined = std::mem::replace(&mut self.blue.lined, !prints.is_empty()) || !prints.is_empty();
        let gpu = self.gpu.as_ref().unwrap();
        // a rigid body's aimed block (bugs/2026-11-26_14-51-04): drawn each frame, the body may move
        let body = self.aim_body.and_then(|(id, _, hit, _)| self.world.rigid.get(id).map(|b| (b, hit)));
        // a pole line aimed at ([draft]): outlined along its length, drawn again each frame as a body's is
        let line = self.aim_line;
        // a pile looked at (bugs/2026-11-30_19-15-13): the outline round it, its cell's lowest 0.4 m
        let pile = self.sensed.looked.as_ref().filter(|l| thing.is_none() && (self.held.is_none() || still) && self.dead.is_none() && l.item.is_some()).and_then(|l| match l.what {
            edit::Look::Block(b) if self.piles.contains_key(&b) => Some(b),
            _ => None,
        });
        let slots = crate::gpu::SLOTS_MOVED.load(std::sync::atomic::Ordering::Relaxed);
        if lined || body.is_some() || line.is_some() || self.ghost_body || self.hammer || ghost != self.ghost_of || thing != self.ghost_thing || pile != self.ghost_pile || slots != self.ghost_slots || plan != self.ghost_plan || mirror != self.ghost_mirror {
            self.ghost_mirror = mirror;
            (self.ghost_pile, self.ghost_slots) = (pile, slots);
            let colour = crate::settings::outline_colour(&self.settings);
            let mut verts = match (body, thing) {
                _ if line.is_some() => line.map(|(a, b)| hud::line_ghost(&self.world, a, b, colour)).unwrap_or_default(),
                (Some((b, hit)), _) => hud::body_ghost(&self.world, b, self.drawn(b), hit, colour),
                (None, Some((b, th))) => hud::thing_ghost(&self.world, &gpu.still, b, &th, crate::settings::outline_colour(&self.settings)),
                (None, None) if pile.is_some() => pile.map(|b| hud::slab(&self.world, b, 0.4, crate::settings::outline_colour(&self.settings))).unwrap_or_default(),
                // (with the build hammer the aimed block is outlined too: the box of what it would place, before it, read as the block's
                // own, off its model, bugs/2026-12-23_19-53-04)
                (None, None) => ghost
                    .into_iter()
                    .chain(self.aim.filter(|_| self.hammer && self.held.is_none()).map(|(hit, _)| (Shape::one(hit), colour)))
                    .flat_map(|(s, c)| {
                        // a block with snow in eighths on it: the outline is the snow's (ADR 0189)
                        let over = Block { body: s.body, face: s.face, pos: s.min + glam::IVec3::Z };
                        match self.world.snow.seen.get(&World::col(over)).filter(|l| s.min == s.max && l.z == over.pos.z) {
                            Some(l) => hud::slab(&self.world, over, l.top, c),
                            // a block drawn as a model smaller than its cell (a torch, a shaft): the outline is the
                            // model's box, not the cell's (bugs/2026-12-06_15-05-21)
                            None => match drawn_box(&self.world, &self.models, &s) {
                                Some((b, boxes)) => boxes.into_iter().flat_map(|bounds| hud::model_ghost(&self.world, b, bounds, c)).collect(),
                                None => hud::ghost(&self.world, &s, c),
                            },
                        }
                    })
                    .collect(),
            };
            verts.extend(plan.iter().flat_map(|(b, _, holds)| hud::ghost(&self.world, &Shape::one(*b), plan_colour(*holds))));
            verts.extend(mirror.iter().flat_map(|m| hud::mirror_ghost(&self.world, m)));
            verts.extend(prints);
            verts.truncate(hud::GHOST_MAX);
            gpu.queue.write_buffer(&gpu.ghost_buf, 0, bytemuck::cast_slice(&verts));
            (self.ghost_n, self.ghost_of, self.ghost_thing, self.ghost_body, self.ghost_plan) = (verts.len() as u32, ghost, thing, body.is_some() || line.is_some(), plan);
        }
        // the open cells for the air's dots again when the player is in another cell
        let (gases, heat) = (self.overlays.shows(engine::overlay::Layer::Gases), self.overlays.shows(engine::overlay::Layer::Heat));
        let here = (gases || heat).then(|| self.world.block_at(self.me.pos));
        if here != self.gas_open.0 {
            self.gas_open = (here, here.filter(|_| gases).map(|b| hud::open_near(&self.world, b)).unwrap_or_default());
            self.gas_dirty = true;
        }
        if self.gas_dirty {
            let at = here.unwrap_or(self.world.block_at(self.me.pos));
            let mut verts = if heat { crate::overlays::heat_clouds(&self.world, at) } else { Vec::new() };
            if gases {
                verts.extend(hud::gas(&self.world, &self.gas_cells, &self.gas_open.1, self.args.get("gas_alpha", hud::AIR_ALPHA), at));
            }
            gpu.write_verts(&gpu.gas_buf, bytemuck::cast_slice(&verts));
            (self.gas_n, self.gas_dirty) = (verts.len() as u32, false);
        }
        self.overlays.step(&self.world, self.glints.signs(), self.view_at(), gpu);
        let season = crate::gpu::season_here(&self.world, self.view_at());
        // the hotbar's nine slots as they lie (ADR 0074), each drawn as the inventory draws it (ADR 0114)
        // (and the offhand's after them, drawn apart at its left, ADR 0321)
        let slots: Vec<Option<hud::Slot>> = (0..engine::items::HOTBAR)
            .chain([engine::items::OFFHAND])
            .map(|k| self.inv.get(k).copied().flatten().map(slot_shown))
            .collect();
        let height = (self.hammer && self.tool.kind != Kind::Box).then_some(self.tool.height);
        // the title menu shows the orbit view and itself only
        // the title page and any open menu stand alone: no hotbar, chat or labels under them
        let title = self.home() == Menu::Title || self.menu.is_some();
        let (lw, lh) = self.ui_size();
        // the block in hand by name over the hotbar: full for two seconds after a change of slot, then gone in half
        if self.held_name.0 != self.slot {
            self.held_name = (self.slot, Instant::now());
        }
        let shown = (2.5 - self.held_name.1.elapsed().as_secs_f32()).clamp(0.0, 0.5) * 2.0;
        let held = self.inv.get(self.slot).copied().flatten().map(|s| (engine::items::ITEMS.name(s.item).to_string(), shown));
        // (a ship turned by hand has its holds there, `ball`: the number keys are theirs)
        // (what lies under every word of the HUD goes in here, whenever it is drawn)
        let mut under = hud::Under::new(lw, lh);
        let mut rects = if title || self.drone.is_some() || self.steers() { Vec::new() } else { hud::layer(lw, lh, &slots, self.slot, self.creative && !self.spectator, height, held.as_ref().map(|h| (h.0.as_str(), h.1)), &mut |p, k, x, y, size| {
                let k = if k == engine::items::HOTBAR { engine::items::OFFHAND } else { k };
                if let Some(s) = self.inv.get(k).copied().flatten() {
                    self.look_of(p, s, x, y, size, season);
                }
            }) };
        if self.helm.is_some() && !title {
            let mut p = hud::Paint::new(lw, lh);
            self.strip_draw(&mut p);
            if self.steers() && self.drone.is_none() {
                // (X matches the speed of what is looked at)
                hud::crosshair(&mut p);
            }
            self.ball_draw(&mut p);
            rects.extend(p.out);
        }
        if !title {
            let mut p = hud::Paint::new(lw, lh);
            self.doze_draw(&mut under.glow);
            self.trip_draw(&mut p);
            rects.extend(p.out);
        }
        if !title {
            let mut p = hud::Paint::new(lw, lh);
            self.liftoff_draw(&mut p);
            let n = p.out.len();
            self.shipcheck_draw(&mut p, season);
            self.landing_draw(&mut p);
            // (and the count and the lift-off are told large on that side)
            self.side_taken = p.out.len() > n || self.helm.as_ref().is_some_and(|h| self.liftoff.leaving(h.body, Instant::now()));
            if let Some(at) = &mut self.shipcheck.pic.get_mut().place {
                at.0 += rects.len();
            }
            rects.extend(p.out);
        } else {
            self.shipcheck.pic.get_mut().place = None;
        }
        // (where the panel of what ails the ship lies: the keys of a craft keep off it)
        let mut ails = None;
        if let Some((d, at)) = self.danger.as_ref().filter(|_| !title) {
            let mut p = hud::Paint::new(lw, lh);
            // (nobody sleeps through a meteoroid that matters, `Server::wakes`: who sleeps has nowhere to run from it)
            let mut d = d.clone();
            d.coming = d.coming.filter(|_| self.ship_pace() == 1.0);
            hud::danger(&mut p, &d, at.elapsed().as_secs_f32() * self.ship_pace(), self.start.elapsed().as_secs_f32(), self.trip_foot().1);
            ails = crate::modes::bounds(&p);
            rects.extend(p.out);
        }
        if !title && !self.creative && !self.spectator && self.avatar.is_none() {
            // health and hunger over the hotbar (ADR 0040): survival's, and how it is told from creative
            let mut p = hud::Paint::new(lw, lh);
            // the body told at the screen's edge, under all the rest: hurt, a dark red that beats with the heart; the core
            // too cold, frost; too hot, an orange glow (`body::core_edge`, not the air felt: bugs/2026-12-12_09-12-18)
            let t = self.heart_from.map_or(0.0, |s| s.elapsed().as_secs_f32());
            let hurt = if self.dead.is_some() { 0.0 } else { crate::body::hurt(self.vitals.0) as f32 };
            let beat = 0.7 + 0.3 * (std::f32::consts::PI * t / HEART_S).cos().powi(8);
            hud::edge_glow(&mut under.glow, [0.22, 0.0, 0.01], 0.8 * hurt * beat);
            if self.dead.is_none() {
                let (cold, hot) = crate::body::core_edge(self.core.0 as f32 / 10.0);
                hud::edge_glow(&mut under.glow, [0.78, 0.9, 1.0], 0.5 * cold);
                hud::edge_glow(&mut under.glow, [1.0, 0.5, 0.15], 0.4 * hot);
            }
            let ages = self.flash.map(|(at, from)| (at.elapsed().as_secs_f32(), from));
            hud::vitals(&mut p, self.vitals, ages, self.start.elapsed().as_secs_f32());
            hud::breath(&mut p, self.breath);
            // a suit worn: its tank and battery, from its stack's payload (the inventory the server sends)
            if let Some((k, s)) = engine::items::suit_worn(&self.inv) {
                let (air, charge) = engine::items::suit_left(&s, self.inv[k].unwrap().payload);
                hud::suit(&mut p, (air / s.air_s) as f32, (charge / s.battery_j) as f32, s.drive.is_some());
            }
            if let Some((_, left)) = engine::items::steam_worn(&self.inv) {
                hud::steam(&mut p, left as f32, engine::items::suit_worn(&self.inv).is_some());
            }
            hud::core(&mut p, self.core.0, self.core.1.map_or(f32::MAX, |s| s.elapsed().as_secs_f32()), self.start.elapsed().as_secs_f32());
            hud::core_word(&mut p, self.core.0, self.breath < engine::vitals::MAX);
            let panes = engine::items::suit_worn(&self.inv).is_some() as usize + engine::items::steam_worn(&self.inv).is_some() as usize;
            hud::radiation(&mut p, self.rad.0, self.rad.1, self.rad.2, self.rad.3.elapsed().as_secs_f32(), self.start.elapsed().as_secs_f32(), panes, self.ball_right(lw));
            rects.extend(p.out);
        }
        // a pick-up held: its progress round the crosshair
        if let Some((_, t0)) = self.picking.filter(|_| !title) {
            let mut p = hud::Paint::new(lw, lh);
            hud::ring(&mut p, lw / 2.0, lh / 2.0, 18.0, ((self.start.elapsed().as_secs_f64() - t0) / PICK_HOLD) as f32);
            rects.extend(p.out);
        }
        // the text over it (ADR 0023): F3's numbers, the chat, the bug report's form
        let mut paint = hud::Paint::new(lw, lh);
        if self.f3 {
            let (l, r) = self.debug_sections();
            if self.f3_all {
                hud::panels(&mut paint, &l, &r);
            } else {
                hud::panels(&mut paint, &[brief(l)], &[]);
            }
        } else if !title && self.settings.on(S::ShowFps) {
            let avg = self.recent.iter().sum::<f32>() / self.recent.len().max(1) as f32;
            let s = format!("{:.0} fps", 1000.0 / avg.max(0.01));
            paint.text(lw - hud::text_width(&s) - 10.0, 10.0, &s, [1.0, 1.0, 1.0, 0.9]);
        }
        let lines: Vec<(f32, &str)> = self.chat.iter().map(|(at, l, kept)| (if *kept { f32::INFINITY } else { at.elapsed().as_secs_f32() }, l.as_str())).collect();
        let caret = self.start.elapsed().as_millis() / 400 % 2 == 0;
        let (at, hints) = complete(self.typing.as_deref().unwrap_or(""));
        let (mut cards, mut under_list) = (0.0, 0.0);
        if !title {
            // (the opened chat has what the cards said)
            // (and all of it stands over what is told in the middle, where the screen is too narrow for both)
            self.keys_shown.frame();
            let told = if self.menu.is_none() && !self.f3 { crate::signals::words(self, &mut paint).or_else(|| self.print_draw(&mut paint, season)) } else { None };
            // (nor over the word beside the core's sign)
            let word = if self.creative || self.spectator || self.avatar.is_some() { None } else { hud::core_word_at(lw, self.core.0, self.breath < engine::vitals::MAX) };
            // (nor over the dial of the craft one sits in)
            let dial = self.dial_box(lw);
            let clear = |right: f32| crate::notices::clear_of(told, right).max(crate::notices::clear_of(dial, right)).max(crate::notices::clear_of(word, right));
            // (nor over what the tool in hand looks for, whose words are long for a flint pick)
            let seeks = self.seeking().filter(|_| !self.looking && self.scope.is_none()).map_or(f32::MAX, |(_, set)| sought(lw, set, self.seeks()).2 - 8.0);
            let over = clear(crate::notices::card_right()).max(if seeks < crate::notices::card_right() { SOUGHT_UP + 8.0 } else { 0.0 });
            let lift = if self.typing.is_some() { 0.0 } else { self.notices_draw(&mut paint, p.fwd, over) };
            cards = if lift > 0.0 { crate::notices::FOOT.max(over) + lift } else { 0.0 };
            let lift = if lift > 0.0 { lift + hud::chat_over(over).max(0.0) } else { lift };
            let cards = lift;
            let lift = lift.max(hud::chat_over(clear(hud::chat_right())));
            // (nor does it run under what the tool in hand looks for, on a narrow screen)
            let lift = if seeks < hud::chat_right() { lift.max(hud::chat_over(SOUGHT_UP + 8.0)) } else { lift };
            let lift = self.ball_lift(lw).map_or(lift, |l| lift.max(l));
            // (where the cards begin, or the chat with a few lines while it says something: the pilot's keys end over that)
            let says = lines.iter().any(|l| l.0 < hud::chat_secs());
            let under = lh - hud::CHAT_FOOT - if says { lift + 4.0 * hud::LINE } else { cards };
            let foot = self.liftoff.foot.get().max(self.modes_draw(&mut paint, under, ails));
            // (what ails a ship reaches over the left on a narrow screen: the overlays' pane goes under it)
            under_list = ails.filter(|a| a[0] < 12.0 + crate::overlays::WIDE).map_or(foot, |a| foot.max(a[3]));
            (self.chat_rows, self.chat_scroll) = hud::chat(&mut paint, &lines, self.typing.as_deref(), self.typing.as_deref().filter(|_| self.bug.is_none()).map(|t| self.field.marks(t, caret)), at, &hints, self.pick, self.chat_scroll, (lift, foot));
        }
        // a vote, for a minute or till answered (bugs/2026-11-30_20-11-03)
        if self.vote.as_ref().is_some_and(|v| v.1.elapsed().as_secs() >= 60) {
            self.vote = None;
        }
        if let Some((q, _)) = self.vote.as_ref().filter(|_| !title) {
            self.vote_btns = hud::vote(&mut paint, q, self.typing.is_some());
        }
        // the compass and the waypoints (docs/design/navigation.md): in both modes; where you are in numbers
        // only in creative, with the setting "Coordinates" on
        let mut label_y = 10.0;
        let (eye, fwd) = (p.pos, p.fwd);
        let on = self.world.frame_at(eye);
        if !title && self.menu.is_none() && !self.f3 {
            // the journal's goal, always in sight (ADR 0410)
            self.goal_draw(&mut paint, season);
            self.pickups_draw(&mut paint, season);
            self.captions_draw(&mut paint);
            // each waypoint where it is now in the camera's frame (it may be on another body, or this one in
            // space), and its up there; those its view lets show from here, unless the marks are switched off
            // (the death's stays: its card and hint send the player after it)
            let aboard = self.ship_pings();
            let wd = &self.world;
            let here: Vec<(&nav::Waypoint, DVec3, DVec3)> = nav::drawn(&self.waypoints, self.marks.iter().chain(&self.factory.mark), self.settings.on(S::Marks))
                .filter(|p| p.body < wd.bodies.len())
                // (the chests just asked for show with the marks switched off too)
                .chain(self.stores.marks.iter().map(|m| &m.1).filter(|p| p.body < wd.bodies.len()))
                // (and the players' pings)
                .chain(crate::pings::standing(&self.pings, Instant::now()).filter(|p| p.body < wd.bodies.len()))
                .map(|p| {
                    let (rot, off) = wd.place(p.body, on);
                    (p, rot * p.rel + off, rot * p.rel.normalize())
                })
                .filter(|(p, at, _)| p.shown(on, at.distance(eye)))
                // (those on a ship go with it, in space too)
                .chain(aboard.into_iter().map(|(k, at)| (&self.pings[k].mark, at, p.up)))
                .collect();
            let colour = |p: &nav::Waypoint| nav::colour(p.colour);
            if let Some(line) = nav::space_line(wd, eye) {
                // (between two worlds the way says where one is, and the pilot's strip does)
                if !self.crosses() && self.helm.is_none() {
                    label_y = hud::place_tag(&mut paint, &line) + 10.0;
                }
            } else if on != engine::world::INERTIAL {
                let b = &wd.bodies[on];
                let rel = eye - b.centre;
                let up = rel.normalize();
                let mut marks: Vec<(f64, [f32; 3], usize)> = here.iter().map(|(p, at, _)| (nav::bearing(up, *at - eye), colour(p), p.icon)).collect();
                // the way to the ore the last strike found (ADR 0242): a plus in the ore's colour
                if let Some((deg, colour)) = self.notices.way(on, rel, Instant::now()) {
                    marks.push((deg, colour, 2));
                }
                let heading = nav::bearing(up, fwd);
                // (the friends' go with the waypoints' switch)
                let (theirs, friend) = if self.settings.on(S::Marks) { self.friends_marks(eye, up, heading) } else { Default::default() };
                marks.extend(theirs);
                // the season where one stands is the home's year's (bugs/2026-11-25_20-12-18); the city's sun stands where it is all year
                let season = (on == 0).then(|| if b.city.is_some() { ("Endless evening".into(), [1.0, 0.72, 0.5]) } else { nav::season_tag(up, wd.time, wd.sky.year) });
                let suit = engine::items::suit_worn(&self.inv).and_then(|(k, s)| Some((s, self.inv[k]?.payload)));
                let felt = self.sensed.felt.as_ref().map(|f| {
                    let body = suit.and_then(|(s, used)| engine::vitals::suit_step(&s, used, false, Some(f.temp), 1.0, 0.0).2).unwrap_or(f.temp);
                    nav::Felt { air: f.temp, body, warmth: engine::items::warmth(&self.inv) }
                });
                // (creative's, for who asks for them)
                let at = (self.creative && self.settings.on(S::Coords)).then(|| format!("{}  {:.0} m up", nav::geo_text(nav::geo(rel, self.meridian(on))), rel.length() - b.radius));
                let mut text = self.told.line(self.start.elapsed().as_secs_f64(), &b.name, at, season, felt);
                text.extend(friend);
                label_y = hud::compass(&mut paint, heading, &marks, &text) + 10.0;
                // (at a drone on the ground while the ship flies, the way across stands under the compass, and what ails the ship under that)
                if self.crosses() && (self.drone.is_some() || self.avatar.is_some()) {
                    label_y = label_y.max(self.trip_foot().1).max(ails.map_or(0.0, |a: [f32; 4]| a[3] + 10.0));
                }
                // the ground's name beside it (its biome, else its kind of ground or province), looked up only when
                // the column under the feet changes, faded in over 0.4 s when the name does, and out again after `nav::NEW_S`
                let blk = wd.block_at(self.view_at());
                let col = (blk.body as usize, blk.face, blk.pos.x, blk.pos.y);
                if col != self.ground_label.0 {
                    let name = if b.gas { None } else { nav::ground_name(b, blk.face, blk.pos.x, blk.pos.y) };
                    if name != self.ground_label.1 {
                        self.ground_label.2 = Instant::now();
                    }
                    (self.ground_label.0, self.ground_label.1) = (col, name);
                }
                if let Some(n) = self.vent_ground().or_else(|| self.flood_ground()).or_else(|| self.geyser_ground()) {
                    hud::ground_tag(&mut paint, &n, 1.0);
                } else if let Some(n) = self.ground_label.1 {
                    let since = self.ground_label.2.elapsed().as_secs_f32();
                    // (new ground says its name and is done)
                    hud::ground_tag(&mut paint, n, (since / 0.4).min((nav::NEW_S as f32 - since) / 0.4));
                }
            }
            // this frame's view, as `frame` makes it after this: from the camera, the up kept off the look
            let (eye, fwd) = { let c = self.camera(p); (c.pos, c.fwd) };
            let cam_up = if fwd.cross(p.up).length() < 1e-4 { DVec3::Z } else { p.up };
            let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse((self.fov() as f32).to_radians(), w() as f32 / h() as f32, 0.1);
            let vp = proj * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, fwd.as_vec3(), cam_up.as_vec3());
            // the holes in the hull of the ship one is in, and where the next comes (ADR 0610, `dangers`), marked through what stands before them
            for (cell, p, mark) in self.holes_seen() {
                let clip = vp * (p - eye).as_vec3().extend(1.0);
                if clip.w > 0.01 {
                    let aimed = self.aim_body.is_some_and(|a| a.2 == cell);
                    hud::hole_tag(&mut under.marks, ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh), p.distance(eye) as f32, aimed, mark);
                }
            }
            // the other players' names over their heads, within 64 m, through walls (bugs/2026-11-30_19-46-46)
            let now = Instant::now();
            for o in self.globe.others.iter().filter(|o| o.id != self.globe.id && Some(o.id) != self.watched_id() && !o.name.is_empty()) {
                let Some(s) = self.seen.get(&o.id).filter(|s| s.hurt < 255) else { continue };
                let feet = self.seen_feet(s, now);
                let head = feet + p.up * (engine::phys::EYE + 0.55);
                let clip = vp * (head - eye).as_vec3().extend(1.0);
                // shortcut: only one in the camera's own frame (the review: another frame's place needs its transform);
                // two players in different frames are far apart anyway
                if self.world.frame_at(feet) == on && head.distance(eye) < 64.0 && clip.w > 0.01 {
                    hud::nametag(&mut under.marks, ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh), &o.name);
                }
            }
            self.sky_lights(&mut under.world, &vp, &Pose { pos: eye, fwd, up: cam_up }, true);
            // where the ship flown goes with its engines off (ADR 0642)
            crate::path::draw(self, &mut under.world, &vp, eye);
            // a star telescope's marks: its reticle, Luna's ground, the meteorites coming in ([draft])
            crate::telescope::draw(self, &mut paint, &mut under.marks, &vp, eye, fwd, lw, lh);
            // a camera drone's: its name, battery and signal ([draft])
            crate::drone::draw(self, &mut paint, lw, lh);
            crate::avatar::draw(self, &mut paint, lw, lh);
            crate::rovers::draw(self, &mut paint);
            crate::strikes::draw(self, &mut under.marks, &vp, eye);
            crate::signals::draw(self, &mut under.marks, &vp, eye);
            crate::stores::draw(self, &mut under.marks, &vp, eye);
            self.signs(&mut under.world, &vp, eye);
            // 4. the nearest sixteen are drawn: more would crowd the view and the HUD's room for rectangles
            let mut here = here;
            // (the players' pings before all: they stand for seconds)
            let ping = |w: &nav::Waypoint| self.pings.iter().any(|p| std::ptr::eq(&p.mark, w));
            here.sort_by(|a, b| ping(b.0).cmp(&ping(a.0)).then(a.1.distance_squared(eye).total_cmp(&b.1.distance_squared(eye))));
            here.truncate(16);
            // (under the looked-at label too, and a ship's strip: the tag stands 34 px over the beam's top)
            // (a chest's two rows of pictures reach lower)
            let roof = (label_y + if self.world.told_inside.is_some() { 128.0 } else { 96.0 }).max(self.trip_foot().1 + 40.0);
            for (w, at, up) in here {
                // a beam from where it stands to a height that grows with how far it is, so the tag stays
                // over the ground between: 3 m up close by, 60 m from 400 m on
                let far = at.distance(eye);
                // (on a ship close to it: its deck is no ground to look over)
                let rise = (far * 0.15).clamp(if self.on_ship(w) { 0.6 } else { 3.0 }, 60.0);
                let screen = |d: DVec3| {
                    let clip = vp * d.as_vec3().extend(1.0);
                    (clip.w > 0.01).then(|| ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh))
                };
                if let (Some(base), Some(top)) = (screen(at - eye), screen(at + up * rise - eye)) {
                    // a beam that would run up past the compass ends under it, its tag there
                    let (base, top) = if top.1 >= roof {
                        (base, top)
                    } else if base.1 > roof {
                        let t = (base.1 - roof) / (base.1 - top.1);
                        (base, (base.0 + (top.0 - base.0) * t, roof))
                    } else {
                        // its foot is up there too: no beam, the tag where the foot points
                        ((base.0, roof), (base.0, roof))
                    };
                    if top.0 > -200.0 && top.0 < lw + 200.0 && top.1 >= roof - 0.5 && top.1 < lh + 100.0 {
                        let far = nav::far_text(far);
                        hud::marker(&mut under.marks, base, top, colour(w), w.icon, &w.name, &far);
                    }
                }
            }
        }
        // What the crosshair is on (2026-11-11), when no menu or overlay covers it: lines from `sense`, remade when the
        // aimed cell or block changes, else every `SENSE_S` (temperature, hardness, fluid name); a creature aimed at
        // (bugs/2026-11-26_14-58-51) stands before any block: its name and health.
        let creature = self.aim_animal.and_then(|id| self.animals.get(&id)).and_then(|(a, _, _)| Some((a.hurt, self.kind_info.get(a.kind as usize)?)));
        let person = self.aim_animal.and_then(engine::people::of);
        if let (Some(p), None, false) = (person, self.menu, self.f3 || title) {
            hud::looking_at_creature(&mut paint, &format!("{}, {}. Right click to talk", p.name, p.trade), 0, 0, label_y);
        } else if let (Some((hurt, (name, max))), None, false) = (creature, self.menu, self.f3 || title) {
            hud::looking_at_creature(&mut paint, &capital(name), creature_health(hurt, *max), *max, label_y);
        } else if let (Some(name), None, false) = (self.rover_name(), self.menu, self.f3 || title) {
            hud::looking_at_creature(&mut paint, &name, 0, 0, label_y);
        } else if let (Some(name), None, false) = (self.cart_name(), self.menu, self.f3 || title) {
            hud::looking_at_creature(&mut paint, name, 0, 0, label_y);
        } else if let (Some(l), None, false) = (&self.sensed.looked, self.menu, self.f3 || title) {
            // a plant or pick-up with a model of its own (the reeds): its picture, not the block its item's look is
            let picture = l.model.as_deref().and_then(|n| self.models.picture(n, 0)).or_else(|| {
                match l.what {
                    edit::Look::Block(hit) => BLOCKS.get(self.world.block(hit)).and_then(|d| d.model.as_deref()).and_then(|n| self.models.picture(n, 0)),
                    edit::Look::Fluid(_, _) => None,
                }
            });
            // (a machine that stands still: where to read how it works)
            let stuck = matches!(l.what, edit::Look::Block(hit) if self.world.told_needs.is_some_and(|n| n.0 == hit));
            let note = self.guide_key_name().filter(|_| stuck).map_or(l.note.clone(), |k| format!("{}, Hold {k}: help", l.note));
            match l.what {
                edit::Look::Block(hit) => {
                    let m = l.item.and_then(|i| engine::items::ITEMS.get(i)).map_or_else(|| edit::turned_of(self.world.block(hit)), |d| d.look);
                    if let Some(d) = BLOCKS.get(m) {
                        let (colour, side, pattern) = crate::gpu::shown(d, season);
                        let pt = crate::gpu::painting(d);
                        // (a chest: what is in it, as pictures and numbers; the developer, 2026-12-26)
                        let none = Default::default();
                        let inside = self.world.told_inside.as_ref().filter(|n| n.0 == hit && engine::stores::is_chest(self.world.block(hit))).map_or(&none, |n| &n.1);
                        let mut look = |p: &mut hud::Paint, item, x, y, size| self.look_of(p, engine::items::Stack::new(item, 1), x, y, size, season);
                        hud::looking_in(&mut paint, &crate::labels::called(&inside.name, &l.name), colour, side, pattern, [pt[0].as_ref(), pt[1].as_ref()], picture, &note, label_y, inside, &mut look);
                    } else if let Some(s) = picture {
                        // a thing whose item shows as no block after all: its own picture in the panel
                        hud::looking_at(&mut paint, &l.name, [0.5; 3], [0.35; 3], 0, [None; 2], Some(s), &note, label_y);
                    }
                }
                edit::Look::Fluid(_, k) => {
                    let c = engine::fluids::FLUIDS.now().get(k).colour;
                    hud::looking_at(&mut paint, &l.name, c, c.map(|v| v * 0.7), 0, [None; 2], None, &l.note, label_y);
                }
            }
        }
        if !title && self.menu.is_none() && !self.f3 && self.typing.is_none() && !self.steers() {
            let has_offhand = self.inv.get(engine::items::OFFHAND).is_some_and(Option::is_some);
            if let Some((k, slot)) = hud::hotbar_hover(lw, lh, self.pointer, self.slot, has_offhand) {
                let inv_slot = if k == 9 { engine::items::OFFHAND } else { k };
                if let Some(stack) = self.inv.get(inv_slot).copied().flatten() {
                    hud::item_help(&mut paint, engine::items::ITEMS.name(stack.item), engine::items::ITEMS.tip(stack.item), slot);
                }
            }
        }
        // what the overlays on show, what their colours mean and how to turn them off
        self.overlay_pane(&mut paint, lh, under_list, cards);
        // The block in hand, large at lower right (ADR 0031): dips when it digs or places, bobs with the steps.
        if !title {
            if let (Some(d), false) = (self.slot_block(self.slot).and_then(|m| BLOCKS.get(m)), self.hammer || self.f3 || self.spectator || self.third() || lw < 1100.0) {
                let [dx, dy] = self.dip.at(self.start.elapsed().as_secs_f64());
                let pace = if self.me.on_ground { (self.me.vel.length() / 4.0).min(1.0) as f32 } else { 0.0 };
                let [bx, by] = BOB.at(self.walked).map(|v| v * pace);
                let (colour, side, pattern) = crate::gpu::shown(d, season);
                let (x, y) = (lw - 226.0 + dx + bx, lh - 236.0 + dy + by);
                // a block with a model of its name is held as the model (frame.rs, ADR 0047)
                let pt = crate::gpu::painting(d);
                if flat_in_hand(&d.name, self.models.has(&d.name), pt[0].is_some()) { hud::cube(&mut |x, y, w, h, c, g| under.hands.rect(x, y, w, h, c, g), x, y, 176.0, colour, side, pattern, 1.0, [pt[0].as_ref(), pt[1].as_ref()]); }
            }
            // the offhand's block, its mirror at the lower left, still (ADR 0321)
            if let (Some(d), false) = (self.slot_block(engine::items::OFFHAND).and_then(|m| BLOCKS.get(m)), self.hammer || self.f3 || self.spectator || self.third() || lw < 1100.0) {
                let pace = if self.me.on_ground { (self.me.vel.length() / 4.0).min(1.0) as f32 } else { 0.0 };
                let [bx, by] = BOB.at(self.walked).map(|v| v * pace);
                let (colour, side, pattern) = crate::gpu::shown(d, season);
                let pt = crate::gpu::painting(d);
                if flat_in_hand(&d.name, self.models.has(&d.name), pt[0].is_some()) { hud::cube(&mut |x, y, w, h, c, g| under.hands.rect(x, y, w, h, c, g), 50.0 - bx, lh - 236.0 + by, 176.0, colour, side, pattern, 1.0, [pt[0].as_ref(), pt[1].as_ref()]); }
            }
        }
        if self.looking && !title {
            let up = over_bars(!self.creative && !self.spectator, false);
            // (over how fast one flies)
            let up = if self.flying && self.drone.is_none() && self.avatar.is_none() { up + 24.0 } else { up };
            right_note(&mut paint, lh - up, &format!("Telescope {:.0}x", self.glass));
        }
        if let Some(k) = self.dev_tool().filter(|_| !title) {
            let s = crate::devtools::label(k, self.dev.power[k]);
            paint.text_px(lw / 2.0 + 268.0 - s.len() as f32 * hud::ADV * hud::SMALL, lh - 136.0, &s, [1.0, 0.85, 0.6, 0.95], hud::SMALL);
        }
        if let Some((_, set)) = self.seeking().filter(|_| !title && !self.looking && self.scope.is_none()) {
            // what the prospecting tool in hand looks for, in the ore's colour, and how to change it
            let [r, g, b] = set.map_or([1.0, 1.0, 1.0], |k| engine::ore::SOUGHT[k].colour);
            let (s, how, x) = sought(lw, set, self.seeks());
            // (over the bars and the breath's ball, on a pane of its own: it is read over any ground)
            let y = lh - SOUGHT_UP;
            paint.rect(x - 8.0, y - 4.0, lw / 2.0 + 276.0 - x, 22.0, [0.03, 0.06, 0.09, 0.8], 0);
            paint.text_px(x, y, &s, [r, g, b, 1.0], hud::SMALL);
            paint.text_px(x + s.len() as f32 * hud::ADV * hud::SMALL, y, how, [0.75, 0.75, 0.75, 0.9], hud::SMALL);
        }
        if let Some(s) = self.scope.filter(|_| !title) {
            let live = if s.reach / s.zoom <= SCOPE_LIVE { ", live" } else { "" };
            let s = crate::guide::keyed(&format!("{{telescope}}: put it down   Telescope {:.0}x, {:.0} m off{live}", s.zoom, s.reach / s.zoom), &self.settings);
            paint.text_px(lw / 2.0 + 268.0 - s.len() as f32 * hud::ADV * hud::SMALL, lh - 136.0, &s, [1.0, 1.0, 1.0, 0.9], hud::SMALL);
        }
        if self.flying && self.drone.is_none() && self.avatar.is_none() && !title {
            let most = engine::items::drives(&self.inv).filter(|_| !self.creative && !self.spectator).map_or(f64::MAX, |d| d.speed);
            let s = format!("{} {:.0} m/s", if self.spectator { "Spectator, flying" } else { "Flying" }, self.fly_speed.min(most));
            let seeks = self.seeking().is_some() && !self.looking && self.scope.is_none();
            right_note(&mut paint, lh - over_bars(!self.creative && !self.spectator, seeks), &s);
        }
        if !title {
            self.gesture_draw(&mut paint);
        }
        self.minimap_draw(&mut paint, p.fwd);
        self.clock_draw(&mut paint);
        if self.menu == Some(Menu::Globe) {
            self.menu_boxes = self.globe_draw(&mut paint, lw, lh, p.fwd, season);
        } else if self.menu == Some(Menu::Inventory) {
            // a soft tick as the pointer comes onto a slot, an item or a button, as the menus' rows (2026-11-28)
            let under = self.inv_under();
            if under != self.inv_lit {
                self.inv_lit = under;
                if under.is_some() {
                    self.audio.play("ui.hover", None, 1.0, 1.0, false);
                }
            }
            self.inv_draw(&mut paint, season);
            self.menu_boxes.clear();
        } else if self.menu == Some(Menu::Book) {
            self.book_draw(&mut paint, season);
            self.menu_boxes.clear();
        } else if self.menu == Some(Menu::Prints) {
            self.prints_draw(&mut paint, season);
            self.menu_boxes.clear();
        } else if self.menu == Some(Menu::Guide) {
            self.guide_draw(&mut paint, season);
            self.menu_boxes.clear();
        } else if self.menu == Some(Menu::Console) {
            self.console_draw(&mut paint, lw, lh);
            self.menu_boxes.clear();
        } else if self.loading.is_some() {
            // a world being made or fetched is a plain loading screen: no menu's buttons under it
            self.menu_boxes.clear();
        } else if let Some(Menu::Page(page)) = self.menu {
            let marks = self.edit.as_ref().filter(|_| self.bug.is_none() && self.typing.is_none()).map(|e| self.field.marks(&e.1, caret));
            self.scroll = self.scroll.min(self.page_rows(page).len().saturating_sub(self.menu_fit()));
            let (boxes, hover) = self.settings_draw(&mut paint, page, lw, lh, marks);
            if self.lit.0 != hover {
                self.lit = (hover, Instant::now());
                if hover.is_some() {
                    self.audio.play("ui.hover", None, 1.0, 1.0, false);
                }
            }
            self.menu_boxes = boxes;
        } else if let Some(m) = self.menu {
            let cause = self.dead.clone().unwrap_or_default();
            let noted = self.title_note.clone().unwrap_or_else(|| "From bare hands to other worlds".into());
            let lost = self.reconnect.as_ref().map_or(String::new(), |(r, at)| r.text(at.elapsed().as_secs_f64()));
            if m == Menu::Dead {
                // the world under it darker and a little red, before the menu's own shade
                paint.rect(0.0, 0.0, lw, lh, [0.22, 0.0, 0.02, 0.4], 0);
            }
            let whereabouts = if let Menu::Waypoint(j) = m { self.waypoint_hint(j) } else { String::new() };
            let worlds = self.world_hint(m);
            let drilled = self.drill.as_ref().map_or(String::new(), |d| d.1.clone());
            let switched = self.signals.told.as_ref().map_or(String::new(), crate::signals::hint);
            let overlaid = self.overlay_hint();
            let screened = match self.screen.as_ref().map(|s| &s.1) {
                Some(Err(why)) => why.clone(),
                Some(Ok(_)) if self.screen.as_ref().and_then(|s| BLOCKS.get(self.world.block(s.0))).is_some_and(|d| d.name == "elevator control desk") => "Feed any wall, by belt or by hand.".to_string(),
                Some(Ok(r)) if r.own => "Read once a second.".to_string(),
                _ => "This network's power, once a second.".to_string(),
            };
            // (an instrument's own panel is named by its block, [draft])
            let screen_title = match self.screen.as_ref().and_then(|s| engine::blocks::BLOCKS.get(self.world.block(s.0))).map(|d| d.name.as_str()) {
                // (short: its panel stands beside the title)
                Some("elevator control desk") => "Space elevator".to_string(),
                Some(n) if !n.starts_with("screen") => {
                    let mut c = n.chars();
                    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
                }
                _ => "Screen".to_string(),
            };
            let rest = if m == Menu::Sleep { self.sleep_hint() } else { String::new() };
            let (title, hint) = match m {
                Menu::Inventory | Menu::Book | Menu::Prints | Menu::Guide | Menu::Console => unreachable!(),
                Menu::Dead => ("You died", cause.as_str()),
                Menu::Title => ("TechnoApe", noted.as_str()),
                Menu::Worlds => ("Singleplayer", worlds.as_str()),
                Menu::NewWorld => ("New universe", "The same seed and size always make the same universe. Click a row to change it."),
                Menu::World(_) => ("World", worlds.as_str()),
                Menu::Remove(..) => ("Remove world", "It moves to saves/removed/ and can be put back by hand."),
                Menu::Waypoints => ("Waypoints", crate::menu::WAY_HINT),
                Menu::Notes => ("To-do list", crate::notes::HINT),
                Menu::Rules => ("World rules", crate::rules::HINT),
                Menu::Waypoint(_) => ("Waypoint", whereabouts.as_str()),
                Menu::Pick(_, row) => (["Colour", "Icon", "Shown"][row.clamp(nav::COLOUR_ROW, nav::VIEW_ROW) - 1], "Click to select. Esc or Back cancels."),
                Menu::Globe => ("", ""),
                Menu::Playtest => ("Playtest", "Set-ups to look at: the clock and you move there. F10 or Esc closes it."),
                Menu::Pause => ("Menu", "The game goes on while this is open. Esc goes back."),
                Menu::Page(_) => unreachable!(),
                Menu::Confirm => ("Display", "Can you see this? It goes back by itself if you do nothing."),
                Menu::Lost => ("Connection lost", lost.as_str()),
                Menu::Credits => ("Credits", "The wheel or the arrow keys scroll. Esc goes back."),
                Menu::Signal => ("Automatic switch", switched.as_str()),
                Menu::Overlays => ("Overlays", overlaid.as_str()),
                Menu::Drill => ("Prospecting drill", drilled.as_str()),
                Menu::Screen => (screen_title.as_str(), screened.as_str()),
                Menu::Sign => ("Sign", crate::signs::HINT),
                Menu::Sleep => ("Sleep", rest.as_str()),
                Menu::Ape => ("Your ape", crate::ape::HINT),
            };
            let (items, sliders, tones, pics) = (self.menu_items(), self.menu_sliders(), self.menu_tones(), self.menu_pics());
            // as many rows as fit, from `scroll` on
            self.scroll = self.scroll.min(items.len().saturating_sub(self.menu_fit()));
            let end = (self.scroll + self.menu_fit()).min(items.len());
            let (items, sliders) = (&items[self.scroll..end], &sliders[self.scroll..end]);
            // (the tones end before the page's last row, Back, which has none)
            // (headings have no number: the first row shown has that of the rows before it)
            let heads = tones.iter().take(self.scroll).filter(|t| hud::is_head(**t)).count();
            let tones = tones.get(self.scroll.min(tones.len())..end.min(tones.len())).unwrap_or(&[]);
            let pics = pics.get(self.scroll.min(pics.len())..end.min(pics.len())).unwrap_or(&[]);
            let picker = matches!(m, Menu::Pick(..));
            let boxes = if picker { hud::tile_boxes(lw, lh, items.len() - 1) } else if crate::menu::as_cards(m) { hud::card_boxes(lw, lh, items) } else { hud::menu_boxes(lw, lh, items, sliders) };
            let (x, y) = self.pointer;
            let under = boxes.iter().position(|b| x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]);
            // the keyboard's row is the lit one until the pointer moves
            // (the row typed into stays lit: its box changes width under a still pointer as the text grows)
            let hover = match self.edit.as_ref().map(|e| e.0).or(self.sel) {
                Some(k) => k.checked_sub(self.scroll).filter(|v| *v < boxes.len()),
                // (the title's rows are not seen under the splash)
                None => under.filter(|_| self.splash.is_none()),
            };
            // the page slides in over a tenth of a second, the lit row out as long (ADR 0030)
            let now = Instant::now();
            let began = self.splash.as_mut().map(|s| *s.get_or_insert_with(crate::boot::shown));
            if began.is_some_and(|b| (now - b).as_secs_f32() >= hud::SPLASH_SECONDS) {
                self.splash = None;
                self.menu_since = now;
            }
            if self.lit.0 != hover {
                self.lit = (hover, now);
                if hover.is_some() {
                    self.audio.play("ui.hover", None, 1.0, 1.0, false);
                }
            }
            // (off screen the rows stand still, so a scripted run's pictures repeat; motion=1 shows it there)
            let moving = self.onscreen || self.args.get("motion", 0) == 1;
            let ease = if moving { ((now - self.menu_since).as_secs_f32() / 0.14, (now - self.lit.1).as_secs_f32() / 0.1) } else { (1.0, 1.0) };
            let marks = self.edit.as_ref().filter(|_| self.bug.is_none() && self.typing.is_none()).map(|e| self.field.marks(&e.1, caret));
            let items = if picker { &[] } else { items };
            if self.splash.is_some() {
                hud::splash(&mut paint, crate::upscale::DLSS_BUILT, self.start.elapsed().as_secs_f32());
            } else {
                hud::menu(&mut paint, title, items, sliders, tones, pics, hint, hover, marks, self.scroll - heads, ease, crate::menu::as_cards(m));
                if m == Menu::Title {
                    hud::version(&mut paint, gpu::BUILD);
                }
                hud::more_rows(&mut paint, &boxes, self.scroll, self.menu_items().len());
            }
            if let (Menu::Screen, Some((_, Ok(r)))) = (m, &self.screen) {
                let left = boxes.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max) + 24.0;
                self.dock_scroll = self.dock_scroll.min(hud::screen(&mut paint, &hud::screen_sections(r), left, self.dock_scroll));
            }
            if m == Menu::Pause {
                let left = boxes.iter().map(|b| b[0] + b[2]).fold(0.0, f32::max) + 24.0;
                // (beside the rows, clear of the line over them)
                let top = boxes.first().map_or(0.0, |b| b[1]);
                let list = self.tally_sections(lh, top);
                if !list.is_empty() {
                    hud::screen_from(&mut paint, &list, left, top, 0);
                }
            }
            if m == Menu::Ape {
                self.ape_picture(&mut paint, lw, lh);
            }
            self.waypoint_buttons(&mut paint, &boxes, hover);
            self.menu_boxes = boxes;
        }
        // a first-hour hint (tips.rs): under the compass, over the inventory and the death screen too, fading out
        // (not over the console, whose command line is where it stands)
        if let Some((k, at)) = self.tip.filter(|_| self.home() != Menu::Title && self.menu != Some(Menu::Console)) {
            let e = at.elapsed().as_secs_f32();
            if e < crate::tips::SHOW_S {
                hud::tip(&mut paint, &crate::tips::lines()[k], ((crate::tips::SHOW_S - e) / 0.5).min(e / 0.2).min(1.0), match self.menu {
                    _ if self.dead.is_some() => hud::TipAt::Dead,
                    Some(_) => hud::TipAt::Window,
                    None => hud::TipAt::World,
                });
            }
        }
        // the guide's key held over a thing with a guide (ADR 0239): its bar fills, then the guide opens
        if let Some(f) = self.guide_holding() {
            self.guide_hold_draw(&mut paint, f);
        }
        // a new world's bake or a server's map under way: the stage and a bar across the foot of the screen
        if let Some(l) = &self.loading {
            let (stage, f) = l.progress.get();
            paint.rect(0.0, 0.0, lw, lh, [0.0, 0.02, 0.05, 0.55], 0);
            let quit = hud::loading(&mut paint, l.what, &stage, f, true);
            self.menu_boxes = vec![quit];
        }
        // the bug report's form over everything, the menus too
        if let Some(b) = &self.bug {
            hud::bug_form(&mut paint, self.bug_about, b, self.field.marks(b, caret));
        }
        // photo mode: none of it
        if self.photo.is_some() {
            rects.clear();
            paint = self.photo_layer(p);
            self.shipcheck.pic.get_mut().place = None;
        } else {
            let n = rects.len();
            under.lay(&mut rects);
            // (those laid under come before the ship's drawing)
            if let Some(at) = &mut self.shipcheck.pic.get_mut().place {
                at.0 += rects.len() - n;
            }
        }
        // (a guide's picture goes among the menu's rects, which come after the HUD's)
        match &mut self.guide.pic.get_mut().place {
            Some(_) if self.menu != Some(Menu::Guide) => self.guide.pic.get_mut().place = None,
            Some(at) => at.0 += rects.len(),
            None => {}
        }
        rects.extend(paint.out);
        let n = rects.len().min(hud::RECTS_MAX);
        gpu.write_verts(&gpu.ui_buf, bytemuck::cast_slice(&rects[..n]));
        self.ui_n = n as u32;
        // shortcut: the tool and mode as words in the window title, until the HUD has text
        let block = self.slot_block(self.slot).and_then(|m| BLOCKS.get(m)).map_or("-".to_string(), |d| d.name.clone());
        let tool = match (self.hammer, self.tool.kind) {
            (false, _) => "hands".to_string(),
            (true, Kind::Box) => "build hammer: box".to_string(),
            (true, k) => format!("build hammer: {} {} high", format!("{k:?}").to_lowercase(), self.tool.height),
        };
        let title = format!("TechnoApe | {} | {tool} | {block}", if self.creative { "creative" } else { "survival" });
        if title != self.title {
            gpu.window.set_title(&title);
            self.title = title;
        }
    }

    /// The lights that cross the sky, as the view `vp` from `cam` has them; `names`: the one looked at is named.
    pub(crate) fn sky_lights(&self, paint: &mut hud::Paint, vp: &glam::Mat4, cam: &Pose, names: bool) {
        let (eye, fwd) = (cam.pos, cam.fwd);
        // the satellites and the space station crossing the sky (ADR 0611): points of light, a name by the one looked at
        let (now, on, (lw, lh)) = (Instant::now(), self.world.frame_at(eye), (paint.w, paint.h));
        let station = engine::blocks::BLOCKS.id("docking hatch");
        let up_there = self.globe.sats.iter().filter(|s| s.orbit.body as usize == on && s.id != engine::orbit::PLANNED).map(|s| (s.orbit.at(&self.world, self.world.time), engine::orbit::of(s.kind).name.as_str(), 2.0f32));
        let builds = self.rigid.values().filter(|s| s.body.cells.contains(&station)).map(|s| (s.pose(now).0, "space station", 4.0));
        for (at, name, px) in up_there.chain(builds) {
            let to = at - eye;
            let (far, dir) = (to.length(), to.normalize());
            let clip = vp * dir.as_vec3().extend(1.0);
            // (hidden by the planet, a hill or a roof)
            if self.world.frame_at(eye) != on || on == engine::world::INERTIAL || far < 200.0 || clip.w < 0.01 || clip.x.abs() > clip.w || clip.y.abs() > clip.w {
                continue;
            }
            let b = &self.world.bodies[on];
            if engine::sky::hidden(eye, at, &[(b.centre, b.radius * 0.995)]) || !engine::power::sees(&self.world, self.world.block_at(eye), dir) {
                continue;
            }
            let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * lw, (0.5 - clip.y / clip.w * 0.5) * lh);
            paint.rect(x - px / 2.0, y - px / 2.0, px, px, [1.0, 0.97, 0.88, 0.9], 0);
            if names && dir.dot(fwd) > 0.999 {
                paint.text_px(x + 8.0, y - 6.0, name, [0.85, 0.92, 1.0, 0.9], hud::SMALL);
            }
        }
    }

    /// The text on the signs near, as the view `vp` from `eye` has them.
    pub(crate) fn signs(&self, paint: &mut hud::Paint, vp: &glam::Mat4, eye: DVec3) {
        // the signs' text (ADR 0419, family 4): each character a rectangle between its square's projected corners,
        // so a line narrows as its board turns away; none behind a wall, fading out toward 16 m
        // shortcut: flat on the 2D layer, so no keystone on a board seen from above or below, and the hand and
        // glass never cover it; a texture on the board when that is seen
        let (on, (lw, lh)) = (self.world.frame_at(eye), (paint.w, paint.h));
        for (b, slots) in self.piles.iter().filter(|(b, _)| self.world.frame_at(self.world.block_centre(**b)) == on && self.world.block_centre(**b).distance(eye) < SIGN_FAR) {
            let quads = crate::piles::written(&self.world, *b, slots, eye);
            let Some(first) = quads.first() else { continue };
            let steps = (first.1.distance(eye) / 0.4) as usize;
            let wall = |k: usize| {
                let c = self.world.block_at(eye + (first.1 - eye) * (k as f64 / steps as f64));
                c != *b && engine::blocks::BLOCKS.opaque(self.world.block(c))
            };
            if (1..steps).any(wall) {
                continue;
            }
            let ink = [0.1, 0.07, 0.04, (2.0 - 2.0 * (first.1.distance(eye) / SIGN_FAR) as f32).clamp(0.0, 0.95)];
            for (ch, a, c) in quads {
                let (pa, pc) = (vp * (a - eye).as_vec3().extend(1.0), vp * (c - eye).as_vec3().extend(1.0));
                let to = |p: glam::Vec4| ((p.x / p.w * 0.5 + 0.5) * lw, (0.5 - p.y / p.w * 0.5) * lh);
                let ((x0, y1), (x1, y0)) = (to(pa), to(pc));
                if pa.w > 0.05 && pc.w > 0.05 && x1 - x0 > 1.0 && y1 - y0 > 2.0 {
                    paint.rect(x0, y0, x1 - x0, y1 - y0, ink, hud::glyph(ch));
                }
            }
        }
    }

    /// Sends the steps not sent yet (ADR 0019).
    pub(crate) fn send_steps(&mut self) {
        let inputs: Vec<Input> = self.steps.iter().filter(|s| s.0 >= self.unsent).map(|s| s.1).collect();
        if !inputs.is_empty() {
            self.link.send(ToServer::steps(self.unsent, inputs));
            self.unsent = self.next_step;
        }
    }

    /// The server's state after step `step` (ADR 0019): the steps it has not taken yet are replayed from it, and
    /// where that lands is where this player is. A difference is a correction, drawn eased out unless it is a
    /// jump of metres (a teleport, a respawn). The first answer places the player.
    pub(crate) fn reconcile(&mut self, step: u32, server: phys::Player, hunger: f64, t: f64) {
        self.server_hunger = hunger;
        self.got_out = self.got_out.filter(|s| *s > step);
        if !self.spawned {
            (self.me, self.prev, self.spawned, self.hunger) = (server, server.pos, true, hunger);
            self.steps.retain(|s| s.0 > step);
            return;
        }
        self.steps.retain(|s| s.0 > step);
        // each step again at the time it was first taken (the server takes it at that time too)
        let drains = self.drains();
        let (me, h) = replay(&mut self.world, server, (hunger, (self.creative, self.spectator), drains), &self.steps, self.seat_told, self.avatar.as_ref().map(|a| &a.posts[..]));
        self.hunger = h;
        let off = self.me.pos - me.pos;
        // a word from before the server took this player's last edit moves it only when it must (`takes_answer`)
        if !takes_answer(step, self.edit_after, off.length(), self.skipped) {
            self.skipped += 1;
            return;
        }
        self.skipped = 0;
        // (the faster the player, the more lost steps move it; in a cart it is drawn where the cart is: `ride`)
        let jump = self.rides().is_none() && self.rover_in().is_none() && is_jump(off.length(), self.me.vel.length().max(me.vel.length()));
        if jump {
            // a teleport (/goto, a respawn): the look is the server's, in the frame it lands in, level; the
            // steps not answered yet only turn it (an F10 row's jump tilts up to its sight)
            let sight = self.sight_pitch.take().filter(|(_, at)| at.elapsed().as_secs_f64() < SIGHT_S);
            (self.pitch, self.tilt, self.roll) = (sight.map_or(0.0, |(p, _)| p), 0.0, 0.0);
        }
        self.drift_max = self.drift_max.max(off.length());
        if off.length() > 0.001 {
            if keeps_frames(&self.run, &self.args) {
                self.snap_t.push((t, off.length()));
            }
            self.snaps += 1;
            self.path.clear(); // a correction is counted as one, not as jerk
            self.smooth = if jump { DVec3::ZERO } else { self.smooth + off };
            self.prev -= off;
        }
        // (a rigid body under the feet turns the player on the server alone, `carry`: that turn is the server's to give)
        let gu = phys::up(&self.world, me.pos);
        let riding = self.rigid.values().any(|s| phys::box_in(&s.body, me.pos - gu * 0.05, gu));
        if !jump && !riding {
            // the server's facing differs by steps it lost: the next steps turn it back, and the view stays
            let up = |p: &phys::Player| p.body_up(phys::up(&self.world, p.pos));
            let (t, ti, ro) = turn_between((me.fwd, up(&me)), (self.me.fwd, up(&self.me)));
            (self.turn, self.tilt, self.roll) = (self.turn + t, self.tilt + ti, self.roll + ro);
        }
        self.me = me;
    }
}

/// The command line's completions: the engine's (what the server runs), and what only the files of this
/// machine name: `/structure`'s files and `/spawn`'s creatures.
fn complete(line: &str) -> (usize, Vec<String>) {
    // (asked for every frame of play: the files are looked at only while a command is being typed)
    if !line.starts_with('/') {
        return engine::net::complete(line);
    }
    let (structures, creatures) = data_names();
    complete_with(line, &structures, &creatures)
}
fn complete_with(line: &str, structures: &[String], creatures: &[String]) -> (usize, Vec<String>) {
    let (at, v) = engine::net::complete(line);
    let Some(rest) = line.strip_prefix('/') else { return (at, v) };
    // (the place in the line counts as typed: a small letter may be longer or shorter than its capital)
    match rest.split_once(' ') {
        // its one name (what follows a name is a number: no list)
        Some((cmd, arg)) if ["structure", "spawn"].contains(&cmd.to_lowercase().as_str()) && !arg.trim_start().contains(' ') => {
            let (arg, names) = (arg.trim_start(), if cmd.eq_ignore_ascii_case("structure") { structures } else { creatures });
            let low = arg.to_lowercase();
            (line.len() - arg.len(), names.iter().filter(|n| n.to_lowercase().starts_with(&low) && n.to_lowercase() != low).cloned().collect())
        }
        _ => (at, v),
    }
}
/// The files of data/structures and the rows of data/creatures.toml by name. The list is asked for every
/// frame while it shows, so the files are read again every two seconds at the most.
/// shortcut: that reading is on the frame thread (a folder's names and one small file, only while a command
/// is being typed); a watcher's thread should hand them over if either grows large.
fn data_names() -> (Vec<String>, Vec<String>) {
    static KEPT: std::sync::Mutex<Option<(Instant, (Vec<String>, Vec<String>))>> = std::sync::Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 2) {
        let mut structures: Vec<String> = std::fs::read_dir("data/structures").into_iter().flatten().flatten().filter_map(|f| f.file_name().to_str()?.strip_suffix(".toml").map(str::to_string)).collect();
        structures.sort();
        let creatures = creature_names(&std::fs::read_to_string("data/creatures.toml").unwrap_or_default());
        *kept = Some((Instant::now(), (structures, creatures)));
    }
    kept.as_ref().unwrap().1.clone()
}
/// The `name = "..."` of every row of a creatures file, as written (the list is a help: /spawn itself reads
/// the file with the real reader).
fn creature_names(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.trim().strip_prefix("name")?.trim_start().strip_prefix('=')?.trim().strip_prefix('"')?.split('"').next().map(str::to_string)).collect()
}

/// The name of liquid `kind` as the look-at panel writes it: its row's, its first letter upper case (`Water`, `Oil`).
pub(crate) fn liquid_name(kind: u8) -> String {
    let fluids = engine::fluids::FLUIDS.now();
    let name = fluids.rows.get(kind as usize).map_or("Water", |f| f.name.as_str());
    name[..1].to_uppercase() + &name[1..]
}

#[cfg(test)]
mod complete_tests {
    use super::*;

    /// A chat line's folder is opened only when it is one of ours and lies inside the working folder: a line from
    /// another player can name any path, and one climbing out of our folders is refused too.
    #[test]
    fn only_our_own_folders_are_opened_from_a_chat_line() {
        std::fs::create_dir_all("out/path-test").unwrap();
        assert!(openable_path("bug report saved to out/path-test/").is_some());
        assert!(openable_path("saved to C:/Windows/System32/").is_none());
        assert!(openable_path("saved to ../../etc/").is_none());
        assert!(openable_path("saved to saves/../..").is_none(), "climbing out of the folder is refused");
        assert!(openable_path("nothing to open here").is_none());
        // a plain path: the shell does not open the `\\?\` form `canonicalize` gives
        let p = openable_path("bug report saved to out/path-test/").unwrap();
        assert!(p.is_absolute() && !p.to_string_lossy().starts_with(r"\\?\"), "{}", p.display());
        let _ = std::fs::remove_dir("out/path-test");
    }

    /// The chat marks only a path in our own folders as clickable; other paths read as plain text.
    #[test]
    fn the_chat_finds_the_folder_a_click_would_open() {
        let line = "bug report saved to bugs/2026-12-06_14-08-21/";
        let (at, len) = folder_word(line).unwrap();
        assert_eq!(&line[at..at + len], "bugs/2026-12-06_14-08-21/");
        assert!(opens_a_folder("clip saved: clips/2026-12-06_14-08-00.gif"));
        assert!(!opens_a_folder("nothing at all here"));
        assert!(!opens_a_folder("saved to C:/Windows/System32/"), "not one of ours");
        assert!(!opens_a_folder("out of the rain"), "a word that starts like a folder is not one");
    }

    /// The in-game loading bar fills as the chunks arrive, never falls, and ends full: it used to sit at 0 until the
    /// end, the fraction chasing a maximum that grew with the view.
    #[test]
    fn the_ingame_loading_bar_fills_as_the_chunks_arrive() {
        let mut peak = (0, 0.0);
        let seen: Vec<f32> = [0u32, 300, 240, 180, 60, 0].iter().map(|m| App::load_fill(*m, &mut peak)).collect();
        assert_eq!(seen[0], 0.0, "nothing wanted yet: no bar");
        assert!(seen.windows(2).all(|w| w[0] <= w[1] + 1e-6), "the bar never falls: {seen:?}");
        assert!((seen[2] - 0.2).abs() < 1e-6, "240 of 300 left is a fifth done: {seen:?}");
        assert_eq!(*seen.last().unwrap(), 1.0, "and ends full");
        // more asked for after the first frame: the bar still moves, and does not fall
        let mut peak = (0, 0.0);
        let seen: Vec<f32> = [10u32, 5, 300, 200, 100].iter().map(|m| App::load_fill(*m, &mut peak)).collect();
        assert_eq!(seen[1..4], [0.5; 3], "{seen:?}");
        assert!(seen[4] > 0.6, "two thirds in: {seen:?}");
    }

    #[test]
    fn structure_and_spawn_complete_to_the_files_names() {
        let (s, c) = (vec!["boulder".to_string(), "bush".into(), "oak".into()], creature_names(include_str!("../../../data/creatures.toml")));
        assert!(c.contains(&"boar".to_string()) && c.contains(&"ape".to_string()), "{c:?}");
        let f = |l: &str| complete_with(l, &s, &c);
        // the commands themselves, the engine's one list (/help's)
        assert_eq!(f("/s"), (1, vec!["sleep".to_string(), "sign".into(), "structure".into(), "start".into(), "spawn".into(), "sea".into(), "shiphit".into(), "shipfault".into()]));
        assert!(f("/").1.contains(&"spawn".to_string()) && f("/").1.contains(&"time".to_string()));
        assert_eq!(f("/structure "), (11, s.clone()));
        assert_eq!(f("/structure b"), (11, vec!["boulder".to_string(), "bush".into()]));
        assert_eq!(f("/SPAWN bo"), (7, vec!["boar".to_string()]));
        // a name typed out in full, and what follows it (a seed), have no list
        assert!(f("/structure oak").1.is_empty() && f("/structure oak ").1.is_empty() && f("/spawn boar:2").1.is_empty());
        // the engine's own are as they were
        assert_eq!(f("/time s"), engine::net::complete("/time s"));
        assert_eq!(f("hello"), engine::net::complete("hello"));
        // a second space, a capital in a name, no names at all
        assert_eq!(f("/structure  b"), (12, vec!["boulder".to_string(), "bush".into()]));
        assert_eq!(complete_with("/spawn bo", &[], &["Boar".to_string()]), (7, vec!["Boar".to_string()]));
        assert!(complete_with("/structure ", &[], &[]).1.is_empty());
        // letters whose small form is shorter (the Kelvin sign) or longer (a dotted capital I): the place
        // stays inside the line and on a character's edge
        for l in ["/spawn \u{212a}", "/spawn \u{130}\u{130}\u{130}\u{130}\u{130}\u{130}\u{130}\u{130}", "/\u{212a}", "/structure \u{130}o"] {
            let (at, _) = complete_with(l, &["k".to_string(), "i\u{307}o".into()], &["k".to_string()]);
            assert!(l.is_char_boundary(at), "{l}: {at}");
        }
    }
}

/// A meteor's glowing head drawn larger than its row (4.5 m squares): rock `size` m across at `far` m, about 8 times
/// the rock across (ADR 0340), at most 100 m more, and never smaller to the eye than the row at 300 m.
fn head_scale(size: f64, far: f64) -> f32 {
    ((size + (7.0 * size).min(100.0)) / 4.5).max(far / 300.0).max(1.0) as f32
}

/// Where to watch a meteorite from the side (F10's big one): it strikes `t` (the ground's `up` there) coming in
/// along `flat` at `angle` degrees up, as `/meteor` takes it, from beyond the strike as the server sends it. The
/// eye is 300 m to the side of its path and 120 m over the strike (looking down on it, well inside Luna's horizon); the point it looks at (returned) lies 200 m back
/// up the path, so the strike and the path's last seconds are in view. `far` times all three (the planet destroyer's).
pub(crate) fn side_view(t: DVec3, up: DVec3, flat: DVec3, angle: f64, far: f64) -> (DVec3, DVec3) {
    let a = angle.to_radians();
    // (as the server's `/meteor`: `dir` the way it flies, down and towards the player)
    let dir = (-up * a.sin() - flat * a.cos()).normalize();
    let side = up.cross(flat).normalize();
    // (from further off, the point looked at no further up the path than 300 m: the strike, its fireball and its plume in
    // the view's middle, not at its foot, ADR 0338)
    (t + (side * 300.0 + up * 120.0) * far, t - dir * 200.0 * far.min(1.5))
}

#[cfg(test)]
mod meteor_tests {
    use super::*;

    /// A meteor's head looks as large from far off as it did drawn 300 m before the eye, and is its own size near.
    #[test]
    fn a_meteors_head_glares_from_afar_and_is_its_own_size_near() {
        assert!((head_scale(1.9, 6000.0) / 6000.0 - 1.0 / 300.0).abs() < 1e-6);
        assert!((head_scale(9.0, 100.0) - 16.0).abs() < 1e-6);
        assert!(head_scale(2900.0, 3000.0) * 4.5 < 3100.0, "a planet melter's is about the rock's size");
    }

    /// bugs/2026-11-29_15-27-54: from where the big meteorite is watched, its strike and where it is 2 s before
    /// (at its speed) both lie in the view: within 33 degrees of its middle up and down (it is 70 high) and 48
    /// across (about 100 wide at 16:9),
    /// and it crosses the view: its last 2 s seen from the side, not coming straight at the eye.
    #[test]
    fn the_big_meteorite_is_watched_crossing_to_its_strike() {
        let (t, up, flat) = (DVec3::new(0.0, 0.0, 1200.0), DVec3::Z, DVec3::X);
        let (size, speed, angle) = BIG_METEOR;
        assert!(size >= 6.0, "the biggest the server makes");
        let (eye, at) = side_view(t, up, flat, angle, 1.0);
        let look = (at - eye).normalize();
        let a = angle.to_radians();
        let dir = (-up * a.sin() - flat * a.cos()).normalize();
        let before = t - dir * speed * 2.0;
        // (the head's up: the eye's, square to the look)
        let right = look.cross(up).normalize();
        let head = right.cross(look);
        let off = |p: DVec3| {
            let d = (p - eye).normalize();
            (d.dot(head).atan2(d.dot(look)).to_degrees().abs(), d.dot(right).atan2(d.dot(look)).to_degrees().abs())
        };
        for (what, p) in [("the strike", t), ("2 s before it", before)] {
            let (v, h) = off(p);
            assert!(v < 33.0 && h < 48.0, "{what} {v:.0} degrees up or down and {h:.0} across off the middle");
        }
        let across = (before - eye).normalize().dot((t - eye).normalize()).acos().to_degrees();
        assert!(across > 40.0, "its last 2 s cross only {across:.0} degrees of the view");
        assert!((eye - t).length() > 300.0, "watched from outside its crater");
    }

    /// ADR 0338: the planet destroyer on the 4 km planet is watched from outside its blast (2 crater radii) and its
    /// blanket (3), the strike in view.
    #[test]
    fn the_planet_destroyer_is_watched_from_outside_its_blast() {
        let (t, up, flat) = (DVec3::new(0.0, 0.0, 4245.0), DVec3::Z, DVec3::X);
        let s = engine::impact::destroyer(4245.0);
        let r = engine::impact::diameter(&s, 19.6) / 2.0;
        let (eye, at) = side_view(t, up, flat, s.angle, DESTROYER_FAR);
        assert!((eye - t).length() > 3.0 * r, "{:.0} m off a crater of radius {r:.0}", (eye - t).length());
        let look = (at - eye).normalize();
        assert!((t - eye).normalize().dot(look) > 0.97, "the strike within 14 degrees of the view's middle (it lay at its foot)");
    }
}

#[cfg(test)]
mod looked_tests {
    use super::*;

    /// A creature's health on the look-at panel is what the server took from it, not a share rounded off.
    #[test]
    fn a_creatures_health_comes_back_whole_from_its_hurt_share() {
        for max in 1..=255u8 {
            for taken in 0..=max {
                assert_eq!(creature_health(engine::net::hurt_share(taken, max), max), max - taken, "{taken} of {max}");
            }
        }
    }

    /// The look-at panel's lines (draft 2026-11-24): a granite block in the open air names itself with the air's
    /// temperature, its row's hardness and tool; lava poured in a pit names the fluid, its pour heat (a client keeps
    /// no node's heat) and its depth.
    #[test]
    fn the_panel_names_a_granite_block_and_lava_with_their_heat() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = |dz: i32| Block { pos: top.pos + IVec3::Z * dz, ..top };
        w.set_block(at(3), BLOCKS.id("granite"));
        let l = looked(&w, edit::Look::Block(at(3)), Some(21.5));
        assert_eq!((l.name.as_str(), l.note.as_str()), ("granite", ""), "a mild block is its name alone");
        assert_eq!(looked(&w, edit::Look::Block(at(3)), Some(-9.0)).note, "Heat -9 °C", "a freezing one tells its cold");
        // the dev heat gun's heat the server told (bugs/2026-12-04_18-45-25): over the place's rest
        w.dev_hot.insert(at(3), 400.0);
        assert_eq!(looked(&w, edit::Look::Block(at(3)), Some(21.5)).note, "Heat 422 °C", "a hot one tells its heat");
        w.dev_hot.clear();
        let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
        w.set_block(at(-2), BLOCKS.id("stone"));
        w.set_block(at(-1), AIR);
        w.set_block(at(0), AIR);
        {
            let World { bodies, edits, water, time, .. } = &mut w;
            let g = engine::world::Solid::at(bodies, edits, *time);
            let c = World::col(at(0));
            water.regap(&g, c);
            assert!(water.pour_kind(&g, c, at(-1).pos.z, engine::liquid::U, lava));
        }
        let l = looked(&w, edit::Look::Fluid(at(-1), lava), Some(21.5));
        assert_eq!((l.name.as_str(), l.note.as_str()), ("Lava", "Heat 1150 °C, Depth 1.0 m"));
    }

    /// A shaft's machine tells its power first (the developer, 2026-12-08): the most a boiler gives, either way it is
    /// turned, and what a machine on it takes at full rate; a shaft and a gearbox have none.
    #[test]
    fn the_panel_tells_what_a_boiler_gives_and_a_machine_takes() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        for (m, says) in [("windmill bearing", ""), ("windmill bearing 1", ""), ("portable boiler", "Shaft +375 W, "), ("portable boiler 1", "Shaft +375 W, "), ("steel boiler", "Shaft +3000 W, Needs a safety valve: bursts at 20 bar, Needs a boiler intake, "), ("crusher", "Shaft -150 W, Wire -180 W, "), ("sawmill", "Shaft -150 W, Wire -180 W, "), ("trip hammer", "Shaft -150 W, Wire -180 W, "), ("wire drawer", "Shaft -150 W, Wire -180 W, "), ("bellows", "Shaft -150 W, "), ("dynamo", "Shaft -240 W, Wire +200 W, "), ("boiler generator", "Shaft -2970 W, Wire +2500 W, "), ("vacuum pump", "Wire -100 W, "), ("electric lamp dim", "Wire -60 W, "), ("electric lamp lit", "Wire -60 W, "), ("copper cable", "Cable 3600 W, "), ("boiler turbine", "Wire +15000 W, "), ("electric motor", "Shaft +900 W, Wire -1000 W, "), ("wooden shaft", ""), ("gearbox", "")] {
            w.set_block(at, BLOCKS.id(m));
            let note = looked(&w, edit::Look::Block(at), Some(21.5)).note;
            assert_eq!(note, says.trim_end_matches(", "), "{m}");
        }
    }

    /// ADR 0443, [draft] the multimeter: a cable tells its limit, and what is seen of it (smoking, a short); with the meter in hand
    /// the server's reading: its flow of its run's limit, its loss, a leak, warming or smoking by its heat. A reading for another
    /// cell is not shown. A machine read with the meter tells its watts now of its rating.
    #[test]
    fn the_panel_reads_a_cable() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        w.set_block(at, BLOCKS.id("copper cable"));
        let note = |w: &World| looked(w, edit::Look::Block(at), Some(21.5)).note;
        let short = engine::power::SHORT_W as f32;
        for (meter, told, says) in [
            (true, None, "Cable 3600 W, "),
            (true, Some((Block { pos: at.pos + IVec3::X, ..at }, 2100.0, 1800.0, 84.0, 0, 0.0)), "Cable 3600 W, "),
            (true, Some((at, 2100.4, 1800.0, 84.3, 0, 0.0)), "Flow 2100/1800 W, Loss 84 W, "),
            (true, Some((at, 2100.4, 1800.0, 84.3, 20, 0.0)), "Flow 2100/1800 W, Loss 84 W, Warm, "),
            (true, Some((at, 2100.4, 1800.0, 84.3, 60, 0.0)), "Flow 2100/1800 W, Loss 84 W, Smoking, "),
            (true, Some((at, 2100.4, 1800.0, 84.3, 0, 57.6)), "Flow 2100/1800 W, Loss 84 W, Leak 58 W, "),
            (true, Some((at, 2100.4, 1800.0, 84.3, 0, short)), "Flow 2100/1800 W, Loss 84 W, Leak 960 W, Short, "),
            (false, Some((at, 2100.4, 1800.0, 84.3, 20, 57.6)), "Cable 3600 W, "),
            (false, Some((at, 2100.4, 1800.0, 84.3, 60, short)), "Cable 3600 W, Short, Smoking, "),
        ] {
            (w.told_cable, w.meter) = (told, meter);
            let n = note(&w);
            assert_eq!(n, says.trim_end_matches(", "), "{meter} {told:?}");
        }
        let lamp = Block { pos: at.pos + IVec3::X, ..at };
        w.set_block(lamp, BLOCKS.id("electric lamp"));
        let note = |w: &World| looked(w, edit::Look::Block(lamp), Some(21.5)).note;
        (w.told_cable, w.meter) = (Some((lamp, 45.0, 60.0, 0.0, 0, 0.0)), true);
        assert_eq!(note(&w), "Wire -45/60 W");
        w.meter = false;
        assert_eq!(note(&w), "Wire -60 W");
    }

    /// ADR 0430: a steel boiler's window and panel name the least of its fire, its water and its demand, its fire first on a tie, "at full
    /// power" when none holds it back; its water is its inlets' fill, "no intake" with none.
    #[test]
    fn a_steel_boiler_says_what_holds_it_back() {
        let mut w = World::new(768, 256, 7);
        let b = w.block_at(w.bodies[0].centre + DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
        let p = engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap();
        for (d, ps) in p.cells(0) {
            // (a generator and an intake on both its sides)
            let part = match (d.x, d.y.abs(), d.z) {
                (1, 1, 0) => BLOCKS.id("generator"),
                (0, 1, 1) => BLOCKS.id("boiler intake"),
                _ => ps[0].placed(0),
            };
            w.set_block(Block { pos: b.pos + d, ..b }, part);
        }
        for (c, m) in engine::multiblocks::settle(&w, b) {
            w.set_block(c, m);
        }
        let says = |w: &World| (boiler_holds(w, b, false), boiler_holds(w, b, true));
        assert_eq!(says(&w), ("The fire is out".to_string(), String::new()));
        (w.fires.insert(b), w.told_heat.insert(b, 75));
        assert_eq!(says(&w), ("The fire is still heating up".to_string(), "Heating up".to_string()));
        w.told_boilers.insert(b, (0, 0));
        assert_eq!(says(&w).0, "The fire is still heating up", "the fire first on a tie");
        w.told_heat.insert(b, 175);
        w.told_boilers.insert(b, (40, 70));
        assert_eq!(says(&w), ("Too little water: 40 % power".to_string(), "Needs more water".to_string()));
        w.told_boilers.insert(b, (100, 20));
        assert_eq!(says(&w), ("Only 20 % of its power is used".to_string(), "20% of its power used".to_string()));
        w.told_boilers.insert(b, (50, 50));
        assert!(says(&w).0.contains("little water"), "water before demand on a tie");
        w.told_boilers.remove(&b);
        assert_eq!(says(&w), ("At full power".to_string(), String::new()));
        let inlets = engine::boiler::inlets(&w, b);
        (w.told_pipes.insert(inlets[0], (80, 0, 0, 20, [0; 3], 0)), w.told_pipes.insert(inlets[1], (40, 0, 0, 20, [0; 3], 0)));
        assert_eq!(boiler_water(&w, b), Some(60));
        w.told_boilers.insert(b, (40, 70));
        assert_eq!(says(&w), ("Shaft gets 40 % of the steam".to_string(), String::new()));
        // (a tenth full is plenty for a second's boiling; full of oil is none)
        (w.told_pipes.insert(inlets[0], (10, 0, 0, 20, [0; 3], 0)), w.told_pipes.insert(inlets[1], (10, 0, 0, 20, [0; 3], 0)));
        assert_eq!(says(&w).1, "");
        (w.told_pipes.insert(inlets[0], (80, 0, 0, 20, [0; 3], 1)), w.told_pipes.insert(inlets[1], (80, 0, 0, 20, [0; 3], 1)));
        assert_eq!(says(&w), ("Too little water: 40 % power".to_string(), "Needs more water".to_string()));
        (w.told_pipes.insert(inlets[0], (80, 0, 0, 20, [0; 3], 0)), w.told_pipes.insert(inlets[1], (40, 0, 0, 20, [0; 3], 0)));
        w.told_boilers.remove(&b);
        let note = looked(&w, edit::Look::Block(inlets[0]), Some(21.5)).note;
        assert!(note.ends_with("Water 60%"), "{note}");
        // (a generator tells its own power, not the boiler's, ADR 0434)
        let note = looked(&w, edit::Look::Block(Block { pos: b.pos + IVec3::new(1, 1, 0), ..b }), Some(21.5)).note;
        assert!(note.starts_with("Shaft -2970 W, Wire +2500 W"), "{note}");
        w.set_block(inlets[0], BLOCKS.id("boiler wall"));
        w.set_block(inlets[1], BLOCKS.id("boiler wall"));
        assert_eq!(boiler_water(&w, b), None, "no intake");
        w.told_needs = Some((b, engine::factory::Why::NoWater, 0));
        let note = looked(&w, edit::Look::Block(b), Some(21.5)).note;
        assert!(note.contains("Needs a boiler intake") && !note.contains("Needs water"), "{note}");
    }

    /// ADR 0455: the panel tells what an interface's machine still wants and what stands in its way; nothing of another block.
    #[test]
    fn an_interface_says_what_it_still_wants() {
        let mut w = World::new(768, 256, 7);
        let b = w.block_at(w.bodies[0].centre + DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
        w.set_block(b, BLOCKS.id("steel boiler interface 3"));
        let up = Block { pos: b.pos + IVec3::Z, ..b };
        assert_eq!(still_wants(&w, b), "Needs 26 boiler casing, ");
        w.set_block(up, BLOCKS.id("granite"));
        assert_eq!(still_wants(&w, b), "Needs 26 boiler casing, Blocked 1, ");
        w.set_block(up, BLOCKS.id("generator"));
        assert_eq!((still_wants(&w, b), still_wants(&w, up)), ("Needs 25 boiler casing, ".to_string(), String::new()));
    }

    /// The space elevator's interface says how far off the equator it stands before the anchor is built, and what it wants on it.
    #[test]
    fn an_elevators_interface_says_where_it_cannot_stand() {
        let mut w = World::new(768, 256, 7);
        let mut says = |lat: f64| {
            let d = DVec3::new(lat.to_radians().cos(), 0.02, lat.to_radians().sin()).normalize();
            let b = w.block_at(w.bodies[0].centre + d * (w.bodies[0].radius + 60.0));
            w.set_block(b, BLOCKS.id("space elevator interface"));
            still_wants(&w, b)
        };
        let far = says(40.0);
        assert!(far.starts_with("Can't stand here: a tether hangs over the equator: build at least ") && far.ends_with(" m further south, "), "{far}");
        assert_eq!(says(2.0), "Needs 144 anchor footing and 1 elevator desk and 1 elevator cabin, ");
    }

    /// A turned twin is the item it was placed from (2026-12-06): a laid log's row is "oak log side 1".
    #[test]
    fn the_panel_names_a_laid_log_as_the_log() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        w.set_block(at, BLOCKS.id("oak log side 1"));
        assert_eq!(looked(&w, edit::Look::Block(at), Some(21.5)).name, "oak log");
    }

    /// A creative hotbar's slot tells its count too (bugs/2026-12-06_15-01-16).
    #[test]
    fn a_hotbar_slot_tells_how_many_it_holds() {
        let s = slot_shown(engine::items::Stack { n: 37, ..engine::items::Stack::new(BLOCKS.id("granite"), 1) });
        assert_eq!((s.count, s.wear.is_none()), (Some(37), true));
    }

    /// A pipe says what it holds, and the rest only while it matters.
    #[test]
    fn a_pipe_says_only_what_matters_now() {
        let say = |fill, bar, temp, steam| pipe_note("Water", fill, bar, temp, steam, 8.0);
        assert_eq!(say(0, 0.0, 20.0, 0.0), "Empty, ");
        assert_eq!(say(60, 0.0, 20.0, 0.0), "Water 60%, ");
        assert_eq!(say(60, 1.2, 80.0, 0.0), "Water 60%, Pressure 1.2 bar, Heat 80 °C, ");
        assert_eq!(say(0, 0.0, 20.0, 2.0), "Steam 2.0 bar, ");
        assert_eq!(say(0, 0.0, 20.0, 4.5), "Steam 4.5 bar, ");
        assert_eq!(say(0, 0.0, 20.0, 7.5), "Steam 7.5 bar, Bursts 8 bar, ");
        assert_eq!(say(100, 7.5, 20.0, 0.0), "Water 100%, Pressure 7.5 bar, Bursts 8 bar, ", "water bursts it too");
        assert_eq!(say(0, 0.0, 20.0, 0.02), "Empty, ");
    }

    /// A crop (ADR 0285) tells how far it has grown, and out of them its best seasons; its air only when that holds it back.
    #[test]
    fn the_panel_tells_a_crops_stage_and_seasons() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        w.set_block(at, BLOCKS.id("young potato"));
        let l = looked(&w, edit::Look::Block(at), Some(21.5));
        assert_eq!(l.note, "Stage 2/4", "in one of its best seasons");
        w.time += w.sky.year / 4.0;
        assert_eq!(looked(&w, edit::Look::Block(at), Some(21.5)).note, "Stage 2/4, Grows best in spring or autumn");
        w.set_block(at, BLOCKS.id("ripe carrot"));
        let l = looked(&w, edit::Look::Block(at), Some(21.5));
        assert_eq!(l.note, "Ripe");
        // near the equator, where the compass says "no seasons", none is named
        let top = w.block_at(b.centre + DVec3::X * (b.height(DVec3::X) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        w.set_block(at, BLOCKS.id("young potato"));
        assert_eq!(looked(&w, edit::Look::Block(at), Some(21.5)).note, "Stage 2/4");
    }

    /// Snow in eighths (ADR 0189) on the block aimed at is named first, not what it lies on.
    #[test]
    fn the_panel_names_snow_in_eighths_and_what_it_lies_on() {
        let mut w = World::new(256, 32, 1);
        let b = w.bodies[0].clone();
        let top = w.block_at(b.centre + DVec3::Z * (b.height(DVec3::Z) - 0.5));
        let at = Block { pos: top.pos + IVec3::Z * 3, ..top };
        w.set_block(at, BLOCKS.id("granite"));
        let snow = engine::snow::Seen { z: at.pos.z + 1, top: 0.375, eighths: 3, block: BLOCKS.id("snow") };
        w.snow.apply(&[(World::col(at), Some(snow))]);
        let l = looked(&w, edit::Look::Block(at), Some(-3.0));
        assert_eq!((l.name.as_str(), l.note.as_str()), ("Snow", ""));
    }

    /// bugs/2026-12-09_19-17-37: the outline of a BlockCutter's slab was its whole cell. A piece's outline is its
    /// shape's boxes as it lies: a slab the lower half, stairs two boxes, turned with the piece.
    #[test]
    fn a_pieces_outline_is_its_shapes_boxes() {
        use glam::Vec3;
        let mut w = World::new(256, 32, 1);
        let granite = BLOCKS.id("granite");
        let put = |w: &mut World, k: u16, shape: &str, turn: u8| w.cuts.put(engine::cut::BASE + k, engine::cut::Cut { block: granite, turn, shape: engine::cut::Shape::preset(shape).unwrap() });
        put(&mut w, 0, "slab", 0);
        put(&mut w, 1, "stairs", 0);
        put(&mut w, 2, "stairs", 1);
        assert_eq!(super::piece_boxes(&w, engine::cut::BASE), Some(vec![[Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0)]]));
        let (a, b) = (super::piece_boxes(&w, engine::cut::BASE + 1).unwrap(), super::piece_boxes(&w, engine::cut::BASE + 2).unwrap());
        assert_eq!(a.len(), 2, "{a:?}");
        assert_ne!(a, b, "turned with the piece");
        assert!(a.iter().all(|[lo, hi]| lo.min_element() >= 0.0 && hi.max_element() <= 1.0));
        assert_eq!(super::piece_boxes(&w, granite), None, "a block is no piece");
    }
}

#[cfg(test)]
mod acts_tests {
    #[test]
    fn a_comma_that_starts_no_timed_act_stays_in_its_act() {
        let v = super::parse_acts("1:say:/goto 0.1,0.8,0.5,2:F");
        assert_eq!(v, vec![(2.0, "F".to_string()), (1.0, "say:/goto 0.1,0.8,0.5".to_string())]);
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn only_a_block_without_a_painting_is_flat_in_hand() {
        assert!(flat_in_hand("granite", false, false), "nothing else can draw it");
        assert!(!flat_in_hand("granite", false, true), "its painted cube is the hand's, shown or hidden");
        assert!(!flat_in_hand("torch", true, false), "its model is the hand's");
    }

    /// A plant's panel shows the plant, not its item's block (bugs/2026-12-06_15-01-30): the thing carries its own
    /// model's name, and the panel draws that picture first.
    #[test]
    fn a_plants_panel_carries_its_own_model() {
        use engine::clutter::{Thing, CLUTTER};
        let row = CLUTTER.iter().position(|r| r.name == "reeds").expect("the reeds");
        let b = Block { body: 0, face: 0, pos: glam::IVec3::ZERO };
        let l = thing_looked(b, &Thing { row, h: 0 }, 1);
        let fibre = engine::items::ITEMS.get(l.item.expect("the reeds give plant fibre")).expect("plant fibre");
        // the block the panel drew before is the grass block the fibre's look is...
        assert_eq!(BLOCKS.get(fibre.look).map(|d| d.name.as_str()), Some("grass"));
        // ...so the reeds' own model is what it goes by
        assert_eq!((l.name.as_str(), l.model.as_deref()), ("reeds", Some("reeds")));
        // and nothing under its name: what it gives and how is the item's tip, not the aim's (the developer, 2026-12-18)
        assert_eq!(l.note, "");
        // of a row of several models, the one that stands there
        let row = CLUTTER.iter().position(|r| r.name == "flowers").expect("the flowers");
        let l = thing_looked(b, &Thing { row, h: 1 << 16 }, 4);
        assert_eq!((l.name.as_str(), l.model.as_deref()), ("flowers", Some("flowers.1")));
    }
}
