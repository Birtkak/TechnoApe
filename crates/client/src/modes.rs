//! What a key has switched on and left on: named at the left under the minimap for as long as it is on, with the key that ends it
//! (docs/design/telling.md). One press by accident changes how the game answers, and the card that said so is gone in seconds. Over it the keys of what one is at the
//! controls of, a ship as it is flown now, a rover or a drone: said for ten seconds and gone, they were asked for later.
use crate::app::App;
use crate::guide::keyed;
use crate::hud::{self, Paint, LINE};
use engine::edit::Kind;
use std::cell::{Cell, RefCell};
use std::mem::Discriminant;
use std::time::Instant;

const LEFT: f32 = 12.0;
/// Its top: under the minimap, there or not, so it does not jump.
pub(crate) const TOP: f32 = 202.0;
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];

/// What one is at the controls of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Craft {
    /// A ship off the ground and on no trip, flown by its computer after the walk keys (`beside`: kept still beside something; `high`: over
    /// `ship::LOW`, where it holds no speed and back brakes).
    Ship { beside: bool, high: bool },
    /// The same, turned by the pilot.
    ShipByHand,
    /// In the copilot's seat of either (`up`: off the ground, where the ship's picture comes when asked for).
    Copilot { up: bool },
    /// An airship at its wheel (`turns`: something turns its propellers, so the walk keys push it).
    Airship { turns: bool },
    /// A rover, and one that dives.
    Rover,
    Diver,
    /// The other seat of either.
    Beside,
    /// The camera drone looked through, and the player drone.
    Camera,
    Drone { trip: bool },
    /// The star telescope looked through: none either.
    Telescope,
    /// No craft at all: a spectator, whom F10's sky events make of a player (`creative`: one who played so before).
    Spectator { creative: bool },
}

/// Seconds the keys of a kind of craft or panel stand in full, the first time in a run of the game that one has it: read once, they were a pane
/// of text for the whole flight (the developer, 2026-12-26: "still a lot of text and clutter"). Then how one leaves stands alone, with the key
/// that shows the rest.
const FULL_S: f32 = 20.0;
/// Seconds under which the guide's key was tapped, not held.
const TAP_S: f32 = 0.3;

/// Whose keys fold: a kind of craft's, or those of a panel over the hotbar (`blueprint::print_draw`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Of {
    Craft(Discriminant<Craft>),
    /// A blueprint in hand, a page of a book, and a ghost of one block.
    Print,
    Page,
    Ghost,
}

impl From<Craft> for Of {
    fn from(c: Craft) -> Of {
        Of::Craft(std::mem::discriminant(&c))
    }
}

/// Whether the keys of a craft or a panel stand in full.
#[derive(Default)]
pub(crate) struct Keys {
    /// How long each kind's have stood in full, s: not behind a menu, F3 or an open chat, nor where there was no room.
    seen: RefCell<Vec<(Of, f32)>>,
    /// The key showed them: they stay, in the next craft too.
    kept: Cell<bool>,
    /// What has keys that can be folded in this frame, and whether they are to stand in full: a player drone's and a blueprint's at once.
    now: RefCell<Vec<(Of, bool)>>,
    /// What this frame counts for as read, s, once it is known.
    step: Cell<Option<f32>>,
    /// The last frame that showed any, and when the guide's key went down.
    last: Cell<Option<Instant>>,
    down: Cell<Option<Instant>>,
}

impl Keys {
    /// A new frame, in which nothing has keys to fold yet.
    pub(crate) fn frame(&self) {
        self.now.borrow_mut().clear();
        self.step.set(None);
    }

    pub(crate) fn kept(&self) -> bool {
        self.kept.get()
    }

    /// Whether the keys of `kind` are to stand in full.
    pub(crate) fn full(&self, kind: impl Into<Of>) -> bool {
        let kind = kind.into();
        let full = self.kept.get() || self.seen.borrow().iter().all(|s| s.0 != kind || s.1 < FULL_S);
        self.now.borrow_mut().push((kind, full));
        full
    }

    /// Those of `kind` stood so in a frame at `now`.
    pub(crate) fn stood(&self, kind: impl Into<Of>, now: Instant) {
        // (the time since the last frame that showed them: after a menu next to none of it, and on a slow machine a frame's)
        let dt = self.step.get().unwrap_or_else(|| self.last.replace(Some(now)).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.5)));
        self.step.set(Some(dt));
        self.read(kind.into(), dt);
    }

    fn read(&self, kind: Of, s: f32) {
        let mut seen = self.seen.borrow_mut();
        match seen.iter_mut().find(|x| x.0 == kind) {
            Some(x) => x.1 += s,
            None => seen.push((kind, s)),
        }
    }

    /// The guide's key went down or up at `now` in the world: a tap shows the keys, to stay, or folds them.
    pub(crate) fn key(&self, down: bool, now: Instant) {
        let was = self.down.replace(down.then_some(now));
        if !down && was.is_some_and(|t| now.duration_since(t).as_secs_f32() < TAP_S) {
            self.tap();
        }
    }

    pub(crate) fn tap(&self) {
        let now = self.now.borrow();
        if now.is_empty() {
            return;
        }
        // (with any folded all are shown)
        let full = now.iter().all(|n| n.1);
        self.kept.set(!full);
        if full {
            now.iter().for_each(|n| self.read(n.0, FULL_S));
        }
    }
}

/// Whether there is enough of `craft`'s keys to fold: a spectator's last line is a command, and long.
fn folds(craft: Craft, row: &Row) -> bool {
    row.keys.len() > 2 && !matches!(craft, Craft::Spectator { .. })
}

/// Who flies the ship at whose helm `h` is; None where its keys are not these: on the pad, docked, on its way or landing by itself.
fn flown(h: &engine::ship::Helm) -> Option<Craft> {
    if h.mate {
        return Some(Craft::Copilot { up: !crate::shipcheck::stands(h) });
    }
    if let Some(b) = &h.bag {
        return Some(Craft::Airship { turns: b.turned > 0 });
    }
    let free = crate::ways::by_hand(h) && h.leg.is_none() && h.eta <= 0.0;
    free.then_some(if h.steer.is_some() { Craft::ShipByHand } else { Craft::Ship { beside: h.beside.is_some(), high: f64::from(h.high) >= engine::ship::LOW } })
}

/// What is on: the craft one is at the controls of, the shape of a build hammer in hand with its height, and how fast time runs.
struct On {
    craft: Option<Craft>,
    hammer: Option<(Kind, i32)>,
    warp: u64,
    /// The walk goes on by itself, and a crouch by one press.
    ahead: bool,
    low: bool,
}

/// A thing on, or a ship's keys: its name with its colour, and the lines of what to press.
struct Row {
    name: String,
    colour: [f32; 4],
    keys: Vec<String>,
}

/// Each as its name and what to press, the keys by their names in the settings (`guide::keyed`).
fn told(on: &On) -> Vec<Row> {
    let mut out = Vec::new();
    let mut row = |name: String, colour, keys: &[&str]| out.push(Row { name, colour, keys: keys.iter().map(|k| k.to_string()).collect() });
    match on.craft {
        Some(Craft::Ship { beside, high }) => row("Computer keeps it level".into(), hud::CYAN, &[
            if high { "{forward} {left} {right}: push  {back}: brake" } else { "{forward} {left} {back} {right}: move" },
            "{jump}: up  {sprint}: down",
            if beside { "{match_speed}: let go" } else { "{match_speed}: match speed" },
            "{map}: worlds  {manual_flight}: manual",
            "{down}: get out",
        ]),
        Some(Craft::ShipByHand) => row("You fly by hand".into(), hud::CYAN, &[
            "{forward} {left} {back} {right}: turn",
            "{roll_left} {roll_right}: roll",
            "{jump}: burn  {sprint}: gently",
            "{map}: worlds  {match_speed}: match speed",
            "{manual_flight}: back to computer",
            "{down}: get out",
        ]),
        Some(Craft::Airship { turns }) => row("You steer the airship".into(), hud::CYAN, &[
            "{jump}: climb  {sprint}: sink",
            if turns { "{forward} {back}: push  {left} {right}: turn" } else { "The wind takes it along" },
            "{down}: get out",
        ]),
        Some(Craft::Copilot { up: true }) => row("You are the copilot".into(), hud::CYAN, &["{person}: inside or outside", "{place}: engines and damage", "{map}: map", "{down}: get out"]),
        Some(Craft::Copilot { up: false }) => row("You are the copilot".into(), hud::CYAN, &["{person}: inside or outside", "{map}: map", "{down}: get out"]),
        Some(Craft::Rover) => row("You drive".into(), hud::CYAN, &["{forward} {left} {back} {right}: drive", "{jump}: brake", "{dig}: lamps", "{down}: get out"]),
        Some(Craft::Diver) => row("You steer".into(), hud::CYAN, &["{forward} {left} {back} {right}: swim", "{jump}: up  {sprint}: down", "{dig}: lamps, or take", "{down}: get out"]),
        Some(Craft::Beside) => row("You ride along".into(), hud::CYAN, &["{down}: get out"]),
        Some(Craft::Camera) => row("Camera drone".into(), hud::CYAN, &[
            "{forward} {left} {back} {right}: fly",
            "{jump}: up  {down}: down",
            "{sprint}: fast  {dig}: lamp",
            "Wheel: next drone",
            "{blueprints}: blueprints",
            "{hammer}: home  {place}: leave",
        ]),
        Some(Craft::Drone { trip }) => row("Player drone".into(), hud::CYAN, &["{forward} {left} {back} {right}: fly", "{jump}: up  {down}: down", "{sprint}: fast", if trip { "{match_speed}: back to the ship" } else { "{match_speed}: leave it" }]),
        Some(Craft::Telescope) => row("Star telescope".into(), hud::CYAN, &["Wheel: zoom", "{place}: leave"]),
        // (what ends it is the last line, all that a small window may keep: `short`)
        Some(Craft::Spectator { creative }) => row("You only watch".into(), hud::CYAN, &["{jump}: up  {down}: down", "Wheel: faster, slower", if creative { "Play on: {chat}, /playmode creative" } else { "Play on: {chat}, /playmode survival" }]),
        None => {}
    }
    if let Some((kind, high)) = on.hammer {
        let (name, tall) = match kind {
            Kind::Box => ("box", String::new()),
            Kind::Cylinder => ("cylinder", format!(", {high} high")),
            Kind::Cone => ("cone", format!(", {high} high")),
        };
        row(format!("Build hammer: {name}{tall}"), AMBER, &["{shape}: shape  {hammer}: put it away"]);
    }
    if on.ahead {
        row("Auto-run".into(), AMBER, &["{auto_run}: stop"]);
    }
    if on.low {
        row("Crouched".into(), AMBER, &["{down}: stand up"]);
    }
    if on.warp > 1 {
        row(format!("Time runs {}x as fast", on.warp), AMBER, &["{warp_down}: slower"]);
    }
    out
}

fn size(rows: &[Row]) -> (f32, f32) {
    let w = rows.iter().flat_map(|r| r.keys.iter().chain([&r.name])).map(|s| hud::text_width(s)).fold(0.0, f32::max) + 28.0;
    (w, rows.iter().map(|r| (1 + r.keys.len()) as f32 * LINE + 6.0).sum::<f32>() + 8.0)
}

/// Where a list of `(w, h)` begins on a `screen`: under the minimap's place; clear of the ship's checklist, which goes from `list.0` to `list.1` (0: none),
/// in the corner the minimap leaves (`map`: it shows) or else under it. (The overlays' pane stands under this one.)
fn place((w, h): (f32, f32), (sw, _): (f32, f32), (list, foot): (f32, f32), map: bool) -> (f32, f32) {
    if foot > 0.0 {
        return (LEFT, if !map && LEFT + w < sw / 2.0 - crate::minimap::COMPASS && 12.0 + h <= list { 12.0 } else { foot + 8.0 });
    }
    (LEFT, TOP)
}

fn draw(p: &mut Paint, (x, top): (f32, f32), rows: &[Row]) {
    let (w, h) = size(rows);
    hud::glass(p, x, top, w, h);
    p.rect(x, top, 4.0, h, rows.first().map_or(AMBER, |r| r.colour), 0);
    let mut y = top + 8.0;
    for r in rows {
        p.text(x + 16.0, y, &r.name, r.colour);
        for k in &r.keys {
            y += LINE;
            p.text(x + 16.0, y, k, [0.85, 0.9, 0.95, 1.0]);
        }
        y += LINE + 6.0;
    }
}

/// Left, top, right and foot on the screen, px.
pub(crate) type Edges = [f32; 4];

/// The edges of all that is drawn on `p`; None of nothing.
pub(crate) fn bounds(p: &Paint) -> Option<Edges> {
    p.out.iter().map(|r| [(r.xy[0] + 1.0) / 2.0 * p.w, (1.0 - r.xy[3]) / 2.0 * p.h, (r.xy[2] + 1.0) / 2.0 * p.w, (1.0 - r.xy[1]) / 2.0 * p.h]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

pub(crate) fn on(a: Edges, b: Edges) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// What the keys of a craft keep off.
struct Off {
    /// Where the cards or the chat begin, px from the top.
    under: f32,
    /// The panel of what ails the ship: they go under it.
    ails: Option<Edges>,
    /// The crosshair, the ball of who flies by hand, a diver's gauge.
    rest: Vec<Edges>,
}

/// Where a craft's keys, a list of `all`, stand that would begin `at`: there, or under what ails the ship. None: there is no room for them.
fn room(all: (f32, f32), at: (f32, f32), off: &Off) -> Option<(f32, f32)> {
    let edges = |y: f32| [at.0, y, at.0 + all.0, y + all.1];
    let y = off.ails.filter(|a| on(edges(at.1), *a)).map_or(at.1, |a| a[3] + 8.0);
    (y + all.1 <= off.under && !off.rest.iter().any(|b| on(edges(y), *b))).then_some((at.0, y))
}

/// A craft's list where there is no room for all of it: how one leaves it, the last of its keys.
fn short(rows: &mut [Row]) {
    let keys = &mut rows[0].keys;
    keys.drain(..keys.len() - 1);
}

/// The keys' line that shows or folds the rest, by the guide's `key`.
fn more(rows: &mut [Row], key: &str, full: bool) {
    rows[0].keys.push(rest(key, full));
}

pub(crate) fn rest(key: &str, full: bool) -> String {
    format!("{key}: {}", if full { "fewer keys" } else { "all keys" })
}

/// The rows with the keys named as they are bound.
fn named(on: &On, s: &crate::settings::Settings) -> Vec<Row> {
    told(on).into_iter().map(|r| Row { keys: r.keys.iter().map(|k| keyed(k, s)).collect(), ..r }).collect()
}

impl App {
    /// Not in a menu, beside F3's numbers or an open chat; the hammer only where its keys are its own, and time not while asleep, when the
    /// hours pass by themselves (who is awake while the others sleep sees it for those seconds: the server does not say why time runs).
    /// `under` and `ails`: what a craft's keys keep off (`Off`). Where the list ends, px from the top; 0: nothing is on.
    pub(crate) fn modes_draw(&self, p: &mut Paint, under: f32, ails: Option<Edges>) -> f32 {
        if self.menu.is_some() || self.f3 || self.typing.is_some() {
            return 0.0;
        }
        let own = !self.spectator && self.drone.is_none() && self.avatar.is_none() && self.helm.is_none() && self.rover_in().is_none();
        let warp = self.clock.filter(|_| self.lies().is_none()).map_or(1, |c| c.1 as u64);
        let hammer = (self.hammer && own).then_some((self.tool.kind, self.tool.height));
        let craft = if self.mount.is_some() {
            Some(Craft::Telescope)
        } else if self.drone.is_some() {
            // (a blueprint in hand has the buttons, and its own panel tells them)
            (!self.blue.busy()).then_some(Craft::Camera)
        } else if self.avatar.is_some() {
            Some(Craft::Drone { trip: self.crosses() })
        } else if let Some((_, seat)) = self.rover_in() {
            Some(if seat > 0 { Craft::Beside } else if self.dives() { Craft::Diver } else { Craft::Rover })
        } else if self.watched_id().is_some() {
            // (through another player's eyes: a film, which no key moves)
            None
        } else if self.spectator {
            Some(Craft::Spectator { creative: self.creative })
        } else {
            self.helm.as_ref().and_then(flown)
        };
        let mut rows = named(&On { craft, hammer, warp, ahead: self.strides.ahead, low: self.strides.low }, &self.settings);
        let screen = (p.w, p.h);
        let at = |rows: &[Row]| place(size(rows), screen, (self.liftoff.top.get(), self.liftoff.foot.get()), self.corner_taken());
        let mut stands = None;
        if craft.is_some() {
            let mut rest = vec![[p.w / 2.0 - 24.0, p.h / 2.0 - 24.0, p.w / 2.0 + 24.0, p.h / 2.0 + 24.0]];
            rest.extend(self.steers().then(|| crate::ball::edges(p.w, p.h)));
            rest.extend((craft == Some(Craft::Diver)).then(|| crate::rovers::gauge(p.w, p.h)));
            let off = Off { under, ails, rest };
            // in full while they are read or kept so, else folded, else, with no room for that, how one leaves alone (`short`)
            let key = self.guide_key_only().filter(|_| craft.is_some_and(|c| folds(c, &rows[0])));
            let full = craft.filter(|_| key.is_some()).is_none_or(|c| self.keys_shown.full(c));
            let all = rows[0].keys.clone();
            if full {
                if let Some(k) = key.as_ref().filter(|_| self.keys_shown.kept.get()) {
                    more(&mut rows, k, true);
                }
                stands = room(size(&rows), at(&rows), &off);
                if stands.is_some() && key.is_some() {
                    craft.into_iter().for_each(|c| self.keys_shown.stood(c, Instant::now()));
                }
            }
            for key in [key.as_ref(), None] {
                if stands.is_none() {
                    rows[0].keys = all.clone();
                    short(&mut rows);
                    if let Some(k) = key {
                        more(&mut rows, k, false);
                    }
                    stands = room(size(&rows), at(&rows), &off);
                }
            }
            if stands.is_none() {
                rows.remove(0);
            }
        }
        if rows.is_empty() {
            return 0.0;
        }
        let at = stands.unwrap_or_else(|| at(&rows));
        draw(p, at, &rows);
        at.1 + size(&rows).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn what_is_on_is_named_with_the_key_that_ends_it() {
        let s = Settings::default();
        let say = |hammer, warp| named(&On { craft: None, hammer, warp, ahead: false, low: false }, &s).into_iter().map(|r| format!("{} | {}", r.name, r.keys.join(" | "))).collect::<Vec<_>>();
        assert!(say(None, 1).is_empty());
        assert_eq!(say(Some((Kind::Box, 5)), 1), ["Build hammer: box | B: shape  H: put it away"]);
        assert_eq!(say(Some((Kind::Cone, 5)), 10), ["Build hammer: cone, 5 high | B: shape  H: put it away", "Time runs 10x as fast | Comma: slower"]);
        let walks = named(&On { craft: None, hammer: None, warp: 1, ahead: true, low: true }, &s);
        assert_eq!(walks.iter().map(|r| format!("{} | {}", r.name, r.keys.join(" | "))).collect::<Vec<_>>(), ["Auto-run | R: stop", "Crouched | Shift: stand up"]);
    }

    /// At a helm the keys are those of who flies, and there are none where the ship goes by itself.
    #[test]
    fn a_pilot_reads_the_keys_that_fly() {
        let s = Settings::default();
        let say = |ship| named(&On { craft: Some(ship), hammer: None, warp: 1, ahead: false, low: false }, &s).remove(0).keys;
        assert_eq!(say(Craft::ShipByHand), ["W A S D: turn", "Q E: roll", "Space: burn  Ctrl: gently", "M: worlds  X: match speed", "Y: back to computer", "Shift: get out"]);
        assert_eq!(say(Craft::Ship { beside: false, high: false }), ["W A S D: move", "Space: up  Ctrl: down", "X: match speed", "M: worlds  Y: manual", "Shift: get out"]);
        assert_eq!(say(Craft::Ship { beside: true, high: false })[2], "X: let go");
        assert_eq!(say(Craft::Ship { beside: false, high: true })[0], "W A D: push  S: brake");
        assert_eq!(say(Craft::Airship { turns: true }), ["Space: climb  Ctrl: sink", "W S: push  A D: turn", "Shift: get out"]);
        assert_eq!(say(Craft::Airship { turns: false })[1], "The wind takes it along");
        assert_eq!(say(Craft::Rover), ["W A S D: drive", "Space: brake", "Left click: lamps", "Shift: get out"]);
        assert_eq!(say(Craft::Diver)[1..3], ["Space: up  Ctrl: down", "Left click: lamps, or take"]);
        assert_eq!(say(Craft::Beside), ["Shift: get out"]);
        assert_eq!(say(Craft::Camera)[5], "H: home  Right click: leave");
        assert_eq!(say(Craft::Drone { trip: false })[3], "X: leave it");
        assert_eq!(say(Craft::Telescope), ["Wheel: zoom", "Right click: leave"]);
        assert_eq!(say(Craft::Spectator { creative: false }), ["Space: up  Shift: down", "Wheel: faster, slower", "Play on: T, /playmode survival"]);
        use crate::ways::tests::helm;
        use engine::ship::{Helm, Leg, Pad};
        assert_eq!(flown(&helm()), Some(Craft::Ship { beside: false, high: false }));
        assert_eq!(flown(&Helm { high: 2000.0, beside: Some(engine::ship::Beside::Ground), ..helm() }), Some(Craft::Ship { beside: true, high: true }));
        assert_eq!(flown(&Helm { steer: Some(Default::default()), ..helm() }), Some(Craft::ShipByHand));
        assert_eq!(flown(&Helm { mate: true, steer: Some(Default::default()), ..helm() }), Some(Craft::Copilot { up: true }));
        assert_eq!(flown(&Helm { mate: true, pad: engine::ship::Pad::Stands, ..helm() }), Some(Craft::Copilot { up: false }), "its picture stands there anyway");
        let bag = engine::airship::Reading { full: 80, hydrogen: false, left: Some(600.0), leaks: false, props: 2, turned: 2, ground: 0.0 };
        assert_eq!(flown(&Helm { bag: Some(bag), landing: true, ..helm() }), Some(Craft::Airship { turns: true }));
        assert_eq!(flown(&Helm { bag: Some(engine::airship::Reading { turned: 0, ..bag }), ..helm() }), Some(Craft::Airship { turns: false }));
        for h in [Helm { pad: Pad::Stands, ..helm() }, Helm { to: Some(1), ..helm() }, Helm { landing: true, ..helm() }, Helm { leg: Some(Leg::Rise), ..helm() }, Helm { eta: 60.0, ..helm() }, Helm { dock: engine::ship::Dock::Full, ..helm() }] {
            assert_eq!(flown(&h), None, "{h:?}");
        }
    }

    /// At a craft's controls every key stands for a while, the time it can be read; then how one leaves and the key for the rest. That key
    /// shows them to stay, and folds them.
    #[test]
    fn a_crafts_keys_fold_and_come_back() {
        let (k, t) = (Keys::default(), Instant::now());
        let at = |s: f32| t + std::time::Duration::from_secs_f32(s);
        // ten frames a second from `a` to `b`, as `modes_draw` does it
        let fly = |c: Craft, a: f32, b: f32| (0..((b - a) * 10.0) as i32).map(|i| at(a + i as f32 / 10.0)).fold(false, |_, now| {
            k.frame();
            let full = k.full(c);
            if full {
                k.stood(c, now);
            }
            full
        });
        let ship = Craft::Ship { beside: false, high: false };
        assert!(fly(ship, 0.0, 10.0));
        // on the map for a minute: not read there
        assert!(fly(Craft::Ship { beside: true, high: true }, 70.0, 79.0) && !fly(ship, 79.0, 84.0));
        // other keys are read anew, once
        assert!(fly(Craft::ShipByHand, 84.0, 90.0) && !fly(ship, 90.0, 91.0));
        // the key: held, it is the guide's; tapped, it folds them, shows them again, in the next craft too, and folds them
        let tap = |s: f32, held: f32| (k.key(true, at(s)), k.key(false, at(s + held)));
        k.frame();
        k.full(Craft::ShipByHand);
        tap(91.0, 1.0);
        assert!(k.full(Craft::ShipByHand));
        tap(93.0, 0.1);
        assert!(!k.full(Craft::ShipByHand));
        tap(94.0, 0.1);
        assert!(fly(Craft::ShipByHand, 95.0, 200.0) && fly(Craft::Rover, 200.0, 300.0));
        tap(300.0, 0.1);
        assert!(!k.full(Craft::Rover) && !k.full(Craft::ShipByHand) && k.full(Craft::Diver));
        k.frame();
        tap(301.0, 0.1);
        assert!(!k.full(Craft::Rover), "on foot the tap does nothing");
        // two at once, a drone's and a blueprint's: each is read, and one tap shows both, the next folds both
        for i in 0..100 {
            k.frame();
            [Of::from(Craft::Beside), Of::Print].map(|o| k.full(o).then(|| k.stood(o, at(400.0 + i as f32 / 10.0))));
        }
        let read = |o: Of| k.seen.borrow().iter().find(|s| s.0 == o).unwrap().1;
        assert!((read(Of::Print) - 10.0).abs() < 1.0 && read(Of::Print) == read(Craft::Beside.into()));
        for (first, then) in [(false, true), (true, false)] {
            k.frame();
            assert_eq!([k.full(Craft::Rover), k.full(Of::Print)], [first, true]);
            tap(500.0, 0.1);
            k.frame();
            assert_eq!([k.full(Craft::Rover), k.full(Of::Print)], [then; 2]);
        }
        for (c, some) in [(ship, true), (Craft::Rover, true), (Craft::Camera, true), (Craft::Telescope, false), (Craft::Spectator { creative: true }, false)] {
            assert_eq!(folds(c, &named(&On { craft: Some(c), hammer: None, warp: 1, ahead: false, low: false }, &Settings::default())[0]), some, "{c:?}");
        }
    }

    /// The keys stand clear of the pilot's strip over them and of the ball beside them, with faster time under them too.
    #[test]
    fn a_pilots_keys_run_over_nothing() {
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            for ship in [Craft::ShipByHand, Craft::Ship { beside: false, high: false }, Craft::Airship { turns: true }, Craft::Copilot { up: true }, Craft::Copilot { up: false }, Craft::Rover, Craft::Diver, Craft::Camera, Craft::Drone { trip: true }, Craft::Telescope, Craft::Spectator { creative: true }] {
                let rows = named(&On { craft: Some(ship), hammer: None, warp: 100, ahead: false, low: false }, &Settings::default());
                let (wide, tall) = size(&rows);
                let (x, y) = place((wide, tall), (w, h), (0.0, 0.0), false);
                assert!(y >= crate::ways::UNDER_STRIP, "{w} x {h}: on the strip");
                // (nothing told there is room for all of it, beside the crosshair and what the craft has there itself)
                let mut rest = vec![[w / 2.0 - 24.0, h / 2.0 - 24.0, w / 2.0 + 24.0, h / 2.0 + 24.0]];
                if ship == Craft::ShipByHand {
                    rest.push(crate::ball::edges(w, h));
                }
                let mut off = Off { under: h - hud::CHAT_FOOT, ails: None, rest };
                assert_eq!(room((wide, tall), (x, y), &off), Some((x, y)), "{w} x {h}: {ship:?}");
                // (kept in full, and folded, with the key that does so: a key that shows them must not take them away)
                for full in [true, false] {
                    let mut with = named(&On { craft: Some(ship), hammer: None, warp: 100, ahead: false, low: false }, &Settings::default());
                    if folds(ship, &with[0]) {
                        if !full {
                            short(&mut with);
                        }
                        more(&mut with, "G", full);
                        assert_eq!(room(size(&with), (x, y), &off), Some((x, y)), "{w} x {h}: {ship:?}, {full}");
                    }
                }
                // a leak told in the middle: under it, or in short
                let mut few = named(&On { craft: Some(ship), hammer: None, warp: 1, ahead: false, low: false }, &Settings::default());
                short(&mut few);
                assert_eq!(few[0].keys.len(), 1);
                let ails = [w / 2.0 - 336.0, crate::ways::UNDER_STRIP, w / 2.0 + 336.0, crate::ways::UNDER_STRIP + 60.0];
                off.ails = Some(ails);
                let said = [(wide, tall), size(&few)].into_iter().find_map(|all| Some((all, room(all, (x, y), &off)?)));
                let (all, at) = said.unwrap_or_else(|| panic!("{w} x {h}: {ship:?} says nothing beside a leak"));
                assert!(!on([at.0, at.1, at.0 + all.0, at.1 + all.1], ails), "{w} x {h}: {ship:?} on the leak");
                // a diver's gauge
                off.ails = None;
                off.rest.push(crate::rovers::gauge(w, h));
                assert!(ship != Craft::Diver || [(wide, tall), size(&few)].into_iter().any(|all| room(all, (x, y), &off).is_some()), "{w} x {h}: {ship:?} beside the gauge");
                // cards up to the list leave no room
                assert_eq!(room((wide, tall), (x, y), &Off { under: y + tall - 1.0, ails: None, rest: Vec::new() }), None);
            }
        }
    }

    /// Whole on every screen; clear of a ship's checklist, and the compass.
    #[test]
    fn it_fits_and_runs_over_nothing() {
        let rows = named(&On { craft: None, hammer: Some((Kind::Cylinder, 32)), warp: 10_000, ahead: false, low: false }, &Settings::default());
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            for rows in [&rows[..], &rows[1..]] {
                let all = size(rows);
                // (a pilot's checklist, short and long, and that of a craft that cannot fly, under the minimap)
                for (list, foot, map) in [(0.0, 0.0, true), (176.0, 250.0, false), (((h - 328.0) * 0.45).clamp(16.0, 176.0), 328.0 + ((h - 328.0) * 0.45).clamp(16.0, 176.0), false), (TOP, TOP + 200.0, true)] {
                    let (x, y) = place(all, (w, h), (list, foot), map);
                    let mut p = Paint::new(w, h);
                    draw(&mut p, (x, y), rows);
                    assert!(p.out.iter().filter(|r| r.glyph != 0).all(|r| r.xy.iter().all(|v| (-1.0..=1.0).contains(v))), "{w} x {h}");
                    assert!(foot == 0.0 || y >= foot || y + all.1 <= list, "{w} x {h}: on the checklist, {y}");
                    assert!(!map || y >= 200.0, "{w} x {h}: on the minimap");
                    assert!(y >= 60.0 || x + all.0 <= w / 2.0 - crate::minimap::COMPASS, "{w} x {h}: on the compass");
                }
            }
        }
    }
}
