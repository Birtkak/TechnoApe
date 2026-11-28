//! The TechnoApe client binary: the library (lib.rs) does the work.
// a windowed program, so a double-click opens no console beside the game (ADR console-window); a terminal that
// starts it gets its output back (`console::attach`)
#![windows_subsystem = "windows"]

/// mimalloc: the Windows heap is slow under many threads (speed-lever spike, ADR 0012).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    client::main();
}
