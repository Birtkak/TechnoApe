//! A freeze writes `bugs/<UTC time>-freeze/freeze.md` (the freeze watchdog, ADR 0467): a loop that owns a `Beat` (the client's frame, the
//! server's tick) stores the time on each pass; a watchdog thread looks every 100 ms, and a beat later than its
//! limit gets one report: which loop, how late, the stack of every thread of the process (Windows x64) and the
//! state last noted for a crash (`crash::note`). The process goes on; when the loop beats again the report gets
//! a line saying how long the freeze lasted, and stderr a JSON line `{"freeze_recovered":...}`.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

struct Watched {
    name: &'static str,
    root: PathBuf,
    limit_ms: u64,
    /// ms since `EPOCH` at the last beat, plus one (0: not beaten yet, not watched until then)
    last: AtomicU64,
    thread: u32,
    thread_name: String,
}

/// A loop's heartbeat: `beat` once a pass. Dropped, its loop is no longer watched.
pub struct Beat(Arc<Watched>);

/// ms since the first use, plus one: 0 is "never"
fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

static WATCHED: Mutex<Vec<Weak<Watched>>> = Mutex::new(Vec::new());

/// Watches the calling thread's loop as `name`: a report under `root` (the program's `bugs/`) when its `beat`
/// is more than `limit` late. Its first beat starts the watch (a loop's slow start is not a freeze).
pub fn watch(root: &Path, name: &'static str, limit: Duration) -> Beat {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("watchdog".into()).spawn(watchdog);
    });
    let me = std::thread::current();
    let w = Arc::new(Watched { name, root: root.to_path_buf(), limit_ms: limit.as_millis() as u64, last: AtomicU64::new(0), thread: stacks::current_id(), thread_name: me.name().unwrap_or("(unnamed)").to_string() });
    WATCHED.lock().unwrap().push(Arc::downgrade(&w));
    Beat(w)
}

impl Beat {
    /// One pass of the loop: a clock read and an atomic store (some 20 ns).
    #[inline]
    pub fn beat(&self) {
        self.0.last.store(now_ms(), Ordering::Relaxed);
    }
}

fn watchdog() {
    // a loop reported, by its beat at the time, and its report's folder
    let mut late: Vec<(Weak<Watched>, u64, PathBuf)> = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let list: Vec<Arc<Watched>> = {
            let mut l = WATCHED.lock().unwrap();
            l.retain(|w| w.strong_count() > 0);
            l.iter().filter_map(Weak::upgrade).collect()
        };
        late.retain(|(w, last, dir)| {
            let Some(w) = w.upgrade() else { return false };
            let now = w.last.load(Ordering::Relaxed);
            if now == *last {
                return true;
            }
            let s = (now - last) as f64 / 1000.0;
            eprintln!("{{\"freeze_recovered\":{{\"loop\":\"{}\",\"seconds\":{s:.1},\"report\":{:?}}}}}", w.name, dir.display().to_string());
            let md = dir.join("freeze.md");
            let _ = std::fs::read_to_string(&md).and_then(|t| std::fs::write(&md, format!("{t}\n## Recovered\n\nThe loop beat again {s:.1} s after the beat before.\n")));
            false
        });
        for w in list {
            let last = w.last.load(Ordering::Relaxed);
            let behind = now_ms().saturating_sub(last);
            if last == 0 || behind <= w.limit_ms || late.iter().any(|(l, _, _)| l.as_ptr() == Arc::as_ptr(&w)) {
                continue;
            }
            match report(&w, behind) {
                Ok(dir) => {
                    eprintln!("[watchdog] {} has not beaten for {:.1} s: written to {}", w.name, behind as f64 / 1000.0, dir.display());
                    late.push((Arc::downgrade(&w), last, dir));
                }
                Err(e) => {
                    eprintln!("[watchdog] {} has not beaten for {:.1} s, and its report could not be written: {e}", w.name, behind as f64 / 1000.0);
                    late.push((Arc::downgrade(&w), last, PathBuf::new()));
                }
            }
        }
    }
}

fn report(w: &Watched, behind: u64) -> std::io::Result<PathBuf> {
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let stamp = crate::crash::utc_stamp(unix);
    let dir = w.root.join(format!("{stamp}-freeze-{}", w.name.replace(' ', "-")));
    std::fs::create_dir_all(&dir)?;
    let program = std::env::args().collect::<Vec<_>>().join(" ");
    let text = format!(
        "# Freeze {stamp}\n\n- Loop: {} on thread `{}` (id {})\n- Late: {:.1} s since its last beat (limit {:.1} s)\n- Program: {program}\n\n## Stacks (the late loop's thread first)\n\n{}\n## State (as last noted)\n\n{}\n",
        w.name,
        w.thread_name,
        w.thread,
        behind as f64 / 1000.0,
        w.limit_ms as f64 / 1000.0,
        stacks::all(w.thread),
        crate::crash::noted()
    );
    std::fs::write(dir.join("freeze.md"), text)?;
    Ok(dir)
}

/// Every thread's stack: each suspended in turn, walked by its unwind tables into a fixed array (nothing is
/// allocated while it is held: it may hold the heap's lock), resumed, then named by dbghelp.
#[cfg(all(windows, target_arch = "x86_64"))]
mod stacks {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::Debug::*;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Threading::*;

    pub fn current_id() -> u32 {
        unsafe { GetCurrentThreadId() }
    }

    #[repr(C, align(16))]
    struct Ctx(CONTEXT);

    pub fn all(first: u32) -> String {
        let mut ids = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snap != INVALID_HANDLE_VALUE {
                let mut te: THREADENTRY32 = std::mem::zeroed();
                te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
                let (me, mine) = (GetCurrentProcessId(), GetCurrentThreadId());
                let mut ok = Thread32First(snap, &mut te) != 0;
                while ok {
                    if te.th32OwnerProcessID == me && te.th32ThreadID != mine {
                        ids.push(te.th32ThreadID);
                    }
                    ok = Thread32Next(snap, &mut te) != 0;
                }
                CloseHandle(snap);
            }
        }
        // the late loop's thread first, and only when it is still this process's (an id can be reused)
        if let Some(i) = ids.iter().position(|&id| id == first) {
            ids[..=i].rotate_right(1);
        }
        let mut stalled = false;
        let stacks: Vec<(u32, String, Vec<u64>)> = ids
            .iter()
            .map(|&id| {
                if stalled {
                    return (id, "(not walked: a walk before stalled)".into(), Vec::new());
                }
                // on a helper: a thread suspended holding the unwind tables' lock (a DLL loading) would stall
                // the walk, and leave it suspended for good; after 1 s it is resumed from here instead
                let (tx, rx) = std::sync::mpsc::channel();
                if std::thread::Builder::new().name("watchdog walk".into()).spawn(move || drop(tx.send(unsafe { walk(id) }))).is_err() {
                    return (id, "(not walked)".into(), Vec::new());
                }
                rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap_or_else(|_| {
                    stalled = true;
                    unsafe { resume(id) };
                    (id, "(its walk stalled: resumed)".into(), Vec::new())
                })
            })
            .collect();
        let mut out = String::new();
        unsafe {
            // dbghelp serves one thread at a time: std's backtrace (a panic's crash.md) takes this mutex too
            let name = format!("Local\\RustBacktraceMutex{:08X}\0", GetCurrentProcessId());
            let lock = CreateMutexA(std::ptr::null(), 0, name.as_ptr());
            if !lock.is_null() {
                WaitForSingleObject(lock, INFINITE);
            }
            let p = GetCurrentProcess();
            let old = SymGetOptions();
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_LOAD_LINES | SYMOPT_DEFERRED_LOADS);
            // the exe's folder: its .pdb beside it (dbghelp's own search did not find it)
            let dir: Vec<u16> = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.as_os_str().to_owned())).unwrap_or_default().encode_wide().chain([0]).collect();
            // fails when std's backtrace has a session already: that one is used, and kept
            let mine = SymInitializeW(p, dir.as_ptr(), 1) != 0;
            for (id, name, ips) in &stacks {
                out += &format!("### Thread {id} `{name}`\n\n```\n");
                for (k, &ip) in ips.iter().enumerate() {
                    out += &format!("{k:3}: {ip:#018x} {}\n", symbol(p, ip));
                }
                out += "```\n\n";
            }
            if mine {
                // std's own backtrace (a later panic) initialises it again
                SymCleanup(p);
            }
            SymSetOptions(old);
            if !lock.is_null() {
                ReleaseMutex(lock);
                CloseHandle(lock);
            }
        }
        out
    }

    unsafe fn resume(id: u32) {
        let h = OpenThread(THREAD_SUSPEND_RESUME, 0, id);
        if !h.is_null() {
            ResumeThread(h);
            CloseHandle(h);
        }
    }

    unsafe fn walk(id: u32) -> (u32, String, Vec<u64>) {
        let h = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION, 0, id);
        if h.is_null() {
            return (id, "(not opened)".into(), Vec::new());
        }
        let mut name = String::from("(unnamed)");
        let mut w: windows_sys::core::PWSTR = std::ptr::null_mut();
        if GetThreadDescription(h, &mut w) >= 0 && !w.is_null() {
            let n = (0..).take_while(|&i| *w.add(i) != 0).count();
            if n > 0 {
                name = String::from_utf16_lossy(std::slice::from_raw_parts(w, n));
            }
            LocalFree(w as _);
        }
        let mut ips = [0u64; 64];
        let mut n = 0;
        if SuspendThread(h) != u32::MAX {
            let mut c: Ctx = std::mem::zeroed();
            c.0.ContextFlags = CONTEXT_FULL_AMD64;
            if GetThreadContext(h, &mut c.0) != 0 {
                let c = &mut c.0;
                while n < ips.len() && c.Rip != 0 {
                    ips[n] = c.Rip;
                    n += 1;
                    let mut base = 0u64;
                    let f = RtlLookupFunctionEntry(c.Rip, &mut base, std::ptr::null_mut());
                    if f.is_null() {
                        // a leaf has no table, its return address on top of the stack; past the top frame no
                        // table is code without one (a driver's): stop rather than read a guessed address
                        if n > 1 {
                            break;
                        }
                        c.Rip = *(c.Rsp as *const u64);
                        c.Rsp += 8;
                    } else {
                        let (mut data, mut frame) = (std::ptr::null_mut(), 0u64);
                        RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, f, c, &mut data, &mut frame, std::ptr::null_mut());
                    }
                }
            }
            ResumeThread(h);
        }
        CloseHandle(h);
        (id, name, ips[..n].to_vec())
    }

    unsafe fn symbol(p: windows_sys::Win32::Foundation::HANDLE, ip: u64) -> String {
        #[repr(C, align(8))]
        struct Buf(SYMBOL_INFOW, [u16; 512]);
        let mut b: Buf = std::mem::zeroed();
        b.0.SizeOfStruct = std::mem::size_of::<SYMBOL_INFOW>() as u32;
        b.0.MaxNameLen = 512;
        let mut off = 0u64;
        // a return address points after its call: look up the call's own byte
        let at = ip.saturating_sub(1);
        if SymFromAddrW(p, at, &mut off, &mut b.0) == 0 {
            return String::new();
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(b.0.Name.as_ptr(), (b.0.NameLen as usize).min(512)));
        let mut line: IMAGEHLP_LINEW64 = std::mem::zeroed();
        line.SizeOfStruct = std::mem::size_of::<IMAGEHLP_LINEW64>() as u32;
        let mut d = 0u32;
        if SymGetLineFromAddrW64(p, at, &mut d, &mut line) != 0 && !line.FileName.is_null() {
            let n = (0..).take_while(|&i| *line.FileName.add(i) != 0).count();
            format!("{name} ({}:{})", String::from_utf16_lossy(std::slice::from_raw_parts(line.FileName, n)), line.LineNumber)
        } else {
            format!("{name}+{off:#x}")
        }
    }
}

/// shortcut: other threads' stacks only on Windows x64 (the dev PC and the friends' builds); the Linux server's
/// report names the loop and the state only. A signal to the stuck thread would do it there.
#[cfg(not(all(windows, target_arch = "x86_64")))]
mod stacks {
    pub fn current_id() -> u32 {
        0
    }
    pub fn all(_first: u32) -> String {
        "(not read on this platform)\n".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freeze_md(root: &Path) -> Option<String> {
        let d = std::fs::read_dir(root).ok()?.flatten().find(|e| e.file_name().to_string_lossy().contains("-freeze"))?;
        std::fs::read_to_string(d.path().join("freeze.md")).ok()
    }

    /// a loop that stops beating past its limit gets one report with its name, its stack and the noted state;
    /// beating again adds how long it lasted
    #[test]
    fn a_late_beat_writes_a_report() {
        // (the whole of it again, up to ten times, with the same limits: on a busy PC the threads' stacks can take over
        // the 1.2 s; the gate, 2026-12-15)
        let whole = |m: &String| m.contains("Recovered") && (m.contains("stuck_here") || cfg!(not(all(windows, target_arch = "x86_64"))));
        let mut md = None;
        for k in 0..10 {
            md = late_beat(k);
            if md.as_ref().is_some_and(whole) {
                break;
            }
        }
        let md = md.expect("a freeze report");
        assert!(md.contains("test loop") && md.contains("stuck loop"), "{md}");
        assert!(md.contains("Recovered"), "{md}");
        #[cfg(all(windows, target_arch = "x86_64"))]
        assert!(md.contains("stuck_here"), "the stuck thread's own stack: {md}");
    }

    /// The report of a loop that beats, stops for 1.2 s and beats once more.
    fn late_beat(k: usize) -> Option<String> {
        let root = std::env::temp_dir().join(format!("technoape-watchdog-{}-{k}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let r = root.clone();
        std::thread::Builder::new()
            .name("stuck loop".into())
            .spawn(move || {
                let b = watch(&r, "test loop", Duration::from_millis(300));
                b.beat();
                let _ = stuck_here(); // 1.2 s with no beat
                b.beat();
                std::thread::sleep(Duration::from_millis(400)); // the watchdog sees it beat again
            })
            .unwrap()
            .join()
            .unwrap();
        let md = freeze_md(&root);
        let _ = std::fs::remove_dir_all(&root);
        md
    }

    #[inline(never)]
    fn stuck_here() -> u64 {
        std::thread::sleep(Duration::from_millis(1200));
        std::hint::black_box(1) // not a tail call: this frame stays on the stack
    }
}
