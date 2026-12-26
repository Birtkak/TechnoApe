//! Titan's floods (`engine::floods`) as a player sees them: the valleys' marks on the map and the name of the ground in one. All from the map
//! and the clock, as `vents`; the liquid itself is the lakes' (shader_water.wgsl), its rain `engine::methane`'s.
use crate::app::App;
use crate::hud;
use engine::floods::Phase;
use glam::DVec3;

/// The colour of a valley's marks.
const BLUE: [f32; 3] = [0.35, 0.72, 1.0];

impl App {
    /// What the ground's tag says on a flood valley's ground, None off it.
    pub(crate) fn flood_ground(&self) -> Option<String> {
        let (b, k) = self.world.valley_at(self.me.pos)?;
        Some(match self.world.flood_now(b, k)?.phase(self.world.time) {
            Phase::Gathers => "flood valley: a storm gathers".into(),
            Phase::Rises => "flood valley: the river rises".into(),
            Phase::Stands => "flood valley: flooded".into(),
            Phase::Drains => "flood valley: draining".into(),
            _ => dry(self.world.flood_in(b, k)?),
        })
    }

    /// The flood valleys of the body the map looks at: dots along the edge of the ground each may reach, brighter while it floods, and its name
    /// where there is room.
    pub(crate) fn floods_draw(&self, p: &mut hud::Paint, at: &dyn Fn(DVec3) -> Option<(f32, f32)>) {
        let g = &self.globe;
        let (b, r) = (g.body, self.world.bodies[g.body].radius);
        for (k, v) in self.world.valleys(b).iter().enumerate() {
            let Some(f) = self.world.flood_now(b, k) else { continue };
            let now = f.phase(self.world.time);
            let awake = !matches!(now, Phase::Quiet | Phase::Over);
            let a = if awake { 0.6 + 0.4 * (self.start.elapsed().as_secs_f32() * 4.0).sin() } else { 0.8 };
            let px = (v.reach * g.view.r / r) as f32;
            // (from far off a few dots do)
            for d in v.edge.iter().step_by(thin(v.edge.len(), px)) {
                if let Some((x, y)) = at(*d * r) {
                    p.rect(x.round() - 1.0, y.round() - 1.0, 2.0, 2.0, [BLUE[0], BLUE[1], BLUE[2], a], 0);
                }
            }
            if let Some((x, y)) = at(v.mid * r).filter(|_| awake || px > 40.0) {
                let name = match now {
                    Phase::Gathers => format!("floods in {:.0} s", f.start - self.world.time),
                    Phase::Rises | Phase::Stands => "flooded".into(),
                    Phase::Drains => "draining".into(),
                    _ => self.world.flood_in(b, k).map_or("flood valley".into(), dry),
                };
                p.text_px(x + 6.0, y - 6.0, &name, [BLUE[0] + 0.2, BLUE[1] + 0.1, BLUE[2], 0.95], hud::SMALL);
            }
        }
    }
}

/// A valley at rest: when it floods next.
fn dry(secs: f64) -> String {
    format!("flood valley, floods in {}", engine::notice::wait(secs))
}

/// Every how many of a valley's `n` dots one is drawn where it is `px` pixels wide: about one each three pixels of its outline.
fn thin(n: usize, px: f32) -> usize {
    (n as f32 / (px * 2.0).max(6.0)).ceil().max(1.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_far_valley_is_a_few_dots() {
        assert_eq!((thin(200, 1.0), thin(200, 300.0), thin(0, 5.0)), (34, 1, 1));
    }
}
