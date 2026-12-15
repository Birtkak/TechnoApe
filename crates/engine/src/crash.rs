//! A panic writes `bugs/<UTC time>-crash/crash.md` before the process ends (bugs/2026-11-29_15-30-09: the game
//! died under `panic = "abort"` and the message was lost): the message, where it was, the thread, a backtrace and
//! the program's last note of its state (`note`: the client's F3 lines and chat). Shared by the client, the server
//! and the bot.
use std::sync::Mutex;

/// The program's state as last noted (the client: F3's lines and the chat's tail, about once a second).
static NOTE: Mutex<String> = Mutex::new(String::new());

/// Keeps `s` as the state a crash report shows.
pub fn note(s: String) {
    if let Ok(mut n) = NOTE.lock() {
        *n = s;
    }
}

/// The state as last noted, for a crash's or a freeze's report: never waits (the panic, or the frozen thread, may
/// hold the lock).
pub fn noted() -> String {
    match NOTE.try_lock() {
        Ok(n) if n.is_empty() => "(none noted)".into(),
        Ok(n) => n.clone(),
        Err(_) => "(the state was being noted at the time)".into(),
    }
}

/// A UTC date and time for file names, from seconds since 1970: 2026-11-10_14-03-22.
pub fn utc_stamp(secs: u64) -> String {
    // days to a civil date (Howard Hinnant's algorithm)
    let (z, s) = ((secs / 86400) as i64 + 719468, secs % 86400);
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Writes the crash's folder under `root` (the program's `bugs/`) and says where; `what` is the panic's own text.
pub fn write(root: &std::path::Path, program: &str, what: &str) -> std::io::Result<std::path::PathBuf> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let dir = root.join(format!("{}-crash", utc_stamp(now)));
    std::fs::create_dir_all(&dir)?;
    let note = noted();
    let report = format!("# Crash {}\n\n{program}\n\n{what}\n\n## State (as last noted)\n\n{note}\n", utc_stamp(now));
    std::fs::write(dir.join("crash.md"), report)?;
    Ok(dir)
}

/// From now on a panic, on any thread, writes its folder under `bugs/` (of the working directory at the time) and
/// says so on stderr, then goes on as before (the release builds abort).
/// `program` names it and its build; `more` adds what the program can tell at the time (the client: its console's
/// last lines), and must not wait on a lock.
pub fn install(program: &'static str, more: fn() -> String) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "(no message)".into());
        let at = info.location().map_or("(unknown)".to_string(), |l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let thread = std::thread::current().name().unwrap_or("(unnamed)").to_string();
        let what = format!("## Panic\n\n- Message: {msg}\n- At: {at}\n- Thread: {thread}\n\n## Backtrace\n\n```\n{}\n```", std::backtrace::Backtrace::force_capture());
        let what = format!("{what}{}", more());
        match write(std::path::Path::new("bugs"), program, &what) {
            Ok(d) => eprintln!("[{program}] crashed: written to {}", d.display()),
            Err(e) => eprintln!("[{program}] crashed, and its report could not be written: {e}"),
        }
        before(info);
    }));
}

#[test]
fn utc_stamps() {
    assert_eq!(utc_stamp(0), "1970-01-01_00-00-00");
    assert_eq!(utc_stamp(1_700_000_000), "2023-11-14_22-13-20");
    assert_eq!(utc_stamp(951_782_400), "2000-02-29_00-00-00");
}
