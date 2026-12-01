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
