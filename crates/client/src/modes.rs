//! What a key has switched on and left on: named at the left under the minimap for as long as it is on, with the key that ends it
//! (docs/design/telling.md). One press by accident changes how the game answers, and the card that said so is gone in seconds.
use crate::app::App;
use crate::guide::keyed;
use crate::hud::{self, Paint, LINE};
use engine::edit::Kind;

const LEFT: f32 = 12.0;
/// Its top: under the minimap, there or not, so it does not jump.
const TOP: f32 = 202.0;
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 1.0];

/// What is on: the shape of a build hammer in hand with its height, and how fast time runs.
struct On {
    hammer: Option<(Kind, i32)>,
    warp: u64,
}

/// Each as its name and what to press, the keys by their names in the settings (`guide::keyed`).
fn told(on: &On) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some((kind, high)) = on.hammer {
        let (name, tall) = match kind {
            Kind::Box => ("box", String::new()),
            Kind::Cylinder => ("cylinder", format!(", {high} high")),
            Kind::Cone => ("cone", format!(", {high} high")),
        };
        out.push((format!("Build hammer: {name}{tall}"), "{shape}: shape  {hammer}: put it away".to_string()));
    }
    if on.warp > 1 {
        out.push((format!("Time runs {}x as fast", on.warp), "{warp_down}: slower".to_string()));
    }
    out
}

fn size(rows: &[(String, String)]) -> (f32, f32) {
    let w = rows.iter().flat_map(|r| [&r.0, &r.1]).map(|s| hud::text_width(s)).fold(0.0, f32::max) + 28.0;
    (w, rows.len() as f32 * (2.0 * LINE + 6.0) + 8.0)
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

fn draw(p: &mut Paint, (x, top): (f32, f32), rows: &[(String, String)]) {
    let (w, h) = size(rows);
    hud::glass(p, x, top, w, h);
    p.rect(x, top, 4.0, h, AMBER, 0);
    let mut y = top + 8.0;
    for (name, how) in rows {
        p.text(x + 16.0, y, name, AMBER);
        p.text(x + 16.0, y + LINE, how, [0.85, 0.9, 0.95, 1.0]);
        y += 2.0 * LINE + 6.0;
    }
}

impl App {
    /// Not in a menu, beside F3's numbers or an open chat; the hammer only where its keys are its own, and time not while asleep, when the
    /// hours pass by themselves (who is awake while the others sleep sees it for those seconds: the server does not say why time runs).
    /// Where the list ends, px from the top; 0: nothing is on.
    pub(crate) fn modes_draw(&self, p: &mut Paint) -> f32 {
        if self.menu.is_some() || self.f3 || self.typing.is_some() {
            return 0.0;
        }
        let own = self.drone.is_none() && self.avatar.is_none() && self.helm.is_none() && self.rover_in().is_none();
        let warp = self.clock.filter(|_| self.lies().is_none()).map_or(1, |c| c.1 as u64);
        let rows: Vec<_> = told(&On { hammer: (self.hammer && own).then_some((self.tool.kind, self.tool.height)), warp }).into_iter().map(|(name, how)| (name, keyed(&how, &self.settings))).collect();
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
        let say = |hammer, warp| told(&On { hammer, warp }).into_iter().map(|(n, h)| format!("{n} | {}", keyed(&h, &s))).collect::<Vec<_>>();
        assert!(say(None, 1).is_empty());
        assert_eq!(say(Some((Kind::Box, 5)), 1), ["Build hammer: box | B: shape  H: put it away"]);
        assert_eq!(say(Some((Kind::Cone, 5)), 10), ["Build hammer: cone, 5 high | B: shape  H: put it away", "Time runs 10x as fast | Comma: slower"]);
    }

    /// Whole on every screen; clear of a ship's checklist, the compass and the gas overlay's legend.
    #[test]
    fn it_fits_and_runs_over_nothing() {
        let rows: Vec<_> = told(&On { hammer: Some((Kind::Cylinder, 32)), warp: 10_000 }).into_iter().map(|(n, h)| (n, keyed(&h, &Settings::default()))).collect();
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
