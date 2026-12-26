//! What works by a giant's field and in its moons' ice (ADR 0648, data/power.toml): the flux mast, which makes power of the field that sweeps over it
//! (`engine::radiation::flux`). The ice borer is a digger (`diggers`), the isotope column a machine by its recipes alone.
use super::*;
use engine::factory::Why;

/// How long a mast's look at the sky and the giant holds, s.
const LOOK_S: u64 = 10;

/// Whether `m` is a flux mast: a dynamo no shaft turns (`power`).
pub(super) fn is_mast(m: u16) -> bool {
    static MAST: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("flux mast"));
    m == *MAST
}

impl Server {
    /// `mast_now` as it was looked at within the last `LOOK_S` seconds (its look at the sky is the costly part, as a panel's), each mast in its own tick.
    pub(super) fn mast(&mut self, b: Block) -> f64 {
        let k = key(b);
        if let Some(&(share, until)) = self.elec.masts.get(&k) {
            if self.tick < until {
                return share;
            }
        }
        let share = self.mast_now(b);
        let spread = (b.pos.x as u64).wrapping_mul(7).wrapping_add(b.pos.y as u64) % TICK_HZ as u64;
        self.elec.masts.insert(k, (share, self.tick + LOOK_S * TICK_HZ as u64 + spread));
        share
    }

    /// Why the flux mast at `b` makes nothing, as it was last looked at (one on no network never was).
    pub(super) fn mast_lacks(&self, b: Block) -> Option<Why> {
        if self.elec.masts.get(&key(b)).map_or_else(|| self.mast_now(b), |m| m.0) > 0.0 {
            return None;
        }
        Some(if engine::radiation::flux(&self.world, self.world.block_centre(b)) > 0.0 { Why::Roofed } else { Why::NoField })
    }

    /// The share of its watts the flux mast at `b` makes: the giant's field there; none under a roof (its wire stands in the open).
    fn mast_now(&self, b: Block) -> f64 {
        let up = engine::power::up_of(&self.world, b);
        if !engine::power::sees(&self.world, b, up) {
            return 0.0;
        }
        engine::radiation::flux(&self.world, self.world.block_centre(b))
    }
}
