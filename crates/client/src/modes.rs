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
        out.push((format!("Time runs {} times as fast", on.warp), "{warp_down}: slower".to_string()));
    }
    out
}

/// `x`: where it begins.
fn draw(p: &mut Paint, x: f32, rows: &[(String, String)]) {
    if rows.is_empty() {
        return;
    }
    let w = rows.iter().flat_map(|r| [&r.0, &r.1]).map(|s| hud::text_width(s)).fold(0.0, f32::max) + 28.0;
    let h = rows.len() as f32 * (2.0 * LINE + 6.0) + 8.0;
    hud::glass(p, x, TOP, w, h);
    p.rect(x, TOP, 4.0, h, AMBER, 0);
    let mut y = TOP + 8.0;
    for (name, how) in rows {
        p.text(x + 16.0, y, name, AMBER);
        p.text(x + 16.0, y + LINE, how, [0.85, 0.9, 0.95, 1.0]);
        y += 2.0 * LINE + 6.0;
    }
}

impl App {
    /// Not in a menu, beside F3's numbers or an open chat; and not asleep, when the hours pass by themselves.
    pub(crate) fn modes_draw(&self, p: &mut Paint) {
        if self.menu.is_some() || self.f3 || self.typing.is_some() {
            return;
        }
        let warp = self.clock.filter(|_| self.lies().is_none()).map_or(1, |c| c.1 as u64);
        let rows = told(&On { hammer: self.hammer.then_some((self.tool.kind, self.tool.height)), warp });
        // (beside the gas overlay's legend, which reaches up to it on a low screen)
        let x = if self.gas_view { LEFT + hud::GAS_LEGEND_W + 8.0 } else { LEFT };
        draw(p, x, &rows.into_iter().map(|(name, how)| (name, keyed(&how, &self.settings))).collect::<Vec<_>>());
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
        assert_eq!(say(Some((Kind::Cone, 5)), 10), ["Build hammer: cone, 5 high | B: shape  H: put it away", "Time runs 10 times as fast | Comma: slower"]);
    }

    /// Whole on every screen, beside the gas overlay's legend too.
    #[test]
    fn it_fits_at_the_left() {
        let rows: Vec<_> = told(&On { hammer: Some((Kind::Cylinder, 32)), warp: 10_000 }).into_iter().map(|(n, h)| (n, keyed(&h, &Settings::default()))).collect();
        for (.., w, h) in crate::ui_fit::ui_sizes() {
            let mut p = Paint::new(w, h);
            draw(&mut p, LEFT + hud::GAS_LEGEND_W + 8.0, &rows);
            assert!(!p.out.is_empty() && p.out.iter().filter(|r| r.glyph != 0).all(|r| r.xy.iter().all(|v| (-1.0..=1.0).contains(v))), "{w} x {h}");
        }
    }
}
