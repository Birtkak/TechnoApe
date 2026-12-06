//! Which neighbours are joined, for the connected looks: a model's parts named `link+x`, `link-x`, `link+z` and
//! `link-z` are drawn only on the sides where `linked` holds (client `models.rs`, the guide screen). One rule for
//! every kind of network, each asked in turn: shafts today; pipes and belts add theirs here.
use glam::IVec3;

/// Whether block `a` and block `b`, one grid step `d` from it, are joined.
pub fn linked(a: u16, b: u16, d: IVec3) -> bool {
    crate::shaft::linked(a, b, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;

    /// Shafts in line are joined, side by side not; a crusher takes a shaft on any of its four sides; a shaft
    /// joins nothing that is no machine, nor anything above it.
    #[test]
    fn shafts_link_along_their_axle_and_to_a_crusher() {
        let id = |n: &str| BLOCKS.id(n);
        let a = crate::shaft::axis(id("wooden shaft")).unwrap();
        let side = IVec3::new(a.y, a.x, 0);
        assert!(linked(id("wooden shaft"), id("wooden shaft"), a));
        assert!(linked(id("wooden shaft"), id("crusher"), -a));
        assert!(linked(id("crusher"), id("wooden shaft"), a));
        assert!(!linked(id("wooden shaft"), id("wooden shaft"), side));
        assert!(!linked(id("crusher"), id("wooden shaft"), side), "the shaft's side faces the crusher");
        assert!(linked(id("crusher"), id("wooden shaft 1"), side));
        assert!(!linked(id("wooden shaft"), id("granite"), a));
        assert!(!linked(id("crusher"), id("crusher"), IVec3::Z));
    }
}
