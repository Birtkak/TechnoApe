//! What works by a giant's field and in its moons' ice ([draft], data/power.toml): the flux mast, which makes power of the field that sweeps over it
//! (`engine::radiation::flux`). The ice borer is a digger (`diggers`), the isotope column a machine by its recipes alone.
use super::*;

/// Whether `m` is a flux mast: a dynamo no shaft turns (`power`).
pub(super) fn is_mast(m: u16) -> bool {
    static MAST: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("flux mast"));
    m == *MAST
}

impl Server {
    /// The share of its watts the flux mast at `b` makes: the giant's field there; none under a roof (its wire stands in the open).
    pub(super) fn mast(&self, b: Block) -> f64 {
        let up = engine::power::up_of(&self.world, b);
        if !engine::power::sees(&self.world, b, up) {
            return 0.0;
        }
        engine::radiation::flux(&self.world, self.world.block_centre(b))
    }
}
