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

/// `work` on a worker, shown in `window` (made if none): `what`, the bake's stage and share; its result or panic here.
/// Closing or Quit ends the game (bake files are written whole or not at all).
pub(crate) fn wait<T: Send>(el: &mut EventLoop<()>, window: &mut Option<Arc<Window>>, settings: &Settings, what: &'static str, onscreen: bool, work: impl FnOnce() -> T + Send) -> T {
    let progress = Arc::new(engine::bake::Progress::default());
    std::thread::scope(|s| {
        let p = progress.clone();
        let job = s.spawn(move || engine::bake::reporting(p, work));
        let t = std::time::Instant::now();
        let mut b = Boot { window: window.take(), settings, what, onscreen, progress, since: t, pointer: (0.0, 0.0), quit: [0.0; 4] };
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
    since: std::time::Instant,
    pointer: (f64, f64),
    /// The Quit button's box, pixels.
    quit: [f32; 4],
}

impl ApplicationHandler for Boot<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // as `App::resumed` makes play's window (shortcut: kept alike by hand; a difference is one window change).
        let mon = self.settings.at(S::Monitor).checked_sub(1).and_then(|k| el.available_monitors().nth(k)).or_else(|| el.primary_monitor());
        let (fs, _) = fullscreen(self.settings, mon);
        let attrs = Window::default_attributes()
            .with_title("TechnoApe")
            .with_inner_size(winit::dpi::PhysicalSize::new(self.settings.get(S::Width) as u32, self.settings.get(S::Height) as u32))
            .with_resizable(self.onscreen && fs.is_none())
            .with_decorations(fs.is_none())
            .with_fullscreen(fs.filter(|_| self.onscreen))
            .with_position(winit::dpi::PhysicalPosition::new(if self.onscreen { 0 } else { -30000 }, if self.onscreen { 0 } else { -30000 }));
        self.window = el.create_window(crate::icon::on(attrs)).ok().map(Arc::new);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => std::process::exit(0),
            WindowEvent::CursorMoved { position, .. } => self.pointer = (position.x, position.y),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if within(self.quit, self.pointer) => std::process::exit(0),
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
        self.quit = show(win, size, self.settings.get(S::UiScale), |p| {
            let secs = self.since.elapsed().as_secs_f32();
            hud::night(p, secs);
            hud::loading(p, self.what, stage, f, true)
        });
    }
}

/// `draw`n on a UI of the scale `chosen` in the settings, as the game's own screens are (`settings::ui_scale`), put on the
/// window; the box it gives back in the window's pixels.
fn show(win: &Window, size: winit::dpi::PhysicalSize<u32>, chosen: f64, draw: impl FnOnce(&mut hud::Paint) -> [f32; 4]) -> [f32; 4] {
    SHOWN.get_or_init(std::time::Instant::now);
    let k = crate::settings::ui_scale(chosen, size.width, size.height) as f32;
    let mut p = hud::Paint::new(size.width as f32 / k, size.height as f32 / k);
    let button = draw(&mut p);
    blit(win, &paint(&p, size.width as usize, size.height as usize), size.width as i32, size.height as i32);
    button.map(|v| v * k)
}

/// When the first loading screen was drawn.
static SHOWN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Since when the player sees what the game is built with (`hud::SPLASH_SECONDS`): the first loading screen, else now.
pub(crate) fn shown() -> std::time::Instant {
    *SHOWN.get_or_init(std::time::Instant::now)
}

/// Seconds for the loading screens' tips: one clock through every stage of a start, begun at another place each time.
pub(crate) fn clock() -> f64 {
    static FROM: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let from = FROM.get_or_init(|| std::time::UNIX_EPOCH.elapsed().map_or(0.0, |d| (d.as_secs() % 3600) as f64));
    from + shown().elapsed().as_secs_f64()
}

/// Whether the pointer is in a button's box.
fn within([x, y, w, h]: [f32; 4], p: (f64, f64)) -> bool {
    (p.0 as f32) >= x && (p.0 as f32) < x + w && (p.1 as f32) >= y && (p.1 as f32) < y + h
}

type Graphics = (crate::gpu::Gpu, crate::rt::Rt, crate::gi::Gi);

/// `Gpu::new` on a thread of its own, for play: after an update the driver takes minutes for it, and the window goes on answering
/// Windows, shows how far it is and can be closed. The window is painted as `Boot`'s is, until the GPU has its surface.
pub(crate) struct Making {
    window: Arc<Window>,
    /// The settings' interface scale.
    scale: f64,
    job: std::thread::JoinHandle<Graphics>,
    since: std::time::Instant,
    drawn: Option<std::time::Instant>,
    pointer: (f64, f64),
    quit: [f32; 4],
}

impl Making {
    pub(crate) fn start(window: Arc<Window>, args: crate::Args, cap: u32, scale: f64) -> Making {
        for n in &crate::gpu::PARTS {
            n.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        let (win, surface) = (window.clone(), crate::gpu::Gpu::surface(&window));
        // (as much stack as the main thread may take: it ran there)
        let job = std::thread::Builder::new().name("graphics".into()).stack_size(16 << 20).spawn(move || crate::gpu::Gpu::new(win, surface, &args, cap)).expect("the graphics' thread");
        Making { window, scale, job, since: std::time::Instant::now(), drawn: None, pointer: (0.0, 0.0), quit: [0.0; 4] }
    }

    /// (not while the window is minimised: a surface of no size may be refused, and a first refusal ends the game)
    pub(crate) fn done(&self) -> bool {
        let size = self.window.inner_size();
        self.job.is_finished() && size.width > 0 && size.height > 0
    }

    /// The graphics and the seconds they took; a panic there goes on here.
    pub(crate) fn take(self) -> (Graphics, f64) {
        (self.job.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), self.since.elapsed().as_secs_f64())
    }

    /// Whether the player closes the game.
    pub(crate) fn event(&mut self, ev: &WindowEvent) -> bool {
        match ev {
            WindowEvent::CursorMoved { position, .. } => self.pointer = (position.x, position.y),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => return within(self.quit, self.pointer),
            WindowEvent::CloseRequested => return true,
            _ => {}
        }
        false
    }

    /// The loading screen, ten times a second (the CPU goes to the driver), and a short sleep between.
    pub(crate) fn draw(&mut self) {
        std::thread::sleep(Duration::from_millis(10));
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 || self.drawn.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        self.drawn = Some(std::time::Instant::now());
        let [done, parts] = [0, 1].map(|k| crate::gpu::PARTS[k].load(std::sync::atomic::Ordering::Relaxed));
        self.quit = show(&self.window, size, self.scale, |p| {
            let secs = self.since.elapsed().as_secs_f32();
            hud::night(p, secs);
            hud::preparing(p, done, parts, secs)
        });
    }
}

/// The background under the loading screen: the title's night blue.
const BACK: [f32; 3] = [0.015, 0.02, 0.035];

/// `p`'s rects over the background: `w` x `h` 0x00RRGGBB pixels, top row first (`overlay.wgsl`).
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
                    if cells.get(r.glyph as usize - 32).is_none_or(|c| c[v.min(7)] >> u.min(7) & 1 == 0) {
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
    let q = hud::loading(&mut p, "Loading the universe", "rivers", 0.5, true);
    let px = paint(&p, w, h);
    // the bar's left half green, its right half not; the Quit button's text has light dots
    let (bw, y) = ((w as f32 * 0.5).min(720.0), (h as f32 * 0.53 + 10.0) as usize);
    let x = (w as f32 - bw) / 2.0;
    let green = |v: u32| (v >> 8 & 0xff) > 150 && (v >> 16 & 0xff) < 150;
    assert!(green(px[y * w + (x + bw * 0.25) as usize]), "the done half is green");
    assert!(!green(px[y * w + (x + bw * 0.75) as usize]), "the half to go is not");
    let light = (q[1] as usize..(q[1] + q[3]) as usize).flat_map(|y| (q[0] as usize..(q[0] + q[2]) as usize).map(move |x| (x, y))).any(|(x, y)| px[y * w + x] & 0xff > 200);
    assert!(light, "Quit is written");
}

/// The long first start says what it does, how far and how long, and that it is only the first; a short one does not explain itself.
#[test]
fn the_graphics_loading_screen_says_why_it_takes_long() {
    let lit = |secs: f32| {
        let mut p = hud::Paint::new(1280.0, 720.0);
        let q = hud::preparing(&mut p, 10, 30, secs);
        let px = paint(&p, 1280, 720);
        // (the line right under the button: a line on the game stands under it from the first moment, and a star may be in it)
        px[(q[1] + q[3] + 14.0) as usize * 1280..(q[1] + q[3] + 34.0) as usize * 1280].iter().filter(|v| **v & 0xff > 200).count()
    };
    assert!(lit(3.0) < 20, "a start of 3 s");
    assert!(lit(30.0) > 200, "one of 30 s says why");
}

/// Its Quit button and the window's cross close the game while the graphics are made; a click elsewhere does not.
#[test]
fn the_quit_button_is_where_it_is_drawn() {
    let mut p = hud::Paint::new(1280.0, 720.0);
    let q = hud::preparing(&mut p, 0, 0, 0.0);
    assert!(within(q, ((q[0] + q[2] / 2.0) as f64, (q[1] + q[3] / 2.0) as f64)));
    assert!(!within(q, (10.0, 10.0)) && !within([0.0; 4], (0.0, 0.0)));
}
