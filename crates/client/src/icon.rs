//! The game's icon (`tools/icon.py` paints it): on the window and the taskbar, and the ape that rides the loading bar.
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

/// The ape's runs of one colour, for `hud`'s rectangles: x, y, width in dots of a `DOTS` wide picture, and the colour.
pub(crate) type Run = (f32, f32, f32, [f32; 4]);
/// The large icon is painted on this many dots, each `256 / DOTS` pixels.
pub(crate) const DOTS: usize = 64;

pub(crate) fn runs() -> &'static [Run] {
    static RUNS: std::sync::OnceLock<Vec<Run>> = std::sync::OnceLock::new();
    RUNS.get_or_init(|| {
        let (n, px) = picture(include_bytes!("../../../data/icon/icon-256.png"));
        let step = n as usize / DOTS;
        let dot = |x: usize, y: usize| {
            let at = (y * step * n as usize + x * step) * 4;
            [px[at], px[at + 1], px[at + 2], px[at + 3]]
        };
        let mut out = Vec::new();
        for y in 0..DOTS {
            let mut x = 0;
            while x < DOTS {
                let (from, c) = (x, dot(x, y));
                while x < DOTS && dot(x, y) == c {
                    x += 1;
                }
                if c[3] > 0 {
                    out.push((from as f32, y as f32, (x - from) as f32, c.map(|v| v as f32 / 255.0)));
                }
            }
        }
        out
    })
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
        assert!(!runs().is_empty() && runs().iter().all(|r| r.0 + r.2 <= DOTS as f32 && r.1 < DOTS as f32));
    }
}
