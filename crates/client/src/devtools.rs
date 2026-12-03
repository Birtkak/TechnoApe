//! The dev laser and dev heat gun in hand (ADR draft-dev-tools; the server's side in crates/server/src/devtools.rs):
//! either mouse button held fires the beam, the wheel sets its power in steps of `DEV_STEP` from 1x to 10,000x (each
//! tool's own, kept while the game runs), the number keys still pick the slot. The beam goes to the server as
//! `ToServer::Beam` on a change, at most a tick apart, and is drawn here as glowing particles from the hand to what it
//! meets, sparks or a shimmer there (data/effects.toml's `laser beam`, `heat beam`, `heat shimmer`).
use super::*;
use engine::net::{DEV_POWER, DEV_STEP};

/// The tools' names (data/items.toml) and the HUD's names for them, by `Dev::power`'s index.
const TOOLS: [(&str, &str); 2] = [("dev laser", "Laser"), ("dev heat gun", "Heat gun")];
/// Beam particles a frame at most, and how far it is drawn, m (the server's reach).
const BEAM_DOTS: usize = 40;
const BEAM_REACH: f64 = 160.0;

/// The dev tools' state on the client.
pub(crate) struct Dev {
    /// Each tool's power, by `TOOLS`' index.
    pub(crate) power: [f32; 2],
    /// A mouse button is held with one in hand.
    pub(crate) firing: bool,
    /// The beam last sent and when (`App::start`'s seconds).
    sent: Option<([f32; 3], f32)>,
    sent_at: f64,
    frame: u32,
    /// The other players' beams the server last told (`ToClient::Beams`, ADR 0361) and when (`App::start`'s seconds).
    pub(crate) others: Vec<engine::net::Beam>,
    pub(crate) others_at: f64,
}

impl Default for Dev {
    fn default() -> Dev {
        Dev { power: [DEV_POWER.0; 2], firing: false, sent: None, sent_at: f64::NEG_INFINITY, frame: 0, others: Vec::new(), others_at: 0.0 }
    }
}

impl Dev {
    /// A wheel notch with tool `tool` in hand (`TOOLS`' index): its power a step up or down within `DEV_POWER`. False,
    /// and nothing changed, with none in hand (the wheel then picks the slot).
    pub(crate) fn wheel(&mut self, tool: Option<usize>, up: bool) -> bool {
        let Some(k) = tool else { return false };
        self.power[k] = (self.power[k] * if up { DEV_STEP } else { 1.0 / DEV_STEP }).clamp(DEV_POWER.0, DEV_POWER.1);
        true
    }
}

/// The HUD's line for tool `k` at power `p`: "Laser 340x".
pub(crate) fn label(k: usize, p: f32) -> String {
    format!("{} {}x", TOOLS[k].1, if p < 10.0 { format!("{p:.1}") } else { format!("{p:.0}") })
}

impl App {
    /// The dev tool in hand (`TOOLS`' index): not as a spectator, nor with the build hammer up.
    pub(crate) fn dev_tool(&self) -> Option<usize> {
        let st = self.inv.get(self.slot).copied().flatten()?;
        let name = engine::items::ITEMS.get(st.item)?.name.as_str();
        TOOLS.iter().position(|t| t.0 == name).filter(|_| !self.hammer && !self.spectator)
    }

    /// Each frame with the eye `eye`: the beam sent when it starts, stops or changes (at most a tick apart) and each second while held, and drawn.
    pub(crate) fn dev_frame(&mut self, eye: &Pose) {
        let tool = self.dev_tool().filter(|_| self.dev.firing && self.dead.is_none() && self.menu.is_none());
        let want = tool.map(|k| (eye.fwd.as_vec3().to_array(), self.dev.power[k]));
        let now = self.start.elapsed().as_secs_f64();
        let changed = want != self.dev.sent && (want.is_none() || self.dev.sent.is_none() || now - self.dev.sent_at >= 1.0 / engine::net::TICK_HZ);
        // while firing, sent again each second: a beam the server let go (a lost state) comes back
        if changed || (want.is_some() && now - self.dev.sent_at >= 1.0) {
            self.link.send(ToServer::Beam(want));
            (self.dev.sent, self.dev.sent_at) = (want, now);
        }
        self.dev.frame = self.dev.frame.wrapping_add(1);
        // the other players' beams, drawn as this one's; a list the server has not refreshed in two seconds is gone
        // (its stop lost)
        if now - self.dev.others_at > 2.0 {
            self.dev.others.clear();
        }
        for b in self.dev.others.clone() {
            let (from, dir) = (DVec3::from_array(b.from), DVec3::from_array(b.dir.map(f64::from)));
            self.draw_beam(from, dir, from + dir * 1.5, b.tool as usize);
        }
        let Some(k) = tool else { return };
        let right = eye.fwd.cross(eye.up).normalize_or_zero();
        // (from a metre and a half out: dots nearer the eye fill the view)
        self.draw_beam(eye.pos, eye.fwd, eye.pos + eye.fwd * 1.5 - eye.up * 0.3 + right * 0.3, k);
    }

    /// Tool k's beam from an eye at `eye` along unit `fwd`, drawn from `from` to what it meets: solid ground, or for
    /// the heat gun water (the server's rule).
    fn draw_beam(&mut self, eye: DVec3, fwd: DVec3, from: DVec3, k: usize) {
        let w = &self.world;
        let g = w.ground();
        let water = |b: Block| k == 1 && b.pos.z >= 0 && w.water.kind_in(&g, World::col(b), b.pos.z) == Some(engine::fluids::WATER);
        let solid = |b: Block| w.in_grid(b) && BLOCKS.solid(w.block(b));
        let t = (1..).map(|n| n as f64 * 0.25).take_while(|t| *t < BEAM_REACH).find(|t| {
            let b = w.block_at(eye + fwd * *t);
            solid(b) || water(b)
        });
        drop(g);
        let end = eye + fwd * t.unwrap_or(if k == 1 { 3.0 } else { BEAM_REACH });
        let body = w.block_at(eye).body;
        let c = w.bodies[body as usize].centre;
        let row = if k == 0 { "laser beam" } else { "heat beam" };
        for n in 0..BEAM_DOTS {
            // spread along the beam, each frame a little further on, so the dots of a few frames fill it
            let s = ((n as f64 + (self.dev.frame % 7) as f64 / 7.0) / BEAM_DOTS as f64).powf(1.5);
            let p = from + (end - from) * s;
            self.fx.play_named(row, &crate::fx::At::point(body, p - c, DVec3::ZERO, 0.0));
        }
        if t.is_some() {
            let at = crate::fx::At::point(body, end - fwd * 0.3 - c, DVec3::ZERO, 0.0);
            self.fx.play_named(if k == 0 { "sparks" } else { "heat shimmer" }, &at);
        }
    }
}

#[test]
fn the_wheel_sets_a_dev_tools_power_only_while_one_is_in_hand() {
    let mut d = Dev::default();
    // nothing in hand: the wheel is not taken (it picks the slot), the powers stay
    assert!(!d.wheel(None, true));
    assert_eq!(d.power, [1.0, 1.0]);
    // the laser in hand: a notch up is a step of DEV_STEP, the heat gun's untouched
    assert!(d.wheel(Some(0), true));
    assert_eq!(d.power, [DEV_STEP, 1.0]);
    // held within 1x to 10,000x: some 41 notches from end to end
    for _ in 0..60 {
        d.wheel(Some(1), true);
    }
    assert_eq!(d.power[1], DEV_POWER.1);
    for _ in 0..60 {
        d.wheel(Some(0), false);
    }
    assert_eq!(d.power[0], DEV_POWER.0);
    assert_eq!(label(0, 340.2), "Laser 340x");
    assert_eq!(label(1, 1.25), "Heat gun 1.2x");
}
