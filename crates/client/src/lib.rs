//! The TechnoApe client as a library: window, renderer and the benchmark runs (docs/plans/roadmap.md, "The shared
//! benchmark"). `technoape` (main.rs) runs it; the Studio draws with `gpu` and plays with `audio`.
// (prints that outlive their reader)
#[macro_use(eprintln, println)]
extern crate engine;

mod ape;
mod app;
mod avatar;
pub mod audio;
mod bench;
mod alarms;
mod overlays;
mod ambience;
mod flame;
mod glints;
mod falls;
mod ball;
mod path;
mod signals;
mod signs;
mod sleep;
mod watch;
mod body;
mod book;
mod clip;
mod console;
mod devtools;
mod dials;
mod docking;
mod hullshade;
mod entry;
mod boot;
mod deep;
pub mod frame;
mod factory;
pub mod fx;
mod gestures;
mod strides;
mod friends;
mod pings;
mod gi;
mod ground;
mod globe;
mod carts;
mod robots;
mod blueprint;
mod rocks;
mod cranes;
mod cries;
mod crumbs;
mod cutter;
mod grapple;
mod globe_ui;
mod guide;
pub mod gpu;
mod hud;
mod inventory;
/// The game's font as cells, for the Studio's interface (its `font.rs`).
pub use hud::font_cells;
mod maker;
mod meals;
mod menu;
mod minimap;
mod labels;
mod clock;
mod modes;
pub mod models;
mod photo;
mod gather;
mod locks;
mod captions;
mod pickups;
mod pins;
mod planner;
mod stores;
mod tally;
mod boosts;
mod piles;
mod ragdoll;
mod rigid;
mod looks;
mod pov;
mod proxy;
mod play;
mod nav;
mod notes;
mod notices;
mod sights;
mod rt;
mod settings;
mod sea_cull;
mod sharp;
mod site;
mod settings_ui;
pub mod sprite;
mod strikes;
mod sunkeep;
mod sim;
mod sys;
mod reconnect;
mod report;
mod telescope;
mod drone;
mod rovers;
mod living;
mod ocean;
mod pods;
mod tethers;
mod launches;
mod landing;
mod liftoff;
mod shipcheck;
mod yards;
mod tips;
mod icon;
mod textedit;
mod unbuilt;
mod update;
mod fsr;
#[cfg_attr(not(feature = "dlss"), path = "dlss_off.rs")]
mod dlss;
mod upscale;
mod aurora;
mod quakes;
mod vents;
mod floods;
mod view;
mod water;
#[cfg(test)]
mod ui_fit;
mod places;
mod voyage;
mod lay;
mod rules;
mod worlds;
mod wounds;
mod ways;
mod weather;

/// The quad buffer in millions of quads (8 bytes each; `quad_cap_m=` on a run): 32 since ADR 0120. At 16 a forest
/// at detail 8 filled it (127 of its 128 MB wanted, first-fit leaves gaps) and some 3,800 chunks never came.
const QUAD_CAP_M: u32 = 32;

use app::*;
use bench::*;
use gpu::*;
use menu::*;
use play::*;

use engine::bodies::BODIES;
use engine::blocks::{AIR, BLOCKS};
use engine::edit::{self, Kind, Predictor, Shape, Tool};
use engine::net::{self, Link, Recv, ToClient, ToServer, TICK_HZ};
use engine::phys::{self, Input};
use engine::stream::{DrawChunk, FrameStats, Opts, Streamer, View};
use engine::world::{Block, World};
use server::Server;
use settings::{Act, Bind, Row, Settings, S};
use glam::{DQuat, DVec3, IVec3, Mat4, Vec3, Vec4};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{CursorGrabMode, Window, WindowId};

#[derive(Clone)]
pub struct Args(pub HashMap<String, String>);
impl Args {
    pub fn get<T: std::str::FromStr>(&self, k: &str, d: T) -> T {
        self.0.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
    pub fn s(&self, k: &str, d: &str) -> String {
        self.0.get(k).cloned().unwrap_or(d.to_string())
    }
}

impl App {
    /// The graphics are there: the session begins.
    fn graphics_made(&mut self, (gpu, rt, gi): (Gpu, rt::Rt, gi::Gi), secs: f64) {
        eprintln!("[technoape] graphics ready in {secs:.1} s");
        let play = self.onscreen && self.run == "play";
        // (not before: until now the window shows what `boot::Making` paints on it)
        gpu.surface.configure(&gpu.device, &gpu.config);
        self.gpu = Some(gpu);
        self.rt = Some(rt);
        self.gi = Some(gi);
        self.start = Instant::now();
        self.last_frame = Instant::now();
        // (the mouse moved over the loading screen turns no head)
        self.mouse = Default::default();
        hud::set_look(&self.settings);
        if play && (self.settings.on(S::Vsync) || self.settings.on(S::LowLatency)) {
            self.apply_present();
        }
        if self.home() == Menu::Title {
            self.set_menu(Some(Menu::Title));
        }
        // (dragged to another size meanwhile)
        if play {
            let size = self.gpu.as_ref().unwrap().window.inner_size();
            self.resize(size.width, size.height);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_some() || self.making.is_some() {
            return;
        }
        let onscreen = self.args.get("onscreen", 0) == 1;
        self.onscreen = onscreen;
        // sound where someone listens: play on screen (sound=0 keeps it quiet, sound=1 opens the card anywhere)
        if self.args.get("sound", (onscreen && self.run == "play") as i32) == 1 {
            self.audio.device = self.settings.at(S::SoundDevice);
            self.audio.open();
        }
        // play on screen as the settings say (ADR 0023): a window with a title bar, or fullscreen
        let play = onscreen && self.run == "play";
        let mon = self.settings.at(S::Monitor).checked_sub(1).and_then(|k| el.available_monitors().nth(k)).or_else(|| el.primary_monitor());
        let (fs, (fw, fh)) = if play { fullscreen(&self.settings, mon) } else { (None, (w(), h())) };
        SIZE.store((fw as u64) << 32 | fh as u64, Ordering::Relaxed);
        let attrs = Window::default_attributes()
            .with_fullscreen(fs.clone())
            .with_title("TechnoApe")
            .with_inner_size(winit::dpi::PhysicalSize::new(w(), h()))
            // a played window is dragged to any size (ADR 0279): `resize` follows, the UI's scale and layouts with it
            .with_resizable(play && fs.is_none())
            .with_decorations(play && fs.is_none())
            .with_position({
                // off-screen runs keep the window far outside every monitor
                let at = if onscreen { 0 } else { -30000 };
                winit::dpi::PhysicalPosition::new(at, at)
            });
        let window = match self.carried.take() {
            // the window of the session before (ADR 0073): as this one's settings want it
            Some(win) => {
                win.set_fullscreen(fs.clone());
                win.set_decorations(play && fs.is_none());
                if fs.is_none() {
                    let _ = win.request_inner_size(winit::dpi::PhysicalSize::new(w(), h()));
                }
                win
            }
            None => Arc::new(el.create_window(icon::on(attrs)).unwrap()),
        };
        let cap: u32 = self.args.get("quad_cap_m", QUAD_CAP_M) * 1_000_000;
        // played on screen, beside the window: a first start after an update makes every pipeline anew, for minutes
        // (boot=1 does this off-screen too, to check it; measured runs wait for it here)
        if play || self.run == "play" && self.args.get("boot", 0) == 1 {
            // (the window of a world left has the pointer held; Quit needs it)
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.making = Some(boot::Making::start(window, self.args.clone(), cap, self.settings.get(S::UiScale)));
            return;
        }
        let t = Instant::now();
        let surface = Gpu::surface(&window);
        let made = Gpu::new(window, surface, &self.args, cap);
        self.graphics_made(made, t.elapsed().as_secs_f64());
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, ev: WindowEvent) {
        // Windows' modal move and size loop sends events but no about_to_wait: a held title bar is no freeze
        if let Some(b) = &self.beat {
            b.beat();
        }
        if let Some(m) = &mut self.making {
            if let WindowEvent::Focused(f) = ev {
                self.focused = f;
            }
            if m.event(&ev) {
                el.exit();
            }
            return;
        }
        // any key or click ends the splash, and does nothing else; one made while the game still started (Windows hands
        // it over at the first frames) ends nothing. An update's loading screen stands before the splash, its Quit live
        if self.splash.is_some() && self.loading.is_none() && matches!(ev, WindowEvent::KeyboardInput { event: KeyEvent { state: ElementState::Pressed, .. }, .. } | WindowEvent::MouseInput { state: ElementState::Pressed, .. }) {
            if self.splash.flatten().is_some_and(|t| t.elapsed().as_secs_f32() > 0.3) {
                self.splash = None;
                self.menu_since = Instant::now();
                eprintln!("[technoape] splash skipped");
            }
            return;
        }
        match ev {
            WindowEvent::CloseRequested => {
                self.finish();
                el.exit();
            }
            WindowEvent::KeyboardInput { event: KeyEvent { physical_key: PhysicalKey::Code(code), logical_key, state, text, repeat, .. }, .. } => {
                // (held, one of these opened and shut its page for as long as it was down)
                if repeat && state == ElementState::Pressed && menu::once(code) {
                    return;
                }
                // a text field's keys (bugs/2026-11-29_15-21-22): the arrows, Home, End, Delete, Backspace and Ctrl's
                // A, Z, Y, C, X, V by the layout's letter
                let letter = match &logical_key {
                    winit::keyboard::Key::Character(s) => s.chars().next().map(|c| c.to_ascii_lowercase()),
                    _ => None,
                };
                let field_key = textedit::key_act(code, letter, self.ctrl, self.shift);
                // a picture of any screen (ADR 0625), but while a key is chosen or its key types
                let types = text.as_ref().is_some_and(|t| !t.chars().any(char::is_control));
                if (self.menu.is_some() || self.texting()) && !types && self.rebind.is_none() && self.settings.acts_of(Bind::Key(code)).any(|a| a == settings::Act::Shot) {
                    self.photo_grab |= state == ElementState::Pressed && !repeat && self.loaded_at.is_some();
                    return;
                }
                // (held since before a line was opened, a walking key would fill it)
                if state == ElementState::Pressed && !repeat {
                    self.text_key = self.texting().then_some(code);
                }
                if self.texting() && repeat && self.text_key != Some(code) {
                    return;
                }
                if self.texting() {
                    // the chat's bar or the report's form takes the keys; Esc closes it
                    if state == ElementState::Pressed {
                        match code {
                            KeyCode::Escape => self.act("cancel"),
                            // the console's own key closes it from its line
                            c if !repeat && self.menu == Some(Menu::Console) && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Console) => self.act("console"),
                            // F3 still works over the console (F9's form would need the typing line: close the console first)
                            KeyCode::F3 if self.menu == Some(Menu::Console) => self.act("f3"),
                            KeyCode::Enter | KeyCode::NumpadEnter => self.act("enter"),
                            _ if field_key.is_some() => self.act(field_key.as_deref().unwrap()),
                            KeyCode::ArrowUp => self.act("earlier"),
                            KeyCode::ArrowDown => self.act("later"),
                            KeyCode::Tab => self.act("tab"),
                            _ => {
                                if let Some(t) = text.filter(|t| !t.chars().any(char::is_control)) {
                                    self.act(&format!("type:{t}"));
                                }
                            }
                        }
                    }
                    return;
                }
                // the journal's and the guides' search, while it takes the keys: Enter opens the first it found, Esc lets it go
                if self.search_on && matches!(self.menu, Some(Menu::Book | Menu::Guide | Menu::Prints)) && state == ElementState::Pressed {
                    match code {
                        KeyCode::Escape => self.act("unfocus"),
                        KeyCode::Enter | KeyCode::NumpadEnter => self.find_first(),
                        KeyCode::F3 => self.act("f3"),
                        KeyCode::F9 => self.act("f9"),
                        _ if field_key.is_some() => self.act(field_key.as_deref().unwrap()),
                        _ => {
                            if let Some(t) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
                                self.act(&format!("type:{t}"));
                            }
                        }
                    }
                    return;
                }
                // the guide's key (ADR 0239): held over a thing opens its guide, in a guide it closes it (not while
                // creative's search tab types)
                // (in the world the key's other actions still go through `bind_event`)
                if !repeat && self.photo.is_none() && self.settings.acts_of(Bind::Key(code)).any(|a| a == settings::Act::Guide) && !(self.menu == Some(Menu::Inventory) && self.search_on) && matches!(self.menu, None | Some(Menu::Inventory | Menu::Guide)) {
                    self.guide_key(state == ElementState::Pressed);
                    if self.menu.is_some() {
                        return;
                    }
                }
                if self.menu == Some(Menu::Inventory) && state == ElementState::Pressed {
                    // the inventory (ADR 0075): `inventory::inv_key_acts` routes the key (its key or Esc closes it,
                    // the focused search types, R, U and A over an item)
                    let acts: Vec<settings::Act> = self.settings.acts_of(Bind::Key(code)).collect();
                    // the focused search's own keys first
                    if let Some(k) = field_key.filter(|_| self.search_on) {
                        self.act(&k);
                        return;
                    }
                    // F1's console over the inventory too, unless its search is typing (ADR 0281)
                    if !repeat && !self.search_on && acts.contains(&settings::Act::Console) {
                        self.act("console");
                        return;
                    }
                    for a in inventory::inv_key_acts(code, text.as_deref(), self.search_on, self.recipe_view.open, repeat, &acts) {
                        self.act(&a);
                    }
                    return;
                }
                if self.menu.is_some() {
                    if state == ElementState::Pressed && self.rebind.is_some() {
                        // a key row waits for its key: Esc leaves it as it was, Backspace clears it
                        // the Enter or arrow still held from choosing the row repeats; that is no answer
                        match code {
                            _ if repeat => {}
                            KeyCode::Escape => self.rebind = None,
                            KeyCode::Backspace => self.bind_to(None),
                            c if Bind::Key(c).name() != "?" => self.bind_to(Some(Bind::Key(c))),
                            _ => {}
                        }
                    } else if state == ElementState::Pressed && !repeat && self.lay_key(code, letter) {
                        // (a blueprint in hand over the map: turned, taken back, put away)
                    } else if state == ElementState::Pressed {
                        // the menus take Esc, the arrows and Enter; the numbers, a report and the playtest menu by their own keys too
                        let bound = |a: settings::Act| !repeat && self.settings.acts_of(Bind::Key(code)).any(|b| b == a);
                        match code {
                            KeyCode::Escape => self.act("esc"),
                            // F1's console opens over any page and closes with its key (ADR 0281)
                            c if !repeat && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Console) => self.act("console"),
                            _ if bound(settings::Act::Overlay) => self.act("f3"),
                            _ if bound(settings::Act::Bug) => self.act("f9"),
                            _ if bound(settings::Act::Playtest) => self.act("f10"),
                            KeyCode::ArrowDown => self.act("next"),
                            KeyCode::ArrowUp => self.act("prev"),
                            KeyCode::ArrowRight => self.act("nudge+"),
                            KeyCode::ArrowLeft => self.act("nudge-"),
                            KeyCode::Enter | KeyCode::NumpadEnter => self.act("go"),
                            KeyCode::Delete => self.act("remove"),
                            // the settings screen's tabs
                            KeyCode::KeyQ | KeyCode::KeyE if matches!(self.menu, Some(Menu::Page(_))) => self.act(if code == KeyCode::KeyQ { "tab:prev" } else { "tab:next" }),
                            // Tab switches what the globe shows (ADR 0241)
                            KeyCode::Tab if !repeat && self.menu == Some(Menu::Globe) => self.act("globe:mode"),
                            // the globe's own key closes it as it opened it
                            c if !repeat && self.menu == Some(Menu::Globe) && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Factory) => self.act("factory"),
                            c if !repeat && matches!(self.menu, Some(Menu::Globe)) && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Map) => self.act("map"),
                            KeyCode::Space if self.menu == Some(Menu::Guide) => self.guide_act("pause"),
                            KeyCode::KeyR if self.menu == Some(Menu::Guide) => self.guide_act("again"),
                            c if !repeat && self.menu == Some(Menu::Prints) && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Prints) => self.act("prints"),
                            c if !repeat && self.menu == Some(Menu::Book) && self.settings.acts_of(Bind::Key(c)).any(|a| a == settings::Act::Journal) => self.act("journal"),
                            _ => {}
                        }
                    }
                    return;
                }
                if code == KeyCode::Escape && self.run != "play" {
                    self.finish();
                    el.exit();
                } else if code == KeyCode::Escape {
                    if state == ElementState::Pressed {
                        self.act("esc");
                    }
                } else {
                    // the settings' bindings say what a key does (docs/design/settings.md, Keys)
                    // a key that types "/" opens the chat on a command wherever the layout has it, and its own
                    // actions stay quiet for that press (ADR 0023; on a German board it is shift and 7)
                    let down = state == ElementState::Pressed;
                    let slash = down && !repeat && text.as_deref() == Some("/");
                    if self.print_repeat(code, down, repeat) || down && !repeat && self.print_key(code, letter) {
                        return;
                    }
                    // (a repeat only holds the key again, after a page let go of all: held, the inventory's own key
                    // closed its screen and opened it again)
                    self.bind_event(Bind::Key(code), down, !slash && !repeat);
                    if slash {
                        self.act("/");
                    }
                }
            }
            // AltGr is Ctrl with Alt on Windows: its letters (Polish ą, ż) type, they are no shortcuts
            WindowEvent::ModifiersChanged(m) => (self.shift, self.ctrl) = (m.state().shift_key(), m.state().control_key() && !m.state().alt_key()),
            WindowEvent::CursorMoved { position, .. } => {
                self.globe_move((position.x as f32 / self.ui(), position.y as f32 / self.ui()));
                self.guide_move((position.x as f32 / self.ui(), position.y as f32 / self.ui()));
                self.book_move((position.x as f32 / self.ui(), position.y as f32 / self.ui()));
                self.pointer = (position.x as f32 / self.ui(), position.y as f32 / self.ui());
                self.sel = None;
                self.slide();
                self.inv_drag_over();
            }
            WindowEvent::MouseInput { state: ElementState::Released, .. } if self.inv_drag.is_some() || self.inv_sweep.is_some() || self.cutter.as_ref().is_some_and(|c| c.drag.is_some()) => self.inv_release(),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if self.drag.is_some() || self.dock_drag => {
                (self.drag, self.dock_drag) = (None, false);
                self.save_settings();
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if self.guide.open.as_ref().is_some_and(|o| o.drag.is_some()) => {
                self.guide.open.as_mut().unwrap().drag = None;
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if self.book.drag.is_some() && self.menu == Some(Menu::Book) => self.book.drag = None,
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if self.globe.drag.is_some() && self.menu == Some(Menu::Globe) => self.globe_release(),
            WindowEvent::MouseWheel { delta, .. } if self.menu == Some(Menu::Globe) && !self.texting() => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                self.globe_wheel(y);
            }
            WindowEvent::Resized(size) if (self.run == "play" && self.onscreen) || self.run == "view" => self.resize(size.width, size.height),
            WindowEvent::Focused(f) => {
                self.focused = f;
                // a key held as the window lost the keyboard is never seen let go (the review of ADR 0118: Ctrl
                // through an alt-tab sprinted on)
                if !f {
                    self.keys.clear();
                    // a press held in the inventory whose release is never seen (the review)
                    (self.inv_drag, self.inv_sweep) = (None, None);
                    self.book.drag = None;
                    self.guide.hold = None;
                    self.gestures.wheel = None;
                    // nor a button, nor a zoom, a pick-up, a slider or the dock dragged
                    self.hands_off();
                    self.zoomed &= self.settings.at(S::ZoomMode) == 1;
                    (self.drag, self.dock_drag) = (None, false);
                }
                // the pointer's hold is set again on coming back
                if f {
                    self.cursor_free = None;
                }
            }
            // the report's form over everything: a click on what it is about chooses that
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if self.bug.is_some() => self.act("bugclick"),
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } if self.menu_takes_press() => {
                if self.rebind.is_some() {
                    if let Some(b) = mouse_bind(button) {
                        self.bind_to(Some(b));
                    }
                } else {
                    self.menu_click(button == MouseButton::Right);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.menu.is_some() && (!self.texting() || self.menu == Some(Menu::Console)) => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                self.scroll_by(if y > 0.0 { -1 } else { 1 });
            }
            // the open chat: the wheel scrolls its lines, a click goes to a line's place
            WindowEvent::MouseWheel { delta, .. } if self.typing.is_some() => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                // a touchpad's small steps add up (each alone rounds to no line)
                self.chat_wheel += y * 3.0;
                let n = self.chat_wheel.trunc();
                self.chat_wheel -= n;
                if n != 0.0 {
                    self.act(&format!("chatwheel:{}", n as i64));
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if self.typing.is_some() && self.menu != Some(Menu::Console) => self.act("chatclick"),
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } if self.texting() || self.menu.is_some() => {}
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(b) = mouse_bind(button) {
                    self.bind_event(b, state == ElementState::Pressed, true);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                if y != 0.0 {
                    self.act(if (y > 0.0) != self.settings.on(S::InvertWheel) { "up" } else { "down" });
                }
            }
            _ => {}
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, ev: DeviceEvent) {
        if let (DeviceEvent::MouseMotion { delta }, false) = (ev, self.texting() || self.menu.is_some()) {
            self.mouse.0 += delta.0;
            self.mouse.1 += delta.1;
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.gpu.is_none() {
            // a later session on the same event loop may not be resumed again: it starts here
            self.resumed(el);
            if let Some(m) = &mut self.making {
                if let Some(b) = &self.beat {
                    b.beat();
                }
                if !m.done() {
                    m.draw();
                    return;
                }
                let (made, secs) = self.making.take().unwrap().take();
                self.graphics_made(made, secs);
            }
            if self.gpu.is_none() {
                return;
            }
        }
        // (a lost GPU never draws again: play ends as a closed window does, so the local server saves; an off-screen run
        // exits with 2, `surface_gives_up`)
        if self.done || self.onscreen && gpu::DEVICE_LOST.load(Ordering::Relaxed) {
            el.exit();
            return;
        }
        if self.revert.as_ref().is_some_and(|r| Instant::now() >= r.1) {
            self.undo_display();
        }
        if self.run == "play" {
            self.sync_cursor();
        }
        // the frame cap (docs/design/settings.md, Display): sleep up to the next frame's time
        if let Some(hz) = self.cap_hz() {
            let now = Instant::now();
            if self.next_frame > now {
                std::thread::sleep(self.next_frame - now);
            }
            self.next_frame = self.next_frame.max(now) + Duration::from_secs_f64(1.0 / hz);
        }
        if let Some(b) = &self.beat {
            b.beat();
        }
        if self.freeze > 0.0 && self.start.elapsed().as_secs_f64() > 3.0 {
            eprintln!("[technoape] freeze={}: the frame thread sleeps", self.freeze);
            std::thread::sleep(Duration::from_secs_f64(std::mem::take(&mut self.freeze)));
        }
        self.frame();
    }
}

/// The game: reads the command line's key=value pairs and runs until the window closes.
pub fn main() {
    // a panic writes bugs/<UTC time>-crash/ first (bugs/2026-11-29_15-30-09: the release build aborts, its message was lost)
    engine::crash::install(concat!("technoape ", env!("TECHNOAPE_BUILD")), console::crash_tail);
    console::attach();
    engine::prof::name_thread("frame");
    let mut args = parse_args(std::env::args().skip(1));
    // crash=1: a panic on purpose, to see the crash's report written
    assert!(args.get("crash", 0) != 1, "crash=1: a panic on purpose");
    if args.0.contains_key("bake_only") {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(menu::bake_only(&raw));
    }
    if args.0.is_empty() {
        // started without arguments (a double click, playtest/): the title menu on screen, in the repository the
        // exe sits in, so saves/ and bugs/ are the usual ones
        args.0.extend(TITLE_ARGS.iter().filter_map(|a| a.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())));
        let exe = std::env::current_exe().unwrap_or_default();
        if let Some(r) = exe.ancestors().skip(1).find(|d| d.join("Cargo.toml").exists() && d.join("crates").is_dir()) {
            let _ = std::env::set_current_dir(r);
        }
        // the friends' build: a newer one on the Tower is taken under the title's bar before play (`update`)
        if update::folder().is_some_and(|(d, _)| update::newer(&d).is_some()) {
            args.0.insert("update".into(), "1".into());
        }
        // the splash NVIDIA's licence asks for, before the title (not when the title comes back from a world; after an
        // update that failed too)
        args.0.insert("splash".into(), "1".into());
    }
    let threads: usize = args.get("threads", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8).saturating_sub(2).max(1));
    // workers below normal priority can never preempt the frame thread (speed-lever spike, ADR 0012)
    let low = args.get("low_workers", 1) == 1;
    LOW_WORKERS.store(low, std::sync::atomic::Ordering::Relaxed);
    if low {
        let _ = engine::same::THREAD_START.set(sys::below_normal);
    }
    rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("worker {i}")).start_handler(move |_| if low { sys::below_normal() }).build_global().unwrap();
    // one window for the whole program (ADR 0073): the title menu and every world are sessions on one event loop,
    // each starting the next in the same window (a fresh process per world swapped windows, bug 2026-11-11_17-37-12)
    let mut el = EventLoop::new().unwrap();
    let mut window = None;
    while let Some((next, win)) = session(args, &mut el, threads, window) {
        if next.iter().any(|a| a == update::RESTART) {
            if let Some((dir, exe)) = update::folder() {
                update::restart(&dir, &exe, next.iter().filter(|a| *a != update::RESTART));
            }
            return;
        }
        args = parse_args(next.into_iter());
        window = win;
    }
}

/// `key=value` arguments; anything else is left out.
fn parse_args(a: impl Iterator<Item = String>) -> Args {
    Args(a.filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect())
}


/// Why a server whose `Welcome` names these block and item hashes is not this build's, in words for the title; None
/// when it is (bugs/2026-11-30_18-48-24-crash: the two asserts that stood here ended the game).
fn other_build(blocks: u64, items: u64) -> Option<&'static str> {
    if blocks != engine::blocks::BLOCKS.hash {
        Some("The server runs another version (other blocks): update the game")
    } else if items != engine::items::ITEMS.hash {
        Some("The server runs another version (other items): update the game")
    } else {
        None
    }
}

/// Whether a join that fails sends this run back to the title with the reason: a player's, on screen. A scripted,
/// off-screen or measured run stops with it instead, so its caller sees the failure.
fn to_title(run: &str, args: &Args) -> bool {
    run == "play" && args.0.contains_key("connect") && args.get("onscreen", 0) == 1
}

/// Where a played `connect=` run goes whose server is of another build. A friends' build takes the home server's own by itself and joins again
/// (`after=`); one that cannot, or whose update is not handed out yet, goes to the title with the reason.
fn update_and_join(args: &Args, why: &str) -> Vec<String> {
    let home = menu::server_addr(&args.s("connect", "")) == menu::TOWER;
    let folder = update::folder().filter(|_| home);
    let ready = folder.is_some().then(|| folder.as_ref().is_some_and(|(d, _)| update::newer(d).is_some()));
    refused(args, why, ready)
}

/// `update_and_join`'s arguments; `ready`: whether an update waits, None for a build or a server that has none.
fn refused(args: &Args, why: &str, ready: Option<bool>) -> Vec<String> {
    match ready {
        Some(true) => {
            let mut a = title_with_note(args, "");
            a.retain(|a| !a.starts_with("note="));
            a.extend(["update=1".into(), format!("after={}", args.s("connect", "")), format!("name={}", args.s("name", "player"))]);
            a
        }
        // (the server is put out some minutes before the game its page hands out: `tools/deploy.sh`)
        Some(false) => title_with_note(args, "The server and your game differ: an update is on its way. Try again in a few minutes"),
        None => title_with_note(args, why),
    }
}

/// What the updated game starts with (`refused`): the server joined as the same player, or nothing, the title.
fn join_after(args: &Args) -> Vec<String> {
    let Some(addr) = args.0.get("after") else { return Vec::new() };
    let mut a: Vec<String> = ["run=play".into(), "onscreen=1".into(), format!("connect={addr}"), format!("name={}", args.s("name", "player"))].into();
    a.extend(args.0.get("settings").map(|s| format!("settings={s}")));
    a
}

/// The title's line for a server that does not answer (the home server is reached over Tailscale, ADR 0130).
fn no_answer(addr: &str) -> String {
    format!("No answer from the server at {addr}. Is Tailscale on and signed in?")
}

/// The title's arguments with a line to show there: where a played `connect=` run goes when the server refuses it.
fn title_with_note(args: &Args, note: &str) -> Vec<String> {
    let mut a: Vec<String> = TITLE_ARGS.iter().map(|s| s.to_string()).collect();
    a[1] = format!("onscreen={}", args.get("onscreen", 0));
    a.extend(["seconds", "settings"].iter().filter_map(|k| args.0.get(*k).map(|v| format!("{k}={v}"))));
    a.push(format!("note={note}"));
    a
}


/// One world (or the title's) in `window`, or a new window when there is none yet: runs until it closes, and
/// returns what to start next in the same window.
fn session(mut args: Args, el: &mut EventLoop<()>, threads: usize, mut window: Option<Arc<Window>>) -> Option<(Vec<String>, Option<Arc<Window>>)> {
    // join=host:port: the title screen downloading a server's map under its bar (a connect= run that lacked it
    // started this); the join starts first, and the title's own world is a small one with no save
    let loading = args.0.get("join").map(|addr| menu::Loading::join(addr.clone(), args.s("name", "player"), menu::joined_args(&args.0)));
    // update=1 (`main`): the Tower's newer build downloaded and laid over the folder under the title's bar, then started
    let loading = loading.or_else(|| {
        let (dir, exe) = update::folder().filter(|_| args.get("update", 0) == 1)?;
        let then = std::iter::once(update::RESTART.into()).chain(join_after(&args)).collect();
        Some(menu::Loading::start(then, "Updating TechnoApe", move || update::run(dir, exe)))
    });
    if loading.is_some() {
        for (k, v) in [("run", "play"), ("title", "1"), ("save", "0"), ("record", "0"), ("planet", "768")] {
            args.0.insert(k.into(), v.into());
        }
        args.0.remove("moon");
    }
    // run=impact (ADR 0230): a played run with no save, setting F10's big meteorite off at 4 s (time for a `/goto luna`
    // act to land), watched from the side for 30 s (acts= and seconds= add to or change that). `destroyer=1`: the
    // planet destroyer (ADR 0338), watched 130 s: its 30 s coming in, its crater forming and its dust going up.
    if args.s("run", "") == "impact" {
        let destroyer = args.s("destroyer", "0") == "1";
        let acts = format!("4:playtest:{}", play::PLAYTEST.len() + destroyer as usize);
        let acts = args.0.get("acts").map_or(acts.clone(), |a| format!("{acts},{a}"));
        args.0.insert("acts".into(), acts);
        for (k, v) in [("run", "play"), ("save", "0"), ("seconds", if destroyer { "130" } else { "30" })] {
            args.0.entry(k.into()).or_insert(v.into());
        }
        args.0.insert("run".into(), "play".into());
    }
    let run = args.s("run", "stand");
    let clips = (run == "play" || args.0.contains_key("gif")).then(clip::Clips::new);
    if run == "meshbench" {
        sys::meshbench(&args.0);
        return None;
    }
    // The world comes from the server: remote (connect=host[:port]) or local on its own thread (planet= and moon= are
    // columns per face edge, 1 m each, ADR 0033: 6144 the 4 km planet for testing, 12288 the 8 km standard, 768 the
    // benchmark's 500 m class). On a worker under the loading screen when played on screen (`boot::wait`).
    let start = || {
        let mut local_server = None;
        let mut tick_log = None;
        let (mut save_path, mut rec_path) = (None, None);
        // a local server's world, built once: the client takes its bodies (shared, `World::fresh`) instead of making
        // every body again from the maps (a 4 km Terra costs about 4 s, and it stood twice in a local load)
        let mut shared: Option<World> = None;
        let mut link: Link<ToServer, ToClient> = match args.0.get("connect") {
            Some(addr) => {
                let addr = menu::server_addr(addr);
                let link = std::net::TcpStream::connect(&addr).map_err(|e| e.to_string()).and_then(|s| net::join(s).map_err(|e| format!("{e:?}")));
                match link {
                    Ok(l) => l,
                    // a friend without Tailscale on clicked Multiplayer and the game closed (their crash.md, 2026-11-30)
                    Err(e) if to_title(&run, &args) => {
                        eprintln!("[technoape] {addr}: {e}");
                        return Err(title_with_note(&args, &no_answer(&addr)));
                    }
                    Err(e) => panic!("connect to the server at {addr}: {e}"),
                }
            }
            None => {
                let (accept_tx, accept_rx) = std::sync::mpsc::channel();
                // a played world is the 8 km Terra unless planet= says (ADR 0265); the measured runs keep the 4 km one
                let planet = args.get("planet", if run == "play" { engine::bodies::NEW_TERRA } else { BODIES[0].n });
                // Luna follows Terra's size (ADR 0041); moon= still overrides it, for tests
                let (moon, seed) = (args.get("moon", engine::bodies::moon_columns(planet)), args.get("seed", 1337));
                // the flight recorder (ADR 0011): on for play on screen, or wherever record= says
                let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let rec = args.0.get("record").cloned().or((args.get("onscreen", 0) == 1).then(|| format!("out/rec/play-{unix}.rec")));
                // saves (ADR 0016): play keeps one per seed and planet under saves/, save= names another, save=0 none
                // (creatures=0 keeps no save: its empty herds would be written over the save's)
                let save = args.0.get("save").cloned().or((run == "play").then(|| format!("saves/seed-{seed}-planet-{planet}.sav"))).filter(|s| s != "0" && args.get("creatures", 1) != 0);
                // (the first time this build opens it the world is set aside as it was: an update that spoils it can be taken back)
                if let Some(Err(e)) = save.as_deref().filter(|_| run == "play").map(|p| worlds::back_up(std::path::Path::new(p), gpu::BUILD)) {
                    eprintln!("[technoape] the world could not be backed up before this update: {e}");
                }
                let mut server = match save.as_deref().map(std::path::Path::new).filter(|p| p.exists()) {
                    Some(p) => {
                        // a save this build cannot read stops the game rather than being overwritten
                        let s = server::save::Save::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                        eprintln!("[technoape] carrying on from {} ({} edited cells)", p.display(), s.edits.len());
                        let mut s = Server::from_save(s, accept_rx);
                        s.read_herds(p);
                        s
                    }
                    // a new world of the newest generation, or `gen=`
                    None => Server::baked_warp(planet, moon, seed, 0.0, server::gen_arg(args.get("gen", -1), args.get("flat", 0), args.get("city", 0)), accept_rx),
                };
                // sea=: its sea so many metres over where it first stood, or under with a minus, from the start
                if let Some(m) = args.0.get("sea").and_then(|m| m.parse().ok()) {
                    server.lay_sea(m);
                }
                server.autosave = save.clone().map(|p| (p.into(), 30 * TICK_HZ as u64));
                server.live_data = true;
                // creatures=0: herds with no rows, so no animal is ever made; the fixed viewpoints' animals stood
                // wherever the ticks of a slow or quick load had walked them (the kinds stay: the wire's list is the
                // same). No live data then: its first look would read herds.toml back in.
                if args.get("creatures", 1) == 0 {
                    server.herds = engine::herds::Herds::parse(include_str!("../../../data/creatures.toml"), "", seed).unwrap();
                    server.live_data = false;
                }
                // flow=0: the water lies as it was (`Server::still_water`): a fixed view's shore is the same however
                // many ticks its load took
                server.still_water = args.get("flow", 1) == 0;
                // the in-process server's tick is watched at twice the frame's limit (the freeze watchdog, ADR 0467)
                server.watchdog_s = 2.0 * args.get("watchdog", 5.0f64);
                save_path = save;
                if let Some(r) = rec.filter(|r| r != "0") {
                    rec_path = Some(r.clone());
                    match server.record(std::path::Path::new(&r)) {
                        Ok(()) => eprintln!("[technoape] recording to {r}"),
                        Err(e) => eprintln!("[technoape] not recording: {e}"),
                    }
                    // every on-screen session records: the newest 20 of them are kept, this one among them
                    if r.starts_with("out/rec/") {
                        if let Err(e) = server::prune_recordings(std::path::Path::new("out/rec"), 20) {
                            eprintln!("[technoape] out/rec/ not pruned: {e}");
                        }
                    }
                }
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let st = stop.clone();
                // every tick's time: the benchmark's numbers (ADR 0025, S) and F3's graph in play
                let v = Arc::new(std::sync::Mutex::new(Vec::new()));
                server.tick_ms = Some(v.clone());
                tick_log = Some(v);
                // the client's world is this one's bodies, shared (no edits yet: those come as the server's messages)
                shared = Some(server.world.fresh());
                local_server = Some((stop, std::thread::Builder::new().name("server".into()).spawn(move || server.run(TICK_HZ, &st)).expect("the server's thread")));
                let (c, s) = net::local();
                accept_tx.send(s).unwrap();
                if run == "sim" {
                    sim::start(accept_tx.clone(), args.get("bots", 4), seed as u64);
                }
                c
            }
        };
        link.send(ToServer::hello(args.s("name", "player")));
        // weather=: a forced weather from the start, for filming (ADR 0076, the server's /weather)
        if let Some(w) = args.0.get("weather") {
            link.send(ToServer::Chat(format!("/weather {w}")));
        }
        // watch=<player>: through its eyes, as a spectator (pov.rs)
        if args.0.contains_key("watch") {
            link.send(ToServer::Chat("/playmode spectator".into()));
        }
        // (mode=creative: a new world made creative on its page; a world carried on keeps each player's own mode)
        if run != "play" || args.s("mode", "") == "creative" {
            link.send(ToServer::Creative(true)); // the edit benchmark places stone it never dug
        }
        // a server whose block and item files are not the build's sends them first (ADR 0134)
        let mut first = link.rx.recv_timeout(Duration::from_secs(10));
        if let Ok(ToClient::Defs { blocks, items }) = &first {
            if let Err(e) = engine::live::apply(blocks, items) {
                if to_title(&run, &args) {
                    return Err(title_with_note(&args, &format!("The server's blocks and items do not fit this game: {e}")));
                }
                panic!("the server's rows: {e}");
            }
            first = link.rx.recv_timeout(Duration::from_secs(10));
        }
        let (my_id, mut world, seed) = match first {
            Ok(ToClient::Welcome { version, id, seed, bodies, blocks, items, gen }) => {
                // a server of another wire version: the reason, before anything else of its Welcome is read
                if let Some(why) = engine::net::other_version(version, engine::net::PROTOCOL) {
                    eprintln!("[technoape] the server speaks version {version}, this game {}", engine::net::PROTOCOL);
                    if to_title(&run, &args) {
                        return Err(update_and_join(&args, &why));
                    }
                    panic!("{why}");
                }
                if let Err(why) = engine::world::known_generation(gen).and_then(|g| engine::bodies::known_bodies(bodies.len(), g)) {
                    if to_title(&run, &args) {
                        return Err(update_and_join(&args, &why));
                    }
                    panic!("{why}");
                }
                if let Some(why) = other_build(blocks, items) {
                    // a player goes back to the title with the reason; a scripted or measured run fails loudly
                    if to_title(&run, &args) {
                        return Err(update_and_join(&args, why));
                    }
                    panic!("{why} (data/blocks.toml, data/items.toml)");
                }
                // the baked maps (ADR 0043): a local server's world is taken as it stands (`shared`, its bodies made
                // once), else the maps from the disk or the server
                // (a local server's body loaded on approach is not looked up here at all: step 6b, below)
                let local = !args.0.contains_key("connect");
                let rows = engine::bodies::of(gen);
                let world = match shared.take() {
                    Some(w) => w,
                    None => {
                        let kept: Vec<_> = bodies.iter().enumerate().map(|(i, &(n, h))| h.filter(|h| !(*h == engine::world::UNMADE || local && engine::world::lazy_row(rows, i))).and_then(|h| engine::bake::find(seed, n, Some(h)))).collect();
                        let missing = bodies.iter().zip(&kept).enumerate().any(|(i, (b, k))| b.1.is_some_and(|h| h != engine::world::UNMADE) && k.is_none() && !(local && engine::world::lazy_row(rows, i)));
                        if args.0.contains_key("connect") && missing && run == "play" && args.get("joined", 0) != 1 {
                            // in play, a map to download comes in on the title screen, under its bar, which joins after it
                            // (once: the run it starts has joined=1 and fetches here if the map is still not kept)
                            drop(link);
                            if let Some((stop, thread)) = local_server {
                                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                                let _ = thread.join();
                            }
                            return Err(menu::join_args(&args.0));
                        }
                        // a body loaded on approach (step 6b) is a stub: its map is checked (kept, or downloaded from a remote
                        // server, as every body's) and let go, and its loader makes it again from the disk when it nears
                        let list = bodies
                            .iter()
                            .zip(kept)
                            .enumerate()
                            .map(|(i, (&(n, h), k))| Ok(match h {
                                Some(h) if engine::world::lazy_row(rows, i) => {
                                    // (a remote server's map not kept here comes now, is kept under its name and let go)
                                    if k.is_none() && !local && h != engine::world::UNMADE {
                                        engine::net::fetch_map(&mut link, i, seed, n, h)?;
                                    }
                                    (n, engine::world::Source::Later(h))
                                }
                                h => (n, engine::world::Source::Now(h.map(|h| k.map_or_else(|| engine::net::fetch_map(&mut link, i, seed, n, h), Ok)).transpose()?)),
                            }))
                            .collect::<Result<_, String>>();
                        let list = match list {
                            Ok(l) => l,
                            // (the server gone, or stopped, as its map came)
                            Err(e) if to_title(&run, &args) => return Err(title_with_note(&args, &e)),
                            Err(e) => panic!("{e}"),
                        };
                        World::of_sources(rows, list, seed, 0.0, gen)
                    }
                };
                (id, world, seed)
            }
            // a server restarting takes the connection and drops it, or is silent while it loads: the game closed on every
            // player who tried again then
            Err(e) if to_title(&run, &args) => {
                eprintln!("[technoape] no welcome from the server: {e}");
                return Err(title_with_note(&args, "The server did not let you in: it may be starting. Try again in a minute."));
            }
            other => panic!("no welcome from the server: {other:?}"),
        };
        // the far chunks' summary of the edits is the client's (ADR 0109)
        world.open_far();
        engine::bake::report("the client's world", 0.95);
        // a run that stands on a body loaded on approach (body=2, Mars; step 6b) has its ground before it stands: at
        // the load, not in a frame
        if run == "stand" {
            let bi = args.get("body", 0usize);
            if let Some(load) = world.loader(bi) {
                let b = load().unwrap_or_else(|e| panic!("{e}"));
                world.put(bi, b);
            }
        }
        Ok((link, local_server, tick_log, save_path, rec_path, my_id, world, seed))
    };
    // One window from the double click on (ADR 0281): a played session's slow start under a loading screen; measured
    // runs start as before, with no window till the world is there (boot=1 does this off-screen too, to check it).
    let started = if run == "play" && (args.get("onscreen", 0) == 1 || args.get("boot", 0) == 1) {
        let settings = Settings::parse(&std::fs::read_to_string(args.s("settings", "settings.txt")).unwrap_or_default());
        let what = if args.get("title", 0) == 1 { "Starting the game" } else { "Loading the universe" };
        boot::wait(el, &mut window, &settings, what, args.get("onscreen", 0) == 1, start)
    } else {
        start()
    };
    let (link, local_server, tick_log, save_path, rec_path, my_id, mut world, seed) = match started {
        Ok(s) => s,
        Err(next) => return Some((next, window)),
    };
    // the waypoints live beside the save; a remote server's world has a file of its own here (none without either)
    let remote = args.0.get("connect").filter(|_| run == "play" && args.s("save", "") != "0").map(|a| menu::server_marks(a, &args.s("name", "player"), (seed, world.bodies[0].n, world.bodies[0].gen)));
    if remote.is_some() {
        // (one that cannot be made is told as the first waypoint is kept)
        let _ = std::fs::create_dir_all("saves/servers");
    }
    let waypoint_file = save_path.as_ref().map(|s| format!("{s}.waypoints")).or(remote);
    // the player's own to-do list beside them
    let notes_file = waypoint_file.as_ref().and_then(|f| f.strip_suffix(".waypoints")).map(|f| format!("{f}.notes"));
    // the server spawns players on the +y pole; the client starts its prediction there too
    let spawn = world.bodies[0].spawn_point();
    // run=sim stands at the spawn, among its players (sim.rs)
    if (run == "sim" || run == "view") && !args.0.contains_key("at") {
        let s = world.bodies[0].spawn;
        args.0.insert("at".into(), format!("{},{},{}", s.x, s.y, s.z));
    }
    // creature= (ADR 0053), model=, fxplay=, structure= and pour= stand at the spawn too, on land as the Studio's view
    // does (the +y pole of the baked planet can be open sea)
    if ["creature", "model", "fxplay", "structure", "pour"].iter().any(|k| args.0.contains_key(*k)) && !args.0.contains_key("at") {
        let s = world.bodies[0].spawn;
        args.0.insert("at".into(), format!("{},{},{}", s.x, s.y, s.z));
    }
    // place=di:dj:dl:block,... (a name, _ for a space) sets blocks around the stand point, the air block at its
    // feet the origin: lamps or metal in a shot without a session. Only the client's world has them.
    // fxedit=t:di:dj:dl:block,... does the same t seconds after loading, as a click would, with its effects
    // (ADR 0031; with fx=1): filmstrips of a break and a place
    let mut fx_edits = Vec::new();
    // pot=1 (a stand run's): every placed fire that takes a crucible is drawn with one in it (ADR 0325)
    let mut stand_pots = Vec::new();
    // turning=1 (a stand run's): every placed part of a shaft's line is drawn at work (ADR 0391)
    let mut stand_turning = Vec::new();
    let mut stand_working = Vec::new();
    let mut stand_poles = Vec::new();
    let mut pours: Vec<(f64, Block, u8)> = Vec::new();
    let erupt = args.0.get("erupt").and_then(|v| v.parse::<f64>().ok());
    let up = stand_at(&args).unwrap_or_else(|e| {
        eprintln!("[technoape] {e}");
        std::process::exit(1)
    });
    if run != "play" {
        let (place, fxedit, structure) = stand_args(&args, "data").unwrap_or_else(|e| {
            eprintln!("[technoape] {e}");
            std::process::exit(1)
        });
        // (depth=m: the stand point that far under the ground, in the rock: a pocket dug with place= `_`)
        // on the body= the stand is on (as `bench::pose`), not always Terra
        let bi = args.get("body", 0usize).min(world.bodies.len() - 1);
        let b = &world.bodies[bi];
        let feet = world.block_at(b.centre + up * (b.top(up) - stand_depth(&args, b, up) + 0.1));
        for (d, id) in place {
            world.set_block(Block { pos: feet.pos + d, ..feet }, id);
            if args.s("pot", "") == "1" && engine::recipes::RECIPES.furnace(id).is_some_and(|f| f.crucible.is_some()) {
                stand_pots.push(Block { pos: feet.pos + d, ..feet });
            }
            if args.s("turning", "") == "1" && (engine::shaft::SHAFTS.of(id).is_some() || engine::belt::runs(id).is_some()) {
                stand_turning.push(Block { pos: feet.pos + d, ..feet });
            }
            // (working=1: every placed block with a model plays its `working` state: a cooling tower's plume, [draft])
            if args.s("working", "") == "1" && BLOCKS.get(id).is_some_and(|d| d.model.is_some()) {
                stand_working.push(Block { pos: feet.pos + d, ..feet });
            }
            // (strung=1: the placed power poles strung each to the next, as the server sends them, [draft])
            if args.s("strung", "") == "1" && engine::power::is_pole(id) {
                stand_poles.push(Block { pos: feet.pos + d, ..feet });
            }
        }
        // structure=name[:seed] stands data/structures/<name>.toml grown from that seed, its anchor in the first air
        // over the stand point (ADR 0052); axes `models::cell_axes`, the Studio's `models::view_axes` made square.
        if let Some(s) = structure {
            let foot = world.air_over_ground(bi, up);
            for (d, id) in s.blocks(&BLOCKS) {
                world.set_block(Block { pos: foot.pos + IVec3::new(d[2], d[0], d[1]), ..foot }, id);
            }
        }
        for (t, d, id) in fxedit {
            fx_edits.push((t, Block { pos: feet.pos + d, ..feet }, id));
        }
        // pour=t:di:dj:dl:fluid: at t s, the bucket pours a data/fluids.toml fluid into the cell (liquids.md step 3).
        for one in args.s("pour", "").split(',').filter(|s| !s.is_empty()) {
            let f: Vec<&str> = one.split(':').collect();
            let num = |v: &str| v.parse::<i32>().ok().filter(|v| (-PLACE_REACH..=PLACE_REACH).contains(v));
            let parsed = (f.len() == 5).then(|| Some((f[0].parse::<f64>().ok().filter(|t| t.is_finite())?, IVec3::new(num(f[1])?, num(f[2])?, num(f[3])?), engine::fluids::FLUIDS.kind(f[4])?))).flatten();
            let Some((t, d, k)) = parsed else {
                eprintln!("[technoape] pour={one}: not t:di:dj:dl:fluid (fluids: {})", engine::fluids::FLUIDS.names());
                std::process::exit(1)
            };
            pours.push((t, Block { pos: feet.pos + d, ..feet }, k));
        }
        pours.sort_by(|a, b| b.0.total_cmp(&a.0));
        // the soonest last, whatever order they came in
        fx_edits.sort_by(|a: &(f64, Block, u16), b| b.0.total_cmp(&a.0));
    }
    // play's settings (ADR 0023); other runs keep defaults unless settings= names a file.
    let settings_file = args.s("settings", "settings.txt");
    let settings = if run == "play" || args.0.contains_key("settings") { Settings::parse(&std::fs::read_to_string(&settings_file).unwrap_or_default()) } else { Settings::default() };
    // the favourites beside them, read and kept on the same terms (favs= names another file)
    let favs_file = (run == "play" || args.0.contains_key("settings") || args.0.contains_key("favs")).then(|| args.0.get("favs").cloned().unwrap_or_else(|| std::path::Path::new(&settings_file).with_file_name("favourites.txt").to_string_lossy().into_owned()));
    // a file there but unreadable is never written over (the review: a failed read saved an empty list over it)
    let (favs_file, (favs, favs_unknown)) = match favs_file.as_ref().map(std::fs::read_to_string) {
        Some(Ok(s)) => (favs_file, inventory::favs_parse(&s)),
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => (favs_file, Default::default()),
        Some(Err(e)) => {
            eprintln!("[technoape] favourites {}: {e}; not kept this session", favs_file.unwrap_or_default());
            (None, Default::default())
        }
        None => (None, Default::default()),
    };
    // the pinned recipes beside both, on the same terms
    let pins_file = favs_file.as_ref().map(|f| std::path::Path::new(f).with_file_name("pinned.txt").to_string_lossy().into_owned());
    let pins = match pins_file.as_ref().map(std::fs::read_to_string) {
        Some(Ok(s)) => pins::Pins { file: pins_file, ..pins::Pins::parse(&s) },
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("[technoape] pinned recipes {}: {e}; not kept this session", pins_file.unwrap_or_default());
            Default::default()
        }
        _ => pins::Pins { file: pins_file, ..Default::default() },
    };
    // and the pack's locked places
    let locks_file = favs_file.as_ref().map(|f| std::path::Path::new(f).with_file_name("locked.txt").to_string_lossy().into_owned());
    let locks = match locks_file.as_ref().map(std::fs::read_to_string) {
        Some(Ok(s)) => locks::Locks { file: locks_file, ..locks::Locks::parse(&s) },
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("[technoape] locked places {}: {e}; not kept this session", locks_file.unwrap_or_default());
            Default::default()
        }
        _ => locks::Locks { file: locks_file, ..Default::default() },
    };
    if let Some(d) = args.0.get("sound_dir") {
        let _ = audio::DIR.set(d.into());
    }
    // sounds=1: every sound in numbers, as one JSON line, and nothing else
    if args.get("sounds", 0) == 1 {
        println!("{}", audio::report());
        return None;
    }
    // dump=1: what the file means, every row and key as one JSON line, and nothing else
    if args.get("dump", 0) == 1 {
        println!("{}", settings.json());
        return None;
    }
    SIZE.store((settings.get(S::Width) as u64) << 32 | settings.get(S::Height) as u64, Ordering::Relaxed);
    gpu::SCALE.store(upscale::percent(&args, &settings), Ordering::Relaxed);
    upscale::POST.store(upscale::post(&args, &settings), Ordering::Relaxed);
    // far colour (ADR 0352): on unless farcolour=0
    engine::world::FAR_COVER.store(args.get("farcolour", 1) == 1, Ordering::Relaxed);
    let opts = Opts {
        k: args.get("k", settings.get(S::Detail)),
        // merging inside a lattice with interpolated corners (ADR 0025 I2); greedy=0 draws every face
        greedy: args.get("greedy", 1) == 1,
        // fancy leaves (ADR 0069): the setting, or leaves=fancy|fast; frame.rs follows a change
        cutout: args.0.get("leaves").map_or(settings.at(S::Leaves) == 1, |v| v == "fancy"),
        horizon: args.get("horizon", 1) == 1,
        prefetch_s: args.get("prefetch", 0.5),
        // Queue refilled once a frame: 4 a worker (~8 ms of meshing) idled the frame's rest, and a /goto's ground came
        // in at half speed (bug 2026-11-25_19-56-57). 8 a worker (~3 ms) still idled most of a fast flight's frame: at
        // 300 m/s, detail 8, some 7,000 chunks missing; none at 32 (2026-11-28). An edit's remesh goes first
        // (`stream::Jobs`).
        max_inflight: args.get("inflight", threads * 32),
    };
    let cap: u32 = args.get("quad_cap_m", QUAD_CAP_M) * 1_000_000;
    let mut streamer = Streamer::new(&world, cap, opts);
    streamer.size_all = args.get("drop_home", 0) == 1;
    el.set_control_flow(ControlFlow::Poll);
    let lines_on = run == "play" && args.s("lines", "") == "stdin";
    let (acts, creative, shot) = (parse_acts(&args.s("acts", "")), run != "play", args.0.get("shot").cloned());
    // stops=file: one load, a picture at each of its lines (`bench::Stop`); the first line's place before anything reads `args`
    let stops = args.0.get("stops").map(|f| bench::stops(&std::fs::read_to_string(f).unwrap_or_else(|e| panic!("stops={f}: {e}")))).unwrap_or_default();
    if let Some(s) = stops.front() {
        s.put(&mut args);
        args.0.entry("shot".into()).or_insert_with(|| "out/stops.png".into());
    }
    let begin = args.get("time", 0.0);
    bench::over(&world, &mut args, begin);
    let time0 = args.0.get("sun").and_then(|d| d.parse().ok()).map_or_else(|| args.get("time", if run == "orbit" { orbit_start(&world) } else { 0.0 }), |d| bench::sun_time(&world, &args, d));
    bench::over(&world, &mut args, time0);
    let server_at = args.0.get("connect").map_or("on this machine".to_string(), |a| a.clone());
    // effects play in play and their own benchmark; elsewhere only with fx=1, so pictures repeat (ADR 0031)
    let fx = {
        let on = run == "play" || run == "fx" || args.get("fx", 0) == 1;
        let k = settings.at(S::Particles);
        let mut fx = fx::Fx::new(on, args.get("fx_cap", if run == "fx" { fx::CAP[2] } else { fx::CAP[k] }).min(MAX_FX), fx::SCALE[k], seed as u32);
        // play follows the Particles setting as the menu changes it
        if run == "play" && args.get("fx_cap", 0usize) == 0 {
            fx.setting = Some(k);
        }
        // data/effects.toml (effects=file another) read again when it changes (ADR 0050)
        if on {
            fx.watch(std::path::PathBuf::from(args.s("effects", "data/effects.toml")));
        }
        fx
    };
    let mut models = models::Models::new(&args);
    for b in stand_pots {
        models.set_pot(b, true);
    }
    // belted=item,... (a stand run's, with turning=1): every placed belt runs, those things by turns along its two lanes ([draft])
    let stand_eye = world.bodies[0].centre + up * (world.bodies[0].top(up) + args.get("eye", 1.7));
    let belted: Vec<engine::items::Stack> = args.s("belted", "").split(',').filter_map(|n| engine::items::ITEMS.named(&n.replace('_', " "))).map(|i| engine::items::Stack::new(i, 1)).collect();
    for b in stand_turning {
        models.set_machine(b, true, true);
        if !belted.is_empty() && engine::belt::runs(world.block(b)).is_some() {
            world.turning.insert(b, engine::shaft::LEVEL1);
            for k in 0..8 {
                world.belts.put(b, k % 2, engine::belt::Item::new(belted[(k % 2 + k / 4) % belted.len()], (k / 2) as f32 * engine::belt::GAP, 0));
            }
        }
    }
    for b in stand_working {
        models.set_state(b, Some("working"));
    }
    models.stand_spans = stand_poles.windows(2).map(|w| (w[0], w[1])).collect();
    models.lines = frame::pole_lines(&world, &models.stand_spans);
    world.set_spans(models.stand_spans.clone());
    // Globe pictures start on a worker; what was seen is kept by the save (ADR 0077); meridians as `App::meridian`.
    let mut globe = globe::State::new(
        &world.rows,
        (0..world.rows.len()).map(|b| if b == 0 { world.bodies[0].spawn_point() - world.bodies[0].centre } else { -DVec3::X }).collect(),
        save_path.as_ref().map(|s| format!("{s}.seen")),
    );
    globe.id = my_id;
    globe.gen = world.bodies[0].gen;
    // note=: a line the title shows as it opens (why a server refused the join)
    let note = args.0.get("note").cloned();
    let wind_arg = args.get("wind", 0.0f32);
    let (watchdog, freeze) = (args.get("watchdog", 5.0f64), args.get("freeze", 0.0));
    let splash: Option<Option<Instant>> = (args.get("splash", 0) == 1).then_some(None);
    let reading = (args.get("title", 0) == 1).then(|| std::thread::spawn(menu::read_worlds));
    let mut app = App {
        time0,
        stops,
        blue: blueprint::Prints::load(args.s("blueprints", "blueprints.txt").to_string()),
        args,
        gpu: None,
        rt: None,
        slots: ChunkSlots::default(),
        sea_big: Default::default(),
        gi: None,
        lamps: Vec::new(),
        lamps_at: (0, (0, u64::MAX)),
        tick_log,
        world,
        link,
        // (a stand of belts is where they are: what lies on them is drawn by how near the player is)
        me: phys::Player::at(if belted.is_empty() { spawn } else { stand_eye }, DVec3::X),
        prev: spawn,
        steps: Default::default(),
        next_step: 1,
        unsent: 1,
        spawned: false,
        edit_after: 0,
        skipped: 0,
        server_hunger: engine::vitals::MAX as f64,
        hunger: engine::vitals::MAX as f64,
        sprinted: false,
        smooth: DVec3::ZERO,
        debt: 0.0,
        drift_max: 0.0,
        keys: Default::default(),
        mouse: (0.0, 0.0),
        pitch: 0.0,
        turn: 0.0,
        tilt: 0.0,
        roll: 0.0,
        input: Input::default(),
        snaps: 0,
        tail_prev: 0.0,
        frame_end: None,
        last_move: Instant::now(),
        edits_applied: 0,
        players: 0,
        kinds: Vec::new(),
        swimmers: Vec::new(),
        kind_info: Vec::new(),
        animals: Default::default(),
        animal_hits: Default::default(),
        blows: Default::default(),
        corpses: Vec::new(),
        aim_animal: None,
        aim_from: Default::default(),
        streamer,
        run,
        start: Instant::now(),
        loaded_at: None,
        settled_at: None,
        surface_misses: 0,
        loaded_frame: 0,
        last_frame: Instant::now(),
        ts_slot: 0,
        samples: Samples::default(),
        rng: 0x9E3779B97F4A7C15,
        edits_done: 0,
        pred: Predictor::default(),
        tool: Tool { kind: Kind::Box, single: true, height: 4 },
        hammer: false,
        aim: None,
        aim_body: None,
        aim_line: None,
        body_held: false,
        body_dig: None,
        ghost_body: false,
        sensed: Default::default(),
        held: None,
        belt_way: None,
        belt_left: 0,
        aim_thing: None,
        taking: None,
        picking: None,
        slot: 0,
        hand_sent: None,
        struck: f64::MIN,
        struck_at: glam::DVec3::ZERO,
        struck_for: &[],
        held_name: (usize::MAX, Instant::now()),
        vote: None,
        vote_btns: [[0.0; 4]; 2],
        ghost_pile: None,
        ghost_slots: 0,
        told: Default::default(),
        ground_label: ((usize::MAX, 0, 0, 0), None, Instant::now()),
        spectator: false,
        seat: None,
        got_up: None,
        seat_told: None,
        store_aboard: None,
        voyage: None,
        crossed: ([0; 2], 0.0),
        risen: 0.0,
        docking: Default::default(),
        hull_told: Default::default(),
        berth: None,
        dozed: 0.0,
        helm: None,
        track: None,
        track_due: false,
        danger: None,
        hull_struck: None,
        leak_at: Instant::now(),
        danger_beep: 0,
        ways: Default::default(),
        launches: Default::default(),
        airships: Default::default(),
        burns: Default::default(),
        blaze: 0.0,
        blades_at: std::time::Instant::now(),
        shipcheck: Default::default(),
        landing: Default::default(),
        side_taken: false,
        mirror: None,
        print_eye: (DVec3::ZERO, DVec3::X),
        ghost_mirror: None,
        aboard: None,
        beside: None,
        exhaust_at: Instant::now(),
        throws: Vec::new(),
        falls_at: Instant::now(),
        liftoff: Default::default(),
        tremor: 0.0,
        vents_at: 0.0,
        quake_at: (0.0, f64::MIN),
        smoking: 0,
        posed_at: Instant::now(),
        jetted: Vec::new(),
        robots: Default::default(),
        slips: Default::default(),
        carts: Default::default(),
        aim_cart: None,
        carts_late: Vec::new(),
        got_out: None,
        ride_way: None,
        act_walk: false,
        act_jump: false,
        hooks: Default::default(),
        hook: None,
        person: 0,
        before_helm: None,
        seen: Default::default(),
        strode: 0.0,
        worn: Default::default(),
        sight_pitch: None,
        front_n: 0,
        tides: Default::default(),
        own_server: local_server.is_some(),
        resea: Vec::new(),
        melted: Vec::new(),
        meteors: Vec::new(),
        looks: Default::default(),
        fx,
        models,
        fx_n: 0,
        shade_n: 0,
        plan_n: 0,
        gas_fx_n: 0,
        dip: fx::Track { tween: fx::Tween::new(-10.0, 0.18, fx::Curve::Pulse), from: [0.0; 2], to: [0.0; 2] },
        swing: (engine::hand::Swing::Dig, -10.0),
        hand_off: [0.0; 2],
        hand_look: None,
        growing: Vec::new(),
        glides: Vec::new(),
        slump_quiet: 0.0,
        pending: Default::default(),
        hold: edit::Hold::default(),
        dig_hit: 0.0,
        tool_told: Default::default(),
        dig_on: None,
        repeat: None,
        scoop: None,
        bucket_asked: Vec::new(),
        eating: false,
        inv_told: false,
        dressed: None,
        window_moved: false,
        digs: Vec::new(),
        fx_edits,
        pours,
        pour_fluid: None,
        erupt,
        world_notes: Vec::new(),
        reading,
        tower: Default::default(),
        new_world: Default::default(),
        creative,
        inv: engine::items::ape(),
        items_pending: Vec::new(),
        piles: Default::default(),
        rigid: Default::default(),
        bomb_fx: Default::default(),
        slabs: Vec::new(),
        slabs_at: None,
        lifted: None,
        inv_drag: None,
        inv_sweep: None,
        lift_at: None,
        inv_tab: 0,
        inv_query: String::new(),
        inv_scroll: 0,
        dock_scroll: 0,
        chat_wheel: 0.0,
        shift: false,
        ctrl: false,
        field: Default::default(),
        bench: None,
        furnace: None,
        fire_seen: None,
        chest: None,
        lids: Vec::new(),
        doing: None,
        store: None,
        drill: None,
        signals: Default::default(),
        signs: Default::default(),
        text_key: None,
        screen: None,
        cutter: None,
        designs: Vec::new(),
        blowing: Default::default(),
        recipe_view: Default::default(),
        favs,
        locks,
        favs_unknown,
        favs_file,
        pins,
        search_on: false,
        inv_lit: None,
        heart_from: None,
        lack: Vec::new(),
        refused: None,
        bucket_water: 0,
        // `wind=<m/s>`: an east wind to film by on a world with no air (flat=1); a world with air sends its own
        air: Some(wind_arg).filter(|w| *w > 0.0).map(|w| engine::weather::Here { temp: 15.0, wind: [w, 0.0], ..Default::default() }),
        sky: Default::default(),
        far_sky: Default::default(),
        fall: Default::default(),
        rocks: Default::default(),
        deep: Default::default(),
        burning: Default::default(),
        vitals: (engine::vitals::MAX, engine::vitals::MAX),
        health_min: engine::vitals::MAX,
        flash: [(Instant::now() - Duration::from_secs(10), 0); 2],
        breath: engine::vitals::MAX,
        core: ((engine::vitals::CORE * 10.0) as i16, None),
        rad: (0.0, 0.0, None, Instant::now()),
        ate_at: f64::NEG_INFINITY,
        meal_at: f64::NEG_INFINITY,
        bitten: None,
        munching: Vec::new(),
        dead: None,
        water: water::WaterMesh::default(),
        falls: Default::default(),
        sea: water::Sea::default(),
        wquad_n: 0,
        wquad_opaque: false,
        ghost_of: None,
        ghost_thing: None,
        ghost_plan: Vec::new(),
        ghost_site: None,
        ghost_n: 0,
        overlays: Default::default(),
        gas_cells: Vec::new(),
        gas_open: (None, Vec::new()),
        gas_dirty: false,
        gas_n: 0,
        ui_n: 0,
        acts,
        title: String::new(),
        shot,
        shot_json: String::new(),
        cam: (DVec3::ZERO, DVec3::X, DVec3::Y),
        clicks: Vec::new(),
        shown: Vec::new(),
        path: Vec::new(),
        jerks: Vec::new(),
        snap_t: Vec::new(),
        last_pos: DVec3::ZERO,
        body: Default::default(),
        breath_in: 0.0,
        prints: Default::default(),
        ambience: Default::default(),
        living: Default::default(),
        soarers: Default::default(),
        glints: Default::default(),
        flames: Default::default(),
        watch: Default::default(),
        turned: Default::default(),
        watch_t: 0.0,
        coarse_since: None,
        sheet: Vec::new(),
        clips,
        next_cap: 0.0,
        film: None,
        film_tick: 0,
        done: false,
        cap_prev: false,
        title_note: None,
        copying: None,
        world_told: String::new(),
        world_backups: Vec::new(),
        chat: Vec::new(),
        notices: Default::default(),
        typing: None,
        chat_scroll: 0,
        chat_rows: Vec::new(),
        cursor_free: None,
        sent: Vec::new(),
        recall: None,
        pick: None,
        zoom: 1.0,
        sprint_fov: 0.0,
        crouch_eye: 0.0,
        reconnect: None,
        rejoin_used: 0,
        tip: None,
        clock: None,
        f3: false,
        f3_all: false,
        recent: VecDeque::new(),
        home: waypoint_file.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| nav::parse_home(&t)),
        waypoints: waypoint_file.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).map_or(Vec::new(), |t| nav::parse(&t)),
        marks: Vec::new(),
        find: None,
        pings: Vec::new(),
        ping_due: false,
        ping_told: false,
        book: Default::default(),
        guide: Default::default(),
        globe,
        factory: Default::default(),
        stores: Default::default(),
        tally: None,
        rules: Default::default(),
        tally_asked: None,
        alarms: Default::default(),
        pickups: Default::default(),
        unbuilt: Default::default(),
        dusk: Default::default(),
        naming: None,
        notes: notes_file.map_or(Default::default(), |f| notes::Notes { list: std::fs::read_to_string(&f).map_or(Vec::new(), |t| notes::Notes::parse(&t)), file: Some(f) }),
        waypoint_file,
        waypoints_back: Menu::Pause,
        waypoint_from_list: false,
        key_query: String::new(),
        found_rows: Vec::new(),
        menu_since: Instant::now(),
        lit: (None, Instant::now()),
        ticks: VecDeque::new(),
        gpu_last: 0.0,
        gpu_all: 0.0,
        dynamic: Default::default(),
        ts_frames: [0; TS_RING],
        gpu_end: None,
        sun_keep: Default::default(),
        seg_prev: [0.0; CPU_STAGES.len()],
        jobs_at_load: (0.0, 0),
        mem: (sys::ram_mb(), sys::vram_mb()),
        drawn: Drawn::default(),
        bug_grab: false,
        bug: None,
        bug_about: 0,
        bug_shot: None,
        bug_said: std::sync::mpsc::channel(),
        photo: None,
        photo_grab: false,
        photo_said: std::sync::mpsc::channel(),
        gestures: Default::default(),
        crash_noted: f64::NEG_INFINITY,
        beat: Some(watchdog).filter(|&s| s > 0.0).map(|s| engine::watchdog::watch(std::path::Path::new("bugs"), "client frame", Duration::from_secs_f64(s))),
        freeze,
        lines: lines_on.then(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            // (ends with the pipe, or with the game: nothing waits for it)
            let _ = std::thread::Builder::new().name("lines stdin".into()).spawn(move || {
                use std::io::{BufRead, Read};
                // (lines read in pieces of 4096 bytes at most; a missing line end or a bad byte stops no later line)
                let mut stdin = std::io::stdin().lock();
                loop {
                    let mut buf = Vec::new();
                    if !matches!((&mut stdin).take(4096).read_until(b'\n', &mut buf), Ok(n) if n > 0) || tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                        return;
                    }
                }
            });
            rx
        }),
        settings,
        settings_file,
        menu: None,
        pointer: (0.0, 0.0),
        menu_boxes: Vec::new(),
        drag: None,
        dock_drag: false,
        edit: None,
        scroll: 0,
        sel: None,
        rebind: None,
        revert: None,
        splash,
        zoomed: false,
        looking: false,
        glass: crate::play::GLASS,
        scope: None,
        mount: None,
        drone: None,
        avatar: None,
        drones: Default::default(),
        rovers: Default::default(),
        ocean: Default::default(),
        watch_sent: None,
        dev: Default::default(),
        sprint_latch: false,
        strides: Default::default(),
        keys_shown: Default::default(),
        focused: true,
        audio: audio::Audio::new(),
        walked: 0.0,
        stepped: 0.0,
        fell: 0.0,
        next_frame: Instant::now(),
        onscreen: false,
        flying: false,
        fly_speed: 11.0,
        space_at: None,
        seed,
        server_at,
        save_path,
        rec_path,
        worlds: Vec::new(),
        next: None,
        loading,
        prebake: None,
        prebake_tried: None,
        view: None,
        carried: window,
        making: None,
        load_peak: (0, 0.0),
        body_loads: Default::default(),
    };
    if let Some(n) = note {
        app.note(n.clone());
        app.title_note = Some(n);
    }
    el.run_app_on_demand(&mut app).unwrap();
    // the frame loop is over: what follows (the server's save, the GPU let go) is no frame to watch
    app.beat = None;
    // the local server saves as it stops
    if let Some((stop, thread)) = local_server {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = thread.join();
    }
    // closed while the graphics were being made: no waiting out the driver's minutes
    if app.making.is_some() {
        drop(app);
        sys::leave();
    }
    // A world picked or back to title: the next session starts once the old save is written; the old GPU goes first.
    let next = app.next.take()?;
    let win = app.gpu.as_ref().map(|g| g.window.clone());
    drop(app);
    Some((next, win))
}

/// Feet's depth under the ground at `up`: `depth=m`, or `floor=k` for layer k's bottom (the mantle's floor).
pub fn stand_depth(args: &Args, b: &engine::world::Body, up: DVec3) -> f64 {
    args.0.get("floor").and_then(|k| k.parse::<f64>().ok()).map_or(args.get("depth", 0.0), |k| b.top(up) - b.layer_r(k))
}

/// `at=x,y,z`: the stand point's direction from the centre (`0,1,0` unset); three finite numbers, not all 0.
pub fn stand_at(args: &Args) -> Result<DVec3, String> {
    let spec = args.s("at", "0,1,0");
    let v: Vec<f64> = spec.split(',').map(|v| v.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("at={spec}: three numbers, x,y,z"))?;
    let d = (v.len() == 3).then(|| DVec3::new(v[0], v[1], v[2])).filter(|d| d.is_finite() && d.length() > 0.0).ok_or(format!("at={spec}: three numbers, x,y,z, not all 0"))?;
    Ok(d.normalize())
}

/// Max cells a `place=` or `fxedit=` cell may lie from the stand cell per axis (beyond, bake lookups panic).
pub(crate) const PLACE_REACH: i32 = 64;

/// A stand's `at=`, `place=`, `fxedit=` and `structure=` read, and `creature=`, `model=` and `fxplay=` checked:
/// what is wrong names its argument, for one line on stderr (no panic).
#[allow(clippy::type_complexity)]
/// `fxedit=t:di:dj:dl:dig`: a survival dig by the server's rule, the cell and what a crack loosens with it turned to
/// their rubble (ADR 0094; the stills of a good and a bad hit, on blocks only the stand's world has).
pub(crate) const DIG: u16 = u16::MAX;

pub fn stand_args(args: &Args, data: &str) -> Result<(Vec<(IVec3, u16)>, Vec<(f64, IVec3, u16)>, Option<engine::structures::Structure>), String> {
    let block = |n: &str| (0..engine::blocks::IDS as u16).find(|i| BLOCKS.get(*i).is_some_and(|d| d.name == n.replace('_', " "))).ok_or(format!("no block '{n}'"));
    stand_at(args)?;
    let int = |v: &str| v.parse::<i32>().ok().filter(|v| (-PLACE_REACH..=PLACE_REACH).contains(v)).ok_or(format!("'{v}' is not a whole number within {PLACE_REACH} cells"));
    let each = |key: &str, shape: &str, f: &dyn Fn(&[&str]) -> Result<(f64, IVec3, u16), String>| -> Result<Vec<(f64, IVec3, u16)>, String> {
        let spec = args.s(key, "");
        let named = |e: String| format!("{key}={spec}: {e}");
        spec.split(',').filter(|s| !s.is_empty()).map(|one| {
            let parts: Vec<&str> = one.split(':').collect();
            if parts.len() != shape.split(':').count() {
                return Err(named(format!("'{one}' is not {shape}")));
            }
            f(&parts).map_err(named)
        }).collect()
    };
    let place = each("place", "di:dj:dl:block", &|f| Ok((0.0, IVec3::new(int(f[0])?, int(f[1])?, int(f[2])?), block(f[3])?)))?.into_iter().map(|(_, d, id)| (d, id)).collect();
    let fxedit = each("fxedit", "t:di:dj:dl:block", &|f| Ok((f[0].parse::<f64>().ok().filter(|t| t.is_finite()).ok_or(format!("'{}' is not seconds", f[0]))?, IVec3::new(int(f[1])?, int(f[2])?, int(f[3])?), if f[4] == "dig" { DIG } else { block(f[4])? })))?;
    let structure = match args.0.get("structure") {
        None => None,
        Some(spec) => Some((|| {
            let (name, seed) = spec.split_once(':').map_or(Ok((spec.as_str(), None)), |(n, s)| s.parse::<u64>().map(|s| (n, Some(s))).map_err(|_| format!("'{s}' is not a seed")))?;
            let file = format!("{data}/structures/{name}.toml");
            let mut s = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}")).and_then(|t| engine::structures::Structure::parse(&file, &t, &BLOCKS))?;
            if let (Some(seed), Some(r)) = (seed, s.grow.clone()) {
                s = engine::structures::grow(&engine::structures::Recipe { seed, ..r });
            }
            Ok(s)
        })().map_err(|e: String| format!("structure={spec}: {e}"))?),
    };
    if let Some(spec) = args.0.get("creature") {
        let (name, speed) = spec.split_once(':').map_or((spec.as_str(), None), |(n, s)| (n, Some(s)));
        let file = format!("{data}/creatures.toml");
        let t: toml::Table = std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| toml::from_str(&t).map_err(|e| e.to_string())).map_err(|e| format!("creature={spec}: {file}: {e}"))?;
        if !t.get("creature").and_then(|v| v.as_array()).into_iter().flatten().any(|c| c.get("name").and_then(|n| n.as_str()) == Some(name)) {
            return Err(format!("creature={spec}: no creature '{name}' in {file}"));
        }
        if speed.is_some_and(|s| s.parse::<f32>().is_err()) {
            return Err(format!("creature={spec}: the speed after ':' is metres a second"));
        }
    }
    if let Some(spec) = args.0.get("model") {
        let name = spec.split(['@', ':']).next().unwrap_or("");
        let file = format!("{}/{name}.toml", args.s("models", "data/models"));
        if !std::path::Path::new(&file).is_file() {
            return Err(format!("model={spec}: no model file {file}"));
        }
    }
    if let Some((_, n)) = args.0.get("fxplay").and_then(|s| s.split_once(':')) {
        if n.parse::<usize>().is_err() {
            return Err(format!("fxplay={}: the count after ':' is a whole number", args.s("fxplay", "")));
        }
    }
    Ok((place, fxedit, structure))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slots draw their flame over a torch (its model has none); decorations paint theirs on the model (ADR 0419).
    #[test]
    fn a_slot_flames_over_a_torch_not_over_a_lights_painted_fire() {
        let d = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap();
        assert!(inventory::flame_in_slot(d("torch")) && inventory::flame_in_slot(d("coal torch")));
        for n in ["chandelier", "fireplace", "candle", "wall sconce"] {
            assert!(d(n).flame && !inventory::flame_in_slot(d(n)), "{n}");
        }
    }

    /// Another build's server is refused in words, back to title (bugs/2026-11-30_18-48-24-crash, a panic).
    #[test]
    fn another_builds_server_sends_the_player_to_the_title_with_the_reason() {
        let (b, i) = (engine::blocks::BLOCKS.hash, engine::items::ITEMS.hash);
        assert_eq!(other_build(b, i), None);
        assert!(other_build(b ^ 1, i).is_some_and(|w| w.contains("blocks")));
        assert!(other_build(b, i ^ 1).is_some_and(|w| w.contains("items")));
        let kv = [("connect", "box"), ("run", "play"), ("onscreen", "1"), ("settings", "out/x.txt")];
        let args = Args(kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        let t = title_with_note(&args, "why it was refused");
        for want in ["title=1", "onscreen=1", "settings=out/x.txt", "note=why it was refused"] {
            assert!(t.contains(&want.to_string()), "{want} in {t:?}");
        }
        assert!(!t.iter().any(|a| a.starts_with("connect=")), "{t:?}");
        // only a player's run on screen goes to the title: a script must see the failure
        let run = |kv: &[(&str, &str)]| Args(kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert!(to_title("play", &run(&[("connect", "box"), ("onscreen", "1")])));
        assert!(!to_title("play", &run(&[("connect", "box"), ("onscreen", "0")])));
        assert!(!to_title("fly", &run(&[("connect", "box"), ("onscreen", "1")])));
        assert!(!to_title("play", &run(&[("onscreen", "1")])), "singleplayer has no server to refuse it");
        assert!(no_answer("box:7777").contains("box:7777") && no_answer("box:7777").contains("Tailscale"));
    }

    /// The home server was updated while a friend's game ran: the game updates itself, starts again and joins as the same player.
    #[test]
    fn a_friends_game_updates_itself_when_the_server_was() {
        let me = args(&[("connect", "box:7777"), ("run", "play"), ("onscreen", "1"), ("name", "bob"), ("rejoin", "12"), ("settings", "x.txt")]);
        let to = |v: Vec<String>| parse_args(v.into_iter());
        let title = to(refused(&me, "why", Some(true)));
        assert!(title.get("update", 0) == 1 && title.get("title", 0) == 1 && !title.0.contains_key("connect") && !title.0.contains_key("note"), "{:?}", title.0);
        let again = to(join_after(&title));
        assert_eq!(["run", "onscreen", "connect", "name", "settings"].map(|k| again.s(k, "")), ["play", "1", "box:7777", "bob", "x.txt"]);
        assert!(join_after(&args(&[("update", "1")])).is_empty(), "an update at the game's start ends at the title");
        // (nothing handed out yet, and a build that has no updates)
        let note = |ready| to(refused(&me, "why", ready)).s("note", "");
        assert!(note(Some(false)).contains("in a few minutes"));
        assert_eq!(note(None), "why");
    }

    const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data");

    fn args(kv: &[(&str, &str)]) -> Args {
        Args(kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    #[test]
    fn bad_stand_arguments_are_named_not_panicked() {
        let ok = stand_args(&args(&[("models", &format!("{DATA}/models")), ("structure", "oak:3"), ("creature", "boar:2"), ("model", "boar:walk"), ("fxplay", "fire:2")]), DATA).unwrap();
        assert!(ok.2.is_some());
        let ok = stand_args(&args(&[("models", &format!("{DATA}/models")), ("place", "0:1:2:stone,1:0:0:blue_lamp"), ("fxedit", "0.5:0:0:1:air,1:0:0:2:dig")]), DATA).unwrap();
        assert_eq!(ok.0, vec![(IVec3::new(0, 1, 2), BLOCKS.id("stone")), (IVec3::X, BLOCKS.id("blue lamp"))]);
        assert_eq!(ok.1, vec![(0.5, IVec3::Z, AIR), (1.0, IVec3::Z * 2, DIG)]);
        for (k, v) in [
            ("place", "0:1:stone"),
            ("place", "0:x:1:stone"),
            ("place", "0:0:1:no such block"),
            ("fxedit", "0:0:1:air"),
            ("fxedit", "t:0:0:1:air"),
            ("structure", "no such structure"),
            ("structure", "../Cargo"),
            ("creature", "no such creature"),
            ("creature", "boar:fast"),
            ("model", "no such model"),
            ("fxplay", "fire:x"),
            ("at", "1,2"),
            ("at", "1,x,2"),
            ("at", "0,0,0"),
            ("place", "2000000000:0:0:stone"),
            ("fxedit", "0:0:0:-2147483648:air"),
        ] {
            let e = std::panic::catch_unwind(|| stand_args(&args(&[("models", &format!("{DATA}/models")), (k, v)]), DATA)).unwrap_or_else(|_| panic!("{k}={v} panicked")).err().unwrap_or_else(|| panic!("{k}={v} passed"));
            assert!(e.starts_with(&format!("{k}={v}: ")), "{e}");
        }
    }
}
