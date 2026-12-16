//! The TechnoApe client binary: the library (lib.rs) does the work.
// a windowed program, so a double-click opens no console beside the game (ADR 0281); a terminal that
// starts it gets its output back (`console::attach`)
#![windows_subsystem = "windows"]

/// mimalloc: the Windows heap is slow under many threads (speed-lever spike, ADR 0012).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

unsafe extern "C" {
    fn mi_option_set(option: i32, value: std::ffi::c_long);
}
/// mimalloc's `mi_option_purge_delay` (mimalloc.h): its crate names no constant for it.
const PURGE_DELAY: i32 = 15;

/// Memory freed stays with the program for its next use. mimalloc gave it back to Windows once a second, on whichever
/// thread came by: after the climb to orbit let go of the land that held the frame thread for up to 17 ms.
fn keep_freed() {
    // SAFETY: linked with the allocator above; the option is an int it reads
    unsafe { mi_option_set(PURGE_DELAY, -1) };
}

fn main() {
    keep_freed();
    client::main();
}

#[cfg(test)]
mod tests {
    /// The option is known by its number alone: another mimalloc may have it elsewhere.
    #[test]
    fn freed_memory_is_kept() {
        unsafe extern "C" {
            fn mi_option_get(option: i32) -> std::ffi::c_long;
        }
        // SAFETY: as in `keep_freed`
        let get = || unsafe { mi_option_get(super::PURGE_DELAY) };
        assert_eq!(get(), 1000, "not the purge delay: see mimalloc.h");
        super::keep_freed();
        assert_eq!(get(), -1);
    }
}
