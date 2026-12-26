//! Every screen at every window size (ADR 0279): the interface's scale from the window's size and the setting,
//! and each screen's text and boxes inside the screen at the UI size that leaves.

use crate::hud::{self, Paint, Rect, Section};
use crate::settings::{ui_scale, DEFS, Kind, S, UI_MIN};

/// Window sizes: small, the usual, large, ultrawide, tall (a monitor on its side), and under the UI's least.
pub(crate) const WINDOWS: [(u32, u32); 17] = [
    (1024, 600), (1280, 720), (1366, 768), (1600, 900), (1920, 1080), (1920, 1200), (1600, 1200), (2560, 1440),
    (3840, 2160), (3440, 1440), (2560, 1080), (5120, 1440), (1080, 1920), (1440, 2560), (800, 600), (640, 360), (300, 200),
];

/// Each window at each choice of the UI scale setting: the UI's size in its own pixels.
pub(crate) fn ui_sizes() -> Vec<(u32, u32, f64, f32, f32)> {
    let Kind::Steps { list, .. } = DEFS[S::UiScale as usize].kind else { panic!("a steps row") };
    let mut out = Vec::new();
    for &(w, h) in &WINDOWS {
        for &c in list.iter().chain(&[3.0]) {
            let k = ui_scale(c, w, h);
            out.push((w, h, c, w as f32 / k as f32, h as f32 / k as f32));
        }
    }
    out
}

/// What of `p` is not on its screen: the text's glyphs (a backdrop or shade may run past an edge, a letter not).
fn off(p: &Paint) -> Vec<[f32; 4]> {
    let e = 1e-4;
    p.out.iter().filter(|r: &&Rect| r.glyph != 0 && r.xy.iter().any(|v| !(-1.0 - e..=1.0 + e).contains(v))).map(|r| r.xy).collect()
}

fn on(b: [f32; 4], lw: f32, lh: f32) -> bool {
    b[0] >= -0.01 && b[1] >= -0.01 && b[0] + b[2] <= lw + 0.01 && b[1] + b[3] <= lh + 0.01
}

#[test]
fn the_interface_scale_leaves_at_least_the_least_ui_and_keeps_the_font_whole() {
    for (w, h, c, lw, lh) in ui_sizes() {
        assert!(lw >= UI_MIN.0 as f32 - 0.01 && lh >= UI_MIN.1 as f32 - 0.01, "{w}x{h} at {c}: a UI of {lw}x{lh}");
        let k = ui_scale(c, w, h);
        // a window that holds the least UI keeps whole and half steps (the pixel font's pixels whole at 2 a dot)
        if w as f64 >= UI_MIN.0 && h as f64 >= UI_MIN.1 {
            assert_eq!((k * 4.0).fract(), 0.0, "{w}x{h} at {c}: {k}");
            assert!(k >= 0.75_f64.min(c.max(0.5)) || c == 0.0 && k == 1.0, "{w}x{h} at {c}: {k}");
        }
    }
    // Auto as before on the usual screens; the developer's 1440p 1.5, ultrawide by its height, tall by its width
    let auto = |w, h| ui_scale(0.0, w, h);
    assert_eq!([auto(1920, 1080), auto(2560, 1440), auto(3840, 2160), auto(3440, 1440), auto(1440, 2560), auto(1280, 720)], [1.0, 1.5, 2.0, 1.5, 1.0, 1.0]);
    // a chosen scale too large for the window is held to what fits; one under it stays
    assert_eq!((ui_scale(2.0, 1280, 720), ui_scale(2.0, 1920, 1080), ui_scale(0.75, 1280, 720)), (1.0, 1.5, 0.75));
    // five rows of a menu without a scroll on the least UI
    assert!(crate::menu::menu_fit(UI_MIN.1 as f32) >= 5, "{} rows fit 600", crate::menu::menu_fit(UI_MIN.1 as f32));
    // a window under the least UI draws it smaller by as much
    assert_eq!(ui_scale(0.0, 512, 300), 0.5);
}

#[test]
fn every_hud_and_menu_screen_keeps_its_text_on_the_screen_at_every_size() {
    // (the settings' pages are their own screen: settings_ui.rs checks its layout at every size)
    let mut pages: Vec<(&str, Vec<(String, hud::Slider)>)> = Vec::new();
    pages.push(("What's new", crate::news::rows(&[], hud::menu_cols(1024.0), &|_| "Right arrow".into()).into_iter().map(|r| (r.0, None)).collect()));
    pages.push(("Credits", crate::menu::credits(true).into_iter().map(|r| (r.0.to_string(), None)).collect()));
    let rows = crate::play::PLAYTEST.iter().map(|r| r.0).chain([crate::play::BIG_METEOR_ROW, crate::play::DESTROYER_ROW]).chain(crate::play::COMMAND_ROWS.iter().map(|r| r.0));
    pages.push(("Playtest", crate::play::start_rows().chain(rows.map(String::from)).map(|t| (t, None)).collect()));
    pages.push(("Display", vec![("Keep these display settings".into(), None), ("Go back (15 s)".into(), None)]));
    let long = "a line of the chat as long as a line gets, said by someone with a lot to say about it all";
    let chat: Vec<(f32, &str)> = (0..30).map(|_| (0.0, long)).collect();
    let f3 = || Section { title: "Position", rows: vec![("Looking at", "x".repeat(40), 0); 7], graph: None };
    let bad = std::cell::RefCell::new(Vec::<String>::new());
    for (w, h, c, lw, lh) in ui_sizes() {
        let at = format!("{w}x{h} at {c} ({lw}x{lh})");
        let check = |p: &Paint, what: &str| if !off(p).is_empty() { bad.borrow_mut().push(format!("{at}: {what}'s text off the screen: {:?}", &off(p)[..1])) };
        // the hotbar, the vitals and the breath
        let slots: Vec<Option<hud::Slot>> = (0..9).map(|_| Some(hud::Slot { count: Some(64), wear: Some(0.5) })).collect();
        let mut p = Paint::new(lw, lh);
        p.out = hud::layer(lw, lh, &slots, 8, false, Some(3), Some(("Granite cobble stairs", 1.0)), &mut |_, _, _, _, _| {});
        hud::vitals(&mut p, (20, 20), [(9.0, 0); 2], 0.0);
        hud::breath(&mut p, 3);
        check(&p, "the hotbar");
        // every menu page, as many rows as fit, at its widest row's slider
        for (title, items) in &pages {
            let n = crate::menu::menu_fit(lh).min(items.len());
            for first in [0, items.len() - n] {
                let (labels, sliders): (Vec<String>, Vec<hud::Slider>) = items[first..first + n].iter().cloned().unzip();
                let mut p = Paint::new(lw, lh);
                hud::menu(&mut p, title, &labels, &sliders, &[], &[], "A world carries on from its save. Right click or Delete removes one.", None, None, first, (1.0, 1.0), false);
                hud::more_rows(&mut p, &hud::menu_boxes(lw, lh, &labels, &sliders), first, items.len());
                check(&p, title);
                for b in hud::menu_boxes(lw, lh, &labels, &sliders) {
                    if !on(b, lw, lh) { bad.borrow_mut().push(format!("{at}: a row of {title} at {b:?}")) }
                }
            }
        }
        // the title and the world list, their rows at their longest
        let t = crate::menu::Tower { online: true, players: Some(12), version: Some("5e3c4214".into()) };
        let long = format!("{}, played 30 days ago", "w".repeat(35));
        let title = [format!("Continue:   {long}"), "Singleplayer:   your worlds, or a new one".into(), crate::menu::tower_row(Some(&t), "abcdef12+changes").0, "Settings".into(), "What's new (1234)".into(), "Quit game".into()];
        let list = vec![format!("{}:   seed -1999999999, 16 km, played 30 days ago", "w".repeat(35)); crate::menu::cards_fit(lh)];
        for (name, items) in [(hud::GAME_NAME, &title[..]), ("Singleplayer", &list[..])] {
            let mut p = Paint::new(lw, lh);
            let boxes = hud::card_boxes(lw, lh, items);
            hud::menu(&mut p, name, items, &[], &[], &[], "", None, None, 0, (1.0, 1.0), true);
            hud::more_rows(&mut p, &boxes, 0, items.len() + 1);
            hud::version(&mut p, "abcdef12+changes");
            check(&p, name);
            if !boxes.iter().all(|b| on(*b, lw, lh)) { bad.borrow_mut().push(format!("{at}: a card of {name}: {boxes:?}")) }
        }
        // the waypoint list at its longest rows, beside their Hide/Show buttons (ADR 0533)
        let wp: Vec<(String, String, String)> = (0..3).map(|k| (format!("A waypoint with a long name {k}"), "1234 km".into(), "Callisto".into())).collect();
        let items: Vec<(String, hud::Slider)> = ["New waypoint here".to_string()].into_iter().chain(crate::nav::list_rows(&wp, crate::menu::way_cols(lw))).chain(["Back".into()]).map(|t| (t, None)).collect();
        let n = crate::menu::menu_fit(lh).min(items.len());
        for first in [0, items.len() - n] {
            let (labels, sliders): (Vec<String>, Vec<hud::Slider>) = items[first..first + n].iter().cloned().unzip();
            let mut p = Paint::new(lw, lh);
            hud::menu(&mut p, "Waypoints", &labels, &sliders, &[], &[], crate::menu::WAY_HINT, None, None, first, (1.0, 1.0), false);
            check(&p, "Waypoints");
            for b in hud::menu_boxes(lw, lh, &labels, &sliders) {
                if !on(b, lw, lh) || !on(hud::side_box(b), lw, lh) { bad.borrow_mut().push(format!("{at}: a waypoint list row or its side button at {b:?}")) }
            }
        }
        // a waypoint's pickers
        for row in [crate::nav::COLOUR_ROW, crate::nav::ICON_ROW, crate::nav::VIEW_ROW] {
            let names = crate::nav::choices(row);
            let boxes = hud::tile_boxes(lw, lh, names.len());
            assert_eq!(boxes.len(), names.len() + 1);
            for (k, b) in boxes.iter().enumerate() {
                let room = b[2] - if row == crate::nav::VIEW_ROW { 14.0 } else { 48.0 };
                assert!(names.get(k).is_none_or(|n| hud::text_width(n) <= room), "{:?} is wider than its tile", names.get(k));
                let apart = boxes[..k].iter().all(|a| a[0] + a[2] <= b[0] || a[1] + a[3] <= b[1]);
                if !on(*b, lw, lh) || !apart { bad.borrow_mut().push(format!("{at}: a picker's tile at {b:?}")) }
            }
        }
        let mut p = Paint::new(lw, lh);
        hud::chat(&mut p, &chat, Some(&"typed ".repeat(80)), Some(hud::Marks { caret: 480, blink: true, sel: None }), 0, &["/goto".into(), "/give".into()], Some(0), 0, (0.0, 0.0));
        check(&p, "the chat");
        let mut p = Paint::new(lw, lh);
        hud::bug_form(&mut p, 0, &"what went wrong ".repeat(60), hud::Marks { caret: 960, blink: true, sel: None });
        check(&p, "the report's form");
        assert!(hud::about_boxes(lw, lh).iter().all(|&b| on(b, lw, lh)), "{at}: what a report is about");
        let mut p = Paint::new(lw, lh);
        // as long as the real one: six sections down the left (one with its graph), four down the right
        let col = |n: usize| (0..n).map(|k| Section { graph: (k == 1).then(|| (vec![0.5; 120], 0.8)), ..f3() }).collect::<Vec<_>>();
        hud::panels(&mut p, &col(6), &col(4));
        check(&p, "F3");
        // an instrument's screen at its longest, as mission control's sheets (ADR 0611) beside it, beside its button, at every place the wheel gives
        let sheet = |n: usize| Section { title: "Orbit for the next satellite", rows: vec![("", "Makes out ore bodies of 1200 blocks and up at the low point, 3400 at the high one".into(), 0); n], graph: None };
        let sheets = [sheet(12), sheet(9), sheet(14), sheet(30), sheet(2)];
        let items: Vec<String> = vec!["Back".into()];
        let left = hud::menu_boxes(lw, lh, &items, &[]).iter().map(|b| b[0] + b[2]).fold(0.0, f32::max);
        let mut first = 0;
        loop {
            let mut p = Paint::new(lw, lh);
            let most = hud::screen(&mut p, &sheets, left + 24.0, first);
            check(&p, "mission control");
            let edge = p.out.iter().filter(|r| r.glyph != 0).map(|r| (r.xy[0].min(r.xy[2]) + 1.0) / 2.0 * lw).fold(lw, f32::min);
            if edge < left { bad.borrow_mut().push(format!("{at}: mission control's text at {edge} runs over its buttons, to {left}")) }
            if p.out.iter().filter(|r| r.glyph != 0).count() < 20 { bad.borrow_mut().push(format!("{at}: nothing on mission control from {first}")) }
            first += 1;
            if first > most { break }
        }
        let mut p = Paint::new(lw, lh);
        assert!(on(hud::loading(&mut p, "Baking the planet", "rivers", 0.5, true), lw, lh), "{at}: the loading screen's Quit");
        check(&p, "the loading screen");
        let mut p = Paint::new(lw, lh);
        assert!(on(hud::preparing(&mut p, 27, 30, 151.0), lw, lh), "{at}: the graphics' loading screen's Quit");
        check(&p, "the graphics' loading screen");
        let mut p = Paint::new(lw, lh);
        hud::splash(&mut p, true, 0.0);
        check(&p, "the splash");
        // the journal and a guide: their windows inside, as large as fits
        let b = crate::book::layout(lw, lh);
        assert!([b.panel, b.map, b.page, b.hint].iter().all(|&x| on(x, lw, lh)) && b.field[2] >= 128.0 && b.field[3] >= 128.0 && b.cols >= 20, "{at}: the journal");
        let g = crate::guide::layout(lw, lh, 6);
        assert!(on(g.panel, lw, lh) && g.marks.iter().all(|&m| on(m, lw, lh)) && g.buttons.iter().chain([&g.list, &g.close]).all(|&b| on(b, lw, lh)) && on(g.pic, lw, lh) && g.pic[2] > 60.0 && g.pic[3] > 30.0, "{at}: a guide");
    }
    let bad = bad.into_inner();
    assert!(bad.is_empty(), "{} off:
{}", bad.len(), bad.join("
"));
}

#[test]
fn the_credits_name_dlss_with_nvidias_notice_only_in_a_build_with_it() {
    let text = |dlss| crate::menu::credits(dlss).iter().map(|r| r.0).collect::<Vec<_>>().join("\n");
    let (with, without) = (text(true), text(false));
    assert!(with.contains("NVIDIA DLSS") && with.contains("registered trademarks of NVIDIA Corporation") && with.contains("NVIDIA-DLSS-LICENSE.txt"));
    assert!(!without.contains("NVIDIA"));
    assert!(without.contains("Advanced Micro Devices") && without.contains("FSR3-LICENSE.txt"));
}

#[test]
fn the_splash_names_dlss_only_in_a_build_with_it_and_fits_a_small_screen() {
    assert!(hud::built_with_lines(true)[0].contains("NVIDIA DLSS"));
    assert!(!hud::built_with_lines(false).iter().any(|l| l.contains("NVIDIA")));
    // its widest line on the narrowest UI (1024)
    let widest = hud::built_with_lines(true).iter().map(|l| l.len()).max().unwrap() as f32 * hud::ADV * hud::PX;
    assert!(widest < 1024.0 - 32.0, "{widest}");
    // a world left for the title does not show it again
    assert!(!crate::menu::TITLE_ARGS.iter().any(|a| a.starts_with("splash")));
}
