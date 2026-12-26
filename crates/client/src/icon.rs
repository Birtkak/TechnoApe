//! The game's icon, the logo's planet (`tools/icon.py` paints it): on the window and the taskbar.
//! The exe's own, in Explorer, is data/icon/icon.ico by build.rs.

use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Icon, WindowAttributes};

/// Side, pixels, and RGBA.
type Picture = (u32, Vec<u8>);

fn picture(png: &[u8]) -> Picture {
    let p = image::load_from_memory_with_format(png, image::ImageFormat::Png).expect("data/icon: a PNG").to_rgba8();
    (p.width(), p.into_raw())
}

/// `a` with the icon: 32 px on the title bar, the large one on the taskbar and in Alt+Tab.
pub(crate) fn on(a: WindowAttributes) -> WindowAttributes {
    let icon = |png: &[u8]| {
        let (n, px) = picture(png);
        Icon::from_rgba(px, n, n).ok()
    };
    a.with_window_icon(icon(include_bytes!("../../../data/icon/icon-32.png"))).with_taskbar_icon(icon(include_bytes!("../../../data/icon/icon-256.png")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows takes both pictures as icons, and the exe's .ico holds the sizes Explorer and the taskbar ask for at 100 to 400 %.
    #[test]
    fn the_icon_is_whole() {
        for png in [&include_bytes!("../../../data/icon/icon-32.png")[..], include_bytes!("../../../data/icon/icon-256.png")] {
            let (n, px) = picture(png);
            assert!(Icon::from_rgba(px, n, n).is_ok(), "{n}");
        }
        let ico = include_bytes!("../../../data/icon/icon.ico");
        let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
        let sizes: Vec<u32> = (0..n).map(|k| if ico[6 + 16 * k] == 0 { 256 } else { ico[6 + 16 * k] as u32 }).collect();
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 128, 256]);
    }
}
