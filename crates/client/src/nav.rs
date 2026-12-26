//! Where the player is on a body, the compass and the waypoints (docs/design/navigation.md, ADR 0030).
//! North is a body's +z, the axis it spins about (`engine::sky`); longitude counts east from a meridian the
//! caller names: the spawn's on the first body, the face turned to it on a moon.
use glam::DVec3;

/// Latitude and longitude, in degrees, of `rel` (from a body's centre); longitude from `zero`'s meridian,
/// east positive, -180 to 180.
pub fn geo(rel: DVec3, zero: DVec3) -> (f64, f64) {
    let lat = (rel.z / rel.length().max(1e-9)).clamp(-1.0, 1.0).asin().to_degrees();
    let lon = (rel.y.atan2(rel.x) - zero.y.atan2(zero.x)).to_degrees();
    (lat, (lon + 540.0).rem_euclid(360.0) - 180.0)
}

/// "12.4° N 48.1° E".
pub fn geo_text((lat, lon): (f64, f64)) -> String {
    format!("{:.1}° {} {:.1}° {}", lat.abs(), if lat < 0.0 { "S" } else { "N" }, lon.abs(), if lon < 0.0 { "W" } else { "E" })
}

/// North and east along the ground where up is `up`; at a pole, where north has no meaning, the body's +x.
pub fn north_east(up: DVec3) -> (DVec3, DVec3) {
    let n = DVec3::Z - up * up.z;
    let n = if n.length() < 1e-6 { DVec3::X } else { n.normalize() };
    (n, n.cross(up))
}

/// The compass bearing of `dir` where up is `up`: degrees east of north, 0 to 360.
pub fn bearing(up: DVec3, dir: DVec3) -> f64 {
    let (n, e) = north_east(up);
    dir.dot(e).atan2(dir.dot(n)).to_degrees().rem_euclid(360.0)
}

/// A place the player marked: on a body, from its centre, in the body's own frame (it turns with the body);
/// its colour and icon (places in COLOURS and ICONS), and where it shows (bugs/2026-11-11_13-15-26).
#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    pub name: String,
    pub body: usize,
    pub rel: DVec3,
    pub colour: usize,
    pub icon: usize,
    pub view: View,
    /// Switched off in the list: it shows nowhere, and keeps its view for when it is switched on again.
    pub hidden: bool,
}

/// Where a waypoint shows: from anywhere, from its own body, or within a radius (km) of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Always,
    Body,
    Near(f64),
}

/// The views a waypoint's page offers.
pub const VIEWS: [View; 9] =
    [View::Body, View::Always, View::Near(0.5), View::Near(1.0), View::Near(2.0), View::Near(5.0), View::Near(10.0), View::Near(25.0), View::Near(100.0)];

impl View {
    pub fn text(self) -> String {
        match self {
            View::Always => "always".into(),
            View::Body => "on its own body".into(),
            View::Near(km) => format!("within {km} km"),
        }
    }
}

impl Waypoint {
    /// A new one, shown on its own body as before, in the colour `colour` (COLOURS by turn).
    pub fn new(name: String, body: usize, rel: DVec3, colour: usize) -> Waypoint {
        Waypoint { name, body, rel, colour: colour % COLOURS.len(), icon: 0, view: View::Body, hidden: false }
    }
    /// It shows to a player in frame `on` (a body's, or `world::INERTIAL`) who is `far` metres from it.
    pub fn shown(&self, on: usize, far: f64) -> bool {
        !self.hidden
            && match self.view {
                View::Always => true,
                View::Body => on == self.body,
                View::Near(km) => far <= km * 1000.0,
            }
    }
    /// Where it shows, as its page says it.
    pub fn view_text(&self) -> String {
        if self.hidden { HIDDEN.into() } else { self.view.text() }
    }
}

/// The last choice of where a waypoint shows, after `VIEWS`.
const HIDDEN: &str = "hidden";

/// The rows of a waypoint's page that open a picker.
pub const COLOUR_ROW: usize = 1;
pub const ICON_ROW: usize = 2;
pub const VIEW_ROW: usize = 3;

/// The choices of a waypoint's picker, by the page's row it opened from.
pub fn choices(row: usize) -> Vec<String> {
    match row {
        COLOUR_ROW => COLOUR_NAMES.map(String::from).to_vec(),
        ICON_ROW => ICONS.map(String::from).to_vec(),
        _ => VIEWS.iter().map(|v| v.text()).chain([HIDDEN.into()]).collect(),
    }
}

impl Waypoint {
    /// Which of `choices(row)` it has now; none for a radius only its file gave.
    pub fn chosen(&self, row: usize) -> Option<usize> {
        match row {
            COLOUR_ROW => Some(self.colour % COLOURS.len()),
            ICON_ROW => Some(self.icon % ICONS.len()),
            _ if self.hidden => Some(VIEWS.len()),
            _ => VIEWS.iter().position(|v| *v == self.view),
        }
    }
    /// Takes choice `k` of `choices(row)`.
    pub fn choose(&mut self, row: usize, k: usize) {
        match row {
            COLOUR_ROW => self.colour = k % COLOURS.len(),
            ICON_ROW => self.icon = k % ICONS.len(),
            _ => {
                self.hidden = k >= VIEWS.len();
                self.view = VIEWS.get(k).copied().unwrap_or(self.view);
            }
        }
    }
}

/// The colours waypoints take in turn, and their names in the menu. A waypoint's file keeps the place in this list:
/// only add at its end.
pub const COLOURS: [[f32; 3]; 20] = [
    [1.0, 0.45, 0.4],
    [1.0, 0.8, 0.3],
    [0.5, 0.9, 0.55],
    [0.44, 0.83, 1.0],
    [0.75, 0.6, 1.0],
    [1.0, 0.6, 0.85],
    [0.8, 0.06, 0.12],
    [1.0, 0.5, 0.05],
    [1.0, 1.0, 0.2],
    [0.65, 1.0, 0.1],
    [0.08, 0.5, 0.18],
    [0.05, 0.62, 0.58],
    [0.3, 1.0, 0.9],
    [0.15, 0.4, 1.0],
    [0.1, 0.12, 0.55],
    [0.5, 0.15, 0.8],
    [1.0, 0.1, 0.75],
    [0.5, 0.28, 0.12],
    [0.55, 0.57, 0.1],
    [0.55, 0.58, 0.62],
];
pub const COLOUR_NAMES: [&str; 20] = [
    "red", "amber", "green", "sky blue", "violet", "pink", "crimson", "orange", "yellow", "lime", "forest", "teal", "aqua", "blue", "navy", "purple", "magenta",
    "brown", "olive", "grey",
];
/// How many colours there were when the file's first format was written: its lines take these by turn.
const FIRST_COLOURS: usize = 6;
/// The icons a waypoint's tag and compass mark can have (`hud::icon` draws them).
pub const ICONS: [&str; 4] = ["diamond", "square", "plus", "ring"];

/// The death mark's own colour (needs.md: "in the death's own colour"), none of the player's: bone white.
pub const DEATH: [f32; 3] = [0.93, 0.9, 0.82];

/// The death mark's colour index: none of COLOURS'.
pub const DEATH_K: usize = usize::MAX;

/// A rare find's mark ([draft], `engine::finds`): its own gold, and its index.
pub const FIND: [f32; 3] = [1.0, 0.86, 0.25];
pub const FIND_K: usize = usize::MAX - 1;

/// A waypoint's colour: its place in COLOURS (wrapped), the death's or a find's.
pub fn colour(k: usize) -> [f32; 3] {
    match k {
        DEATH_K => DEATH,
        FIND_K => FIND,
        k => COLOURS[k % COLOURS.len()],
    }
}

/// The mark of the rare find `f`: what it is and how long it still lies there. Seen from its own world.
pub fn find_mark(w: &engine::world::World, f: &engine::finds::Told) -> Waypoint {
    let body = f.at.body as usize;
    let left = if f.left == 0 { "going".into() } else { format!("{} min", f.left.div_ceil(60)) };
    // (a ring, in ICONS)
    Waypoint { name: format!("{}, {left}", f.kind.name()), body, rel: w.block_centre(f.at) - w.bodies[body].centre, colour: FIND_K, icon: 3, view: View::Body, hidden: false }
}

/// The game's marks for this player as the server sent them (needs.md "What death costs"): Death at its last
/// death's pile, Home at its sleeping place; seen from anywhere, as the pile may lie on another body.
pub fn game_marks(w: &engine::world::World, death: Option<engine::world::Block>) -> Vec<Waypoint> {
    // (a plus, in ICONS)
    [(death, "Death", DEATH_K, 2)]
        .into_iter()
        .filter_map(|(b, name, colour, icon)| {
            let b = b?;
            let body = b.body as usize;
            Some(Waypoint { name: name.into(), body, rel: w.block_centre(b) - w.bodies[body].centre, colour, icon, view: View::Always, hidden: false })
        })
        .collect()
}

/// The marks to draw with the player's switch for waypoints at `on`: it hides the player's `own`; the game's (`marks`: the death's, whose
/// pile nothing else finds) and the machine just picked in the factory view stay.
pub fn drawn<'a>(own: &'a [Waypoint], marks: impl IntoIterator<Item = &'a Waypoint>, on: bool) -> impl Iterator<Item = &'a Waypoint> {
    own.iter().filter(move |_| on).chain(marks)
}

/// Home (the bed slept in last) as a waypoint of the player's own, to rename, hide or delete as any (bugs/2026-12-23_14-04-52).
/// `seen` is the home told before, `now` the one told: a new one makes the waypoint or moves the one still at the old
/// place, none takes that one away, and the same again (every join tells it) changes nothing, so a hidden or deleted one stays so.
/// (Within 1.5 m is the same bed: it is claimed by either of its two cells.) Only a waypoint exactly there is the one made for it; any other
/// near, a friend's (`take_shared`) or one made by hand, stays, and is mark enough. True: something changed.
pub fn home_moved(list: &mut Vec<Waypoint>, seen: &mut Option<(usize, DVec3)>, now: Option<(usize, DVec3)>) -> bool {
    let same = |a: (usize, DVec3), b: (usize, DVec3)| a.0 == b.0 && a.1.distance(b.1) < 1.5;
    if seen.is_none() && now.is_none() || seen.zip(now).is_some_and(|(a, b)| same(a, b)) {
        return false;
    }
    let old = seen.and_then(|s| list.iter().position(|w| (w.body, w.rel) == s));
    match (old, now) {
        (Some(k), Some((body, rel))) => (list[k].body, list[k].rel) = (body, rel),
        (Some(k), None) => _ = list.remove(k),
        (None, Some(n)) if list.iter().any(|w| same((w.body, w.rel), n)) => {}
        // (a square, in ICONS)
        (None, Some((body, rel))) => list.push(Waypoint { icon: 1, view: View::Always, ..Waypoint::new("Home".into(), body, rel, 2) }),
        (None, None) => {}
    }
    *seen = now;
    true
}

/// A waypoint a friend shares, put in the list as one of the player's own. One that stands there already (within 1.5 m) is shown again
/// if it was hidden, and its name told: no second is made.
pub fn take_shared(list: &mut Vec<Waypoint>, s: engine::net::Spot) -> Option<String> {
    let (body, rel) = (s.body as usize, DVec3::from_array(s.rel));
    if let Some(w) = list.iter_mut().find(|w| w.body == body && w.rel.distance(rel) < 1.5) {
        w.hidden = false;
        return Some(w.name.clone());
    }
    // (a centimetre up, so a friend's Home at one's own bed is never taken for one's own: `home_moved`)
    let rel = rel + rel.normalize_or_zero() * 0.01;
    list.push(Waypoint { icon: s.icon as usize % ICONS.len(), ..Waypoint::new(s.name, body, rel, s.colour as usize) });
    None
}

impl Waypoint {
    /// It as the others are given it.
    pub fn spot(&self) -> engine::net::Spot {
        engine::net::Spot { name: self.name.clone(), body: self.body as u16, rel: self.rel.to_array(), colour: (self.colour % COLOURS.len()) as u8, icon: (self.icon % ICONS.len()) as u8 }
    }
}

/// The home told last as the waypoints' file keeps it, after their lines: one `parse` passes over.
pub fn home_text(home: Option<(usize, DVec3)>) -> String {
    home.map_or(String::new(), |(b, r)| format!("home|{b}|{}|{}|{}\n", r.x, r.y, r.z))
}

pub fn parse_home(text: &str) -> Option<(usize, DVec3)> {
    let f: Vec<&str> = text.lines().find_map(|l| l.strip_prefix("home|"))?.split('|').collect();
    let num = |k: usize| f.get(k)?.parse::<f64>().ok().filter(|v| v.is_finite());
    Some((f[0].parse().ok()?, DVec3::new(num(1)?, num(2)?, num(3)?)))
}

/// The first "Waypoint N" not taken.
pub fn next_name(list: &[Waypoint]) -> String {
    (1..).map(|n| format!("Waypoint {n}")).find(|n| list.iter().all(|w| &w.name != n)).unwrap()
}

/// A new waypoint's colour: the first that the fewest of `list` have, so each looks different while it can.
pub fn next_colour(list: &[Waypoint]) -> usize {
    let used = |k: &usize| list.iter().filter(|w| w.colour % COLOURS.len() == *k).count();
    (0..COLOURS.len()).min_by_key(used).unwrap()
}

/// The order of a list of waypoints `far` metres away: the nearest first.
pub fn nearest_first(far: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..far.len()).collect();
    order.sort_by(|&a, &b| far[a].total_cmp(&far[b]));
    order
}

/// The waypoint list's rows from (name, distance, body), in columns `cols` characters wide at the most: a long name is
/// cut. Each starts with the room its icon takes (`hud::PIC`).
pub fn list_rows(rows: &[(String, String, String)], cols: usize) -> Vec<String> {
    let widest = |f: fn(&(String, String, String)) -> &String| rows.iter().map(|r| f(r).chars().count()).max().unwrap_or(0);
    // (a distance keeps the room of the longest usual one, so the columns stand still as you move)
    let (far, body) = (widest(|r| &r.1).max(7), widest(|r| &r.2));
    let name = widest(|r| &r.0).min(cols.saturating_sub(crate::hud::PIC + 2 + far + 2 + body)).max(4);
    rows.iter()
        .map(|(n, f, b)| {
            let n = if n.chars().count() > name { n.chars().take(name - 2).chain("..".chars()).collect() } else { n.clone() };
            format!("{:pic$}{n:<name$}  {f:>far$}  {b:<body$}", "", pic = crate::hud::PIC)
        })
        .collect()
}

/// A distance as the marks in the world and on the map say it.
pub fn far_text(m: f64) -> String {
    if m >= 1e6 { format!("{:.0} km", m / 1000.0) } else if m >= 1000.0 { format!("{:.1} km", m / 1000.0) } else { format!("{m:.0} m") }
}

/// Waypoints' file, a line each: `body|x|y|z|colour|icon|view|name` (view: always, body, or a radius in km; "off "
/// before it while hidden). The first format `body|x|y|z|name` still reads; a bad line is left out.
pub fn parse(text: &str) -> Vec<Waypoint> {
    let mut out: Vec<Waypoint> = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.splitn(8, '|').collect();
        let num = |k: usize| f.get(k)?.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let (Some(body), Some(x), Some(y), Some(z)) = (f[0].trim().parse::<usize>().ok(), num(1), num(2), num(3)) else { continue };
        let view = |v: &str| match v.strip_prefix("off ").unwrap_or(v) {
            "always" => Some(View::Always),
            "body" => Some(View::Body),
            v => v.parse::<f64>().ok().filter(|km| km.is_finite() && *km > 0.0).map(View::Near),
        };
        let small = |k: usize, n: usize| f.get(k)?.parse::<usize>().ok().map(|v| v % n);
        let mut w = Waypoint::new(String::new(), body, DVec3::new(x, y, z), out.len() % FIRST_COLOURS);
        match (f.len(), small(4, COLOURS.len()), small(5, ICONS.len()), f.get(6).and_then(|v| view(v))) {
            (8, Some(c), Some(i), Some(v)) => (w.name, w.colour, w.icon, w.view, w.hidden) = (f[7].to_string(), c, i, v, f[6].starts_with("off ")),
            _ => match l.splitn(5, '|').nth(4) {
                Some(name) => w.name = name.to_string(),
                None => continue,
            },
        }
        out.push(w);
    }
    out
}
pub fn text(list: &[Waypoint]) -> String {
    let view = |v: View| match v {
        View::Always => "always".to_string(),
        View::Body => "body".to_string(),
        View::Near(km) => km.to_string(),
    };
    list.iter()
        .map(|w| format!("{}|{}|{}|{}|{}|{}|{}{}|{}\n", w.body, w.rel.x, w.rel.y, w.rel.z, w.colour, w.icon, if w.hidden { "off " } else { "" }, view(w.view), w.name.replace(['\n', '\r'], " ")))
        .collect()
}

/// Ground name of column (face, i, j) for the compass and F3: its biome (one table, `biomes::ROWS`), else its rock
/// province; None on a body with no map (gas giant, old noise land).
pub fn ground_name(b: &engine::world::Body, face: u8, i: i32, j: i32) -> Option<&'static str> {
    if b.city.is_some() {
        return Some("old city");
    }
    let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
    match b.biome_at(face as usize, ci, cj, b.dir(face as usize, ci, cj)) {
        Some(k) => engine::biomes::ROWS.biomes.get(k as usize).map(|r| r.name.as_str()),
        None => province_name(b, face, i, j),
    }
}

/// The rock province of column (face, i, j) by its row in data/rocks.toml; None without a map's rock.
pub fn province_name(b: &engine::world::Body, face: u8, i: i32, j: i32) -> Option<&'static str> {
    engine::rock::ROCKS.provinces.get(b.col_rock(face, i, j).province as usize).map(|p| p.name.as_str())
}

/// Luna's elongation at t: how far round her orbit she stands from Sol as seen from Terra, degrees 0 to 360,
/// counted the way she goes (0 new, 90 first quarter, 180 full, 270 last quarter).
pub fn elongation(sky: &engine::sky::Sky, t: f64) -> f64 {
    let p = sky.planet(t).centre;
    let (s, m) = (sky.sun(t) - p, sky.moon(t).centre - p);
    // (her orbit leans 2 degrees off the ecliptic, whose pole is +z: the turn about +z is the one she makes)
    s.cross(m).z.atan2(s.dot(m)).to_degrees().rem_euclid(360.0)
}

/// Luna's eight phases by name, from new on, a 45-degree step of `elongation` each.
pub const PHASES: [&str; 8] = ["new", "waxing crescent", "first quarter", "waxing gibbous", "full", "waning gibbous", "last quarter", "waning crescent"];

/// The phase an elongation (degrees) is in: each name holds the 45 degrees centred on its own.
pub fn phase_name(elong: f64) -> &'static str {
    PHASES[((elong.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}



/// Farther off a body than this one is over none, m.
pub const FAR_OFF_M: f64 = 200_000.0;

/// Where an eye at `p` is once it is in space, over every body's `AIR_TOP_M`, in words; None: lower. Up there the bar at the top of the screen
/// says this alone (nothing at a helm, whose strip says it, nor between two worlds): a season, a climate, the ground's name and a compass are of the ground (the developer, 2026-12-23: "if u are in space it
/// should not say spring anymore").
pub fn space_line(w: &engine::world::World, p: DVec3) -> Option<String> {
    let far = w.altitude(p);
    let name = &w.bodies[w.near(p)].name;
    match far {
        h if h <= engine::world::AIR_TOP_M => None,
        // (farther off than some ten bodies' widths it is over none)
        h if h > FAR_OFF_M => Some("In space".into()),
        _ => Some(format!("Over {name}")),
    }
}

/// What is said where the year brings none.
pub const NO_SEASON: &str = "Tropics, no seasons";

/// The compass's season (2026-11-28; the one plants, looks and cold go by, `sky::season_told`): early, mid or late in its third of the quarter, in the season's colour (spring
/// green, summer gold, autumn orange, winter ice); near the equator, where `season_at` gives none, "Tropics".
pub fn season_tag(up: DVec3, t: f64, year: f64) -> (String, [f32; 3]) {
    let (q, s) = engine::sky::season_at(up, t, year);
    if s <= 0.0 {
        return (NO_SEASON.into(), [0.55, 0.88, 0.78]);
    }
    let (k, through) = engine::sky::season_told(q);
    let part = ["Early", "Mid", "Late"][((through * 3.0) as usize).min(2)];
    let colour = [[0.55, 0.92, 0.45], [1.0, 0.84, 0.35], [0.96, 0.58, 0.26], [0.68, 0.86, 1.0]][k];
    (format!("{part} {}", engine::sky::SEASONS[k]), colour)
}

/// How long the world, the season and the ground's name stand under or beside the compass once they are new, s.
pub const NEW_S: f64 = 6.0;

/// What the line under the compass says, and since when: the world and the season for `NEW_S` when they are new, the felt temperature for as
/// long as it gets through to the body (`Felt`). The rest of the time nothing: F3 has it all.
#[derive(Default)]
pub struct Told {
    world: (String, f64),
    season: (String, f64),
    /// (a degree wide, so it does not come and go on the edge)
    harsh: bool,
}

/// The felt temperature, what of it a worn suit lets through (`engine::vitals::suit_step`), and the warmth of the clothes under that, C.
#[derive(Clone, Copy)]
pub struct Felt {
    pub air: f64,
    pub body: f64,
    pub warmth: f64,
}

impl Told {
    /// The line's parts at `now` s of the client's clock, on `world` and `at` in numbers (the setting "Coordinates"), in `season` (None: this
    /// world has none).
    pub fn line(&mut self, now: f64, world: &str, at: Option<String>, season: Option<(String, [f32; 3])>, felt: Option<Felt>) -> Vec<(String, [f32; 3])> {
        let new = |old: &mut (String, f64), is: &str| {
            if old.0 != is {
                *old = (is.into(), now);
            }
            now - old.1 < NEW_S
        };
        let mut line = Vec::new();
        if new(&mut self.world, world) || at.is_some() {
            line.push((at.map_or(world.into(), |at| format!("{world}  {at}")), [0.85, 0.9, 0.95]));
        }
        let (cold, hot) = engine::vitals::COMFORT;
        let edge = if self.harsh { 1.0 } else { 0.0 };
        self.harsh = felt.is_some_and(|f| f.body < cold - f.warmth + edge || f.body > hot - edge);
        if let Some(f) = felt.filter(|_| self.harsh) {
            // (whole, so never "-0")
            line.push((format!("{} °C", f.air.round() as i64), temp_colour(f.air as f32)));
        }
        line.extend(season.filter(|s| new(&mut self.season, &s.0)));
        line
    }
}

/// A felt temperature's colour (degrees C; the developer, 2026-11-28): a dark blue at -25 and under, brightening to
/// 10, a neutral grey from 10 to 30, then warming to a bright deep red at 45 and over.
pub fn temp_colour(c: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 6] = [(-25.0, [0.16, 0.3, 0.95]), (0.0, [0.38, 0.58, 1.0]), (10.0, [0.78, 0.8, 0.83]), (30.0, [0.78, 0.8, 0.83]), (37.0, [1.0, 0.5, 0.25]), (45.0, [0.95, 0.1, 0.1])];
    let k = STOPS.iter().position(|s| c < s.0).unwrap_or(STOPS.len());
    if k == 0 || k == STOPS.len() {
        return STOPS[k.min(STOPS.len() - 1)].1;
    }
    let ((a, ca), (b, cb)) = (STOPS[k - 1], STOPS[k]);
    let f = (c - a) / (b - a);
    [0, 1, 2].map(|i| ca[i] + (cb[i] - ca[i]) * f)
}

/// Local solar time at body-frame direction `up` on the home, hours 0 to 24 (12 when Sol is due south or north): the
/// world's pose (ADR 0177), the same angle as `Sky::hour_angle`, as body 0's pose is `Sky::planet`.
pub fn local_hour(w: &engine::world::World, t: f64, up: DVec3) -> f64 {
    w.local_hour(0, t, up)
}

/// What Sol does today at body-frame direction `up` when it does not cross the horizon there (`decl` its
/// declination, radians): ", polar night" or ", polar day", else nothing. Past the polar circle in its winter Sol
/// stays down at every local hour: F3's 15:57 with Sol 25 degrees under the horizon (2026-11-24) was the pole at
/// the solstice, where Sol stands the tilt's 25 degrees down all day, and the hour was right.
/// shortcut: Sol's centre on the plain horizon (no disc, no height of the eye).
pub fn polar(up: DVec3, decl: f64) -> &'static str {
    let lat = up.z.clamp(-1.0, 1.0).asin();
    if lat.abs() + decl.abs() <= std::f64::consts::FRAC_PI_2 {
        ""
    } else if lat * decl > 0.0 {
        ", polar day"
    } else {
        ", polar night"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sol's height over the horizon at body-frame direction `up` on the home at t, degrees, as the frame takes it
    /// for F3's Sol line (frame.rs `sun_deg`): from the poses.
    fn sol_deg(w: &engine::world::World, t: f64, up: DVec3) -> f64 {
        let p = w.pose(0, t);
        up.dot((p.rot.inverse() * (w.sky.sun(t) - p.centre)).normalize()).clamp(-1.0, 1.0).asin().to_degrees()
    }

    /// F3's local time against where Sol stands (the review of 2026-11-24: 15:57 local with Sol 25 degrees down):
    /// in the old sky and under real gravity, at every latitude, longitude and season tried, Sol is highest at
    /// local noon, its height at every minute of the day is the one the hour, the latitude and the declination
    /// give (sin h = sin lat sin dec + cos lat cos dec cos H), and at the equinox on the equator it is on the
    /// horizon at 6 and 18. So the hour is right wherever Sol's height is; the pair seen is the polar night.
    #[test]
    fn the_local_time_is_tied_to_where_sol_stands() {
        use std::f64::consts::TAU;
        let real = engine::world::World::with_grid(256, engine::bodies::moon_columns(256), 1, None, None, 0.0, engine::world::GENERATION);
        for w in [engine::world::World::new(256, 32, 1), real] {
            let year = w.sky.year;
            for (lat, lon) in [(-60.0f64, 10.0f64), (-28.0, 356.5), (0.0, 100.0), (45.0, 250.0), (70.0, 181.0)] {
                let (la, lo) = (lat.to_radians(), lon.to_radians());
                let up = DVec3::new(la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin());
                for t0 in [0.0, 0.25 * year, 0.5 * year, 0.7 * year] {
                    let day: Vec<(f64, f64, f64)> = (0..1440).map(|k| t0 + k as f64 * engine::sky::DAY / 1440.0).map(|t| (t, sol_deg(&w, t, up), local_hour(&w, t, up))).collect();
                    let top = day.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                    assert!((top.2 - 12.0).abs() < 0.1, "lat {lat} lon {lon} t {t0}: Sol highest ({:.1} deg) at {:.2} h local", top.1, top.2);
                    for &(t, deg, h) in &day {
                        let (dec, ha) = (w.sky.declination(t), (h - 12.0) / 24.0 * TAU);
                        let want = (la.sin() * dec.sin() + la.cos() * dec.cos() * ha.cos()).asin().to_degrees();
                        assert!((deg - want).abs() < 0.01, "lat {lat} lon {lon} t {t}: {h:.2} h local, Sol {deg:.2} deg, by the hour {want:.2}");
                    }
                    if lat == 0.0 && t0 == 0.0 {
                        for hour in [6.0, 18.0] {
                            let at = day.iter().min_by(|a, b| (a.2 - hour).abs().total_cmp(&(b.2 - hour).abs())).unwrap();
                            assert!(at.1.abs() < 1.5, "the equinox on the equator at {hour} h: Sol {:.2} deg", at.1);
                        }
                    }
                }
            }
            // the pair F3 showed: a step from the south pole in its midwinter Sol is the tilt under the horizon at
            // every hour of the day, and the hour there is whatever the longitude of that step is
            let t = 0.25 * year;
            let down = engine::sky::TILT.to_degrees();
            for lo in [0.0f64, 1.0, 2.5, 4.0] {
                let up = DVec3::new(1e-6 * lo.cos(), 1e-6 * lo.sin(), -1.0).normalize();
                assert!((sol_deg(&w, t, up) + down).abs() < 0.2, "Sol at the pole in midwinter: {:.2} deg", sol_deg(&w, t, up));
                assert_eq!(polar(up, w.sky.declination(t)), ", polar night");
                assert_eq!(polar(-up, w.sky.declination(t)), ", polar day");
            }
            let hours: Vec<f64> = [0.0f64, 1.0, 2.5, 4.0].iter().map(|lo| local_hour(&w, t, DVec3::new(1e-6 * lo.cos(), 1e-6 * lo.sin(), -1.0).normalize())).collect();
            assert!(hours.iter().any(|h| (h - hours[0]).abs() > 3.0), "the hours round the pole: {hours:?}");
            // inside the polar circles Sol rises and sets every day; past them only round the equinoxes
            assert_eq!((polar(DVec3::new(0.0, 1.0, 1.0).normalize(), w.sky.declination(t)), polar(DVec3::new(0.0, 1.0, -1.0).normalize(), w.sky.declination(t))), ("", ""));
            assert_eq!(polar(DVec3::new(0.0, 0.1, -1.0).normalize(), w.sky.declination(0.0)), "");
        }
    }

    #[test]
    fn luna_s_phases_follow_her_elongation() {
        assert_eq!([0.0, 44.0, 70.0, 90.0, 180.0, 270.0, 300.0, 359.0].map(phase_name), ["new", "waxing crescent", "first quarter", "first quarter", "full", "last quarter", "waning crescent", "new"]);
        // in the sky she goes round once a month, the way her elongation is counted: forward a day, it grows
        let w = engine::world::World::with_grid(256, 32, 1, None, None, 0.0, 0);
        let s = w.sky;
        let (a, b) = (elongation(&s, 1000.0), elongation(&s, 1000.0 + engine::sky::DAY));
        assert!((b - a).rem_euclid(360.0) > 5.0 && (b - a).rem_euclid(360.0) < 60.0, "{a} then {b}");
        // the spawn's clock and the local solar time agree within the spawn's longitude's offset: an hour later is an hour later
        let up = DVec3::Y;
        let (h0, h1) = (local_hour(&w, 0.0, up), local_hour(&w, engine::sky::DAY / 24.0, up));
        assert!(((h1 - h0).rem_euclid(24.0) - 1.0).abs() < 0.05, "{h0} {h1}");
        assert_eq!(engine::sky::season_name(DVec3::Z, 1.0, s.year), "spring");
        assert_eq!(engine::sky::season_name(DVec3::X, 1.0, s.year), "no season", "the equator has none");
        // the compass's words: the season's third, and the tropics said as such
        assert_eq!(season_tag(DVec3::Z, 1.0, s.year).0, "Mid spring", "spring's looks and plants are fullest");
        assert_eq!(season_tag(DVec3::Z, s.year * 0.12, s.year).0, "Late spring");
        assert_eq!(season_tag(-DVec3::Z, s.year * 0.2, s.year).0, "Early winter", "the south half a year on: its bushes are bare");
        assert_eq!(season_tag(DVec3::X, 1.0, s.year).0, "Tropics, no seasons");
        // cold is blue, warm gold, hot red, and between them it runs smoothly
        let (cold, hot) = (temp_colour(-30.0), temp_colour(50.0));
        assert!(cold[2] > 0.9 && cold[0] < 0.2 && hot[0] > 0.9 && hot[1] < 0.15, "{cold:?} {hot:?}");
        assert!([10.0, 20.0, 30.0].iter().all(|&c| temp_colour(c) == [0.78, 0.8, 0.83]), "grey from 10 to 30");
        assert!((temp_colour(5.0)[0] - (0.38 + 0.78) / 2.0).abs() < 1e-5, "smooth between");
    }

    #[test]
    fn local_noon_is_where_sol_stands_overhead_in_the_world_s_own_orbits() {
        // local noon under Sol and midnight opposite it, by the poses (F3's 15:57 with Sol 25 degrees down, 2026-11-24,
        // was not a drift of the hour: this held before the rewrite too, which changed nothing it computes)
        let w = engine::world::World::new(256, 32, 1);
        for t in [0.0, 5000.0, 40190.0, 123456.0] {
            let p = w.pose(0, t);
            let s = (p.rot.inverse() * (w.sky.sun(t) - p.centre)).normalize();
            let h = local_hour(&w, t, s);
            assert!((h - 12.0).abs() < 0.1, "under Sol at {t}: {h}");
            let h = local_hour(&w, t, -s);
            assert!(h < 0.1 || h > 23.9, "opposite Sol at {t}: {h}");
        }
    }

    #[test]
    fn the_ground_is_named_by_its_biome_and_a_map_less_body_by_nothing() {
        let plain = engine::world::World::new(256, 32, 1);
        assert_eq!(ground_name(&plain.bodies[0], 0, 10, 10), None);
        let w = engine::world::World::with_map(512, 32, 5, Some(std::sync::Arc::new(engine::bake::Map::bake(5, 512))));
        let b = &w.bodies[0];
        let names: std::collections::HashSet<&str> = (0..6u8).flat_map(|f| (0..8).map(move |k| (f, 20 + k * 60))).filter_map(|(f, k)| ground_name(b, f, k, k)).collect();
        assert!(names.len() >= 2 && names.iter().all(|n| (0..=255u8).filter_map(engine::bake::life::named).any(|b| b.0 == *n)), "{names:?}");
        assert!(province_name(b, 0, 100, 100).is_some());
    }

    #[test]
    fn latitude_longitude_and_bearings_follow_the_spin_axis() {
        // the meridian through +y (the spawn's pole of the grid): on the equator, longitude 0
        let zero = DVec3::Y;
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        assert!(near(geo(DVec3::Y * 4000.0, zero), (0.0, 0.0)));
        assert_eq!(geo(DVec3::Z, zero).0, 90.0);
        assert_eq!(geo(-DVec3::Z, zero).0, -90.0);
        // the body turns about +z from x towards y, so east of +y is towards -x
        assert!(near(geo(-DVec3::X, zero), (0.0, 90.0)));
        assert!(near(geo(DVec3::X, zero), (0.0, -90.0)));
        assert!(near(geo(DVec3::new(0.0, -1.0, 1.0), zero), (45.0, 180.0)) || near(geo(DVec3::new(0.0, -1.0, 1.0), zero), (45.0, -180.0)));
        assert_eq!(geo_text((-12.44, 48.06)), "12.4° S 48.1° E");
        assert_eq!(geo_text((0.0, -179.96)), "0.0° N 180.0° W");
        // standing on +y: north is +z, east is -x
        let up = DVec3::Y;
        assert!((bearing(up, DVec3::Z) - 0.0).abs() < 1e-9);
        assert!((bearing(up, -DVec3::X) - 90.0).abs() < 1e-9);
        assert!((bearing(up, -DVec3::Z) - 180.0).abs() < 1e-9);
        assert!((bearing(up, DVec3::X) - 270.0).abs() < 1e-9);
        // looking down a little does not change the bearing; walking east raises the longitude
        assert!((bearing(up, (DVec3::Z - DVec3::Y * 0.5).normalize()) - 0.0).abs() < 1e-9);
        let (_, e) = north_east(up);
        assert!(geo(up + e * 0.01, zero).1 > 0.0);
        // at the pole north is still a direction, not a NaN
        assert!(bearing(DVec3::Z, DVec3::X).is_finite());
    }

    #[test]
    fn the_games_mark_is_death_in_its_own_colour() {
        let w = engine::world::World::new(256, 32, 1);
        let pile = w.air_over_ground(0, DVec3::Y);
        let m = game_marks(&w, Some(pile));
        assert_eq!(m.iter().map(|p| (p.name.as_str(), p.body)).collect::<Vec<_>>(), [("Death", 0)]);
        // (with the waypoints switched off too, which hides the player's own)
        let own = [Waypoint { colour: 1, name: "Mine".into(), ..m[0].clone() }];
        let names = |on: bool| drawn(&own, &m, on).map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!((names(true), names(false)), (vec!["Mine".to_string(), "Death".into()], vec!["Death".into()]));
        assert!((m[0].rel + w.bodies[0].centre).distance(w.block_centre(pile)) < 1e-9);
        assert_eq!((colour(m[0].colour), m[0].view), (DEATH, View::Always));
        assert!(COLOURS.iter().all(|c| *c != DEATH), "death has its own colour");
        assert!(game_marks(&w, None).is_empty());
        // a rare find's mark: what it is and its minutes, from its own world alone
        let find = |left| find_mark(&w, &engine::finds::Told { kind: engine::finds::Kind::Vein, at: pile, left });
        assert_eq!((find(1500).name, find(61).name, find(0).name), ("Rich vein, 25 min".into(), "Rich vein, 2 min".into(), "Rich vein, going".into()));
        assert!(find(9).shown(pile.body as usize, 1e5) && !find(9).shown(pile.body as usize + 1, 1e5) && colour(find(9).colour) == FIND);
    }

    /// bugs/2026-12-23_14-04-52: Home is the player's own waypoint, and one hidden or deleted stays so when told again.
    #[test]
    fn home_is_a_waypoint_the_player_may_hide_and_delete() {
        let (bed, other) = ((0, DVec3::new(1.5, 4000.0, 0.1)), (1, DVec3::new(0.0, 1061.0, 0.0)));
        let (mut list, mut seen) = (vec![Waypoint::new("Mine".into(), 0, DVec3::X, 0)], None);
        assert!(!home_moved(&mut list, &mut seen, None), "no home yet");
        assert!(home_moved(&mut list, &mut seen, Some(bed)));
        assert_eq!((list.len(), list[1].name.as_str(), list[1].view), (2, "Home", View::Always));
        // hidden, kept in the file and told again at the next join: as it was
        list[1].hidden = true;
        let file = text(&list) + &home_text(seen);
        assert_eq!(parse(&file), list, "the home line is no waypoint");
        seen = parse_home(&file);
        assert!(!home_moved(&mut list, &mut seen, Some(bed)) && list[1].hidden);
        assert!(!home_moved(&mut list, &mut seen, Some((0, bed.1 + DVec3::X))), "the bed's other half");
        // another bed: the same waypoint moves
        assert!(home_moved(&mut list, &mut seen, Some(other)));
        assert_eq!((list.len(), list[1].body), (2, 1));
        // deleted: not back until home is somewhere else
        list.pop();
        assert!(!home_moved(&mut list, &mut seen, Some(other)) && list.len() == 1);
        assert!(home_moved(&mut list, &mut seen, Some(bed)) && list.len() == 2);
        // the bed is gone: so is its waypoint, and no other
        assert!(home_moved(&mut list, &mut seen, None));
        assert_eq!(list.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
    }

    #[test]
    fn a_shared_waypoint_is_one_of_ones_own_and_comes_once() {
        let hers = Waypoint { icon: 2, view: View::Always, hidden: true, ..Waypoint::new("Iron | hill".into(), 1, DVec3::new(1.0, 2.0, 3000.0), 7) };
        let mut mine = Vec::new();
        assert_eq!(take_shared(&mut mine, hers.spot().named().unwrap()), None);
        assert_eq!(mine, [Waypoint { view: View::Body, hidden: false, rel: mine[0].rel, ..hers.clone() }], "where it shows is each player's own");
        assert!(mine[0].rel.distance(hers.rel) < 0.02);
        assert_eq!(parse(&text(&mine)), mine, "and its file keeps it");
        // shared again: still the one, by the name it has here, and seen again
        (mine[0].hidden, mine[0].name) = (true, "Mine".into());
        assert_eq!(take_shared(&mut mine, hers.spot()).as_deref(), Some("Mine"));
        assert!(mine.len() == 1 && !mine[0].hidden);
    }

    /// Only the waypoint `home_moved` made is Home: a friend's at the same bed stays where it is, and is not doubled by a Home of one's own.
    #[test]
    fn a_friends_waypoint_at_the_bed_is_not_ones_home() {
        let (bed, other) = ((0, DVec3::new(1.5, 4000.0, 0.1)), (0, DVec3::new(90.0, 4000.0, 0.0)));
        let hers = Waypoint::new("Base".into(), bed.0, bed.1, 3).spot();
        let (mut list, mut seen) = (Vec::new(), Some(bed));
        take_shared(&mut list, hers.clone());
        assert!(home_moved(&mut list, &mut seen, Some(other)));
        assert_eq!(list.iter().map(|w| (w.name.as_str(), w.rel.distance(bed.1) < 1.5)).collect::<Vec<_>>(), [("Base", true), ("Home", false)]);
        let (mut list, mut seen) = (Vec::new(), None);
        take_shared(&mut list, hers);
        assert!(home_moved(&mut list, &mut seen, Some(bed)) && list.len() == 1, "one mark at the bed is enough");
        assert!(home_moved(&mut list, &mut seen, None) && list.len() == 1, "and the bed gone, hers stays");
    }

    #[test]
    fn waypoints_read_back_and_take_the_first_free_name() {
        let at = |name: &str, body, rel| Waypoint::new(name.into(), body, rel, 0);
        let list = vec![
            at("Waypoint 1", 0, DVec3::new(1.5, -4000.25, 3.0)),
            Waypoint { colour: 4, icon: 2, view: View::Always, ..at("Home | the cave", 1, DVec3::new(0.0, 1061.0, 0.0)) },
            Waypoint { view: View::Near(2.5), ..at("Waypoint 3", 0, DVec3::ZERO) },
        ];
        assert_eq!(parse(&text(&list)), list);
        assert_eq!(next_name(&list), "Waypoint 2");
        assert_eq!(next_name(&[]), "Waypoint 1");
        // a line that does not read is left out, the others stay; a line of the first format reads, its colour
        // by its place as before, shown on its own body
        let old = parse("junk\n0|1|2|NaN|x\n0|1|2|3|ok\n1|0|0|5|a | b\n");
        assert_eq!(old, vec![at("ok", 0, DVec3::new(1.0, 2.0, 3.0)), Waypoint { colour: 1, ..at("a | b", 1, DVec3::new(0.0, 0.0, 5.0)) }]);
    }

    #[test]
    fn old_waypoints_keep_their_colour_as_the_palette_grows() {
        // what the six colours were, by the places the files hold
        let six = [[1.0, 0.45, 0.4], [1.0, 0.8, 0.3], [0.5, 0.9, 0.55], [0.44, 0.83, 1.0], [0.75, 0.6, 1.0], [1.0, 0.6, 0.85]];
        let lines: String = (0..6).map(|k| format!("0|1|2|3|{k}|0|body|w\n")).collect();
        assert_eq!(parse(&lines).iter().map(|w| colour(w.colour)).collect::<Vec<_>>(), six);
        // the first format has no colour: by turn through those six, the eighth line the second's again
        let w = parse(&"0|1|2|3|w\n".repeat(8));
        assert_eq!((colour(w[6].colour), colour(w[7].colour)), (six[0], six[1]));
    }

    #[test]
    fn the_colours_are_told_apart() {
        let all: Vec<[f32; 3]> = COLOURS.iter().copied().chain([DEATH]).collect();
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate().skip(i + 1) {
                let d = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
                assert!(d > 0.2, "{i} {a:?} and {j} {b:?} are {d} apart");
            }
        }
    }

    #[test]
    fn a_new_waypoint_takes_a_colour_not_in_use() {
        let of = |c: &[usize]| c.iter().map(|&c| Waypoint::new("x".into(), 0, DVec3::ZERO, c)).collect::<Vec<_>>();
        assert_eq!(next_colour(&[]), 0);
        // the second removed: its colour is free again, not the third's twice
        assert_eq!(next_colour(&of(&[0, 2])), 1);
        // all in use: the one used least
        assert_eq!(next_colour(&of(&(0..COLOURS.len()).chain([0, 1]).collect::<Vec<_>>())), 2);
    }

    #[test]
    fn the_list_is_nearest_first_in_columns_and_a_long_name_is_cut() {
        assert_eq!(nearest_first(&[50.0, f64::INFINITY, 3.0, 50.0]), [2, 0, 3, 1]);
        assert_eq!([far_text(4.4), far_text(1234.0), far_text(2_345_678.0)], ["4 m", "1.2 km", "2346 km"]);
        let r = |n: &str, f: &str, b: &str| (n.to_string(), f.to_string(), b.to_string());
        let rows = list_rows(&[r("Home", "4 m", "Terra"), r("A cave with a very long name", "1.2 km", "Luna")], 36);
        assert!(rows.iter().all(|l| l.chars().count() == 36), "{rows:?}");
        assert!(rows[0].starts_with("   Home ") && rows[0].contains("    4 m  Terra") && rows[1].contains("..") && rows[1].contains(" 1.2 km  Luna"), "{rows:?}");
    }

    #[test]
    fn a_picker_offers_every_choice_and_one_is_taken() {
        let mut w = Waypoint { view: View::Near(2.0), ..Waypoint::new("x".into(), 1, DVec3::ZERO, 0) };
        for row in [COLOUR_ROW, ICON_ROW, VIEW_ROW] {
            for k in 0..choices(row).len() {
                w.choose(row, k);
                assert_eq!(w.chosen(row), Some(k), "row {row}");
            }
        }
        assert_eq!((w.colour, w.icon, w.view_text().as_str()), (COLOURS.len() - 1, ICONS.len() - 1, "hidden"));
        // hidden keeps the view before it, in the file too
        assert_eq!(w.view, VIEWS[VIEWS.len() - 1]);
        assert_eq!(parse(&text(&[w.clone()])), vec![w]);
    }

    #[test]
    fn a_waypoint_shows_where_its_view_says() {
        // bugs/2026-11-11_13-15-26: always, on its own body only, or within a radius
        let w = |view| Waypoint { view, ..Waypoint::new("x".into(), 1, DVec3::ZERO, 0) };
        assert!(w(View::Always).shown(0, 1e6) && w(View::Always).shown(usize::MAX, 1e9));
        assert!(w(View::Body).shown(1, 1e6) && !w(View::Body).shown(0, 10.0));
        assert!(w(View::Near(5.0)).shown(0, 4999.0) && !w(View::Near(5.0)).shown(1, 5001.0));
        // hidden it shows nowhere, whatever its view
        assert!(!Waypoint { hidden: true, ..w(View::Always) }.shown(1, 1.0));
        assert_eq!((View::Near(25.0).text(), View::Body.text()), ("within 25 km".to_string(), "on its own body".to_string()));
    }

    /// The line under the compass says what is new for a few seconds, a temperature only while it gets to the body, and nothing else.
    #[test]
    fn the_compass_says_only_what_is_new_or_harms() {
        let mut t = Told::default();
        let named = |s: &str| Some((s.to_string(), [1.0; 3]));
        let bare = |air: f64| Felt { air, body: air, warmth: 0.0 };
        let mut say = |now: f64, world: &str, at: Option<&str>, season, felt| t.line(now, world, at.map(Into::into), season, Some(felt)).into_iter().map(|p| p.0).collect::<Vec<_>>().join(", ");
        let (cold, hot) = engine::vitals::COMFORT;
        let mild = bare((cold + hot) / 2.0);
        assert_eq!(say(0.0, "Terra", None, named("Mid spring"), mild), "Terra, Mid spring");
        assert_eq!(say(NEW_S + 1.0, "Terra", None, named("Mid spring"), mild), "");
        assert_eq!(say(18.0, "Terra", None, named("Mid spring"), bare(cold - 3.0)), "7 °C");
        assert_eq!(say(19.0, "Terra", None, named("Mid spring"), bare(-0.3)), "0 °C");
        assert_eq!(say(20.0, "Terra", None, named("Mid spring"), bare(cold + 0.8)), "11 °C", "not off and on at the edge");
        assert_eq!(say(21.0, "Terra", None, named("Mid spring"), bare(cold + 1.5)), "");
        assert_eq!(say(22.0, "Terra", None, named("Mid spring"), bare(cold + 0.8)), "");
        assert_eq!(say(23.0, "Terra", None, named("Mid spring"), bare(hot + 5.0)), "35 °C");
        // dressed for it, and in a suit that keeps it out
        assert_eq!(say(24.0, "Terra", None, named("Mid spring"), Felt { air: 0.0, body: 0.0, warmth: 12.0 }), "");
        assert_eq!(say(40.0, "Terra", None, named(NO_SEASON), mild), NO_SEASON, "a farmer's news");
        assert_eq!(say(60.0, "Mars", None, None, Felt { air: -60.0, body: 15.0, warmth: 0.0 }), "Mars");
        assert_eq!(say(61.0, "Mars", None, None, bare(-60.0)), "Mars, -60 °C");
        // the numbers for who wants them stay
        assert_eq!(say(90.0, "Mars", Some("1 N 2 E"), None, mild), "Mars  1 N 2 E");
    }

    /// The bar says "Over" its world from the end of the air on, over a body with air and one without, and nothing of the kind on the ground.
    #[test]
    fn in_space_the_ground_is_not_told_of() {
        let w = engine::world::World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION);
        for b in 0..w.bodies.len() {
            let at = |h: f64| w.bodies[b].centre + DVec3::Z * (w.bodies[b].radius + h);
            let near = w.nearest(at(1600.0));
            assert_eq!(space_line(&w, at(2.0)), None, "{}", w.bodies[b].name);
            assert_eq!(space_line(&w, at(engine::world::AIR_TOP_M + 50.0)), Some(format!("Over {}", w.bodies[near].name)));
        }
    }
}
