//! The game's output where a double-click can see it (ADR 0281): the exe is a windowed program, so a
//! terminal that started it gets its output back (`attach`), and one started with nowhere to write has its stdout
//! and stderr kept in a ring of lines (`capture`) that F1's console (`Menu::Console`) shows.

use std::collections::VecDeque;
use std::sync::Mutex;
use crate::hud;
use crate::menu::Menu;

/// The most lines kept: older ones go.
pub(crate) const KEEP: usize = 2000;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
/// stderr goes to the ring (a double-click): a chat line's own copy there is its log already.
static CAPTURED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether stderr is kept in the ring.
pub(crate) fn captured() -> bool {
    CAPTURED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A line of the game's own (the chat's) into the ring.
pub(crate) fn push_line(line: String) {
    push(&mut LINES.lock().unwrap_or_else(|e| e.into_inner()), line);
}

/// One line into the ring, the oldest out past `KEEP`.
pub(crate) fn push(ring: &mut VecDeque<String>, line: String) {
    if ring.len() == KEEP {
        ring.pop_front();
    }
    ring.push_back(line);
}

/// The kept lines, oldest first.
pub(crate) fn lines() -> Vec<String> {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

/// The ring's last lines for a crash's report (`engine::crash::install`): never waits, the panic may hold the lock.
pub(crate) fn crash_tail() -> String {
    LINES.try_lock().map_or_else(
        |_| "\n\n## Console\n\n(busy when it crashed)\n".into(),
        |r| format!("\n\n## Console (last lines)\n\n```\n{}\n```\n", r.iter().rev().take(200).rev().cloned().collect::<Vec<_>>().join("\n")),
    )
}

/// At the start of `main`: a terminal that started the game (cmd, PowerShell) gets its output, as under the console
/// subsystem; with no terminal and no pipe or file (a double-click) stdout and stderr go to the ring instead.
/// A pipe or a file the starter set (Git Bash's `| head`, `> out.json`, the tools) is left alone.
pub(crate) fn attach() {
    use windows::Win32::System::Console::{AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
    // (a handle value passed down that is open to nothing here counts as none)
    let unset = |id| unsafe { GetStdHandle(id).map_or(true, |h| h.is_invalid() || h.0.is_null() || GetFileType(h) == FILE_TYPE_UNKNOWN) };
    if unset(STD_OUTPUT_HANDLE) || unset(STD_ERROR_HANDLE) {
        // (fails when no parent has a console: a double-click); a pipe or file already set stays as it was
        let was = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|id| (id, unsafe { GetStdHandle(id) }.ok().filter(|_| !unset(id))));
        if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok() {
            for (id, h) in was {
                if let Some(h) = h {
                    let _ = unsafe { SetStdHandle(id, h) };
                }
            }
        }
    }
    for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if unset(id) {
            capture(id);
            CAPTURED.store(id == STD_ERROR_HANDLE, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Lets go of the ring's pipes before another game is started that outlives this one: it would take them over, and
/// its first print after this one ended would panic (bugs/2026-12-11_23-10-00-crash). Without them it makes its own.
pub(crate) fn release() {
    use windows::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    if CAPTURED.load(std::sync::atomic::Ordering::Relaxed) {
        for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let _ = unsafe { SetStdHandle(id, windows::Win32::Foundation::HANDLE::default()) };
        }
    }
}

/// The std handle `id` (stdout or stderr) made a pipe whose lines a thread reads into the ring.
fn capture(id: windows::Win32::System::Console::STD_HANDLE) {
    use std::io::BufRead;
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Console::SetStdHandle;
    use windows::Win32::System::Pipes::CreatePipe;
    let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
    if unsafe { CreatePipe(&mut r, &mut w, None, 1 << 16) }.is_err() || unsafe { SetStdHandle(id, w) }.is_err() {
        return;
    }
    // (the write end stays open with the process; Rust's stdout and stderr look the std handle up at each write)
    // (never panics while holding the lock: a reader gone would leave the pipe full and every print stuck)
    let read = unsafe { std::fs::File::from_raw_handle(r.0 as _) };
    let _ = std::thread::Builder::new().name("console".into()).spawn(move || {
        let mut read = std::io::BufReader::new(read);
        let mut buf = Vec::new();
        while matches!(read.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&buf).trim_end().to_string();
            push(&mut LINES.lock().unwrap_or_else(|e| e.into_inner()), line);
            buf.clear();
        }
    });
}

impl crate::app::App {
    /// F1 (the Console key): the console over the world or the menu, or back from it (to the title in the title).
    pub(crate) fn toggle_console(&mut self) {
        self.set_menu(match self.menu {
            Some(Menu::Console) => (self.home() == Menu::Title).then_some(Menu::Title),
            // (the death screen stays: closing the console would leave it)
            Some(Menu::Dead) => return,
            _ => Some(Menu::Console),
        });
    }

    /// The console's page: the kept lines, the newest at the bottom, `scroll` lines up from it.
    pub(crate) fn console_draw(&self, paint: &mut hud::Paint, lw: f32, lh: f32) {
        let lines = lines();
        paint.rect(0.0, 0.0, lw, lh, [0.0, 0.01, 0.03, 0.88], 0);
        let (px, x) = (hud::SMALL, 24.0);
        let step = 8.0 * px + 4.0;
        let (top, fit) = (24.0 + 2.0 * step, ((lh - 24.0 - 5.0 * step) / step).max(1.0) as usize);
        let up = self.scroll.min(lines.len().saturating_sub(fit));
        let end = lines.len() - up;
        let head = format!("Console   {} lines{}   Type a command (/help) and Enter; the wheel scrolls; F1 or Esc closes.", lines.len(), if up > 0 { format!(", {up} up") } else { String::new() });
        paint.text_px(x, 24.0, &head, [0.44, 0.83, 1.0, 1.0], px);
        if lines.is_empty() {
            paint.text_px(x, top, "Nothing kept: the output goes to the terminal that started the game.", [0.7, 0.75, 0.8, 1.0], px);
        }
        // the command line, the chat's own (`typing`), at the bottom
        if let Some(t) = &self.typing {
            let y = lh - 24.0 - step;
            paint.rect(x - 8.0, y - 6.0, lw - 2.0 * x + 16.0, step + 8.0, [0.1, 0.12, 0.16, 0.95], 0);
            let room = ((lw - 2.0 * x) / (hud::ADV * px)) as usize;
            let line = format!("> {t}_");
            let skip = line.chars().count().saturating_sub(room);
            paint.text_px(x, y, &line.chars().skip(skip).collect::<String>(), [1.0, 1.0, 1.0, 1.0], px);
        }
        let chars = ((lw - 2.0 * x) / (hud::ADV * px)) as usize;
        for (k, l) in lines[end.saturating_sub(fit)..end].iter().enumerate() {
            let l: String = l.chars().map(|c| if c.is_control() { ' ' } else { c }).take(chars).collect();
            let colour = if l.contains("panicked") || l.contains("error") { [1.0, 0.55, 0.5, 1.0] } else { [0.85, 0.9, 0.95, 1.0] };
            paint.text_px(x, top + k as f32 * step, &l, colour, px);
        }
    }
}

#[test]
fn the_ring_keeps_the_newest_lines_in_order() {
    let mut ring = VecDeque::new();
    for k in 0..KEEP + 5 {
        push(&mut ring, format!("line {k}"));
    }
    assert_eq!(ring.len(), KEEP, "no more than KEEP");
    assert_eq!(ring.front().unwrap(), "line 5", "the oldest five went");
    assert_eq!(ring.back().unwrap(), &format!("line {}", KEEP + 4), "the newest last");
}
