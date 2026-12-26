//! The friends' build updates itself from the Tower (ADR 0130; it replaced Join Tower.bat, 2026-11-29): a folder
//! with `version.txt` beside the exe (the zip `tools/deploy.sh` makes) asks the Tower's page for its own at a
//! double-click's start; another one is downloaded under the title's bar, laid over the folder and started, before
//! any button answers. The same when the server turns out to be updated while the game runs (`refused`), which then joins it again. A build without version.txt (the repository's build/ and target/) never updates.
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The argument the finished update hands back to `main`: start the folder's (new) exe and end this one.
pub(crate) const RESTART: &str = "update_restart=1";
/// What the running exe is renamed to while its new one takes its name (Windows keeps a running exe's file open).
const OLD_EXE: &str = "TechnoApe.old.exe";
/// NVIDIA's DLL and what it is renamed to: DLSS has it loaded under the title (dlss.rs).
const DLL: [&str; 2] = ["nvngx_dlss.dll", "nvngx_dlss.old.dll"];

/// The folder to update and its exe's name: the exe's own, when it carries version.txt. The old exe and DLL
/// a finished update left are removed here.
pub(crate) fn folder() -> Option<(PathBuf, String)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let _ = std::fs::remove_file(dir.join(OLD_EXE));
    let _ = std::fs::remove_file(dir.join(DLL[1]));
    dir.join("version.txt").is_file().then(|| (dir, exe.file_name().unwrap_or_default().to_string_lossy().into_owned()))
}

/// Whether the Tower has another build than `dir`'s: None when it does not answer (the game starts as it is).
/// shortcut: asked on the main thread before the window, up to 2 s when the Tower is down; a thread if it shows.
pub(crate) fn newer(dir: &Path) -> Option<String> {
    let mine = std::fs::read_to_string(dir.join("version.txt")).unwrap_or_default();
    let (_, mut body) = get("/version.txt", Duration::from_secs(2))?;
    let mut theirs = String::new();
    body.read_to_string(&mut theirs).ok()?;
    differs(&mine, &theirs).then(|| theirs.trim().to_string())
}

/// Two version.txt's texts name other builds (the Tower's empty: none to take).
pub(crate) fn differs(mine: &str, theirs: &str) -> bool {
    !theirs.trim().is_empty() && mine.trim() != theirs.trim()
}

/// A page of the Tower's web server (`deploy/web.py`): its length when it says it, and the body to read. HTTP/1.0,
/// so the server closes when done.
pub(crate) fn get(path: &str, wait: Duration) -> Option<(Option<u64>, std::io::BufReader<std::net::TcpStream>)> {
    let game: std::net::SocketAddr = crate::menu::TOWER.parse().expect("TOWER is an ip:port");
    let web = std::net::SocketAddr::new(game.ip(), crate::menu::TOWER_WEB);
    let mut s = std::net::TcpStream::connect_timeout(&web, wait).ok()?;
    s.set_read_timeout(Some(wait)).ok()?;
    write!(s, "GET {path} HTTP/1.0\r\nHost: {}\r\n\r\n", web.ip()).ok()?;
    let mut r = std::io::BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    if !line.contains(" 200 ") {
        return None;
    }
    let mut len = None;
    loop {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 || line.trim().is_empty() {
            return Some((len, r));
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().ok();
            }
        }
    }
}

/// The work under the title's bar: the zip downloaded beside the exe, unpacked by Windows' own tar into a folder
/// of its own, laid over this one, both removed. The game then starts again (`RESTART`, `restart`).
pub(crate) fn run(dir: PathBuf, exe: String) -> Result<(), String> {
    const STAGE: &str = "downloading the update";
    engine::bake::report(STAGE, 0.0);
    let (len, mut body) = get("/TechnoApe.zip", Duration::from_secs(20)).ok_or("the Tower did not hand out its build")?;
    let zip = dir.join("update.zip");
    let mut out = std::fs::File::create(&zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    let (mut got, mut buf) = (0u64, vec![0u8; 1 << 16]);
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", zip.display()))?;
        got += n as u64;
        if let Some(l) = len {
            engine::bake::report(STAGE, 0.95 * got as f32 / l.max(1) as f32);
        }
    }
    drop(out);
    if len.is_some_and(|l| l != got) {
        let _ = std::fs::remove_file(&zip);
        return Err(format!("the download stopped at {got} of {} bytes", len.unwrap()));
    }
    engine::bake::report("unpacking the update", 0.96);
    let stage = dir.join("update.new");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    // (the zip holds one folder, TechnoApe/, deploy.sh's; Windows' own bsdtar, never a GNU tar on the PATH, which
    // reads C: as a host)
    let tar = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join(r"System32\tar.exe")).filter(|t| t.is_file()).unwrap_or("tar".into());
    let ok = std::process::Command::new(tar).arg("-xf").arg(&zip).arg("--strip-components").arg("1").arg("-C").arg(&stage).status();
    let _ = std::fs::remove_file(&zip);
    if !ok.is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err("the update could not be unpacked".into());
    }
    let laid = lay_over(&stage, &dir, &exe);
    let _ = std::fs::remove_dir_all(&stage);
    laid?;
    // the launcher the game replaced (2026-11-29)
    let _ = std::fs::remove_file(dir.join("Join Tower.bat"));
    engine::bake::report("unpacking the update", 1.0);
    Ok(())
}

/// Moves every file under `from` to the same place under `to`, over what is there; the running exe `exe` and
/// the loaded `DLL` first step aside, and come back if their new one cannot take their name. `version.txt` moves last: an
/// update that fails halfway leaves the old one, and the next start tries again.
/// shortcut: a file the new build no longer has stays in the folder; a list in the zip if one ever matters.
pub(crate) fn lay_over(from: &Path, to: &Path, exe: &str) -> Result<(), String> {
    let mut todo = vec![from.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let (src, rel) = (e.path(), e.path().strip_prefix(from).unwrap().to_path_buf());
            let dst = to.join(&rel);
            if src.is_dir() {
                std::fs::create_dir_all(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
                todo.push(src);
                continue;
            }
            if rel.as_os_str() == "version.txt" {
                continue;
            }
            let aside = if rel.as_os_str() == exe { Some(OLD_EXE) } else { (rel.as_os_str() == DLL[0] && dst.exists()).then_some(DLL[1]) };
            if let Some(old) = aside {
                std::fs::rename(&dst, to.join(old)).map_err(|e| format!("{}: {e}", dst.display()))?;
            }
            if let Err(e) = std::fs::rename(&src, &dst) {
                if let Some(old) = aside {
                    let _ = std::fs::rename(to.join(old), &dst);
                }
                return Err(format!("{}: {e}", dst.display()));
            }
        }
    }
    let v = from.join("version.txt");
    if v.is_file() {
        std::fs::rename(&v, to.join("version.txt")).map_err(|e| format!("version.txt: {e}"))?;
    }
    Ok(())
}

/// Starts the folder's exe (the new one) as a double-click does, or with `args` (a server to join again), for `main` to end this one.
pub(crate) fn restart<'a>(dir: &Path, exe: &str, args: impl Iterator<Item = &'a String>) {
    crate::console::release();
    if let Err(e) = std::process::Command::new(dir.join(exe)).args(args).current_dir(dir).spawn() {
        eprintln!("[technoape] the updated game did not start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_differs_only_when_the_tower_names_another() {
        assert!(differs("aaaa111 2026-11-29 12:00\r\n", "bbbb222 2026-11-29 13:00\n"));
        assert!(!differs("aaaa111 2026-11-29 12:00\r\n", "aaaa111 2026-11-29 12:00\n"), "line ends aside");
        assert!(!differs("aaaa111", "  "), "the Tower has none");
    }

    #[test]
    fn an_update_is_laid_over_the_folder_and_the_running_exe_steps_aside() {
        let root = std::env::temp_dir().join(format!("technoape-update-{}", std::process::id()));
        let (from, to) = (root.join("new"), root.join("game"));
        let _ = std::fs::remove_dir_all(&root);
        for d in [from.join("data/models"), to.join("data/models")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let put = |p: PathBuf, s: &str| std::fs::write(p, s).unwrap();
        put(from.join("TechnoApe.exe"), "new exe");
        put(from.join("version.txt"), "new");
        put(from.join("data/models/ape.toml"), "new ape");
        put(from.join("data/added.toml"), "added");
        put(to.join("TechnoApe.exe"), "old exe");
        put(to.join("version.txt"), "old");
        put(to.join("data/models/ape.toml"), "old ape");
        put(to.join("data/kept.toml"), "kept");
        lay_over(&from, &to, "TechnoApe.exe").unwrap();
        let read = |p: &str| std::fs::read_to_string(to.join(p)).unwrap();
        assert_eq!(
            [read("TechnoApe.exe"), read(OLD_EXE), read("version.txt"), read("data/models/ape.toml"), read("data/added.toml"), read("data/kept.toml")],
            ["new exe", "old exe", "new", "new ape", "added", "kept"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Under the title DLSS has its DLL loaded (dlss.rs): Windows lets it be renamed, not replaced.
    #[cfg(windows)]
    #[test]
    fn a_loaded_dll_steps_aside() {
        extern "system" {
            fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
            fn FreeLibrary(lib: *mut std::ffi::c_void) -> i32;
        }
        use std::os::windows::ffi::OsStrExt;
        let root = std::env::temp_dir().join(format!("technoape-update-dll-{}", std::process::id()));
        let (from, to) = (root.join("new"), root.join("game"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let dll = to.join("nvngx_dlss.dll");
        std::fs::copy(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\version.dll"), &dll).unwrap();
        std::fs::write(from.join("nvngx_dlss.dll"), "new").unwrap();
        let name: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a system DLL's copy, let go below
        let lib = unsafe { LoadLibraryW(name.as_ptr()) };
        assert!(!lib.is_null());
        let laid = lay_over(&from, &to, "TechnoApe.exe");
        unsafe { FreeLibrary(lib) };
        laid.unwrap();
        assert_eq!(std::fs::read_to_string(&dll).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An update that fails halfway keeps the old version.txt, so the next start tries it again.
    #[test]
    fn a_failed_update_leaves_the_old_version() {
        let root = std::env::temp_dir().join(format!("technoape-update-fail-{}", std::process::id()));
        let (from, to) = (root.join("new"), root.join("game"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(from.join("data")).unwrap();
        std::fs::create_dir_all(to.join("data/blocked.toml")).unwrap(); // a folder where the new file goes: it cannot move
        std::fs::write(from.join("version.txt"), "new").unwrap();
        std::fs::write(from.join("data/blocked.toml"), "new").unwrap();
        std::fs::write(to.join("version.txt"), "old").unwrap();
        assert!(lay_over(&from, &to, "TechnoApe.exe").is_err());
        assert_eq!(std::fs::read_to_string(to.join("version.txt")).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&root);
    }
}
