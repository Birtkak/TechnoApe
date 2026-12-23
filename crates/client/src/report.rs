//! What a report (F9, ADR 0023) is about, and the list of them all, `bugs/reports.md`. The form is `hud::bug_form`, the
//! report itself `App::report_bug`.

use engine::world::World;
use glam::DVec3;
use std::io::Write;

/// One thing a report can be about.
pub struct About {
    pub name: &'static str,
    /// What the form asks, one line of it.
    pub ask: &'static str,
    /// Whether the save is copied beside it, to play the moment again: not where the words and the picture say it all.
    pub world: bool,
}

/// The developer, 2026-12-23: "lets combine bug report/gameplay feel/ etc.. all the same UI where u choose what this
/// report is about". The first is chosen as the form opens.
pub static ABOUT: [About; 7] = [
    About { name: "Bug", ask: "What went wrong, and what did you expect?", world: true },
    About { name: "Gameplay", ask: "How does it play? Boring, slow, confusing, or fun?", world: false },
    About { name: "Looks", ask: "What looks wrong, ugly or hard to see?", world: true },
    About { name: "Sound", ask: "What sounds wrong, too loud, or is missing?", world: false },
    About { name: "Balance", ask: "What costs too much, or comes too fast or too slowly?", world: false },
    About { name: "Lag", ask: "What stuttered or ran slowly, and what were you doing?", world: true },
    About { name: "Idea", ask: "What would you like to see in the game?", world: false },
];

/// A report's line in the list: when (its folder), what about, on which body, and its words on one line.
pub fn line(stamp: &str, about: &str, body: &str, text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("- [{stamp}]({stamp}/report.md) **{about}**, {body}: {}\n", if words.is_empty() { "(no text)" } else { &words })
}

/// Adds `line` to the end of `reports.md` in `bugs`, in one write (two reports may be written at once).
pub fn list(bugs: &std::path::Path, line: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new().create(true).append(true).open(bugs.join("reports.md"))?.write_all(line.as_bytes())
}

/// The arguments that stand where the report was made: at `pos` in body `bi`'s frame, looking along `fwd`.
pub fn stand(w: &World, bi: usize, pos: DVec3, fwd: DVec3, seed: i32) -> String {
    // (between the bodies there is nothing to stand on)
    let Some(b) = w.bodies.get(bi) else { return "(none: out in space, run=stand stands on a body)".into() };
    let up = (pos - b.centre).normalize();
    let (yaw, pitch) = crate::bench::stand_angles(up, fwd);
    // (planet= is the home's columns, whichever body is stood on: the others' sizes follow from it)
    format!(
        "technoape.exe run=stand body={bi} at={:.6},{:.6},{:.6} yaw={yaw:.1} pitch={pitch:.1} eye={:.2} time={:.1} seed={seed} planet={} capture_ms=2500 sheet=out/bug.png",
        up.x,
        up.y,
        up.z,
        (pos - b.centre).length() - b.top(up),
        w.time,
        w.bodies[0].n
    )
}

#[test]
fn every_report_is_a_line_of_the_list_oldest_first() {
    let d = std::env::temp_dir().join(format!("technoape-reports-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    list(&d, &line("2026-12-23_14-05-00", "Gameplay", "Terra", "digging by hand\nis  boring")).unwrap();
    list(&d, &line("2026-12-23_14-06-00", "Bug", "Luna", "")).unwrap();
    let all = std::fs::read_to_string(d.join("reports.md")).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
    assert_eq!(
        all,
        "- [2026-12-23_14-05-00](2026-12-23_14-05-00/report.md) **Gameplay**, Terra: digging by hand is boring\n\
         - [2026-12-23_14-06-00](2026-12-23_14-06-00/report.md) **Bug**, Luna: (no text)\n"
    );
}

/// The view line stands where the report was made, on a moon too; between the bodies it says there is none.
#[test]
fn the_view_line_stands_where_the_report_was_made() {
    let w = World::with_grid(1536, engine::bodies::moon_columns(1536), 1, None, None, 0.0, 7);
    let up = DVec3::new(0.3, 0.8, 0.5).normalize();
    let fwd = (up.cross(DVec3::X).normalize() - up * 0.3).normalize();
    for bi in [0, 1] {
        let b = &w.bodies[bi];
        let pos = b.centre + up * (b.top(up) + 1.6);
        let line = stand(&w, bi, pos, fwd, 7);
        let args = crate::Args(line.split(' ').filter_map(|a| a.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect());
        assert_eq!((args.get("planet", 0), args.get("body", 9usize)), (1536, bi), "{line}");
        let p = crate::bench::pose("stand", 0.0, &w, 0.0, 0.0, 0.0, 1.0, &args);
        assert!((w.to_inertial(p.pos) - w.pose(bi, w.time).to_inertial(b.centre, pos)).length() < 0.05, "{line}");
    }
    assert!(stand(&w, engine::world::INERTIAL, DVec3::ZERO, fwd, 7).starts_with("(none"));
}

#[test]
fn what_a_report_is_about_fits_its_form() {
    let boxes = crate::hud::about_boxes(1920.0, 1080.0);
    let panel = (1920.0 - 760.0) / 2.0;
    for (k, (a, b)) in ABOUT.iter().zip(&boxes).enumerate() {
        assert!(b[0] >= panel && b[0] + b[2] <= panel + 760.0, "{} is in the panel", a.name);
        assert!(k == 0 || boxes[k - 1][0] + boxes[k - 1][2] <= b[0], "{} is clear of the one before", a.name);
        assert!(a.ask.chars().count() <= 60, "{}'s question is one line", a.name);
    }
}
