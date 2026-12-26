//! Crumbs: what flies off food as it is bitten, in the food's own colour (`crumbs *` in data/effects.toml). Presentation only.

use crate::app::App;
use crate::bench::Pose;
use crate::fx::At;
use crate::looks;
use crate::play::EAT_S;
use crate::sprite::Sprite;
use engine::items::ITEMS;
use engine::net::Mover;
use engine::phys;
use glam::DVec3;

/// The effects there are, and the colour each stands for: a food takes the one nearest to its picture.
const ROWS: [(&str, [f32; 3]); 6] = [
    ("crumbs red", [170.0, 34.0, 32.0]),
    ("crumbs orange", [226.0, 120.0, 22.0]),
    ("crumbs yellow", [224.0, 190.0, 50.0]),
    ("crumbs brown", [104.0, 68.0, 36.0]),
    ("crumbs pale", [215.0, 208.0, 195.0]),
    ("crumbs blue", [32.0, 94.0, 169.0]),
];
/// Bites a mouthful, the first once the hand is at the mouth (`play::mouth`), then one with each chew of the sound.
const BITES: u8 = 3;

/// How many bites are taken `since` seconds after the food was lifted.
fn bites(since: f64) -> u8 {
    let (first, chew) = (EAT_S * 0.2, EAT_S * 0.27);
    if since < first { 0 } else { (((since - first) / chew) as u8 + 1).min(BITES) }
}

/// How high the eye of one on its feet is, as its figure stands, crouches or sits on the ground, m.
fn eye_of(state: u8, gesture: u8) -> f64 {
    if state & Mover::CROUCH != 0 {
        phys::EYE - phys::CROUCH_EYE
    } else if gesture & engine::net::gesture::SIT != 0 {
        phys::SEAT_EYE
    } else {
        phys::EYE
    }
}

/// The mouth under an eye `eye` m over `feet`, before a face that looks along `fwd`.
fn mouth(feet: DVec3, fwd: DVec3, up: DVec3, eye: f64) -> DVec3 {
    feet + up * (eye - 0.12) + fwd * 0.3
}

/// The effect for a food by its picture: the colour that most of its pixels are nearest to. Leaves and stalks are green, which none is
/// for: they don't count. Nor do shine, bone and fat for much.
fn row_of(picture: &Sprite) -> &'static str {
    let mut votes = [0u32; ROWS.len()];
    for &(_, _, long, [r, g, b, a]) in &picture.runs {
        if a < 128 || g > r && g > b {
            continue;
        }
        // (its hue, not how the light fell on it: both as if their strongest channel were full)
        let full = |c: [f32; 3]| c.map(|v| v * 255.0 / c[0].max(c[1]).max(c[2]).max(1.0));
        let c = [r, g, b].map(f32::from);
        let far = |to: [f32; 3]| {
            let hue: f32 = full(c).iter().zip(full(to)).map(|(a, b)| (a - b).powi(2)).sum();
            let light = c.iter().sum::<f32>() - to.iter().sum::<f32>();
            hue + 0.05 * light * light
        };
        let k = (0..ROWS.len()).min_by(|a, b| far(ROWS[*a].1).total_cmp(&far(ROWS[*b].1))).unwrap();
        votes[k] += long as u32 * if ROWS[k].0 == "crumbs pale" { 1 } else { 3 };
    }
    ROWS[(0..ROWS.len()).max_by_key(|k| votes[*k]).unwrap()].0
}

impl App {
    /// Food lifted to the mouth: its bites are to come.
    pub(crate) fn crumbs_start(&mut self) {
        let held = self.inv.get(self.slot).copied().flatten().and_then(|s| ITEMS.get(s.item)).filter(|d| d.feeds > 0);
        let row = held.and_then(|d| self.models.picture(&d.name, 0)).map(row_of);
        self.bitten = row.map(|r| (r, 0, self.slot));
    }

    /// Each frame: the crumbs of the bites taken since the last, falling from before the mouth of `eye` as it moves along; none once
    /// dead or with something else in hand.
    pub(crate) fn crumbs(&mut self, eye: &Pose, now: f64) {
        let Some((row, had, slot)) = self.bitten.take() else { return };
        if self.dead.is_some() || slot != self.slot {
            return;
        }
        let n = bites(now - self.ate_at);
        if n > had {
            // (a little to the right, under the food as the hand holds it up)
            let mouth = eye.pos - eye.up * 0.09 + eye.fwd * 0.45 + eye.fwd.cross(eye.up) * 0.07;
            let body = self.world.block_at(mouth).body;
            // (none in a wall the face is against)
            if let Some(at) = At::falling(&self.world, body, mouth - self.world.bodies[body as usize].centre, self.me.vel) {
                self.fx.play_named(row, &at);
            }
        }
        self.bitten = (n < BITES).then_some((row, n, slot));
    }

    /// Player `by` ate an `item` (`Event::Ate`): another one's bites are heard and their crumbs are to come; this player's own were at the click.
    pub(crate) fn ate(&mut self, item: u16, by: u32) {
        if by == self.globe.id {
            return;
        }
        let Some(mouth) = self.mouth_of(by) else { return };
        self.audio.play("eat", Some(mouth.0), 1.0, 1.0, false);
        let row = ITEMS.get(item).and_then(|d| self.models.picture(&d.name, 0)).map(row_of);
        let now = self.start.elapsed().as_secs_f64();
        self.munching.retain(|m| m.0 != by);
        self.munching.extend(row.map(|r| (by, r, 0, now)));
    }

    /// Where another player's mouth is drawn, and how fast it moves; none for one not seen or dead.
    fn mouth_of(&self, id: u32) -> Option<(DVec3, DVec3)> {
        let (s, now) = (self.seen.get(&id).filter(|s| s.hurt < 255)?, std::time::Instant::now());
        let (feet, fwd, _) = s.at(now);
        if let Some((seat, way, up, _)) = self.rover_sits(id) {
            return Some((mouth(seat, way, up, phys::SEAT_EYE), s.vel()));
        }
        let (feet, up) = self.seen_aboard(s, now).map_or_else(|| (feet, self.world.up_at(feet)), |a| (a.0, a.2));
        let berth = self.rests_aboard(feet);
        let lies = berth.is_some_and(|b| b.is_some()) || looks::lain(&self.world, feet).is_some();
        let eye = if lies { phys::LIE_EYE } else if berth.is_some() || looks::sat(&self.world, feet) { phys::SEAT_EYE } else { eye_of(s.state, s.gesture) };
        Some((mouth(feet, if lies { DVec3::ZERO } else { fwd }, up, eye), s.vel()))
    }

    /// Each frame: the crumbs of the bites the others took since the last.
    pub(crate) fn munched(&mut self, now: f64) {
        for (id, row, had, since) in std::mem::take(&mut self.munching) {
            let n = bites(now - since);
            if n > had {
                let Some((mouth, vel)) = self.mouth_of(id) else { continue };
                let body = self.world.block_at(mouth).body;
                if let Some(at) = At::falling(&self.world, body, mouth - self.world.bodies[body as usize].centre, vel) {
                    self.fx.play_named(row, &at);
                }
            }
            if n < BITES {
                self.munching.push((id, row, n, since));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn food_crumbles_in_its_own_colour() {
        let row = |n: &str| row_of(crate::models::tests::shipped(n).pictures[0].as_ref().unwrap());
        for (food, colour) in [
            ("apple", "red"),
            ("raw meat", "red"),
            ("strawberries", "red"),
            ("orange", "orange"),
            ("carrot", "orange"),
            ("banana", "yellow"),
            ("corn", "yellow"),
            ("bread", "brown"),
            ("cooked meat", "brown"),
            ("puffball", "pale"),
            ("blueberries", "blue"),
        ] {
            assert_eq!(row(food), format!("crumbs {colour}"), "{food}");
        }
    }

    #[test]
    fn a_mouthful_is_three_bites_while_the_food_is_at_the_mouth() {
        assert_eq!([0.0, 0.1, EAT_S * 0.21, EAT_S * 0.5, EAT_S * 0.8, 9.0].map(bites), [0, 0, 1, 2, 3, 3]);
    }

    #[test]
    fn a_friends_mouth_is_where_the_figure_has_it() {
        let sit = engine::net::gesture::SIT;
        assert_eq!([eye_of(Mover::GROUND, 0), eye_of(Mover::CROUCH, 0), eye_of(Mover::GROUND, sit)], [phys::EYE, phys::EYE - phys::CROUCH_EYE, phys::SEAT_EYE]);
        let m = mouth(DVec3::ZERO, DVec3::X, DVec3::Z, phys::SEAT_EYE);
        assert!(m.z < phys::SEAT_EYE && m.z > phys::SEAT_EYE - 0.2 && m.x > 0.0);
    }

    #[test]
    fn every_crumb_is_an_effect() {
        let text = include_str!("../../../data/effects.toml");
        for (name, _) in ROWS {
            assert!(text.contains(&format!("name = \"{name}\"")), "{name}");
        }
    }
}
