
//! The grapple gun (ADR 0402): fired, held and let go here; what it does to its player is `phys::hooked`, on both sides.

use crate::app::App;
use crate::fx;
use engine::blocks::BLOCKS;
use engine::net::ToServer;
use engine::phys::{self, Input};
use engine::world::Block;
use glam::DVec3;

/// How fast the hook is seen to fly, m/s.
const HOOK_FLIES: f64 = 90.0;
/// Another player's rope is gone this long after it was last told, s.
pub(crate) const TOLD_S: f64 = 0.3;
/// How far a figure's arm is raised at its hook (`Figure::swing`).
pub(crate) const ARM_OUT: f32 = 1.0;

impl App {
    /// The place button with the gun in hand: its hook on the solid block looked at, within reach.
    pub(crate) fn fire_hook(&mut self) {
        if self.dead.is_some() || self.seat.is_some() || self.hook.is_some() {
            return;
        }
        if !engine::items::steam_worn(&self.inv).is_some_and(|s| s.1 > 0.0) {
            self.audio.play("grapple.dry", None, 1.0, 1.0, false);
            return self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "grapple", "The grapple gun needs steam", "Wear a full steam tank or jetpack"));
        }
        let (me, pitch) = (&self.me, self.pitch);
        let (eye, dir) = (me.pos + me.up * self.eye_h(), me.fwd * pitch.cos() + me.up * pitch.sin());
        let w = &self.world;
        let hit = (1..=(phys::HOOK_REACH * 10.0) as u32).map(|k| w.block_at(eye + dir * (k as f64 * 0.1))).find(|b| b.pos.z >= 0 && BLOCKS.solid(w.block(*b)));
        let Some(b) = hit else {
            self.audio.play("grapple.dry", None, 1.0, 1.0, false);
            return;
        };
        // the slot in hand first, as `strike`
        if self.hand_sent != Some(self.slot) {
            self.link.send(ToServer::Hand(self.slot as u8));
            self.hand_sent = Some(self.slot);
        }
        self.link.send(ToServer::Hook { from: self.next_step, at: Some(b) });
        self.hook = Some(b);
        self.hook_seen(self.globe.id, b);
    }

    pub(crate) fn let_go(&mut self) {
        if self.hook.take().is_some() {
            self.hooks.remove(&self.globe.id);
            self.link.send(ToServer::Hook { from: self.next_step, at: None });
        }
    }

    /// The block the hook holds in the next step, let go first when nothing holds it any more: the gun put away, the steam out, the block dug.
    pub(crate) fn hook_held(&mut self, inp: &Input) -> Option<Block> {
        let hook = self.hook;
        let gun = engine::items::grapple_at(&self.inv, self.slot) && engine::items::steam_worn(&self.inv).is_some_and(|s| s.1 > 0.0);
        // (a menu or the chat open takes the button's release)
        let held = gun && self.menu.is_none() && !self.texting() && self.dead.is_none() && self.seat.is_none() && !self.spectator && phys::hooked(&self.world, &self.me, &Input { hook, ..*inp }).is_some();
        if !held {
            self.let_go();
        }
        self.hook
    }

    /// Player `by`'s hook holds `at`: its shot heard when it is new.
    pub(crate) fn hook_seen(&mut self, by: u32, at: Block) {
        let now = self.start.elapsed().as_secs_f64();
        let mine = by == self.globe.id;
        // (the server's word on this player's own comes late: one let go since is not fired again)
        if mine && self.hook != Some(at) {
            return;
        }
        // (told ten times a second while it holds)
        self.hooks.retain(|id, h| *id == self.globe.id || now - h.2 < TOLD_S);
        let old = self.hooks.get(&by).filter(|h| h.0 == at).map(|h| h.1);
        self.hooks.insert(by, (at, old.unwrap_or(now), now));
        if old.is_none() {
            let c = self.world.block_centre(at);
            self.audio.play("grapple", (!mine).then_some(c), 1.0, 1.0, false);
            self.fx.play(fx::id("chip"), &fx::At::cell(&self.world, at, self.world.block(at)));
        }
    }

    /// The ropes to draw (`Models::ropes`), each from its gun.
    pub(crate) fn ropes(&self, eye: &crate::bench::Pose) -> Vec<(usize, DVec3, DVec3)> {
        let now = self.start.elapsed().as_secs_f64();
        let (me, third) = (self.globe.id, self.third());
        let gun = |id: u32| {
            let (feet, fwd) = if id != me { self.seen.get(&id).map(|s| s.at(std::time::Instant::now())).map(|s| (s.0, s.1))? } else { (eye.pos - eye.up * self.eye_h(), eye.fwd) };
            let up = phys::up(&self.world, feet);
            let right = fwd.cross(up).normalize_or_zero();
            Some(if id == me && !third { eye.pos + eye.fwd * 0.75 + right * 0.3 - eye.up * 0.2 } else { feet + up * 1.0 + fwd.reject_from(up).normalize_or_zero() * 1.1 + right * 0.45 })
        };
        let mut out = Vec::new();
        for (id, (b, fired, _)) in self.hooks.iter().filter(|(id, h)| **id == me || now - h.2 < TOLD_S) {
            let Some(from) = gun(*id) else { continue };
            let way = self.world.block_centre(*b) - from;
            let long = (way.length() - 0.5).max(0.2).min((now - fired) * HOOK_FLIES + 0.2);
            out.push((b.body as usize, from, from + way.normalize_or_zero() * long));
        }
        out
    }
}
