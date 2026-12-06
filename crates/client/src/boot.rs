//! One window from the double-click to the world (ADR 0281): a played session's slow start (its planet
//! baked or read from the disk, the server made, the world's maps fetched) runs on a worker while this draws the
//! loading screen into the window the game then takes over. Nothing on the GPU yet: `hud::loading`'s rectangles are
//! painted on the CPU and put on the window with GDI, so no second device or surface comes and goes.

use crate::hud;
use crate::menu::fullscreen;
use crate::settings::{Settings, S};
use std::sync::Arc;
use std::time::Duration;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::{Window, WindowId};

/// `work` on a worker, `window` (made now when there is none, as play's settings want it) showing `what` and the
/// bake's stage and share until it is done; its result, or its panic again here. Closing the window or Quit ends
/// the game (a bake's file is written whole or not at all).
pub(crate) fn wait<T: Send>(el: &mut EventLoop<()>, window: &mut Option<Arc<Window>>, settings: &Settings, what: &'static str, onscreen: bool, work: impl FnOnce() -> T + Send) -> T {
    let progress = Arc::new(engine::bake::Progress::default());
    std::thread::scope(|s| {
        let p = progress.clone();
        let job = s.spawn(move || engine::bake::reporting(p, work));
        let mut b = Boot { window: window.take(), settings, what, onscreen, progress, pointer: (0.0, 0.0), quit: [0.0; 4] };
        let t = std::time::Instant::now();
        // (drawn at most every 33 ms: a moving mouse returns the pump on every message, and the CPU goes to the bake)
        let mut drawn = std::time::Instant::now() - Duration::from_secs(1);
        while !job.is_finished() {
            let _ = el.pump_app_events(Some(Duration::from_millis(33)), &mut b);
            if drawn.elapsed() >= Duration::from_millis(33) {
                b.draw();
                drawn = std::time::Instant::now();
            }
        }
        eprintln!("[technoape] {what}: {:.2} s under the loading screen", t.elapsed().as_secs_f64());
        *window = b.window;
        job.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

struct Boot<'a> {
    window: Option<Arc<Window>>,
    settings: &'a Settings,
    what: &'static str,
    /// (off-screen, `boot=1`: the window far outside every monitor, as `App::resumed` keeps it)
    onscreen: bool,
    progress: Arc<engine::bake::Progress>,
    pointer: (f64, f64),
    /// The Quit button's box, pixels.
    quit: [f32; 4],
}

impl ApplicationHandler for Boot<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // as `App::resumed` makes play's window, which then takes it as it is (shortcut: the two are kept alike by
        // hand; a difference only shows as the window changing once when the game starts)
        let mon = self.settings.at(S::Monitor).checked_sub(1).and_then(|k| el.available_monitors().nth(k)).or_else(|| el.primary_monitor());
        let (fs, _) = fullscreen(self.settings, mon);
        let attrs = Window::default_attributes()
            .with_title("TechnoApe")
            .with_inner_size(winit::dpi::PhysicalSize::new(self.settings.get(S::Width) as u32, self.settings.get(S::Height) as u32))
            .with_resizable(self.onscreen && fs.is_none())
            .with_decorations(fs.is_none())
            .with_fullscreen(fs.filter(|_| self.onscreen))
            .with_position(winit::dpi::PhysicalPosition::new(if self.onscreen { 0 } else { -30000 }, if self.onscreen { 0 } else { -30000 }));
        self.window = el.create_window(attrs).ok().map(Arc::new);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        let [x, y, w, h] = self.quit;
        let on_quit = |p: (f64, f64)| (p.0 as f32) >= x && (p.0 as f32) < x + w && (p.1 as f32) >= y && (p.1 as f32) < y + h;
        match ev {
            WindowEvent::CloseRequested => std::process::exit(0),
            WindowEvent::CursorMoved { position, .. } => self.pointer = (position.x, position.y),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if on_quit(self.pointer) => std::process::exit(0),
            _ => {}
        }
    }
}

impl Boot<'_> {
    fn draw(&mut self) {
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let (stage, f) = self.progress.get();
        let mut p = hud::Paint::new(size.width as f32, size.height as f32);
        self.quit = hud::loading(&mut p, self.what, if stage.is_empty() { "reading the universe" } else { stage }, f);
        let px = paint(&p, size.width as usize, size.height as usize);
        blit(win, &px, size.width as i32, size.height as i32);
    }
}

/// The background under the loading screen: the title's night blue.
const BACK: [f32; 3] = [0.015, 0.02, 0.035];

/// `p`'s rectangles over the background, `w` x `h` pixels of 0x00RRGGBB from the top row down, as the overlay
/// shader draws them (`overlay.wgsl`: a glyph's dots from the font, alpha blended; the surface is not sRGB).
pub(crate) fn paint(p: &hud::Paint, w: usize, h: usize) -> Vec<u32> {
    static CELLS: std::sync::OnceLock<Vec<[u8; 8]>> = std::sync::OnceLock::new();
    let cells = CELLS.get_or_init(|| hud::font_cells(include_str!("../../../data/font.txt")).unwrap_or_else(|e| panic!("data/font.txt: {e}")));
    let mut rgb = vec![BACK; w * h];
    for r in &p.out {
        let [x0, y0, x1, y1] = r.xy;
        let (left, right) = ((x0 + 1.0) / 2.0 * w as f32, (x1 + 1.0) / 2.0 * w as f32);
        let (top, bottom) = ((1.0 - y1) / 2.0 * h as f32, (1.0 - y0) / 2.0 * h as f32);
        let (rw, rh) = (right - left, bottom - top);
        for y in top.max(0.0).round() as usize..(bottom.round().max(0.0) as usize).min(h) {
            for x in left.max(0.0).round() as usize..(right.round().max(0.0) as usize).min(w) {
                // (the small digits, glyphs 1..10, are not on the loading screen)
                if r.glyph >= 32 {
                    let (u, v) = (((x as f32 + 0.5 - left) / rw * 8.0) as usize, ((y as f32 + 0.5 - top) / rh * 8.0) as usize);
                    if cells.get(r.glyph as usize - 32).map_or(true, |c| c[v.min(7)] >> u.min(7) & 1 == 0) {
                        continue;
                    }
                } else if r.glyph > 0 {
                    continue;
                }
                let d = &mut rgb[y * w + x];
                let a = r.colour[3];
                for c in 0..3 {
                    d[c] = d[c] * (1.0 - a) + r.colour[c] * a;
                }
            }
        }
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    rgb.iter().map(|c| byte(c[0]) << 16 | byte(c[1]) << 8 | byte(c[2])).collect()
}

/// `px` (`paint`'s) onto the window with GDI.
fn blit(win: &Window, px: &[u32], w: i32, h: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(handle)) = win.window_handle().map(|h| h.as_raw()) else { return };
    let hwnd = HWND(handle.hwnd.get() as _);
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h, // the top row first
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    unsafe {
        let dc = GetDC(Some(hwnd));
        StretchDIBits(dc, 0, 0, w, h, 0, 0, w, h, Some(px.as_ptr() as _), &info, DIB_RGB_COLORS, SRCCOPY);
        ReleaseDC(Some(hwnd), dc);
    }
}

#[test]
fn the_painted_loading_screen_has_its_bar_and_its_text() {
    let (w, h) = (1280, 720);
    let mut p = hud::Paint::new(w as f32, h as f32);
    let q = hud::loading(&mut p, "Loading the universe", "reading the universe", 0.5);
    let px = paint(&p, w, h);
    // the bar's left half green, its right half not; the Quit button's text has light dots
    let (bw, y) = ((w as f32 * 0.5).min(720.0), (h as f32 * 0.55 + 7.0) as usize);
    let x = (w as f32 - bw) / 2.0;
    let green = |v: u32| (v >> 8 & 0xff) > 150 && (v >> 16 & 0xff) < 150;
    assert!(green(px[y * w + (x + bw * 0.25) as usize]), "the done half is green");
    assert!(!green(px[y * w + (x + bw * 0.75) as usize]), "the half to go is not");
    let light = (q[1] as usize..(q[1] + q[3]) as usize).flat_map(|y| (q[0] as usize..(q[0] + q[2]) as usize).map(move |x| (x, y))).any(|(x, y)| px[y * w + x] & 0xff > 200);
    assert!(light, "Quit is written");
}
