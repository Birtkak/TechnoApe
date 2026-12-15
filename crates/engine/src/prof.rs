//! The Tracy profiler's hooks (ADR 0468): one timeline of the client's frame, the server's tick, the bake and the
//! workers. Only a `--features tracy` build has them; without it every hook below is empty and compiles away.
//! Tracy's client starts before `main` and, built `ondemand`, records nothing until a Tracy GUI connects.

#[cfg(feature = "tracy")]
pub use tracy_client;

/// `zone!("name")`: a zone from here to the end of the enclosing block.
#[cfg(feature = "tracy")]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {
        let _zone = $crate::prof::tracy_client::span!($name);
    };
}
#[cfg(not(feature = "tracy"))]
#[macro_export]
macro_rules! zone {
    ($name:literal) => {};
}

/// One frame (of the client's frame thread, or the dedicated server's tick) has ended.
#[inline(always)]
pub fn frame_mark() {
    #[cfg(feature = "tracy")]
    tracy_client::frame_mark();
}

/// The calling thread's name in Tracy (a thread built with a name shows it already).
#[inline(always)]
pub fn name_thread(_name: &str) {
    #[cfg(feature = "tracy")]
    if let Some(c) = tracy_client::Client::running() {
        c.set_thread_name(_name);
    }
}

// Laps: back-to-back zones named as each ends, for the timings that name a stretch after it ran (the frame's
// `lap!`, the tick's `Lap::mark`, the bake's `lap`). `laps()` opens a stretch, `lap(name)` ends the one under way
// as `name` and opens the next, the guard's drop ends the last unnamed. They nest (a bake inside a frame), a stack a
// thread; a zone opened inside a stretch must end before its `lap`. `lap` with none open does nothing.

/// The guard of `laps()`: its drop ends the last stretch.
#[must_use]
pub struct Laps(std::marker::PhantomData<*const ()>);
#[cfg(feature = "tracy")]
mod laps {
    use tracy_client::sys::{self, ___tracy_c_zone_context as Ctx};
    thread_local!(static OPEN: std::cell::RefCell<Vec<Ctx>> = const { std::cell::RefCell::new(Vec::new()) });

    fn open() -> Ctx {
        let (file, func) = (file!(), "lap");
        // SAFETY: the C API takes lengths (no NUL needed); the zone is ended on this thread (a thread-local)
        unsafe {
            let loc = sys::___tracy_alloc_srcloc_name(line!(), file.as_ptr().cast(), file.len(), func.as_ptr().cast(), func.len(), func.as_ptr().cast(), func.len(), 0);
            sys::___tracy_emit_zone_begin_alloc(loc, 1)
        }
    }
    pub fn laps() -> super::Laps {
        OPEN.with(|o| o.borrow_mut().push(open()));
        super::Laps(std::marker::PhantomData)
    }
    pub fn lap(name: &str) {
        OPEN.with(|o| {
            if let Some(z) = o.borrow_mut().last_mut() {
                // SAFETY: `z` is this thread's open zone, ended once and replaced
                unsafe {
                    sys::___tracy_emit_zone_name(*z, name.as_ptr().cast(), name.len());
                    sys::___tracy_emit_zone_end(*z);
                }
                *z = open();
            }
        });
    }
    impl Drop for super::Laps {
        fn drop(&mut self) {
            if let Some(z) = OPEN.with(|o| o.borrow_mut().pop()) {
                // SAFETY: as in `lap`
                unsafe { sys::___tracy_emit_zone_end(z) }
            }
        }
    }
}
#[cfg(feature = "tracy")]
pub use laps::{lap, laps};

#[cfg(not(feature = "tracy"))]
#[inline(always)]
pub fn laps() -> Laps {
    Laps(std::marker::PhantomData)
}
#[cfg(not(feature = "tracy"))]
#[inline(always)]
pub fn lap(_name: &str) {}

#[cfg(test)]
mod tests {
    // with or without the feature: the hooks run (Tracy's client is up before main and records nothing unconnected)
    #[test]
    fn hooks_run() {
        crate::zone!("test zone");
        super::lap("none begun");
        let outer = super::laps();
        super::lap("a");
        {
            let _inner = super::laps();
            super::lap("inner");
        }
        super::lap("b");
        drop(outer);
        super::lap("none open");
        super::name_thread("test");
        super::frame_mark();
    }
}
