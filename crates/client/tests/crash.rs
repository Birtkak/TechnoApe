//! A panic writes its crash folder (bugs/2026-11-29_15-30-09: the game died with its message lost).

#[test]
fn a_panic_writes_bugs_crash_with_its_message_and_place() {
    let dir = std::env::temp_dir().join(format!("technoape-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_technoape")).arg("crash=1").current_dir(&dir).output().unwrap();
    assert!(!out.status.success(), "crash=1 must end the program");
    let crashes: Vec<_> = std::fs::read_dir(dir.join("bugs")).expect("no bugs/ written").flatten().filter(|e| e.file_name().to_string_lossy().ends_with("-crash")).collect();
    assert_eq!(crashes.len(), 1);
    let report = std::fs::read_to_string(crashes[0].path().join("crash.md")).unwrap();
    assert!(report.contains("a panic on purpose"), "{report}");
    assert!(report.contains("lib.rs:"), "the place: {report}");
    assert!(report.contains("## Backtrace"), "{report}");
    assert!(report.contains("technoape "), "the build: {report}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// bugs/2026-12-11_23-10-00-crash, bugs/2026-12-14_18-21-53-crash: a game an older build's updater started held that
/// one's log pipe, and its first print after that one ended was a panic. The reader is gone here from the start.
#[test]
fn a_print_to_a_pipe_whose_reader_is_gone_does_not_end_the_game() {
    let dir = std::env::temp_dir().join(format!("technoape-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |out: std::process::Stdio, err: std::process::Stdio| {
        // a small flat world; favs= a folder: a line on stderr; dump=1: a line on stdout, then the end
        std::process::Command::new(env!("CARGO_BIN_EXE_technoape")).args(["flat=1", "planet=192", "favs=.", "dump=1"]).current_dir(&dir).stdout(out).stderr(err).output().unwrap()
    };
    let gone = || std::process::Stdio::from(std::io::pipe().unwrap().1);
    let both = run(std::process::Stdio::piped(), std::process::Stdio::piped());
    assert!(both.status.success() && !both.stdout.is_empty() && String::from_utf8_lossy(&both.stderr).contains("favourites"), "prints on both: {both:?}");
    for (what, o) in [("stderr", run(std::process::Stdio::piped(), gone())), ("stdout", run(gone(), std::process::Stdio::piped()))] {
        assert!(o.status.success(), "{what} gone: {:?}, bugs/: {}", o.status, dir.join("bugs").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
