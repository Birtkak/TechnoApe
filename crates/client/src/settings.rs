//! Play's settings (ADR 0023, ADR 0028, docs/design/settings.md): every setting as a row of data, the key
//! bindings, the pages of the menu, and the file they are kept in. Only play reads the file, so benchmarks
//! and views keep the defaults, which draw today's picture.

use winit::keyboard::KeyCode;

/// A slider's unit, for its number.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Deg,
    Times,
    Secs,
    Pct,
    Hours,
}

/// What kind of value a setting holds. All are kept as an f64: a choice is its index.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// One of these names; the file holds the name.
    Choice(&'static [&'static str]),
    /// A number on a track from `lo` to `hi` in `step`s; a typed number may go up to `max`.
    Slider { lo: f64, hi: f64, step: f64, max: f64, unit: Unit },
    /// A number the menu steps through `list`; the file may hold any number from `lo` to `hi`.
    Steps { list: &'static [f64], lo: f64, hi: f64 },
}

pub struct Def {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub default: f64,
}

const OFF_ON: &[&str] = &["off", "on"];
const VOLUME: Kind = Kind::Slider { lo: 0.0, hi: 100.0, step: 5.0, max: 100.0, unit: Unit::Pct };

macro_rules! settings {
    ($($id:ident $key:literal $label:literal $kind:expr, $def:expr;)*) => {
        /// Every setting; `as usize` is its place in `DEFS` and in `Settings::v`.
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum S { $($id),* }
        #[allow(dead_code)]
        pub const ALL_S: &[S] = &[$(S::$id),*];
        pub const DEFS: &[Def] = &[$(Def { key: $key, label: $label, kind: $kind, default: $def }),*];
    };
}

settings! {
    Width "width" "Width" Kind::Steps { list: &[], lo: 640.0, hi: 7680.0 }, 1920.0;
    Height "height" "Height" Kind::Steps { list: &[], lo: 360.0, hi: 4320.0 }, 1080.0;
    Monitor "monitor" "Monitor" Kind::Steps { list: &[], lo: 0.0, hi: 16.0 }, 0.0; // 0: the one the window is on
    Display "display" "Display" Kind::Choice(&["windowed", "windowed fullscreen", "fullscreen"]), 1.0;
    FrameCap "frame_cap" "Max FPS" Kind::Choice(&["refresh rate", "half refresh rate", "30", "60", "120", "144", "240", "none"]), 0.0;
    BackCap "background_cap" "Background max FPS" Kind::Choice(&["30", "same"]), 0.0;
    // how a frame reaches the screen (gpu.rs `present_mode`); the file's old off and on read as before
    Vsync "vsync" "VSync" Kind::Choice(&["off", "on", "fast", "adaptive"]), 0.0;
    // one frame waiting for the screen at most, not two
    LowLatency "low_latency" "Low latency" Kind::Choice(OFF_ON), 0.0;
    ShowFps "show_fps" "FPS counter" Kind::Choice(OFF_ON), 0.0; // the frame rate at the top right, F3 or not
    Fov "fov" "Field of view" Kind::Slider { lo: 30.0, hi: 130.0, step: 1.0, max: 130.0, unit: Unit::Deg }, 70.0;
    // the first-person camera's step bob, sway, landing dip and shiver (ADR 0263); 0 holds it still
    HeadBob "head_bob" "Head bob and sway" Kind::Slider { lo: 0.0, hi: 100.0, step: 10.0, max: 100.0, unit: Unit::Pct }, 100.0;
    Brightness "brightness" "Brightness" Kind::Slider { lo: 0.5, hi: 1.5, step: 0.05, max: 1.5, unit: Unit::Times }, 1.0;
    // the scene drawn at this share of the window's size and upscaled to it (ADR 0272): fewer pixels to light
    RenderScale "render_scale" "Render scale" Kind::Choice(&["50% Performance", "59% Balanced", "67% Quality", "77%", "85%", "100% Native"]), 5.0;
    // the scale stepped down by itself while the graphics card misses the frame cap (upscale.rs `Dynamic`)
    DynamicRes "dynamic_resolution" "Dynamic resolution" Kind::Choice(OFF_ON), 0.0;
    // under 100 %: scaled up from this frame alone, or gathered over frames (upscale.rs)
    Upscaling "upscaling" "Upscaling" Kind::Choice(&["FSR 1", "rebuilt", "FSR 3", "DLSS"]), 0.0;
    // off: no rays at all (the developer, 2026-11-28): no sun or lamp shadows, no bounce, sky-only reflections,
    // simple water; the shader's bit 64 (ADR 0273)
    // the picture's edges (ADR 0277): FXAA over the scene; the upscale's sharpen, 0 none (only under 100 % scale)
    Aa "anti_aliasing" "Anti-aliasing" Kind::Choice(&["off", "FXAA", "TAA"]), 0.0;
    Sharpness "sharpness" "Sharpness" Kind::Slider { lo: 0.0, hi: 100.0, step: 5.0, max: 100.0, unit: Unit::Pct }, 85.0;
    RayTracing "ray_tracing" "Ray tracing" Kind::Choice(OFF_ON), 1.0;
    // light through the air (ADR 0275): a march along each half-resolution pixel's ray, lit by the sun's traced
    // shadow (shafts) and the sky; low 8 steps to 160 m, high 20 to 320 m
    Fog "volumetric_fog" "Volumetric fog" Kind::Choice(&["off", "low", "high"]), 0.0;
    Detail "detail" "Render distance" Kind::Steps { list: &[3.0, 4.0, 5.0, 6.0, 8.0], lo: 2.0, hi: 12.0 }, 4.0;
    Shadows "shadows" "Sun shadows" Kind::Choice(&["sharp", "soft", "fine"]), 1.0;
    // on: a surface's sun shadow is kept and traced anew every 8th frame (sunkeep.rs)
    KeepShadows "keep_shadows" "Reuse sun shadows" Kind::Choice(OFF_ON), 1.0;
    // half: a ray for every four pixels; full: four rays there, so a pixel's worth
    Bounce "bounce" "Global illumination" Kind::Choice(&["off", "half", "full"]), 1.0;
    // how dark a corner between blocks is in the light from around (the mesher's corner occlusion)
    Ao "ambient_occlusion" "Ambient occlusion" Kind::Choice(&["off", "low", "high"]), 1.0;
    // low: what is near, in what is near (shader.wgsl, shader_water.wgsl); the sky beyond
    Reflections "reflections" "Reflections" Kind::Choice(&["off", "low", "high"]), 2.0;
    Lamps "lamps" "Lamp light" Kind::Choice(&["nearest 16", "nearest 64", "all in range"]), 2.0;
    Particles "particles" "Particles" Kind::Choice(&["few", "normal", "many"]), 1.0;
    // the weather (ADR 0076): the clouds' steps a ray (and their shadow), the rain's and snow's particles
    Clouds "clouds" "Clouds" Kind::Choice(&["off", "low", "high", "volumetric"]), 1.0;
    Rain "rain" "Rain and snow" Kind::Choice(&["off", "light", "full"]), 2.0;
    Textures "textures" "Block textures" Kind::Choice(&["flat colours", "painted"]), 1.0;
    // each texel tilted by its painting's brightness, so the light catches it (the look pass, 2026-11-29); off by
    // default while the developer judges it (+0.7 ms walking at 1440p); shader bit 128
    Relief "texel_relief" "Bump mapping" Kind::Choice(OFF_ON), 0.0;
    // fancy: seen through, light through them; fast by default: fancy's fly-through misses ADR 0004's p99 (ADR 0069)
    Leaves "leaves" "Leaves" Kind::Choice(&["fast", "fancy"]), 0.0;
    // the plants of planes (ADR 0091): how many, and how far before they shrink into the ground
    Vegetation "vegetation" "Vegetation" Kind::Choice(&["few", "normal", "many"]), 1.0;
    Stars "stars" "Stars and galaxy" Kind::Choice(OFF_ON), 1.0;
    // the air (ADR 0342): scattered, the sun's light marched through it (a blue sky, far land sinking into its
    // haze, a lit rim from orbit); flat, the hand-made sky and one fade colour (ADR 0030). `atmo=0|1` over it
    Air "air" "Atmosphere" Kind::Choice(&["flat", "scattered"]), 1.0;
    // off: the old flat sheet; simple: ripples and the sky in it, no rays of its own; traced: the bed seen
    // through it, the world in it, foam at the shore (ADR 0071)
    Water "water" "Water" Kind::Choice(&["off", "simple", "traced"]), 2.0;
    Sensitivity "sensitivity" "Mouse sensitivity" Kind::Slider { lo: 0.05, hi: 5.0, step: 0.05, max: 10.0, unit: Unit::Times }, 1.0;
    ZoomSens "zoom_sensitivity" "Zoomed sensitivity" Kind::Slider { lo: 0.25, hi: 3.0, step: 0.05, max: 3.0, unit: Unit::Times }, 1.0;
    InvertY "invert_look" "Invert Y axis" Kind::Choice(OFF_ON), 0.0;
    ZoomMode "zoom_mode" "Zoom" Kind::Choice(&["hold", "press once"]), 0.0;
    SprintMode "sprint_mode" "Sprint" Kind::Choice(&["hold", "press once"]), 0.0; // press once: until the walk ahead stops
    CrouchMode "crouch_mode" "Crouch" Kind::Choice(&["hold", "press once"]), 0.0; // press once: until the next press or a jump
    InvertWheel "invert_wheel" "Invert scroll wheel" Kind::Choice(OFF_ON), 0.0;
    AutoJump "auto_jump" "Auto jump" Kind::Choice(OFF_ON), 0.0;
    // a held survival dig takes the hotbar's fastest tool for it in hand (2026-11-30)
    AutoTool "auto_tool" "Pick the tool to dig with" Kind::Choice(OFF_ON), 0.0;
    // a used up hotbar slot takes the next stack of the same from the pack (`inventory::refills`)
    Refill "hotbar_refill" "Refill the hotbar" Kind::Choice(OFF_ON), 1.0;
    FlyTap "fly_tap" "Double tap to fly" Kind::Slider { lo: 0.15, hi: 0.6, step: 0.05, max: 0.6, unit: Unit::Secs }, 0.3;
    // 0 is Auto (the developer, 2026-11-28: a GUI scale as Minecraft's, Auto by default): `ui_scale`
    UiScale "interface_scale" "UI scale" Kind::Steps { list: &[0.0, 0.75, 1.0, 1.25, 1.5, 2.0], lo: 0.0, hi: 3.0 }, 0.0;
    Contrast "high_contrast" "High contrast interface" Kind::Choice(OFF_ON), 0.0;
    // the item viewer's items a row (bugs/2026-11-26_15-02-59): its grip drags it too
    ViewerCols "item_list_columns" "Item list width" Kind::Steps { list: &[4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0], lo: 4.0, hi: 12.0 }, 8.0;
    Marks "waypoints_shown" "Waypoints shown" Kind::Choice(OFF_ON), 1.0;
    // the journal's goal as a card on the HUD (ADR 0410)
    Goal "goal_shown" "Goal on the HUD" Kind::Choice(OFF_ON), 1.0;
    // the ground round you at the top left (minimap.rs)
    Minimap "minimap" "Minimap" Kind::Choice(OFF_ON), 1.0;
    // the time and when it gets dark or light, on the minimap or in its place (clock.rs)
    Clock "clock" "Clock" Kind::Choice(OFF_ON), 1.0;
    // the sleep panel's hours (a bed's right click), on no page: the last chosen kept
    SleepHours "sleep_hours" "Hours to sleep" Kind::Slider { lo: 1.0, hi: 24.0, step: 1.0, max: 24.0, unit: Unit::Hours }, 8.0;
    // what goes into the pack, at the bottom right (pickups.rs)
    Pickups "pickups" "Show what you pick up" Kind::Choice(OFF_ON), 1.0;
    Coords "coords" "Coordinates in creative" Kind::Choice(OFF_ON), 0.0;
    // first-hour hints (tips.rs): shown or not, and which were shown, a bit a trigger (on no page)
    Hints "hints" "First-hour hints" Kind::Choice(OFF_ON), 1.0;
    HintsSeen "hints_seen" "Hints shown" Kind::Slider { lo: 0.0, hi: 127.0, step: 1.0, max: 127.0, unit: Unit::Pct }, 0.0;
    // the ore a prospecting tool looks for: 0 any, else its place in `ore::SOUGHT` and one (Shift and the wheel, on no page)
    SeekOre "prospect_for" "Prospecting for" Kind::Slider { lo: 0.0, hi: 99.0, step: 1.0, max: 99.0, unit: Unit::Pct }, 0.0;
    // the aimed-at outline's rainbow wave (ADR 0073); still holds its colours where they are
    // or plain black (bugs/2026-11-30_19-45-27)
    Outline "outline_colours" "Outline colours" Kind::Choice(&["moving", "still", "black"]), 0.0;
    // how the crosshair looks (`hud::crosshair`), as other first-person games let one choose
    Crosshair "crosshair" "Crosshair" Kind::Choice(&["cross and dot", "cross", "dot", "circle", "off"]), 0.0;
    CrossColour "crosshair_colour" "Crosshair colour" Kind::Choice(&["white", "green", "yellow", "cyan", "pink", "red"]), 0.0;
    CrossSize "crosshair_size" "Crosshair size" Kind::Slider { lo: 50.0, hi: 200.0, step: 10.0, max: 200.0, unit: Unit::Pct }, 100.0;
    // the sounds heard, in words (captions.rs)
    Subtitles "subtitles" "Subtitles" Kind::Choice(OFF_ON), 0.0;
    ChatStays "chat_stays" "Chat stays for" Kind::Slider { lo: 2.0, hi: 60.0, step: 1.0, max: 60.0, unit: Unit::Secs }, 10.0;
    Volume "volume" "Master volume" VOLUME, 100.0;
    SoundDevice "sound_device" "Sound device" Kind::Steps { list: &[], lo: 0.0, hi: 16.0 }, 0.0; // 0: the system's default
    VolWorld "volume_world" "World" VOLUME, 100.0;
    VolSteps "volume_footsteps" "Footsteps" VOLUME, 100.0;
    VolUi "volume_interface" "Interface" VOLUME, 100.0;
    VolMusic "volume_music" "Music" VOLUME, 60.0;
    MuteBack "mute_in_background" "Mute in the background" Kind::Choice(OFF_ON), 1.0;
    SpaceSound "sound_in_space" "Sound in space" Kind::Choice(&["realistic", "softened", "full"]), 0.0;
    WeatherSound "weather_sound" "Weather sound" Kind::Choice(&["soft", "strong"]), 0.0;
}

/// A key or mouse button by its board position (a KeyCode), so WASD stays under the same fingers on any layout.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Bind {
    Key(KeyCode),
    /// 1 left, 2 right, 3 middle, 4 back, 5 forward.
    Mouse(u8),
}

macro_rules! codes {
    ($($c:ident)*) => { &[$((KeyCode::$c, stringify!($c))),*] };
}

/// The keys an action can be bound to, with the names the file holds.
const CODES: &[(KeyCode, &str)] = codes!(
    KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS KeyT KeyU KeyV
    KeyW KeyX KeyY KeyZ Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9
    F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Space Tab Enter Backspace CapsLock
    ShiftLeft ShiftRight ControlLeft ControlRight AltLeft AltRight
    ArrowUp ArrowDown ArrowLeft ArrowRight Insert Delete Home End PageUp PageDown
    Minus Equal BracketLeft BracketRight Backslash Semicolon Quote Backquote Comma Period Slash IntlBackslash
    Numpad0 Numpad1 Numpad2 Numpad3 Numpad4 Numpad5 Numpad6 Numpad7 Numpad8 Numpad9
    NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadEnter
);

impl Bind {
    /// The name the file holds.
    pub fn name(self) -> String {
        match self {
            Bind::Key(c) => CODES.iter().find(|x| x.0 == c).map_or("?".into(), |x| x.1.into()),
            Bind::Mouse(n) => format!("Mouse{n}"),
        }
    }
    pub fn parse(s: &str) -> Option<Bind> {
        if let Some(n) = s.strip_prefix("Mouse") {
            return n.parse().ok().filter(|n| (1..=5).contains(n)).map(Bind::Mouse);
        }
        CODES.iter().find(|x| x.1 == s).map(|x| Bind::Key(x.0))
    }
    /// The name the menu shows.
    pub fn label(self) -> String {
        match self {
            Bind::Mouse(1) => "Left click".into(),
            Bind::Mouse(2) => "Right click".into(),
            Bind::Mouse(3) => "Middle click".into(),
            Bind::Mouse(n) => format!("Mouse {n}"),
            Bind::Key(_) => {
                let n = self.name();
                // the words on the keys themselves, as other games write them; the left one of a pair is the one meant
                match n.as_str() {
                    "ShiftLeft" => "Shift".into(),
                    "ShiftRight" => "Right Shift".into(),
                    "ControlLeft" => "Ctrl".into(),
                    "ControlRight" => "Right Ctrl".into(),
                    "AltLeft" => "Alt".into(),
                    "AltRight" => "Right Alt".into(),
                    "PageUp" => "Page Up".into(),
                    "PageDown" => "Page Down".into(),
                    "CapsLock" => "Caps Lock".into(),
                    "BracketLeft" => "[".into(),
                    "BracketRight" => "]".into(),
                    "Minus" => "-".into(),
                    "Equal" => "=".into(),
                    "Backslash" => "\\".into(),
                    "IntlBackslash" => "<".into(),
                    "Semicolon" => ";".into(),
                    "Quote" => "'".into(),
                    "Backquote" => "`".into(),
                    "Comma" => "Comma".into(),
                    "Period" => "Full stop".into(),
                    "Slash" => "/".into(),
                    "NumpadAdd" => "Num +".into(),
                    "NumpadSubtract" => "Num -".into(),
                    "NumpadMultiply" => "Num *".into(),
                    "NumpadDivide" => "Num /".into(),
                    "NumpadDecimal" => "Num .".into(),
                    _ => match (n.strip_prefix("Arrow"), n.strip_prefix("Numpad")) {
                        (Some(way), _) => format!("{way} arrow"),
                        (_, Some(which)) => format!("Num {which}"),
                        _ => n.strip_prefix("Key").or(n.strip_prefix("Digit")).unwrap_or(&n).to_string(),
                    },
                }
            }
        }
    }
}

pub struct ActDef {
    pub key: &'static str,
    pub label: &'static str,
    pub binds: [Option<Bind>; 2],
    /// The inputs (`App::act`) its press and its release make; empty for one that is only held.
    pub press: &'static str,
    pub release: &'static str,
}

const fn k(c: KeyCode) -> [Option<Bind>; 2] {
    [Some(Bind::Key(c)), None]
}

macro_rules! acts {
    ($($id:ident $key:literal $label:literal $binds:expr, $press:literal $release:literal;)*) => {
        /// Everything the player can do with a key or a button; `as usize` is its place in `ACTS`.
        #[derive(Clone, Copy, PartialEq, Debug)]
        pub enum Act { $($id),* }
        pub const ACTS: &[ActDef] = &[$(ActDef { key: $key, label: $label, binds: $binds, press: $press, release: $release }),*];
        pub const ALL_ACTS: &[Act] = &[$(Act::$id),*];
    };
}

acts! {
    Forward "forward" "Forward" k(KeyCode::KeyW), "" "";
    Back "back" "Back" k(KeyCode::KeyS), "" "";
    Left "left" "Left" k(KeyCode::KeyA), "" "";
    Right "right" "Right" k(KeyCode::KeyD), "" "";
    Jump "jump" "Jump, swim up, fly up" k(KeyCode::Space), "space" "";
    Sprint "sprint" "Sprint, down in a craft" k(KeyCode::ControlLeft), "sprint" "";
    Down "down" "Crouch, down, get out" [Some(Bind::Key(KeyCode::ShiftLeft)), Some(Bind::Key(KeyCode::ShiftRight))], "getout" "";
    AutoRun "auto_run" "Auto-run" k(KeyCode::KeyR), "autorun" "";
    RollLeft "roll_left" "Roll left (space)" k(KeyCode::KeyQ), "" "";
    RollRight "roll_right" "Roll right (space)" k(KeyCode::KeyE), "" "";
    Zoom "zoom" "Zoom" k(KeyCode::KeyC), "zoom" "unzoom";
    Telescope "telescope" "Dev telescope (not survival)" k(KeyCode::KeyZ), "telescope" "";
    Dig "dig" "Dig, scoop" [Some(Bind::Mouse(1)), None], "L" "l";
    Place "place" "Place, pour" [Some(Bind::Mouse(2)), None], "R" "r";
    Hammer "hammer" "Build hammer" k(KeyCode::KeyH), "h" "";
    Shape "shape" "Hammer shape" k(KeyCode::KeyB), "b" "";
    Mirror "mirror" "Mirror building" k(KeyCode::KeyN), "mirror" "";
    Prints "blueprints" "Blueprints" k(KeyCode::KeyL), "prints" "";
    Inventory "inventory" "Inventory" k(KeyCode::Tab), "inventory" "";
    Pick "pick" "Pick block, or its ghost" [Some(Bind::Mouse(3)), None], "pick" "";
    CopySets "copy_settings" "Copy a machine's settings" k(KeyCode::KeyI), "sets" "";
    PasteSets "paste_settings" "Paste them (hold: sweep)" k(KeyCode::KeyO), "setput" "setput-";
    Drop "drop" "Drop one (Sprint: the stack)" k(KeyCode::KeyQ), "drop" "";
    Offhand "offhand" "Swap hand and offhand" k(KeyCode::KeyF), "offhand" "";
    Meal "eat" "Eat from your pack" k(KeyCode::KeyE), "meal" "";
    HotbarRow "hotbar_row" "Next hotbar row (Shift back)" k(KeyCode::KeyU), "row" "";
    Chat "chat" "Chat" k(KeyCode::KeyT), "t" "";
    Command "command" "Command" k(KeyCode::Slash), "/" "";
    Overlay "overlay" "Numbers overlay" k(KeyCode::F3), "f3" "";
    Person "person" "Third person view" k(KeyCode::F5), "f5" "";
    Emotes "emotes" "Emotes (hold)" k(KeyCode::KeyV), "emotes" "emotes-";
    Ping "ping" "Ping: show others a place" k(KeyCode::Backquote), "ping" "";
    Shot "screenshot" "Screenshot" k(KeyCode::F2), "screenshot" "";
    Photo "photo_mode" "Photo mode" k(KeyCode::F6), "photo" "";
    Bug "bug" "Report (bug, feel, idea)" k(KeyCode::F9), "f9" "";
    Clip "clip" "Save the last 30 s as a GIF" k(KeyCode::F8), "f8" "";
    WarpUp "warp_up" "Time warp faster" k(KeyCode::Period), "warp+" "";
    WarpDown "warp_down" "Time warp slower" k(KeyCode::Comma), "warp-" "";
    Marks "waypoint_overlay" "Show or hide waypoints" k(KeyCode::KeyK), "waypoints" "";
    Overlays "gas_overlay" "Overlays: power, gases" k(KeyCode::F7), "overlays" "";
    Map "map" "Globe map" k(KeyCode::KeyM), "map" "";
    Factory "factory" "Map: the factory" k(KeyCode::KeyP), "factory" "";
    Match "match_speed" "Match speed, leave a drone" k(KeyCode::KeyX), "match" "";
    Manual "manual_flight" "Manual flight" k(KeyCode::KeyY), "manual" "";
    Journal "journal" "Journal" k(KeyCode::KeyJ), "journal" "";
    Guide "guide" "Ponder guide (on a thing)" k(KeyCode::KeyG), "" "";
    Recipes "recipes" "Item's recipes (inventory)" k(KeyCode::KeyR), "" "";
    Uses "uses" "Item's uses (inventory)" k(KeyCode::KeyU), "" "";
    Favourite "favourite" "Favourite item (inventory)" k(KeyCode::KeyA), "" "";
    Pin "pin" "Pin a recipe (inventory)" k(KeyCode::KeyP), "" "";
    Find "find" "Find in chests (inventory)" k(KeyCode::KeyF), "" "";
    Sort "sort" "Sort the pack (inventory)" k(KeyCode::KeyS), "" "";
    Lock "lock_slot" "Lock a place (inventory)" k(KeyCode::KeyL), "" "";
    Playtest "playtest" "Playtest menu" k(KeyCode::F10), "f10" "";
    Console "console" "Console (the game's output)" k(KeyCode::F1), "console" "";
    Slot1 "slot1" "Hotbar 1" k(KeyCode::Digit1), "1" "";
    Slot2 "slot2" "Hotbar 2" k(KeyCode::Digit2), "2" "";
    Slot3 "slot3" "Hotbar 3" k(KeyCode::Digit3), "3" "";
    Slot4 "slot4" "Hotbar 4" k(KeyCode::Digit4), "4" "";
    Slot5 "slot5" "Hotbar 5" k(KeyCode::Digit5), "5" "";
    Slot6 "slot6" "Hotbar 6" k(KeyCode::Digit6), "6" "";
    Slot7 "slot7" "Hotbar 7" k(KeyCode::Digit7), "7" "";
    Slot8 "slot8" "Hotbar 8" k(KeyCode::Digit8), "8" "";
    Slot9 "slot9" "Hotbar 9" k(KeyCode::Digit9), "9" "";
}

/// The inventory's keys (recipe window's, JEI's R, U, A) work only while it's open, when world keys do nothing; sharing
/// a key with a world action is no clash (A is Left and Favourite). The inventory's and guide's keys work there too.
fn apart(a: Act, o: Act) -> bool {
    let screen = |a: Act| matches!(a, Act::Recipes | Act::Uses | Act::Favourite | Act::Pin | Act::Find | Act::Sort | Act::Lock);
    let both = |a: Act| matches!(a, Act::Inventory | Act::Guide);
    // Q drops and E eats on the ground, and they roll only out in free flight, where neither is done (`play::drops`, `App::meal`)
    let roll_or_drop = |a: Act, o: Act| matches!((a, o), (Act::Drop, Act::RollLeft) | (Act::RollLeft, Act::Drop) | (Act::Meal, Act::RollRight) | (Act::RollRight, Act::Meal));
    roll_or_drop(a, o) || screen(a) != screen(o) && !both(a) && !both(o)
}

/// A row of a settings page.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Set(S),
    /// Width and height together, from the sizes the screen allows.
    Resolution,
    /// Low to Ultra: sets the graphics rows, and reads "Custom" when they match none.
    Preset,
    /// Sets the preset `preset_for` picks from this PC's graphics memory and threads.
    AutoPreset,
    Key(Act),
    /// All bindings back to the defaults.
    KeyDefaults,
    /// The keys page's search: what is typed keeps the actions with a word or a key that match.
    Search,
    /// A heading over a group of key rows; pressing it does nothing.
    Group(&'static str),
}

/// The keys page's groups, in order (bugs/2026-11-11_13-13-42); every action is in one.
const KEY_GROUPS: &[(&str, &[Act])] = &[
    ("Moving", &[Act::Forward, Act::Back, Act::Left, Act::Right, Act::Jump, Act::Sprint, Act::AutoRun, Act::Down, Act::RollLeft, Act::RollRight, Act::Match, Act::Manual, Act::Emotes]),
    ("Hands and tools", &[Act::Dig, Act::Place, Act::Hammer, Act::Shape, Act::Mirror, Act::Prints, Act::Inventory, Act::Pick, Act::CopySets, Act::PasteSets, Act::Drop, Act::Offhand, Act::Meal, Act::HotbarRow]),
    ("Hotbar", &[Act::Slot1, Act::Slot2, Act::Slot3, Act::Slot4, Act::Slot5, Act::Slot6, Act::Slot7, Act::Slot8, Act::Slot9]),
    ("Looking and finding", &[Act::Zoom, Act::Ping, Act::Marks, Act::Map, Act::Factory, Act::Journal, Act::Guide, Act::Overlay, Act::Overlays, Act::Person, Act::Shot, Act::Photo]),
    ("Recipes (in the inventory)", &[Act::Recipes, Act::Uses, Act::Favourite, Act::Pin, Act::Find, Act::Sort, Act::Lock]),
    ("Chat, time and testing", &[Act::Chat, Act::Command, Act::WarpUp, Act::WarpDown, Act::Bug, Act::Clip, Act::Playtest, Act::Telescope, Act::Console]),
];

/// The settings' pages in the menu's order, each with its hint.
pub const PAGES: &[(&str, &str)] = &[
    ("Display", "A change that could lose the picture goes back unless you keep it."),
    ("Graphics", "A preset sets the rows under it. High is what the game is tuned for."),
    ("Controls", "Drag a slider, or click its number to type one."),
    ("Keys", "Left click: first key. Right click: second. Backspace clears, Esc cancels."),
    ("Sound", "In space, true carries only what you touch, through your suit."),
    ("Accessibility", "Some rows are also on other pages; they are the same setting."),
];

/// Every word of `query` starts a word of `text`; with no word in it, no.
fn starts(text: &str, query: &str) -> bool {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let (text, typed) = (words(text), words(query));
    !typed.is_empty() && typed.iter().all(|t| text.iter().any(|w| w.starts_with(t)))
}

pub fn page_rows(page: usize) -> Vec<Row> {
    use Row::Set;
    match page {
        // grouped under headings (bugs/2026-11-29_08-09-26: "the recommended preset should not just be lost in the
        // list"); since the settings screen (2026-12-18) every row shows, no group folds
        0 => vec![
            Row::Group("Screen"), Row::Resolution, Set(S::Monitor), Set(S::Display), Set(S::FrameCap), Set(S::BackCap), Set(S::Vsync), Set(S::LowLatency), Set(S::ShowFps),
            Row::Group("View"), Set(S::Fov), Set(S::HeadBob), Set(S::Brightness),
        ],
        1 => vec![
            Row::Group("Quality preset"), Row::AutoPreset, Row::Preset,
            Row::Group("Picture"), Set(S::RenderScale), Set(S::DynamicRes), Set(S::Upscaling), Set(S::Sharpness), Set(S::Aa),
            Row::Group("Light and shadow"), Set(S::RayTracing), Set(S::Shadows), Set(S::KeepShadows), Set(S::Bounce), Set(S::Ao), Set(S::Reflections), Set(S::Lamps), Set(S::Fog),
            Row::Group("World detail"), Set(S::Detail), Set(S::Textures), Set(S::Relief), Set(S::Leaves), Set(S::Water), Set(S::Vegetation),
            Row::Group("Sky and effects"), Set(S::Air), Set(S::Clouds), Set(S::Rain), Set(S::Stars), Set(S::Particles),
        ],
        2 => vec![Set(S::Sensitivity), Set(S::ZoomSens), Set(S::InvertY), Set(S::InvertWheel), Set(S::ZoomMode), Set(S::SprintMode), Set(S::CrouchMode), Set(S::AutoJump), Set(S::AutoTool), Set(S::Refill), Set(S::FlyTap)],
        3 => Settings::default().key_rows(""),
        4 => vec![
            Row::Group("Volume"), Set(S::Volume), Set(S::VolWorld), Set(S::VolSteps), Set(S::VolUi), Set(S::VolMusic),
            Row::Group("Output"), Set(S::SoundDevice), Set(S::MuteBack), Set(S::SpaceSound), Set(S::WeatherSound),
        ],
        _ => vec![Set(S::UiScale), Set(S::ViewerCols), Set(S::Contrast), Set(S::Minimap), Set(S::Clock), Set(S::Goal), Set(S::Pickups), Set(S::Subtitles), Set(S::Coords), Set(S::Hints), Set(S::ChatStays), Set(S::Crosshair), Set(S::CrossColour), Set(S::CrossSize), Set(S::Outline), Set(S::ZoomMode), Set(S::SprintMode), Set(S::CrouchMode), Set(S::AutoJump), Set(S::Textures), Set(S::Brightness), Set(S::HeadBob)],
    }
}

/// The options of a choice this PC has: DLSS only where it runs.
fn has(s: S, c: &'static [&'static str]) -> &'static [&'static str] {
    let less = s == S::Upscaling && crate::upscale::NO_DLSS.load(std::sync::atomic::Ordering::Relaxed);
    &c[..c.len() - less as usize]
}

/// Setting `s`'s value `v` as words or a number (a slider's with its unit).
pub fn shown(s: S, v: f64) -> String {
    match DEFS[s as usize].kind {
        Kind::Choice(c) => has(s, c)[(v.max(0.0) as usize).min(has(s, c).len() - 1)].to_string(),
        Kind::Slider { unit, .. } => match unit {
            Unit::Deg => format!("{v:.0}"),
            Unit::Times => format!("{v:.2}x"),
            Unit::Secs if v >= 1.0 => format!("{v:.0}s"),
            Unit::Secs => format!("{v:.2}s"),
            Unit::Pct => format!("{v:.0}%"),
            Unit::Hours => format!("{v:.0} h"),
        },
        Kind::Steps { .. } if s == S::UiScale && v == 0.0 => "Auto".into(),
        Kind::Steps { .. } if s == S::UiScale => format!("{:.0}%", v * 100.0),
        Kind::Steps { .. } if s == S::Monitor && v == 0.0 => "the window's screen".into(),
        Kind::Steps { .. } if s == S::SoundDevice && v == 0.0 => "system default".into(),
        Kind::Steps { .. } => format!("{v:.0}"),
    }
}

/// The values a click steps `s` through, as `shown` writes them: a choice's names, a stepped row's list; none for a
/// slider or a row whose values the PC decides (the monitor, the sound device).
pub fn options(s: S) -> Vec<String> {
    match DEFS[s as usize].kind {
        Kind::Choice(c) => has(s, c).iter().map(|n| n.to_string()).collect(),
        Kind::Steps { list, .. } => list.iter().map(|v| shown(s, *v)).collect(),
        Kind::Slider { .. } => Vec::new(),
    }
}

/// What a row of the settings screen does, for its help pane: a sentence or two in plain words.
pub fn help(row: Row) -> &'static str {
    let s = match row {
        Row::Set(s) => s,
        Row::Resolution => return "The window's size in pixels, from the sizes your screen allows. In windowed fullscreen the window is always the screen's own size, so this row rests.",
        Row::Preset => return "Sets render distance, sun shadows, global illumination, reflections and lamp light at once. High is what the game is tuned for. Custom means those rows were changed by hand.",
        Row::AutoPreset => return "Click to set the preset this PC's graphics memory and processor threads call for. The weaker of the two decides.",
        Row::Key(_) => return "Left click, then press a key or a mouse button: the first key. Right click sets the second. Backspace clears it, Esc leaves it as it was.",
        Row::KeyDefaults => return "Puts every key back to how the game came. Your other settings stay as they are.",
        Row::Search => return "Click and type a word: every setting and key that matches is shown, from all pages. A key's name finds what it does.",
        Row::Group(_) => return "",
    };
    match s {
        S::Width => "The window's width in pixels. Change it with the Resolution row on the Display page.",
        S::Height => "The window's height in pixels. Change it with the Resolution row on the Display page.",
        S::Monitor => "Which screen the game is shown on. The window's screen keeps it where you dragged it; pick another to move there.",
        S::Display => "Windowed is a window you can move and size. Windowed fullscreen fills the screen and is quick to switch away from. Fullscreen takes the screen over alone.",
        S::FrameCap => "The most frames drawn a second. Lower keeps the graphics card cooler and quieter.",
        S::BackCap => "Max FPS while another window is in front. 30 saves power; same keeps the one above.",
        S::Vsync => "On stops tearing, with a little mouse delay. Fast delays less. Adaptive tears when slow.",
        S::LowLatency => "Lets one finished frame wait for the screen instead of two, so the mouse feels quicker. It can lower the frame rate when the graphics card is the limit.",
        S::ShowFps => "Shows the frame rate at the top right of the screen while you play.",
        S::Fov => "How wide you see, in degrees. Wider shows more around you but makes things look smaller and further away.",
        S::HeadBob => "How much the view bobs with your steps, sways, dips on a landing and shivers in the cold. Turn it down if the motion makes you feel unwell.",
        S::Brightness => "Lifts or lowers the whole picture's brightness. Raise it if nights and caves are too dark to see in.",
        S::RenderScale => "The world is drawn at this share of the window's size and sharpened up to it. Lower is faster but softer; the menus and HUD stay sharp.",
        S::DynamicRes => "Lowers the render scale by itself while the graphics card cannot hold the max FPS, and raises it again when there is room, never above the Render scale you set. Each step may show for a moment. Needs a max FPS.",
        S::Upscaling => "How a picture drawn under 100% fills the window. FSR 1 uses each frame alone and costs the least. The others gather detail over frames, but fast things may trail. FSR 3 is AMD's, DLSS NVIDIA's (RTX cards).",
        S::Aa => "FXAA smooths the jagged edges of blocks and leaves, for a slightly softer picture. TAA gathers several frames, so far things stop flickering too; fast ones may leave a faint trail.",
        S::Sharpness => "How much the picture is sharpened after it is scaled up or gathered over frames. It acts only when Render scale is under 100% or Anti-aliasing is TAA.",
        S::RayTracing => "Traced light: sun and lamp shadows, global illumination, reflections and clear water. Off is much faster on a weak graphics card, but flat and without shadows.",
        S::Fog => "Mist lying on the ground and a thin haze, lit by the sun so its shafts show. Thickest around dawn and dusk.",
        S::Detail => "How far land is shown in full detail; simpler land goes on beyond. Further costs more.",
        S::Shadows => "The sun's shadows with hard edges, or soft ones that blur further from what casts them, as real shadows do. Fine blurs them in twice as many steps. Needs Ray tracing.",
        S::KeepShadows => "Each spot's sun shadow is kept for a few frames instead of traced in every one. Faster; a shadow may change a moment late. Needs Ray tracing.",
        S::Bounce => "Light bouncing into caves, rooms and shade. Full has less grain. Needs Ray tracing.",
        S::Ao => "Darkens the corners where blocks meet, as less light reaches into them. It adds to what Global illumination already does.",
        S::Reflections => "Shiny blocks and water show the world in them. Low shows only what is near; off, they reflect only the sky. Needs Ray tracing.",
        S::Lamps => "How many lamps light a place at once: the nearest 16, the nearest 64, or every lamp in range.",
        S::Particles => "How many particles effects make: smoke, sparks, dust and chips of stone.",
        S::Clouds => "How the clouds are drawn: none, thin or thicker layers, or full clouds you see the depth of.",
        S::Rain => "How much rain and snow is drawn falling around you. The weather itself stays the same.",
        S::Textures => "Blocks with their painted textures, or as plain flat colours.",
        S::Relief => "Makes block textures look carved when low light falls on them.",
        S::Leaves => "Fast leaves are solid. Fancy leaves can be seen through and let light pass, but slow the game when flying over forest.",
        S::Vegetation => "How much grass and how many plants grow on the ground, and how far away they are drawn.",
        S::Stars => "The stars and the galaxy in the night sky.",
        S::Air => "Scattered gives a blue sky, haze and red sunsets. Flat is a plain painted sky.",
        S::Water => "Off is a flat sheet. Simple has ripples and the sky in it. Traced shows the bed through it, the world in it and foam at the shore.",
        S::Sensitivity => "How far the view turns for a move of the mouse. Higher turns faster.",
        S::ZoomSens => "The mouse's sensitivity while zoomed in, as a share of the usual one. Lower makes aiming while zoomed steadier.",
        S::InvertY => "Moving the mouse up looks down, as in a flight game.",
        S::ZoomMode => "Hold the zoom key to zoom, or press it once to zoom in and again to zoom out.",
        S::SprintMode => "Hold the sprint key to run, or press it once to run until you stop walking forward.",
        S::CrouchMode => "Hold the crouch key to crouch, or press it once to stay down until you press it again or jump.",
        S::InvertWheel => "Turning the wheel up picks the next hotbar slot instead of the one before. Menus scroll as always.",
        S::AutoJump => "Walk into a one block step and you jump up it by yourself.",
        S::AutoTool => "A held dig takes the hotbar's fastest tool for the block into your hand by itself; never one from the pack.",
        S::Refill => "When you use up a stack or break a tool in the hotbar, the next one of the same comes out of your pack.",
        S::FlyTap => "How quickly jump must be pressed twice to start or stop flying in creative. Raise it if your double taps are missed.",
        S::UiScale => "The size of the menus and the HUD. Auto follows the size of the window.",
        S::Contrast => "Makes the menus' backing nearly solid and their numbers full strength, easier to read over a bright world.",
        S::ViewerCols => "How many items a row the inventory's item list shows. Its grip can be dragged to the same end.",
        S::Marks => "Shows your waypoints in the world and on the compass. Set in the Waypoints menu, or by their key.",
        S::Minimap => "Shows the ground around you at the top left while you play. North is up.",
        S::Goal => "Shows the journal's goal as a card on the screen while you play.",
        S::SleepHours => "How many hours you sleep in a bed. Chosen on the bed's own panel; the last one is kept.",
        S::Clock => "Shows the time where you stand, and how many minutes you play until it gets dark or light.",
        S::Pickups => "Shows what goes into your pack at the bottom right: its picture, how many came in, and how many you have now.",
        S::Subtitles => "Names the sounds you hear at the right edge of the screen, with an arrow to the side they come from.",
        S::Coords => "Shows your latitude, longitude and height under the compass in creative. F3 always has them.",
        S::Hints => "Short tips under the compass the first time something happens, such as your first night.",
        S::HintsSeen => "Which first-hour hints have been shown already. Kept by the game itself.",
        S::SeekOre => "The ore your hammer or flint pick looks for. A flint pick finds only copper gravel and bog iron. Changed with Shift and the wheel while you hold one.",
        S::Outline => "The outline round the block you aim at: a moving rainbow, a still one, or plain black.",
        S::Crosshair => "The mark in the middle of the screen: a cross with a dot, a cross, a dot, a circle, or none.",
        S::CrossColour => "The crosshair's colour. It always has a dark edge, so it shows on snow and in caves.",
        S::CrossSize => "How large the crosshair is.",
        S::ChatStays => "How long a new chat line stays on the screen. The open chat always shows the older ones.",
        S::Volume => "How loud the whole game is. The rows under it are shares of this one.",
        S::SoundDevice => "Which speakers or headphones the sound plays on. System default follows what Windows uses.",
        S::VolWorld => "The world's sounds: blocks, machines, animals and the weather.",
        S::VolSteps => "Footsteps, your own and other players'.",
        S::VolUi => "The menus' clicks and ticks and the inventory's sounds.",
        S::VolMusic => "The calm music that plays now and then, on the title too. 0 silences it.",
        S::MuteBack => "Silences the game while another window is in front.",
        S::SpaceSound => "In a vacuum, realistic carries only what you touch, through your suit. Softened lets some through; full plays everything as on the ground.",
        S::WeatherSound => "How loud rain and wind are around you: soft, or half as loud again.",
    }
}

/// What a graphics setting costs to draw, from what the code does (no numbers: they change with the PC).
pub fn cost(s: S) -> Option<&'static str> {
    Some(match s {
        S::RenderScale | S::DynamicRes => "lower is less work for the graphics card.",
        S::Aa | S::Upscaling => "a little graphics card time.",
        S::Sharpness | S::Textures | S::Stars | S::Ao => "none to speak of.",
        S::RayTracing => "the largest graphics card cost of all; off saves the most.",
        S::Fog => "graphics card; high more than low.",
        S::Detail => "processor, graphics card and memory: more land to build and draw.",
        S::Relief => "graphics card.",
        S::Shadows => "graphics card; fine the most, sharp the least.",
        S::Bounce => "graphics card; full several times half.",
        S::Reflections => "graphics card; high more than low.",
        S::Lamps => "graphics card: more lamps, more work a pixel.",
        S::Particles | S::Rain => "processor and graphics card, more with more.",
        S::Clouds => "graphics card; volumetric the most.",
        S::Leaves => "fancy costs graphics card time, most over forest.",
        S::Vegetation => "processor and graphics card: more plants to build and draw.",
        S::Air => "scattered costs some graphics card time.",
        S::Water => "graphics card; traced the most.",
        _ => return None,
    })
}

pub const PRESETS: [&str; 4] = ["Low", "Medium", "High", "Ultra"];
/// What a preset sets, and each preset's values (a choice by its index).
const PRESET_ROWS: [S; 5] = [S::Detail, S::Shadows, S::Bounce, S::Reflections, S::Lamps];
const PRESET_VALUES: [[f64; 5]; 4] = [[3.0, 0.0, 0.0, 0.0, 0.0], [4.0, 1.0, 1.0, 1.0, 1.0], [4.0, 1.0, 1.0, 2.0, 2.0], [6.0, 2.0, 1.0, 2.0, 2.0]];

/// The preset for a PC with `vram_mb` of graphics memory and `threads` hardware threads: High is tuned for
/// 8 GB and 12 threads (ADR 0004's dev PC, 6 GB of VRAM at High); the weaker of the two decides.
/// shortcut: memory and threads only, not the GPU's speed; a timed test scene would be truer.
pub fn preset_for(vram_mb: f64, threads: usize) -> usize {
    let by_vram = match vram_mb {
        v if v >= 11_000.0 => 3,
        v if v >= 7_000.0 => 2,
        v if v >= 5_000.0 || v <= 0.0 => 1,
        _ => 0,
    };
    let by_cpu = match threads {
        t if t >= 16 => 3,
        t if t >= 12 => 2,
        t if t >= 8 => 1,
        _ => 0,
    };
    by_vram.min(by_cpu)
}

/// The settings that can leave the player without a picture: a change to one is kept only when confirmed.
pub const RISKY: [S; 4] = [S::Width, S::Height, S::Monitor, S::Display];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    v: Vec<f64>,
    pub binds: Vec<[Option<Bind>; 2]>,
    /// Lines of the file this build does not know: written back as they were, so a newer build's settings
    /// survive an older one.
    extra: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { v: DEFS.iter().map(|d| d.default).collect(), binds: ACTS.iter().map(|a| a.binds).collect(), extra: Vec::new() }
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Settings {
    pub fn get(&self, s: S) -> f64 {
        self.v[s as usize]
    }
    /// A choice's index, or an on/off row's "on".
    pub fn at(&self, s: S) -> usize {
        self.v[s as usize] as usize
    }
    pub fn on(&self, s: S) -> bool {
        self.v[s as usize] != 0.0
    }
    /// A choice's name.
    pub fn name(&self, s: S) -> &'static str {
        match DEFS[s as usize].kind {
            Kind::Choice(c) => c[self.at(s).min(c.len() - 1)],
            _ => "",
        }
    }
    /// Sets `s`, kept to what its kind allows.
    pub fn set(&mut self, s: S, v: f64) {
        self.v[s as usize] = match DEFS[s as usize].kind {
            Kind::Choice(c) => v.round().clamp(0.0, c.len() as f64 - 1.0),
            Kind::Slider { lo, step, max, .. } => round2((v.clamp(lo, max) / step).round() * step),
            Kind::Steps { lo, hi, .. } => v.clamp(lo, hi),
        };
    }
    /// The next value of a row that is clicked through (the one before when `back`), around the end.
    pub fn cycle(&mut self, s: S, back: bool) {
        let n = match DEFS[s as usize].kind {
            Kind::Choice(c) => {
                let n = has(s, c).len();
                let i = self.at(s).min(n - 1);
                let next = if back { i + n - 1 } else { i + 1 };
                (next % n) as f64
            }
            Kind::Steps { list, .. } if !list.is_empty() => {
                let i = list.iter().position(|x| *x == self.get(s)).unwrap_or(0);
                let next = if back { i + list.len() - 1 } else { i + 1 };
                list[next % list.len()]
            }
            _ => return,
        };
        self.set(s, n);
    }
    /// A slider row's place on its track (0 to 1) and its number as text.
    pub fn slider(&self, s: S) -> Option<(f32, String)> {
        let Kind::Slider { lo, hi, .. } = DEFS[s as usize].kind else { return None };
        let v = self.get(s);
        Some((((v - lo) / (hi - lo)) as f32, shown(s, v)))
    }
    /// Sets a slider from a place on its track.
    pub fn slide(&mut self, s: S, f: f64) {
        if let Kind::Slider { lo, hi, .. } = DEFS[s as usize].kind {
            self.set(s, lo + f.clamp(0.0, 1.0) * (hi - lo));
        }
    }
    /// A row's text in the menu, for the rows that are not key bindings.
    pub fn row_text(&self, s: S) -> String {
        let d = &DEFS[s as usize];
        match d.kind {
            Kind::Slider { .. } => d.label.to_string(),
            _ => format!("{}: {}", d.label, self.value_text(s)),
        }
    }
    /// A setting's value as the settings screen shows it.
    pub fn value_text(&self, s: S) -> String {
        shown(s, self.get(s))
    }

    /// The preset the graphics rows match: 0 to 3, or None for "Custom".
    pub fn preset(&self) -> Option<usize> {
        PRESET_VALUES.iter().position(|p| PRESET_ROWS.iter().zip(p).all(|(s, v)| self.get(*s) == *v))
    }
    pub fn set_preset(&mut self, p: usize) {
        for (s, v) in PRESET_ROWS.iter().zip(PRESET_VALUES[p % 4]) {
            self.set(*s, v);
        }
    }

    /// The actions bound to `b`.
    pub fn acts_of(&self, b: Bind) -> impl Iterator<Item = Act> + '_ {
        ALL_ACTS.iter().copied().filter(move |a| self.binds[*a as usize].contains(&Some(b)))
    }
    /// A key row's text: the action and its two keys in columns (the font is fixed-width), and the other
    /// action a key of its is also bound to.
    pub fn key_text(&self, a: Act) -> String {
        let b = self.binds[a as usize];
        let name = |x: Option<Bind>| x.map_or("-".to_string(), |x| x.label());
        let clash = b.iter().flatten().find_map(|x| self.acts_of(*x).find(|o| *o != a && !apart(a, *o)));
        let also = clash.map_or(String::new(), |o| format!("  (also {})", ACTS[o as usize].label));
        // the action's column as wide as the longest action and a gap, so every name is whole and the keys stand in
        // one column (bugs/2026-12-06_14-07-38: "keys settings layout wrong": at 26 a longer one ran over the keys)
        let wide = ACTS.iter().map(|a| a.label.chars().count()).max().unwrap_or(0) + 2;
        format!("{:<wide$}{:<13}{}{also}", ACTS[a as usize].label, name(b[0]), name(b[1]))
    }
    /// A key of `a` is also another action's: the menu shows its row in red.
    pub fn clashes(&self, a: Act) -> bool {
        self.binds[a as usize].iter().flatten().any(|x| self.acts_of(*x).any(|o| o != a && !apart(a, o)))
    }
    /// The keys page: the search, each group's heading and the actions under it that match `query` (`starts` of the action, or of a key's
    /// name from three letters on, or a key named by just it; all when it is empty), the defaults.
    pub fn key_rows(&self, query: &str) -> Vec<Row> {
        let q = query.trim().to_lowercase();
        let hit = |a: Act| {
            q.is_empty() || starts(ACTS[a as usize].label, &q) || self.binds[a as usize].iter().flatten().any(|b| b.label().to_lowercase() == q || q.len() > 2 && starts(&b.label(), &q) || matches!((q.as_str(), b), (",", Bind::Key(KeyCode::Comma)) | (".", Bind::Key(KeyCode::Period))))
        };
        let mut rows = vec![Row::Search];
        for (name, acts) in KEY_GROUPS {
            let found: Vec<Row> = acts.iter().filter(|a| hit(**a)).map(|a| Row::Key(*a)).collect();
            if !found.is_empty() {
                rows.push(Row::Group(name));
                rows.extend(found);
            }
        }
        rows.push(Row::KeyDefaults);
        rows
    }
    /// The settings screen's rows on page `page`: the search first, then the page's own; with `query` typed, what matches it on every
    /// page, this one first, each page under its name and no row twice. A row matches by the words of its name or of its options that
    /// start with the typed ones, a key by `key_rows`; only where nothing does, by the words of its help.
    pub fn rows(&self, page: usize, query: &str) -> Vec<Row> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return if page == 3 { self.key_rows("") } else { [vec![Row::Search], page_rows(page)].concat() };
        }
        // (a setting's name in the file too: `fov`, and `volume_music` for a row that says only Music)
        let name = |r: Row| starts(crate::settings_ui::row_label(r), &q) || matches!(r, Row::Set(s) if starts(DEFS[s as usize].key, &q) || options(s).iter().any(|o| starts(o, &q))) || r == Row::Preset && PRESETS.iter().any(|p| starts(p, &q));
        for by_help in [false, true] {
            let mut rows = vec![Row::Search];
            for p in std::iter::once(page).chain((0..PAGES.len()).filter(|p| *p != page)) {
                let all = if p == 3 { self.key_rows(if by_help { "" } else { query }) } else { page_rows(p) };
                let found: Vec<Row> = all.into_iter().filter(|r| !matches!(r, Row::Group(_) | Row::Search) && !rows.contains(r)).filter(|r| match r {
                    Row::Key(_) => !by_help,
                    r => if by_help { starts(help(*r), &q) } else { name(*r) },
                }).collect();
                if !found.is_empty() {
                    rows.push(Row::Group(PAGES[p].0));
                    rows.extend(found);
                }
            }
            if rows.len() > 1 {
                return rows;
            }
        }
        vec![Row::Search, Row::Group("No setting like that")]
    }
    /// A key or button of `a` is down.
    pub fn held(&self, keys: &std::collections::HashSet<Bind>, a: Act) -> bool {
        self.binds[a as usize].iter().flatten().any(|b| keys.contains(b))
    }
    /// The key that goes down is held: at the controls of a `craft` it is sprint's, for there the crouch key gets out.
    pub fn sinks(&self, keys: &std::collections::HashSet<Bind>, craft: bool) -> bool {
        self.held(keys, if craft { Act::Sprint } else { Act::Down })
    }
    pub fn default_binds(&mut self) {
        self.binds = ACTS.iter().map(|a| a.binds).collect();
    }

    /// Reads the file's text: a bad value keeps that row's default, an unknown line is kept as it is.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut version = 0.0;
        let mut told = vec![false; ACTS.len()];
        for line in text.lines() {
            let Some((key, v)) = line.split_once('=').map(|(a, b)| (a.trim(), b.trim())) else {
                if !line.trim().is_empty() && !line.starts_with('#') {
                    s.extra.push(line.to_string());
                }
                continue;
            };
            if let Some(i) = DEFS.iter().position(|d| d.key == key) {
                let id = &DEFS[i];
                // a value's name in older files
                let v = match (key, v) {
                    ("bounce", "on") => "half",
                    ("reflections", "on") => "high",
                    ("upscaling", "sharpened") => "FSR 1",
                    // (the percent alone, before the steps had names)
                    ("render_scale", "50%") => "50% Performance",
                    ("render_scale", "59%") => "59% Balanced",
                    ("render_scale", "67%") => "67% Quality",
                    ("render_scale", "100%") => "100% Native",
                    _ => v,
                };
                let n = match id.kind {
                    Kind::Choice(c) => c.iter().position(|x| *x == v).map(|p| p as f64),
                    _ => v.parse().ok().filter(|x: &f64| x.is_finite()),
                };
                if let Some(n) = n {
                    s.v[i] = match id.kind {
                        Kind::Slider { lo, max, .. } => n.clamp(lo, max),
                        Kind::Steps { lo, hi, .. } => n.clamp(lo, hi),
                        Kind::Choice(_) => n,
                    };
                }
            } else if let Some(i) = key.strip_prefix("key.").and_then(|a| ACTS.iter().position(|d| d.key == a)) {
                let mut it = v.split(',').map(|x| Bind::parse(x.trim()));
                s.binds[i] = [it.next().flatten(), it.next().flatten()];
                told[i] = true;
            } else if key == "version" {
                version = v.parse().unwrap_or(0.0);
            } else {
                s.extra.push(line.to_string());
            }
        }
        // version 2 (ADR 0075's call): the inventory moved from E to Tab and roll right from R back to E; a
        // file still holding those old defaults moves with them, a key the player chose stays
        // version 3 (2026-11-28): the interface scale's default became Auto; a file still at the old 100 % moves
        if version < 3.0 && s.get(S::UiScale) == 1.0 {
            s.v[S::UiScale as usize] = 0.0;
        }
        // version 4 (2026-12-23): the waypoints shown again, once, in a file where they were hidden
        if version < 4.0 {
            s.v[S::Marks as usize] = 1.0;
        }
        if version < 2.0 {
            for (a, old) in [(Act::Inventory, KeyCode::KeyE), (Act::RollRight, KeyCode::KeyR)] {
                if s.binds[a as usize] == k(old) {
                    s.binds[a as usize] = ACTS[a as usize].binds;
                }
            }
        }
        // an action newer than the file (which names them all) takes no key the player gave to another
        for a in ALL_ACTS.iter().filter(|a| !told[**a as usize]) {
            for x in 0..2 {
                let taken = |b: Bind| ALL_ACTS.iter().any(|o| told[*o as usize] && !apart(*a, *o) && s.binds[*o as usize] != ACTS[*o as usize].binds && s.binds[*o as usize].contains(&Some(b)));
                if s.binds[*a as usize][x].is_some_and(taken) {
                    s.binds[*a as usize][x] = None;
                }
            }
        }
        s
    }

    /// The file's text: key=value lines, a group per page.
    pub fn text(&self) -> String {
        let mut out = String::from("version=4\n");
        for (i, d) in DEFS.iter().enumerate() {
            match d.kind {
                Kind::Choice(c) => out += &format!("{}={}\n", d.key, c[(self.v[i] as usize).min(c.len() - 1)]),
                _ => out += &format!("{}={}\n", d.key, self.v[i]),
            }
        }
        out += "# keys: by their place on the board, two per action\n";
        for (a, b) in ACTS.iter().zip(&self.binds) {
            // each key in its own place, so a second key with no first reads back as the second
            let names = b.map(|x| x.map_or(String::new(), |x| x.name())).join(",");
            out += &format!("key.{}={}\n", a.key, names.trim_end_matches(','));
        }
        for l in &self.extra {
            out += &format!("{l}\n");
        }
        out
    }

    /// Every setting and binding as one JSON line (`dump=1`), so a test can read what a file means.
    pub fn json(&self) -> String {
        let mut parts: Vec<String> = DEFS
            .iter()
            .enumerate()
            .map(|(i, d)| match d.kind {
                Kind::Choice(c) => format!("\"{}\":\"{}\"", d.key, c[(self.v[i] as usize).min(c.len() - 1)]),
                _ => format!("\"{}\":{}", d.key, self.v[i]),
            })
            .collect();
        for (a, b) in ACTS.iter().zip(&self.binds) {
            let names: Vec<String> = b.iter().flatten().map(|x| format!("\"{}\"", x.name())).collect();
            parts.push(format!("\"key.{}\":[{}]", a.key, names.join(",")));
        }
        format!("{{{}}}", parts.join(","))
    }
}

/// Shader graphics bits (`g.opt.x`): 1 sharp shadows, 2 no reflections, 4 flat colours, 8 no stars, 16-32 water quality
/// (0 traced), 64 no rays, 4096 no corner shade, 8192 twice as much, 16384 fine shadows, 32768 near
/// reflections only, 131072 four bounce rays, 65536 outline colours moving. Global illumination: its setting, never without rays.
pub fn bounce_on(s: &Settings) -> bool {
    s.on(S::Bounce) && s.on(S::RayTracing)
}
pub fn gfx_bits(s: &Settings) -> u32 {
    let rays = s.on(S::RayTracing);
    (s.at(S::Shadows) == 0) as u32 | (!(s.on(S::Reflections) && rays) as u32) << 1 | ((s.at(S::Textures) == 0) as u32) << 2 | (!s.on(S::Stars) as u32) << 3
        // the water's quality, 0 traced (ADR 0071); without rays simple at best
        | ((2 - s.at(S::Water).min(if rays { 2 } else { 1 })) as u32) << 4
        | (!rays as u32) << 6
        // the texels' tilt and its strength in halves (shader.wgsl `texel_heights`)
        | if s.on(S::Relief) { 128 | 2 << 8 } else { 0 }
        | [4096, 0, 8192][s.at(S::Ao)]
        | ((s.at(S::Shadows) == 2) as u32) << 14
        | ((s.at(S::Reflections) == 1) as u32) << 15
        | ((s.at(S::Bounce) == 2) as u32) << 17
        | ((s.at(S::Outline) == 1) as u32) << 16
}

/// The aimed-at outline's colour for the ghost: white asks overlay.wgsl for the rainbow, black is drawn as it is.
pub fn outline_colour(s: &Settings) -> [u8; 4] {
    if s.at(S::Outline) == 2 { [0, 0, 0, 220] } else { [255, 255, 255, 150] }
}

/// The smallest UI, in its own pixels, every screen is laid out for (ADR 0279): the interface's scale never leaves
/// less, so a screen need only fit `UI_MIN` and up, of any shape.
pub const UI_MIN: (f64, f64) = (1024.0, 600.0);

/// UI scale on a `w` x `h` window, `chosen` the setting (0 Auto). Auto: the window over 1920 x 1080 (tighter
/// side) to the nearest half (pixel font stays whole: 1080p 1, 1440p 1.5, 4K 2), never under 1. Either is held to the
/// largest half step leaving `UI_MIN`; a window smaller than `UI_MIN` draws the UI smaller still (ADR 0279).
pub fn ui_scale(chosen: f64, w: u32, h: u32) -> f64 {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let want = if chosen == 0.0 { ((h / 1080.0).min(w / 1920.0) * 2.0).round() / 2.0 } else { chosen }.max(if chosen == 0.0 { 1.0 } else { 0.5 });
    let fit = (w / UI_MIN.0).min(h / UI_MIN.1);
    want.min(if fit < 1.0 { fit } else { (fit * 2.0).floor() / 2.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sleep panel (the developer's queue, 2026-11-30): its slider is 1 to 24 hours a step, 8 at first and kept,
    /// and its Sleep sends what `/sleep <hours>` sends.
    #[test]
    fn the_sleep_panel_s_slider_is_whole_hours_and_sends_the_command() {
        let mut s = Settings::default();
        assert_eq!((s.get(S::SleepHours), crate::menu::sleep_line(s.get(S::SleepHours) as u32)), (8.0, "/sleep 8".to_string()));
        assert_eq!(s.slider(S::SleepHours).map(|v| v.1), Some("8 h".into()));
        s.slide(S::SleepHours, 1.0);
        assert_eq!(crate::menu::sleep_line(s.get(S::SleepHours) as u32), "/sleep 24");
        s.slide(S::SleepHours, 0.0);
        assert_eq!(crate::menu::sleep_line(s.get(S::SleepHours) as u32), "/sleep 1");
        s.slide(S::SleepHours, 0.5);
        assert_eq!(s.get(S::SleepHours).fract(), 0.0, "whole hours");
        assert_eq!(Settings::parse(&s.text()).get(S::SleepHours), s.get(S::SleepHours), "kept in the file");
    }

    /// The GUI scale (the developer, 2026-11-28: "like in minecraft", Auto by default): Auto follows the window's
    /// height in half steps, so the pixel font keeps whole pixels; a saved 100 % (the old default) becomes Auto.
    #[test]
    fn the_interface_scale_is_auto_by_default_and_follows_the_height() {
        assert_eq!(Settings::default().get(S::UiScale), 0.0, "Auto by default");
        let auto = |h: u32| ui_scale(0.0, h * 16 / 9, h);
        assert_eq!([720, 1080, 1200, 1440, 1600, 2160, 4320].map(auto), [1.0, 1.0, 1.0, 1.5, 1.5, 2.0, 4.0]);
        assert_eq!(Settings::parse("version=2\ninterface_scale=1\n").get(S::UiScale), 0.0, "the old default moves to Auto");
        assert_eq!(Settings::parse("version=2\ninterface_scale=1.25\n").get(S::UiScale), 1.25, "a chosen scale stays");
        assert_eq!(Settings::parse(&Settings::parse("interface_scale=1\n").text()).get(S::UiScale), 0.0);
        let mut s = Settings::default();
        s.set(S::UiScale, 1.0);
        assert_eq!(Settings::parse(&s.text()).get(S::UiScale), 1.0, "100 % chosen after Auto stays 100 %");
        assert!(s.row_text(S::UiScale).ends_with("100%") && Settings::default().row_text(S::UiScale).ends_with("Auto"));
    }

    /// Hints and the settings page name a key as a keyboard does, and no two alike.
    #[test]
    fn a_key_is_named_as_players_know_it_and_no_two_alike() {
        let named = |c| Bind::Key(c).label();
        assert_eq!((named(KeyCode::ShiftLeft), named(KeyCode::ControlLeft), named(KeyCode::ArrowUp)), ("Shift".into(), "Ctrl".into(), "Up arrow".into()));
        assert_eq!((named(KeyCode::KeyM), named(KeyCode::Digit2), named(KeyCode::Space)), ("M".into(), "2".into(), "Space".into()));
        assert_eq!((named(KeyCode::Semicolon), named(KeyCode::Numpad4), named(KeyCode::NumpadAdd)), (";".into(), "Num 4".into(), "Num +".into()));
        assert_eq!((named(KeyCode::Comma), named(KeyCode::Period)), ("Comma".into(), "Full stop".into()));
        assert!(Settings::default().key_rows(",").contains(&Row::Key(Act::WarpDown)) && Settings::default().key_rows("full stop").contains(&Row::Key(Act::WarpUp)));
        let mut all: Vec<String> = CODES.iter().map(|c| named(c.0)).collect();
        assert!(all.iter().all(|n| !["Left", "Right", "Quote", "Slash", "Numpad"].iter().any(|w| n.len() > w.len() && n.contains(w) && !n.contains(' '))), "{all:?}");
        all.sort();
        all.dedup();
        assert_eq!(all.len(), CODES.len(), "two keys share a name");
    }

    /// The aimed-at outline (bugs/2026-11-30_19-45-27): the rainbow, moving or still, or plain black.
    #[test]
    fn the_outline_is_the_rainbow_or_plain_black() {
        let mut s = Settings::default();
        assert_eq!(outline_colour(&s), [255, 255, 255, 150], "white asks overlay.wgsl for the rainbow");
        s.set(S::Outline, 2.0);
        assert_eq!(outline_colour(&s)[..3], [0, 0, 0]);
        assert_eq!(gfx_bits(&s) & 65536, 0);
    }
    /// Bump mapping (the look pass): off by default, no bits; on, bit 128 and a strength of 2 halves in bits 8-11.
    #[test]
    fn texel_relief_is_off_by_default_and_on_asks_for_the_tilt() {
        let mut s = Settings::default();
        assert_eq!(gfx_bits(&s) & 0xf80, 0);
        s.set(S::Relief, 1.0);
        assert_eq!(gfx_bits(&s) & 0xf80, 128 | 2 << 8);
    }

    #[test]
    fn ambient_occlusion_is_today_s_at_low() {
        let mut s = Settings::default();
        let bits = |s: &Settings| gfx_bits(s) & 0x3000;
        assert_eq!((s.name(S::Ao), bits(&s)), ("low", 0));
        s.set(S::Ao, 0.0);
        assert_eq!(bits(&s), 4096);
        s.set(S::Ao, 2.0);
        assert_eq!(bits(&s), 8192);
    }

    #[test]
    fn ray_tracing_off_casts_no_ray_and_asks_for_no_traced_look() {
        let mut s = Settings::default();
        s.set(S::Water, 2.0);
        s.set(S::Reflections, 1.0);
        let on = gfx_bits(&s);
        assert_eq!((on & 64, on & 2, (on >> 4) & 3), (0, 0, 0), "on: rays, reflections, traced water");
        s.set(S::RayTracing, 0.0);
        let off = gfx_bits(&s);
        assert_eq!((off & 64, off & 2, (off >> 4) & 3), (64, 2, 1), "off: no rays, no reflections, simple water");
        s.set(S::Water, 0.0);
        assert_eq!((gfx_bits(&s) >> 4) & 3, 2, "water off stays off");
        assert!(!bounce_on(&s) && { s.set(S::RayTracing, 1.0); bounce_on(&s) });
    }

    #[test]
    fn the_levels_ask_for_their_rays_and_an_old_file_s_on_is_today_s() {
        let s = Settings::parse("version=3\nbounce=on\nreflections=on\nshadows=soft\n");
        assert_eq!((s.name(S::Bounce), s.name(S::Reflections), s.preset()), ("half", "high", Some(2)));
        assert_eq!(gfx_bits(&s), 0, "the picture the game is tuned for");
        let off = Settings::parse("bounce=off\nreflections=off\n");
        assert_eq!((off.at(S::Bounce), off.at(S::Reflections)), (0, 0));
        let mut s = Settings::default();
        s.set(S::Reflections, 1.0);
        assert_eq!(gfx_bits(&s), 32768);
        s.set_preset(3);
        assert_eq!(gfx_bits(&s), 16384);
        s.set(S::Bounce, 2.0);
        assert_eq!(gfx_bits(&s), 16384 | 131072);
        assert_eq!(Settings::parse(&s.text()), s);
    }

    #[test]
    fn an_old_file_s_render_scale_and_upscaling_still_read() {
        for (i, old) in ["50%", "59%", "67%", "77%", "85%", "100%"].iter().enumerate() {
            assert_eq!(Settings::parse(&format!("render_scale={old}\n")).at(S::RenderScale), i);
        }
        assert_eq!((Settings::parse("upscaling=sharpened\n").at(S::Upscaling), Settings::parse("upscaling=rebuilt\n").at(S::Upscaling)), (0, 1));
    }

    #[test]
    fn an_old_file_s_vsync_still_reads() {
        for (old, at) in [("off", 0), ("on", 1)] {
            assert_eq!(Settings::parse(&format!("version=3\nvsync={old}\n")).at(S::Vsync), at);
        }
    }

    #[test]
    fn the_file_reads_back_and_keeps_what_it_does_not_know() {
        let mut s = Settings::default();
        s.set(S::Fov, 90.0);
        s.set(S::Display, 2.0);
        s.set(S::Detail, 6.0);
        s.binds[Act::Forward as usize] = [Some(Bind::Key(KeyCode::ArrowUp)), Some(Bind::Mouse(4))];
        s.binds[Act::Zoom as usize] = [None, None];
        // a second key with no first stays the second
        s.binds[Act::Jump as usize] = [None, Some(Bind::Key(KeyCode::Enter))];
        assert_eq!(Settings::parse(&s.text()), s);
        // a newer build's row and a stray line survive this build
        let t = Settings::parse("fov=95\nhdr=on\nsomething odd\nversion=7\n");
        assert_eq!(t.get(S::Fov), 95.0);
        assert!(t.text().contains("hdr=on\n") && t.text().contains("something odd\n"));
        assert_eq!(Settings::parse(&t.text()), t);
    }

    /// The developer, 2026-12-23: waypoints are shown. A file from before cannot say whether its off was meant (the key
    /// saves it too), so each is turned on once; one turned off after that stays off.
    #[test]
    fn an_older_file_shows_the_waypoints_once() {
        assert!(Settings::default().on(S::Marks));
        let mut s = Settings::parse("version=3\nwaypoints_shown=off\nfov=95\n");
        assert!(s.on(S::Marks) && s.get(S::Fov) == 95.0);
        s.set(S::Marks, 0.0);
        assert!(!Settings::parse(&s.text()).on(S::Marks), "turned off since: off");
    }

    #[test]
    fn nonsense_and_extremes_fall_back_row_by_row() {
        let s = Settings::parse("fov=nonsense\nwidth=99999\ndisplay=sideways\ndetail=-4\nbrightness=NaN\nkey.jump=Banana,Mouse9\nfov\n");
        let d = Settings::default();
        assert_eq!((s.get(S::Fov), s.get(S::Width), s.at(S::Display)), (d.get(S::Fov), 7680.0, d.at(S::Display)));
        assert_eq!((s.get(S::Detail), s.get(S::Brightness)), (2.0, 1.0));
        assert_eq!(s.binds[Act::Jump as usize], [None, None]);
        // every row at its least and its most, by the rows' own table
        for (lowest, i) in [true, false].into_iter().flat_map(|l| (0..DEFS.len()).map(move |i| (l, i))) {
            let mut s = Settings::default();
            s.v[i] = if lowest { -1e9 } else { 1e9 };
            let text: String = DEFS.iter().enumerate().map(|(j, d)| format!("{}={}\n", d.key, s.v[j])).collect();
            let back = Settings::parse(&text);
            match DEFS[i].kind {
                Kind::Choice(_) => assert_eq!(back.v[i], DEFS[i].default, "{}", DEFS[i].key),
                Kind::Slider { lo, max, .. } => assert_eq!(back.v[i], if lowest { lo } else { max }, "{}", DEFS[i].key),
                Kind::Steps { lo, hi, .. } => assert_eq!(back.v[i], if lowest { lo } else { hi }, "{}", DEFS[i].key),
            }
        }
    }

    #[test]
    fn preset_for_this_pc() {
        assert_eq!(preset_for(8192.0, 12), 2, "the dev PC is High");
        assert_eq!(preset_for(24576.0, 32), 3);
        assert_eq!(preset_for(24576.0, 8), 1, "few threads hold a big GPU back");
        assert_eq!(preset_for(6144.0, 16), 1);
        assert_eq!(preset_for(4096.0, 12), 0);
        assert_eq!(preset_for(0.0, 12), 1, "memory unknown: Medium");
    }

    #[test]
    fn rows_cycle_slide_and_presets_match() {
        let mut s = Settings::default();
        assert_eq!(s.preset(), Some(2), "the defaults are High");
        s.cycle(S::Detail, false);
        assert_eq!((s.get(S::Detail), s.preset()), (5.0, None));
        s.set_preset(0);
        assert_eq!((s.preset(), s.name(S::Bounce), s.name(S::Lamps)), (Some(0), "off", "nearest 16"));
        s.cycle(S::Display, false);
        s.cycle(S::Display, false);
        assert_eq!(s.name(S::Display), "windowed");
        s.cycle(S::Display, true);
        assert_eq!(s.name(S::Display), "fullscreen");
        s.set(S::Fov, 83.4);
        s.set(S::Sensitivity, 0.333);
        assert_eq!((s.get(S::Fov), s.get(S::Sensitivity), s.slider(S::Sensitivity).unwrap().1), (83.0, 0.35, "0.35x".to_string()));
        s.slide(S::Fov, 2.0);
        assert_eq!((s.get(S::Fov), s.slider(S::Display)), (130.0, None));
    }

    #[test]
    fn every_key_has_a_name_and_every_action_a_row() {
        for (c, n) in CODES {
            assert_eq!(Bind::parse(n), Some(Bind::Key(*c)));
        }
        let keys = page_rows(3);
        for a in ALL_ACTS {
            assert!(keys.contains(&Row::Key(*a)), "{a:?} has no row");
            assert!(ACTS[*a as usize].binds.iter().flatten().all(|b| b.name() != "?"), "{a:?}: a default key without a name");
        }
        // a clash is named on the row
        let mut s = Settings::default();
        s.binds[Act::Back as usize][0] = Some(Bind::Key(KeyCode::KeyW));
        assert!(s.key_text(Act::Back).contains("(also Forward)"), "{}", s.key_text(Act::Back));
        assert_eq!(s.acts_of(Bind::Key(KeyCode::KeyW)).count(), 2);
        // the row reads as a table: the action, then each key in its own column
        let s = Settings::default();
        assert_eq!(s.key_text(Act::Zoom).find('C'), s.key_text(Act::Forward).find('W'), "{}|{}", s.key_text(Act::Zoom), s.key_text(Act::Forward));
        // every label whole, with a gap before its key (bugs/2026-12-06_14-07-38)
        for a in ALL_ACTS {
            let l = ACTS[*a as usize].label;
            assert!(s.key_text(*a).starts_with(&format!("{l}  ")), "{}", s.key_text(*a));
        }
        // every setting is on a page, but for width and height, which the resolution row holds, the sleep panel's hours and the waypoint list's own
        let on_pages: Vec<Row> = (0..PAGES.len()).flat_map(page_rows).collect();
        for (i, d) in DEFS.iter().enumerate() {
            assert!(i < 2 || [S::SleepHours, S::Marks, S::HintsSeen, S::SeekOre].iter().any(|s| *s as usize == i) || on_pages.iter().any(|r| matches!(r, Row::Set(s) if *s as usize == i)), "{} is on no page", d.key);
        }
    }

    #[test]
    fn the_keys_page_groups_finds_and_marks_clashes() {
        // bugs/2026-11-11_13-13-42: groups under headings, a search by action or key, clashes marked
        let mut s = Settings::default();
        let rows = s.key_rows("");
        assert_eq!((rows[0], rows.last().copied()), (Row::Search, Some(Row::KeyDefaults)));
        assert!(matches!(rows[1], Row::Group(_)));
        for a in ALL_ACTS {
            assert_eq!(rows.iter().filter(|r| **r == Row::Key(*a)).count(), 1, "{a:?} once, under a heading");
        }
        let keys = |rows: Vec<Row>| rows.into_iter().filter_map(|r| if let Row::Key(a) = r { Some(a) } else { None }).collect::<Vec<_>>();
        assert_eq!(keys(s.key_rows("zoo")), [Act::Zoom], "by a word of the action");
        assert_eq!(keys(s.key_rows("F10")), [Act::Playtest], "by its key");
        assert_eq!(keys(s.key_rows("k")), [Act::Marks]);
        assert!(s.key_rows("nothing like it").len() == 2, "the search and the defaults stay");
        assert!(ALL_ACTS.iter().all(|a| !s.clashes(*a)), "the default keys do not clash");
        s.binds[Act::Back as usize][0] = Some(Bind::Key(KeyCode::KeyQ));
        assert!(s.clashes(Act::Back) && s.clashes(Act::RollLeft) && !s.clashes(Act::Forward));
        assert_eq!(keys(s.key_rows("q")), [Act::Back, Act::RollLeft, Act::Drop], "a key's search shows who shares it");
    }

    /// A key the player gave to an action is not also a newer action's: that one waits for a key of its own.
    #[test]
    fn a_new_action_takes_no_key_already_given() {
        let s = Settings::parse("version=4\nkey.map=KeyU\n");
        assert_eq!((s.binds[Act::Map as usize][0], s.binds[Act::HotbarRow as usize][0]), (Some(Bind::Key(KeyCode::KeyU)), None));
        assert_eq!(s.binds[Act::Uses as usize][0], Some(Bind::Key(KeyCode::KeyU)), "the inventory's own keys share");
        assert_eq!(Settings::parse("version=4\nkey.map=KeyM\n").binds, Settings::default().binds);
        let chosen = Settings::parse("version=4\nkey.map=KeyU\nkey.hotbar_row=KeyU\n");
        assert_eq!(chosen.binds[Act::HotbarRow as usize][0], Some(Bind::Key(KeyCode::KeyU)), "both chosen: both stay, in red");
    }

    /// The search is on every page and finds on all of them: by a row's name, an option, a key; by the help's words only where those find none.
    #[test]
    fn the_search_finds_a_setting_on_any_page() {
        let s = Settings::default();
        for p in 0..PAGES.len() {
            assert_eq!(s.rows(p, " ")[0], Row::Search);
            assert_eq!(s.rows(p, "").len(), page_rows(p).len() + (p != 3) as usize);
        }
        assert_eq!(s.rows(4, "field"), [Row::Search, Row::Group("Display"), Row::Set(S::Fov)], "from another page, under its name");
        let fps = s.rows(0, "FPS");
        assert!(fps.contains(&Row::Set(S::FrameCap)) && fps.contains(&Row::Set(S::ShowFps)), "{fps:?}");
        assert!(s.rows(0, "fullscreen").contains(&Row::Set(S::Display)), "by an option");
        // a row that is on two pages comes once, under the page that is open
        assert_eq!(s.rows(5, "auto jump"), [Row::Search, Row::Group("Accessibility"), Row::Set(S::AutoJump)]);
        assert_eq!(s.rows(0, "auto jump"), [Row::Search, Row::Group("Controls"), Row::Set(S::AutoJump)]);
        // a key by its name and its action, under one heading
        assert_eq!(s.rows(0, "f10"), [Row::Search, Row::Group("Keys"), Row::Key(Act::Playtest)]);
        assert!(s.rows(1, "zoom").contains(&Row::Key(Act::Zoom)) && s.rows(1, "zoom").contains(&Row::Set(S::ZoomMode)));
        assert!(s.rows(0, "tearing").contains(&Row::Set(S::Vsync)), "by the help's words");
        // more words, a hyphen, the name players use, and every volume
        assert_eq!(s.rows(0, "roll l"), [Row::Search, Row::Group("Keys"), Row::Key(Act::RollLeft)]);
        assert!(s.rows(0, "anti-aliasing").contains(&Row::Set(S::Aa)) && s.rows(1, "fov").contains(&Row::Set(S::Fov)));
        assert!([S::Volume, S::VolWorld, S::VolSteps, S::VolUi, S::VolMusic].iter().all(|v| s.rows(0, "volume").contains(&Row::Set(*v))));
        assert_eq!(s.rows(0, "-*/")[1], Row::Group("No setting like that"));
        assert_eq!(s.rows(0, "qqq"), [Row::Search, Row::Group("No setting like that")]);
    }

    /// The developer, 2026-11-30: creative's bucket tool is gone (the copper bucket in hand is the one bucket); an
    /// old settings file's `key.bucket` line is kept as an unknown line and binds nothing.
    #[test]
    fn there_is_no_bucket_tool_key() {
        assert!(ACTS.iter().all(|a| a.key != "bucket" && a.press != "v"));
        let s = Settings::default();
        assert_eq!(s.acts_of(Bind::Key(KeyCode::KeyV)).collect::<Vec<_>>(), [Act::Emotes], "V is the emotes' since");
    }

    /// The crouch key gets out of whatever one sits in, so at the controls of a craft it does not go down as well: sprint does.
    #[test]
    fn the_crouch_key_gets_out_and_never_sinks_a_craft() {
        let s = Settings::default();
        let keys = |k: KeyCode| std::collections::HashSet::from([Bind::Key(k)]);
        let (shift, ctrl) = (keys(KeyCode::ShiftLeft), keys(KeyCode::ControlLeft));
        assert_eq!(ACTS[Act::Down as usize].press, "getout");
        assert!(!s.sinks(&shift, true) && s.sinks(&ctrl, true), "in a craft");
        assert!(s.sinks(&shift, false) && !s.sinks(&ctrl, false), "on foot, swimming or flying");
    }

    /// Sprint (ADR 0118): held on Left Ctrl, in the moving group, rebound and kept in the file like any action.
    #[test]
    fn sprint_is_on_left_ctrl_and_its_key_is_kept() {
        let mut s = Settings::default();
        assert_eq!(s.binds[Act::Sprint as usize][0], Some(Bind::Key(KeyCode::ControlLeft)));
        assert_eq!(KEY_GROUPS[0].1.iter().filter(|a| **a == Act::Sprint).count(), 1, "among the moving keys");
        s.binds[Act::Sprint as usize] = [Some(Bind::Key(KeyCode::KeyR)), None];
        assert!(s.text().contains("key.sprint=KeyR"), "{}", s.text());
        assert_eq!(Settings::parse(&s.text()).binds[Act::Sprint as usize][0], Some(Bind::Key(KeyCode::KeyR)));
        s.binds[Act::Sprint as usize][0] = Some(Bind::Key(KeyCode::KeyW));
        assert!(s.clashes(Act::Sprint) && s.clashes(Act::Forward), "a shared key is marked");
    }

    #[test]
    fn the_inventory_is_on_tab_and_an_old_file_moves_to_it() {
        // the developer's call on ADR 0075: Tab opens the inventory, Q and E roll
        let (tab, e, r) = (Some(Bind::Key(KeyCode::Tab)), Some(Bind::Key(KeyCode::KeyE)), Some(Bind::Key(KeyCode::KeyR)));
        let s = Settings::default();
        assert_eq!((s.binds[Act::Inventory as usize][0], s.binds[Act::RollRight as usize][0]), (tab, e));
        // a file from before the call holds the old defaults: they move to the new ones
        let s = Settings::parse("version=1\nkey.inventory=KeyE\nkey.roll_right=KeyR\n");
        assert_eq!((s.binds[Act::Inventory as usize][0], s.binds[Act::RollRight as usize][0]), (tab, e));
        // a key the player chose stays, in an old file as in a new one
        let s = Settings::parse("version=1\nkey.inventory=KeyG\nkey.roll_right=KeyF\n");
        assert_eq!(s.binds[Act::Inventory as usize][0], Some(Bind::Key(KeyCode::KeyG)));
        assert_eq!(s.binds[Act::RollRight as usize][0], Some(Bind::Key(KeyCode::KeyF)));
        let s = Settings::parse(&Settings::parse("version=1\nkey.inventory=KeyE\nkey.roll_right=KeyR\n").text().replace("key.roll_right=KeyE", "key.roll_right=KeyR"));
        assert_eq!(s.binds[Act::RollRight as usize][0], r, "a file written after the move keeps R as chosen");
    }

    /// bugs/2026-11-29_08-09-26: the graphics page opens on its preset rows, under headings; since the settings
    /// screen (2026-12-18) no group folds, every heading has rows under it.
    #[test]
    fn the_pages_group_under_headings() {
        let g = page_rows(1);
        assert_eq!(&g[..3], [Row::Group("Quality preset"), Row::AutoPreset, Row::Preset]);
        for p in [0, 1, 4] {
            let rows = page_rows(p);
            assert!(matches!(rows[0], Row::Group(_)), "page {p}");
            assert!(rows.windows(2).all(|w| !matches!(w, [Row::Group(_), Row::Group(_)])) && !matches!(rows.last(), Some(Row::Group(_))), "page {p}: an empty heading");
        }
    }

    /// The settings screen's help pane (2026-12-18: "its not clear enough"): every setting says what it is for and
    /// shows its options, the current one marked, and its default.
    #[test]
    fn every_setting_has_help_its_options_and_its_default() {
        crate::upscale::NO_DLSS.store(true, std::sync::atomic::Ordering::Relaxed);
        for (i, d) in DEFS.iter().enumerate() {
            let s: S = ALL_S[i];
            assert!(help(Row::Set(s)).len() > 20, "{} has no help", d.key);
            assert!(!help(Row::Set(s)).contains("ADR"), "{}", d.key);
            if let Kind::Choice(c) = d.kind {
                assert_eq!(options(s).len(), c.len() - (s == S::Upscaling) as usize, "{}", d.key);
            }
        }
        for r in [Row::Resolution, Row::Preset, Row::AutoPreset, Row::Search, Row::KeyDefaults, Row::Key(Act::Jump)] {
            assert!(help(r).len() > 20, "{r:?} has no help");
        }
        let s = Settings::default();
        assert_eq!((s.value_text(S::Display), shown(S::Fov, DEFS[S::Fov as usize].default), shown(S::UiScale, 0.0)), ("windowed fullscreen".into(), "70".into(), "Auto".into()));
        assert_eq!(options(S::Detail), ["3", "4", "5", "6", "8"]);
        // DLSS, chosen on another PC, where it does not run: shown and stepped as FSR 3, and kept in the file
        let mut s = Settings::parse("upscaling=DLSS\n");
        assert_eq!((s.value_text(S::Upscaling), s.at(S::Upscaling)), ("FSR 3".into(), 3));
        s.cycle(S::Upscaling, false);
        assert_eq!(s.at(S::Upscaling), 0);
        assert!(cost(S::RayTracing).is_some() && cost(S::Fov).is_none());
    }
}
