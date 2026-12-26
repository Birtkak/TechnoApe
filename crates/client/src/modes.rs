//! What a key has switched on and left on: named at the left under the minimap for as long as it is on, with the key that ends it
//! (docs/design/telling.md). One press by accident changes how the game answers, and the card that said so is gone in seconds. Over it, at a ship's helm, the keys that fly it, which change with who flies: its strip has only what matters now.
use crate::app::App;
use crate::guide::keyed;
use crate::hud::{self, Paint, LINE};
use engine::edit::Kind;

const LEFT: f32 = 12.0;
/// Its top: under the minimap, there or not, so it does not jump.
const TOP: f32 = 202.0;
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];

/// Who flies the ship one sits at the helm of, off the ground and on no trip: its computer after the walk keys (`beside`: kept still beside
/// something; `high`: over `ship::LOW`, where it holds no speed and back brakes), or the pilot, who turns it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Flown {
    Computer { beside: bool, high: bool },
    Hand,
}

/// Who flies the ship at whose helm `h` is; None where its keys are not these: on the pad, docked, on its way or landing by itself, an airship.
fn flown(h: &engine::ship::Helm) -> Option<Flown> {
    let free = crate::ways::by_hand(h) && h.leg.is_none() && h.eta <= 0.0 && h.bag.is_none();
    free.then_some(if h.steer.is_some() { Flown::Hand } else { Flown::Computer { beside: h.beside.is_some(), high: f64::from(h.high) >= engine::ship::LOW } })
}

/// What is on: who flies the ship, the shape of a build hammer in hand with its height, and how fast time runs.
struct On {
    ship: Option<Flown>,
    hammer: Option<(Kind, i32)>,
    warp: u64,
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
    match on.ship {
        Some(Flown::Computer { beside, high }) => row("Computer keeps it level".into(), hud::CYAN, &[
            if high { "{forward} {left} {right}: push  {back}: brake" } else { "{forward} {left} {back} {right}: move" },
            "{jump}: up  {sprint}: down",
            if beside { "{match_speed}: let go  {down}: get out" } else { "{match_speed}: match speed  {down}: get out" },
            "{map}: worlds  {manual_flight}: manual",
        ]),
        Some(Flown::Hand) => row("You fly by hand".into(), hud::CYAN, &[
            "{forward} {left} {back} {right}: turn",
            "{roll_left} {roll_right}: roll  {down}: get out",
            "{jump}: burn  {sprint}: gently",
            "{map}: worlds  {match_speed}: match speed",
            "{manual_flight}: back to computer",
        ]),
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
    if on.warp > 1 {
        row(format!("Time runs {}x as fast", on.warp), AMBER, &["{warp_down}: slower"]);
    }
    out
}

fn size(rows: &[Row]) -> (f32, f32) {
    let w = rows.iter().flat_map(|r| r.keys.iter().chain([&r.name])).map(|s| hud::text_width(s)).fold(0.0, f32::max) + 28.0;
    (w, rows.iter().map(|r| (1 + r.keys.len()) as f32 * LINE + 6.0).sum::<f32>() + 8.0)
}

/// Where a list of `(w, h)` begins on a `screen`: under the minimap's place; clear of the ship's checklist, which ends at `foot` (0: none),
/// in the corner the minimap leaves (`map`: it shows) or else under it; and beside the gas overlay's legend where that begins (`legend`) higher.
fn place((w, h): (f32, f32), (sw, sh): (f32, f32), foot: f32, map: bool, legend: Option<f32>) -> (f32, f32) {
    if foot > 0.0 {
        // (the checklist stands with 0.45 of the room left over it, `liftoff::list`)
        let list = foot - (foot - 0.45 * sh) / 0.55;
        return (LEFT, if !map && LEFT + w < sw / 2.0 - crate::minimap::COMPASS && 12.0 + h <= list { 12.0 } else { foot + 8.0 });
    }
    (if legend.is_some_and(|y| TOP + h > y) { LEFT + hud::GAS_LEGEND_W + 8.0 } else { LEFT }, TOP)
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

/// Half as wide as the panel of what ails a ship gets (`hud::danger`).
const DANGER: f32 = 340.0;

/// Whether a pilot's keys, a list of `all`, have room on a view `sw` wide: over the cards and the chat, which begin at `under`, and beside what
/// ails the ship where that is told (`ails`). They matter more, and are gone sooner.
fn has_room(all: (f32, f32), sw: f32, under: f32, ails: bool) -> bool {
    TOP + all.1 <= under && !(ails && LEFT + all.0 > sw / 2.0 - DANGER)
}

/// The rows with the keys named as they are bound.
fn named(on: &On, s: &crate::settings::Settings) -> Vec<Row> {
    told(on).into_iter().map(|r| Row { keys: r.keys.iter().map(|k| keyed(k, s)).collect(), ..r }).collect()
}

impl App {
    /// Not in a menu, beside F3's numbers or an open chat; the hammer only where its keys are its own, and time not while asleep, when the
    /// hours pass by themselves (who is awake while the others sleep sees it for those seconds: the server does not say why time runs).
    /// `under`: where the cards or the chat begin, for the pilot's keys. Where the list ends, px from the top; 0: nothing is on.
    pub(crate) fn modes_draw(&self, p: &mut Paint, under: f32) -> f32 {
        if self.menu.is_some() || self.f3 || self.typing.is_some() {
            return 0.0;
        }
        let own = self.drone.is_none() && self.avatar.is_none() && self.helm.is_none() && self.rover_in().is_none();
        let warp = self.clock.filter(|_| self.lies().is_none()).map_or(1, |c| c.1 as u64);
        let hammer = (self.hammer && own).then_some((self.tool.kind, self.tool.height));
        let mut rows = named(&On { ship: self.helm.as_ref().and_then(flown), hammer, warp }, &self.settings);
        if self.helm.is_some() && !has_room(size(&rows), p.w, under, self.danger.is_some()) {
            rows = named(&On { ship: None, hammer, warp }, &self.settings);
        }
        if rows.is_empty() {
            return 0.0;
        }
        let all = size(&rows);
        let at = place(all, (p.w, p.h), self.liftoff.foot.get(), self.minimap().is_some(), self.gas_view.then(|| hud::gas_legend_top(p.h)));
        draw(p, at, &rows);
        at.1 + all.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn what_is_on_is_named_with_the_key_that_ends_it() {
        let s = Settings::default();
        let say = |hammer, warp| named(&On { ship: None, hammer, warp }, &s).into_iter().map(|r| format!("{} | {}", r.name, r.keys.join(" | "))).collect::<Vec<_>>();
        assert!(say(None, 1).is_empty());
        assert_eq!(say(Some((Kind::Box, 5)), 1), ["Build hammer: box | B: shape  H: put it away"]);
        assert_eq!(say(Some((Kind::Cone, 5)), 10), ["Build hammer: cone, 5 high | B: shape  H: put it away", "Time runs 10x as fast | Comma: slower"]);
    }

    /// At a helm the keys are those of who flies, and there are none where the ship goes by itself.
    #[test]
    fn a_pilot_reads_the_keys_that_fly() {
        let s = Settings::default();
        let say = |ship| named(&On { ship: Some(ship), hammer: None, warp: 1 }, &s).remove(0).keys;
        assert_eq!(say(Flown::Hand), ["W A S D: turn", "Q E: roll  Shift: get out", "Space: burn  Ctrl: gently", "M: worlds  X: match speed", "Y: back to computer"]);
        assert_eq!(say(Flown::Computer { beside: false, high: false }), ["W A S D: move", "Space: up  Ctrl: down", "X: match speed  Shift: get out", "M: worlds  Y: manual"]);
        assert_eq!(say(Flown::Computer { beside: true, high: false })[2], "X: let go  Shift: get out");
        assert_eq!(say(Flown::Computer { beside: false, high: true })[0], "W A D: push  S: brake");
        use crate::ways::tests::helm;
        use engine::ship::{Helm, Leg, Pad};
        assert_eq!(flown(&helm()), Some(Flown::Computer { beside: false, high: false }));
        assert_eq!(flown(&Helm { high: 2000.0, beside: Some(engine::ship::Beside::Ground), ..helm() }), Some(Flown::Computer { beside: true, high: true }));
        assert_eq!(flown(&Helm { steer: Some(Default::default()), ..helm() }), Some(Flown::Hand));
        for h in [Helm { pad: Pad::Stands, ..helm() }, Helm { to: Some(1), ..helm() }, Helm { landing: true, ..helm() }, Helm { leg: Some(Leg::Rise), ..helm() }, Helm { eta: 60.0, ..helm() }, Helm { dock: engine::ship::Dock::Full, ..helm() }] {
            assert_eq!(flown(&h), None, "{h:?}");
        }
    }

    /// The keys stand clear of the pilot's strip over them and of the ball beside them, with faster time under them too.
    #[test]
    fn a_pilots_keys_run_over_nothing() {
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            for ship in [Flown::Hand, Flown::Computer { beside: false, high: false }] {
                let rows = named(&On { ship: Some(ship), hammer: None, warp: 100 }, &Settings::default());
                let (wide, tall) = size(&rows);
                let (x, y) = place((wide, tall), (w, h), 0.0, false, None);
                assert!(y >= crate::ways::UNDER_STRIP, "{w} x {h}: on the strip");
                // (nothing told: there is room at every size; three cards or a leak on a small one take it)
                assert!(has_room((wide, tall), w, h - hud::CHAT_FOOT, false), "{w} x {h}: no room at all");
                assert!(!has_room((wide, tall), w, TOP + tall - 1.0, false) && (w > 1300.0 || !has_room((wide, tall), w, h, true)), "{w} x {h}");
                assert!(ship != Flown::Hand || crate::ball::clear(w, h, x + wide, y + tall), "{w} x {h}: on the ball: {}, {}", x + wide, y + tall);
            }
        }
    }

    /// Whole on every screen; clear of a ship's checklist, the compass and the gas overlay's legend.
    #[test]
    fn it_fits_and_runs_over_nothing() {
        let rows = named(&On { ship: None, hammer: Some((Kind::Cylinder, 32)), warp: 10_000 }, &Settings::default());
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            for rows in [&rows[..], &rows[1..]] {
                let all = size(rows);
                // (the checklist as eight checks have it)
                let list = ((h - 328.0) * 0.45).max(16.0);
                for (foot, map, legend) in [(0.0, true, None), (0.0, true, Some(hud::gas_legend_top(h))), (list + 328.0, false, None), (list + 328.0, true, None)] {
                    let (x, y) = place(all, (w, h), foot, map, legend);
                    let mut p = Paint::new(w, h);
                    draw(&mut p, (x, y), rows);
                    assert!(p.out.iter().filter(|r| r.glyph != 0).all(|r| r.xy.iter().all(|v| (-1.0..=1.0).contains(v))), "{w} x {h}");
                    assert!(foot == 0.0 || y >= foot || y + all.1 <= list, "{w} x {h}: on the checklist, {y}");
                    assert!(!map || y >= 200.0, "{w} x {h}: on the minimap");
                    assert!(y >= 60.0 || x + all.0 <= w / 2.0 - crate::minimap::COMPASS, "{w} x {h}: on the compass");
                    assert!(legend.is_none_or(|t| y + all.1 <= t || x >= LEFT + hud::GAS_LEGEND_W), "{w} x {h}: on the legend");
                }
            }
        }
    }
}
