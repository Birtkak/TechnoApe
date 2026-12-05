//! `technoape-studio`: paints the game's block textures from its one palette (docs/design/studio.md, ADR 0046).
//! Without arguments it opens its window in the repository the exe sits in. Headless, one JSON line each:
//! `tune=-` (values tried by numbers on stdin, `tune.rs`), `check=1` (palette, every texture, model and map), `drafts=1`, `map=<name> out=out/x.png [frame=k]` (a map
//! of `data/maps/`, an animated one as a strip), `render=<png> sheet=out/x.png` (tiled 3 x 3),
//! `shot=out/studio.png [open=<block>] [page=palette] [cmd=id,id..] [query=text] [scale=1.5] [size=1280x800]
//! [pointer=x,y] [season=autumn]` (one frame of the window, off-screen: `cmd` runs commands as the command box does, e.g.
//! `frame:keys`, `tool.shade`, `open:Models:furnace`, `part:door`, `time:0.4`; `season` sets the view's year and the Textures page's season tab; `query` opens the command box with
//! that typed; `pointer` hovers there). Sounds: `page=Sounds cmd=open:Sounds:furnace.clank,start:metallic,mutate`
//! (`add:<step>`, `toggle:<card>`, `take:<wall item>`); a shot never opens the sound card. Effects:
//! `page=Effects cmd=open:Effects:flames,hour:22,vary,stop:1`. Fauna (ADR 0259): `page=Fauna cmd=open:Fauna:ape,look:ape chimp brown,view:side,speed:4.3,scene:none frames=8`
//! films eight points of the cycle held still (`phase:f`), each cut to the game's view, in one sheet; `view:side|front|three`
//! a close camera in place, `look:<model>` another model with the row's walk (a player's look). The game's view is drawn by `technoape run=view` (ADR 0049): the first there of
//! `renderer=`, `target/release/technoape.exe`, the exe beside the Studio, `build/TechnoApe.exe`; `view=0` none.
//! `input="move 400 300; down; drag @canvas:0.1,0.1 @canvas:0.9,0.1; key Ctrl+S"` drives the shot with real
//! input first (`drive.rs`); `shot=-` draws nothing; `rects=1` adds the pages' named rects; `root=dir` works in
//! that folder's `data/` (a scratch copy) instead of the working folder's; `recover=1` offers (and answers) the
//! unsaved work a crash left in `studio-recovery/`, which a shot otherwise leaves alone; `view_log=1` prints the
//! renderer's own stderr as it comes (a model refused, a place that missed) and `view_dump=<path>` writes the last
//! frame it sent (raw RGBA, `<path>.txt` its size), so a view that draws too little can be read.
mod art;
mod drive;
mod effect;
mod font;
mod import;
mod map;
mod ramp;
mod recover;
mod rows;
mod sound;
mod pattern;
mod shell;
mod tools;
mod tune;
mod wall;
mod ui;
mod voxel;

use eframe::egui;
use std::collections::HashMap;
use std::path::Path;

pub fn js(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
fn list(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|s| js(s)).collect::<Vec<_>>().join(","))
}

fn write_rgba(path: &str, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let mut buf = vec![];
    let mut e = png::Encoder::new(&mut buf, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut wr| wr.write_image_data(rgba)).map_err(|e| e.to_string())?;
    // through a temporary file and a rename: a reader never sees half a picture
    import::put_file(path, Some(&buf))
}

/// `frames=n` with a shot: the page's cycle held at n points (`phase:k/n`, the Fauna page), each frame's game view
/// cut out and laid in a row of up to 4, one sheet; for reading a gait without a window.
fn film(studio: &mut ui::Studio, path: &str, w: u32, h: u32, n: u32) -> Result<String, String> {
    let mut cut: Vec<(u32, u32, Vec<u8>)> = vec![];
    let mut reel = Reel { ctx: egui::Context::default(), textures: vec![] };
    for k in 0..n {
        studio.run_command(&format!("phase:{}", k as f32 / n as f32));
        let mut got = (vec![], None);
        shot(studio, path, w, h, None, "", false, Some(&mut got), Some(&mut reel))?;
        eprintln!("[studio] film frame {k}: the view at {:?} of {w} x {h}", got.1);
        let [x0, y0, x1, y1] = got.1.filter(|r| r[2] > r[0] && r[3] > r[1]).unwrap_or([0, 0, w, h]);
        let (cw, ch) = (x1 - x0, y1 - y0);
        let px = (y0..y1).flat_map(|y| got.0[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize].to_vec()).collect();
        cut.push((cw, ch, px));
    }
    let (cw, ch) = (cut[0].0, cut[0].1);
    let cols = n.min(4);
    let rows = n.div_ceil(cols);
    let (sw, sh) = (cw * cols, ch * rows);
    let mut sheet = vec![0u8; (sw * sh * 4) as usize];
    for (i, (fw, fh, px)) in cut.iter().enumerate() {
        let (ox, oy) = ((i as u32 % cols) * cw, (i as u32 / cols) * ch);
        for y in 0..(*fh).min(ch) {
            let src = &px[(y * fw * 4) as usize..((y * fw + (*fw).min(cw)) * 4) as usize];
            let at = (((oy + y) * sw + ox) * 4) as usize;
            sheet[at..at + src.len()].copy_from_slice(src);
        }
    }
    write_rgba(path, sw, sh, &sheet)?;
    Ok(format!("{{\"film\":{},\"frames\":{n},\"frame\":[{cw},{ch}],\"sheet\":[{sw},{sh}],\"view\":{}}}", js(path), studio.view_report()))
}

fn check() -> Result<String, String> {
    let (pal, ok, mut bad) = art::check_data(Path::new("data"))?;
    bad.extend(import::check_credits(Path::new("data/sounds")));
    let line = format!("{{\"check\":{},\"palette\":{pal},\"textures\":{ok},\"refused\":{}}}", js(if bad.is_empty() { "ok" } else { "failed" }), list(&bad));
    if bad.is_empty() {
        Ok(line)
    } else {
        Err(line)
    }
}

fn render(file: &str, sheet: &str) -> Result<String, String> {
    let img = art::decode(&std::fs::read(file).map_err(|e| format!("{file}: {e}"))?).map_err(|e| format!("{file}: {e}"))?;
    let (side, px) = art::tiled(&img, 3, 8);
    write_rgba(sheet, side as u32, side as u32, &px)?;
    Ok(format!("{{\"render\":{},\"sheet\":{},\"variants\":{},\"size\":{side}}}", js(file), js(sheet), img.variants()))
}

/// One frame of the window drawn off-screen by egui's own wgpu renderer, read back into a PNG.
/// A film's frames share one interface context and its textures (fonts, the game view's picture), as a window does.
struct Reel {
    ctx: egui::Context,
    textures: Vec<(egui::TextureId, egui::epaint::ImageDelta)>,
}

/// `keep`: the picture handed back with the game view's rect in pixels (a film's frame), not written; `reel` the
/// context and textures carried from frame to frame.
#[allow(clippy::too_many_arguments)]
fn shot(studio: &mut ui::Studio, path: &str, w: u32, h: u32, pointer: Option<egui::Pos2>, input: &str, rects: bool, keep: Option<&mut (Vec<u8>, Option<[u32; 4]>)>, reel: Option<&mut Reel>) -> Result<String, String> {
    let mut own = None;
    let reel = match reel {
        Some(r) => r,
        None => own.insert(Reel { ctx: egui::Context::default(), textures: vec![] }),
    };
    let ctx = reel.ctx.clone();
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_zoom_factor(studio.settings.scale);
    let textures = &mut reel.textures;
    let mut out = None;
    // a few passes, so sizes measured in one frame are laid out in the next; half a second apart, so a
    // tooltip under `pointer` shows
    let mut time = 0.0;
    let mut frame = |studio: &mut ui::Studio, f: drive::Frame, dt: f64| {
        // the scale as of now: a command (the interface font) may change it between frames
        let points = egui::vec2(w as f32, h as f32) / studio.settings.scale;
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)), time: Some(time), events: f.events, ..Default::default() };
        if f.close {
            input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }
        time += dt;
        let mut o = ctx.run_ui(input, |ui| studio.show(ui));
        textures.extend(std::mem::take(&mut o.textures_delta.set).into_iter().flat_map(|(id, ds)| ds.into_iter().map(move |d| (id, d))));
        o.textures_delta.clear();
        out = Some(o);
    };
    frame(studio, drive::Frame::default(), 0.5);
    // the game's renderer started by the first pass: wait for its settled frame
    studio.settle(&ctx);
    // sizes measured in one frame are laid out in the next: the script starts on a settled layout
    if !input.is_empty() {
        for _ in 0..2 {
            frame(studio, drive::Frame::default(), 0.5);
        }
    }
    // the script: frames 50 ms apart, so a press and a release are a click, not a long press
    let mut driver = drive::Driver::default();
    let (mut frames, mut slowest) = (0, 0.0f64);
    for step in input.split(';') {
        for f in driver.step(step, &drive::rects(&ctx)).map_err(|e| format!("input '{}': {e}", step.trim()))? {
            // the window's own work for a scripted frame (the UI pass, no GPU), the slowest kept
            let t = std::time::Instant::now();
            frame(studio, f, 0.05);
            slowest = slowest.max(t.elapsed().as_secs_f64() * 1e3);            frames += 1;
        }
        // and one more: what a step changed is drawn, and marked, before the next step aims at it
        frame(studio, drive::Frame::default(), 0.05);
        frames += 1;
    }
    // what the input changed in the game's view (the camera, a voxel) drawn before the picture is taken
    if !input.is_empty() {
        studio.settle(&ctx);
    }
    for pass in 0..3 {
        let events = pointer.filter(|_| pass == 0).map(|p| vec![egui::Event::PointerMoved(p)]).unwrap_or_default();
        frame(studio, drive::Frame { events, close: false }, 0.5);
    }
    drop(frame);
    let out = out.unwrap();
    let marks = drive::rects(&ctx);
    let work = marks.0.iter().find(|(k, _)| k.as_str() == "work").map(|(_, r)| *r);
    let view_px = marks.0.iter().find(|(k, _)| k.as_str() == "view").map(|(_, r)| work.map_or(*r, |w| r.intersect(w))).map(|r| {
        let k = studio.settings.scale;
        [(r.min.x * k) as u32, (r.min.y * k) as u32, ((r.max.x * k) as u32).min(w), ((r.max.y * k) as u32).min(h)]
    });
    let extra = format!(",\"frames\":{frames},\"slowest_ms\":{slowest:.1},\"state\":{}{}", studio.drive_report(), if rects { format!(",\"rects\":{}", drive::rects_json(&drive::rects(&ctx))) } else { String::new() });
    if path == "-" {
        return Ok(format!("{{\"shot\":\"-\"{extra}}}"));
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .map_err(|e| format!("no adapter: {e}"))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| format!("no device: {e}"))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut r = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
    for (id, d) in textures.iter() {
        r.update_texture(&device, &queue, *id, d);
    }
    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
    let sd = egui_wgpu::ScreenDescriptor { size_in_pixels: [w, h], pixels_per_point: out.pixels_per_point };
    let mut enc = device.create_command_encoder(&Default::default());
    let mut cmds = r.update_buffers(&device, &queue, &mut enc, &jobs, &sd);
    {
        let mut rp = enc
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio shot"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        r.render(&mut rp, &jobs, &sd);
    }
    // wgpu wants a copied row's length a multiple of 256 bytes: padded here, cut off below
    let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        size,
    );
    cmds.push(enc.finish());
    queue.submit(cmds);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let px: Vec<u8> = buf.slice(..).get_mapped_range().map_err(|e| e.to_string())?.chunks(row as usize).flat_map(|r| r[..(w * 4) as usize].to_vec()).collect();
    match keep {
        Some(k) => *k = (px, view_px),
        None => write_rgba(path, w, h, &px)?,
    }
    Ok(format!("{{\"shot\":{},\"width\":{w},\"height\":{h},\"adapter\":{},\"view\":{}{extra}}}", js(path), js(&adapter.get_info().name), studio.view_report()))
}

impl eframe::App for ui::Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn main() {
    let args: HashMap<String, String> = std::env::args().skip(1).filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect();
    if args.is_empty() {
        // a double click: the repository the exe sits in, like the game
        let exe = std::env::current_exe().unwrap_or_default();
        if let Some(r) = exe.ancestors().skip(1).find(|d| d.join("Cargo.toml").exists() && d.join("crates").is_dir()) {
            let _ = std::env::set_current_dir(r);
        }
    }
    let get = |k: &str| args.get(k).map(String::as_str);
    if let Some(r) = get("renderer").or(get("view").filter(|v| *v == "0")) {
        let _ = ui::viewport::RENDERER.set(r.to_string());
    }
    if get("view_log").is_some() {
        let _ = ui::viewport::VIEW_LOG.set(true);
    }
    if let Some(d) = get("view_dump") {
        let _ = ui::viewport::VIEW_DUMP.set(d.to_string());
    }
    // the shot's file stays where it was named; the data is the root's
    let shot_path = get("shot").map(|p| if p == "-" { p.to_string() } else { std::path::absolute(p).map_or(p.to_string(), |a| a.to_string_lossy().into_owned()) });
    if let Some(r) = get("root") {
        if let Err(e) = std::env::set_current_dir(r) {
            println!("{{\"error\":{}}}", js(&format!("root={r}: {e}")));
            std::process::exit(1);
        }
    }
    let load = || {
        let mut s = ui::Studio::load(get("open"))?;
        if let Some(p) = get("page") {
            s.run_command(&format!("page:{p}"));
        }
        if let Some(q) = get("season") {
            s.run_command(&format!("season:{q}"));
        }
        Ok::<_, String>(s)
    };
    let result = if get("check") == Some("1") {
        check()
    } else if get("drafts") == Some("1") {
        Ok(format!("{{\"drafts\":{}}}", list(&art::drafts(&std::fs::read_to_string(ui::DRAFTS).unwrap_or_default()))))
    } else if let Some(name) = get("map") {
        map::draw(name, get("out").unwrap_or("out/map.png"), get("frame").and_then(|k| k.parse().ok()))
    } else if let Some(file) = get("render") {
        render(file, get("sheet").unwrap_or("out/studio-sheet.png"))
    } else if let Some(script) = get("tune") {
        tune::main(script)
    } else if let Some(path) = shot_path.as_deref() {
        let (w, h) = get("size").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1280, 800));
        let pointer = get("pointer").and_then(|s| s.split_once(',')).and_then(|(x, y)| Some(egui::pos2(x.parse().ok()?, y.parse().ok()?)));
        load().and_then(|mut s| {
            // a shot never writes the developer's studio.txt
            s.keep_settings();
            if get("recover") == Some("1") {
                s.offer_kept();
            }
            if let Some(k) = get("scale").and_then(|k| k.parse::<f32>().ok()) {
                s.settings.scale = k.clamp(shell::Settings::SCALE.0, shell::Settings::SCALE.1);
            }
            for c in get("cmd").into_iter().flat_map(|c| c.split(',')).filter(|c| !c.is_empty()) {
                s.run_command(c);
            }
            if let Some(q) = get("query") {
                s.type_query(q);
            }
            match get("frames").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n > 0) {
                Some(n) => film(&mut s, path, w, h, n),
                None => shot(&mut s, path, w, h, pointer, get("input").unwrap_or(""), get("rects") == Some("1"), None, None),
            }
        })
    } else {
        let studio = match load() {
            Ok(mut s) => {
                // (open= names a file: that one, not the last one)
                if get("open").is_none() {
                    s.resume();
                }
                s
            }
            Err(e) => {
                eprintln!("technoape-studio: {e}");
                std::process::exit(1);
            }
        };
        let opts = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("TechnoApe Studio").with_inner_size([1280.0, 800.0]), ..Default::default() };
        let r = eframe::run_native(
            "TechnoApe Studio",
            opts,
            Box::new(|cc| {
                cc.egui_ctx.set_theme(egui::Theme::Dark);
                Ok(Box::new(studio))
            }),
        );
        r.map(|_| String::new()).map_err(|e| e.to_string())
    };
    match result {
        Ok(line) if line.is_empty() => {}
        Ok(line) => println!("{line}"),
        Err(e) if e.starts_with('{') => {
            println!("{e}");
            std::process::exit(1);
        }
        Err(e) => {
            println!("{{\"error\":{}}}", js(&e));
            std::process::exit(1);
        }
    }
}
