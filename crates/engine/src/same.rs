//! Maths that rounds the same on every system. `f64::sin` and its kin come from the system's C library, and Windows'
//! and Linux's round the last bit differently, so one seed made two worlds. These are `libm`'s, plain Rust arithmetic, which
//! IEEE 754 fixes to the bit. The engine uses nothing else (`the_engine_asks_no_system_for_its_maths`): call `x.sin_same()`,
//! not `x.sin()`. `sqrt`, `floor`, `round`, `%` and `+ - * /` are exact everywhere and stay as they are.
//!
//! Maps from before `world::SAME_MATHS` were baked with the system's own, and a save names its map by hash: `system` bakes
//! one of those again to the bit, on the kind of system it was made on.
use glam::{DQuat, DVec3};
use std::cell::Cell;

thread_local!(static SYSTEM: Cell<bool> = const { Cell::new(false) });

/// Whether this thread is baking an old map (`system`).
#[inline(always)]
pub fn is_system() -> bool {
    SYSTEM.get()
}

/// Runs `f` with this thread's maths the system's (`true`) or the same everywhere, and puts back what it was.
pub fn on_this_thread<R>(system: bool, f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            SYSTEM.set(self.0);
        }
    }
    let _back = Back(SYSTEM.replace(system));
    f()
}

/// What each thread of `system`'s pool does first: the client lowers its priority, as its own workers' (a planet of an older world
/// loads during play, and must not take the frame thread's time).
pub static THREAD_START: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// A pool of `threads` whose threads do the maths this one does: a bake makes its pools here, or an old map's would
/// lose the system's maths.
pub fn pool(threads: usize) -> rayon::ThreadPool {
    let system = is_system();
    let start = move |_| {
        SYSTEM.set(system);
        if let Some(f) = THREAD_START.get().filter(|_| system) {
            f();
        }
    };
    rayon::ThreadPoolBuilder::new().num_threads(threads).start_handler(start).build().expect("a pool of threads")
}

/// Runs `f`, the bake of an old map, with the system's maths on every thread it uses: a pool of its own.
pub fn system<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    if is_system() {
        return f();
    }
    // (rows whose numbers come from maths are made before: a new world reads them too)
    std::sync::LazyLock::force(&crate::bodies::BODIES);
    crate::warp::stretch();
    let threads = rayon::current_num_threads();
    on_this_thread(true, || pool(threads)).install(f)
}

/// The functions, on `f32` and `f64`, named as std's with `_same` after.
pub trait Same: Sized {
    fn sin_same(self) -> Self;
    fn cos_same(self) -> Self;
    fn sin_cos_same(self) -> (Self, Self);
    fn tan_same(self) -> Self;
    fn asin_same(self) -> Self;
    fn acos_same(self) -> Self;
    fn atan_same(self) -> Self;
    fn atan2_same(self, x: Self) -> Self;
    fn tanh_same(self) -> Self;
    fn exp_same(self) -> Self;
    fn exp2_same(self) -> Self;
    fn ln_same(self) -> Self;
    fn log2_same(self) -> Self;
    fn log10_same(self) -> Self;
    fn powf_same(self, y: Self) -> Self;
    /// By squaring, as the compiler's own; that one works a constant out with the C library of the system it runs on.
    fn powi_same(self, n: i32) -> Self;
    fn cbrt_same(self) -> Self;
    fn hypot_same(self, y: Self) -> Self;
}

macro_rules! same {
    ($t:ident, $exp:path, $atan2:path, $hypot:path, $pow:path: $($name:ident $std:ident $libm:path;)*) => {
        impl Same for $t {
            $(#[inline]
            fn $name(self) -> $t {
                if is_system() { self.$std() } else { $libm(self) }
            })*
            #[inline]
            fn exp_same(self) -> $t {
                if is_system() { self.exp() } else { $exp(self) }
            }
            #[inline]
            fn sin_cos_same(self) -> ($t, $t) {
                if is_system() { self.sin_cos() } else { (self.sin_same(), self.cos_same()) }
            }
            #[inline]
            fn atan2_same(self, x: $t) -> $t {
                if is_system() { self.atan2(x) } else { $atan2(self, x) }
            }
            #[inline]
            fn hypot_same(self, y: $t) -> $t {
                if is_system() { self.hypot(y) } else { $hypot(self, y) }
            }
            #[inline]
            fn powf_same(self, y: $t) -> $t {
                if is_system() {
                    self.powf(y)
                } else if y == 0.5 {
                    // (the erosion's area law asks this of every cell each step, and a root is exact)
                    self.sqrt()
                } else {
                    $pow(self, y)
                }
            }
            #[inline(always)]
            fn powi_same(self, n: i32) -> $t {
                let (mut a, mut b, mut r) = (self, n.unsigned_abs(), 1.0);
                loop {
                    if b & 1 == 1 {
                        r *= a;
                    }
                    b >>= 1;
                    if b == 0 {
                        break;
                    }
                    a *= a;
                }
                if n < 0 { 1.0 / r } else { r }
            }
        }
    };
}
same! { f64, libm::exp, libm::atan2, libm::hypot, libm::pow:
    sin_same sin libm::sin; cos_same cos libm::cos; tan_same tan libm::tan; asin_same asin libm::asin; acos_same acos libm::acos;
    atan_same atan libm::atan; tanh_same tanh libm::tanh; exp2_same exp2 libm::exp2; ln_same ln libm::log; log2_same log2 libm::log2;
    log10_same log10 libm::log10; cbrt_same cbrt libm::cbrt;
}
same! { f32, expf, libm::atan2f, libm::hypotf, libm::powf:
    sin_same sin libm::sinf; cos_same cos libm::cosf; tan_same tan libm::tanf; asin_same asin libm::asinf; acos_same acos libm::acosf;
    atan_same atan libm::atanf; tanh_same tanh libm::tanhf; exp2_same exp2 libm::exp2f; ln_same ln libm::logf; log2_same log2 libm::log2f;
    log10_same log10 libm::log10f; cbrt_same cbrt libm::cbrtf;
}

/// glam's `from_axis_angle`, `from_rotation_z` and `from_rotation_x`: those ask the system.
#[inline]
pub fn turn(axis: DVec3, angle: f64) -> DQuat {
    let (s, c) = (angle * 0.5).sin_cos_same();
    let v = axis * s;
    DQuat::from_xyzw(v.x, v.y, v.z, c)
}

/// `turn` about z.
#[inline]
pub fn turn_z(angle: f64) -> DQuat {
    let (s, c) = (angle * 0.5).sin_cos_same();
    DQuat::from_xyzw(0.0, 0.0, s, c)
}

/// `turn` about x.
#[inline]
pub fn turn_x(angle: f64) -> DQuat {
    let (s, c) = (angle * 0.5).sin_cos_same();
    DQuat::from_xyzw(s, 0.0, 0.0, c)
}

/// The angle between two directions, radians (glam's `angle_between`).
#[inline]
pub fn angle(a: DVec3, b: DVec3) -> f64 {
    (a.dot(b) / (a.length_squared() * b.length_squared()).sqrt()).clamp(-1.0, 1.0).acos_same()
}

/// The angle that turns `a` into `b`, radians (glam's `angle_between`).
#[inline]
pub fn angle_turned(a: DQuat, b: DQuat) -> f64 {
    a.dot(b).abs().clamp(-1.0, 1.0).acos_same() * 2.0
}

/// `exp` of one f32: `exps_side_by_side`'s, so one number and many agree to the bit (and Windows' own, which it matches).
#[inline]
fn expf(x: f32) -> f32 {
    if x.abs() < 80.0 { exps_side_by_side([x])[0] } else { libm::expf(x) }
}

/// `exp_same` of `N` numbers up to 80 either way.
#[inline(always)]
pub fn exps<const N: usize>(x: [f32; N]) -> [f32; N] {
    // (on Windows an old map's are these too: `the_exps_side_by_side_are_the_librarys`)
    if cfg!(not(windows)) && is_system() { x.map(f32::exp) } else { exps_side_by_side(x) }
}

/// `f32::exp` of `N` numbers up to about 80 either way, to the bit of the Windows C library's (2^(j/64) from a table
/// times a cubic, in f64): most of the rain's sweep.
#[inline(always)]
fn exps_side_by_side<const N: usize>(x: [f32; N]) -> [f32; N] {
    // 2^(j / 64), the bits of the nearest f64: written out, as a library's powf may be a bit off in another build and
    // give a seed another map
    const POWERS: [u64; 64] = [
        0x3ff0000000000000, 0x3ff02c9a3e778061, 0x3ff059b0d3158574, 0x3ff0874518759bc8,
        0x3ff0b5586cf9890f, 0x3ff0e3ec32d3d1a2, 0x3ff11301d0125b51, 0x3ff1429aaea92de0,
        0x3ff172b83c7d517b, 0x3ff1a35beb6fcb75, 0x3ff1d4873168b9aa, 0x3ff2063b88628cd6,
        0x3ff2387a6e756238, 0x3ff26b4565e27cdd, 0x3ff29e9df51fdee1, 0x3ff2d285a6e4030b,
        0x3ff306fe0a31b715, 0x3ff33c08b26416ff, 0x3ff371a7373aa9cb, 0x3ff3a7db34e59ff7,
        0x3ff3dea64c123422, 0x3ff4160a21f72e2a, 0x3ff44e086061892d, 0x3ff486a2b5c13cd0,
        0x3ff4bfdad5362a27, 0x3ff4f9b2769d2ca7, 0x3ff5342b569d4f82, 0x3ff56f4736b527da,
        0x3ff5ab07dd485429, 0x3ff5e76f15ad2148, 0x3ff6247eb03a5585, 0x3ff6623882552225,
        0x3ff6a09e667f3bcd, 0x3ff6dfb23c651a2f, 0x3ff71f75e8ec5f74, 0x3ff75feb564267c9,
        0x3ff7a11473eb0187, 0x3ff7e2f336cf4e62, 0x3ff82589994cce13, 0x3ff868d99b4492ed,
        0x3ff8ace5422aa0db, 0x3ff8f1ae99157736, 0x3ff93737b0cdc5e5, 0x3ff97d829fde4e50,
        0x3ff9c49182a3f090, 0x3ffa0c667b5de565, 0x3ffa5503b23e255d, 0x3ffa9e6b5579fdbf,
        0x3ffae89f995ad3ad, 0x3ffb33a2b84f15fb, 0x3ffb7f76f2fb5e47, 0x3ffbcc1e904bc1d2,
        0x3ffc199bdd85529c, 0x3ffc67f12e57d14b, 0x3ffcb720dcef9069, 0x3ffd072d4a07897c,
        0x3ffd5818dcfba487, 0x3ffda9e603db3285, 0x3ffdfc97337b9b5f, 0x3ffe502ee78b3ff6,
        0x3ffea4afa2a490da, 0x3ffefa1bee615a27, 0x3fff50765b6e4540, 0x3fffa7c1819e90d8,
    ];
    // (the lowest bits of a number near 1.5 * 2^52 are its whole part)
    const WHOLE: f64 = 6755399441055744.0;
    let (mut poly, mut n) = ([0f64; N], [0u64; N]);
    for i in 0..N {
        let x = x[i] as f64;
        let k = x * (64.0 / std::f64::consts::LN_2) + WHOLE;
        n[i] = k.to_bits();
        let r = x - (k - WHOLE) * (std::f64::consts::LN_2 / 64.0);
        poly[i] = r + r * r * (0.5 + r * (1.0 / 6.0));
    }
    let mut t = [0f64; N];
    for i in 0..N {
        t[i] = f64::from_bits(POWERS[(n[i] & 63) as usize]);
    }
    let mut out = [0f32; N];
    for i in 0..N {
        // times 2^(n / 64), laid on the exponent
        let t = f64::from_bits(t[i].to_bits().wrapping_add((n[i] >> 6) << 52));
        out[i] = (t + t * poly[i]) as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The functions' bits, over numbers of every size a world uses, are these on every system and compiler: a new
    /// `libm`, or a function that asks the system after all, changes the worlds of every seed (then raise the map
    /// versions, not this number).
    #[test]
    fn the_same_bits_everywhere() {
        let mut h = crate::world::FNV0;
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 12) as f64 / (1u64 << 52) as f64 * 2.0 - 1.0
        };
        for k in 0..20_000 {
            let (u, v) = (next(), next());
            let (a, b) = (u * 10f64.powi_same(k % 9 - 3), v * 10f64.powi_same(k % 7 - 3));
            let (p, e) = (a.abs() + 1e-9, a.clamp(-50.0, 50.0));
            let d = [a.sin_same(), a.cos_same(), a.tan_same(), u.asin_same(), u.acos_same(), a.atan_same(), a.atan2_same(b), e.tanh_same(), e.exp_same(), e.exp2_same(), p.ln_same(), p.log2_same(), p.log10_same(), p.powf_same(v * 3.0), p.powf_same(0.5), b.powi_same(k % 9 - 4), a.cbrt_same(), a.hypot_same(b)];
            let (a, b, u, v, p, e) = (a as f32, b as f32, u as f32, v as f32, p as f32, e as f32);
            let f = [a.sin_same(), a.cos_same(), a.tan_same(), u.asin_same(), u.acos_same(), a.atan_same(), a.atan2_same(b), e.tanh_same(), e.exp_same(), e.exp2_same(), p.ln_same(), p.log2_same(), p.log10_same(), p.powf_same(v * 3.0), p.powf_same(0.5), b.powi_same(k % 9 - 4), a.cbrt_same(), a.hypot_same(b)];
            h = d.iter().fold(h, |h, v| crate::world::fnv(h, &v.to_bits().to_le_bytes()));
            h = f.iter().fold(h, |h, v| crate::world::fnv(h, &v.to_bits().to_le_bytes()));
        }
        assert_eq!(h, 0xda54_2f39_fcc3_c778, "{h:#x}");
    }

    /// They are the functions they are named for: within a few of the last bits of the system's.
    #[test]
    fn they_are_the_functions_they_are_named_for() {
        for k in 1..4000 {
            let x = k as f64 * 0.013;
            let u = k as f64 / 4000.0;
            let all = [
                (x.sin_same(), x.sin()), (x.cos_same(), x.cos()), (x.tan_same(), x.tan()), (u.asin_same(), u.asin()), (u.acos_same(), u.acos()),
                (x.atan_same(), x.atan()), (x.atan2_same(u), x.atan2(u)), (u.tanh_same(), u.tanh()), (x.exp_same(), x.exp()), (x.exp2_same(), x.exp2()),
                (x.ln_same(), x.ln()), (x.log2_same(), x.log2()), (x.log10_same(), x.log10()), (x.powf_same(1.7), x.powf(1.7)), (x.powf_same(0.5), x.powf(0.5)),
                (x.powi_same(3), x.powi(3)), (x.powi_same(-2), x.powi(-2)), (x.cbrt_same(), x.cbrt()), (x.hypot_same(u), x.hypot(u)),
                (x.sin_cos_same().0, x.sin()), (x.sin_cos_same().1, x.cos()),
            ];
            for (i, (a, b)) in all.into_iter().enumerate() {
                assert!((a - b).abs() <= 1e-14 * b.abs().max(1.0), "function {i} at {x}: {a} against {b}");
            }
            for (y, z) in [(x as f32, x as f32), (-(x as f32), -(x as f32))] {
                assert!((y.exp_same() / z.exp() - 1.0).abs() < 2e-7, "e^{y}");
                assert_eq!(exps([y; 4]), [y.exp_same(); 4]);
            }
        }
    }

    /// The turns and angles are glam's, to the bit when an old map is baked.
    #[test]
    fn the_turns_and_angles_are_glams() {
        on_this_thread(true, || {
            for k in 1..2000 {
                let x = k as f64 * 0.017 - 15.0;
                let (a, b) = (DVec3::new(x, 2.0, -0.3 * x).normalize(), DVec3::new(1.0, x, 0.5));
                assert_eq!(turn(a, x), DQuat::from_axis_angle(a, x));
                assert_eq!((turn_z(x), turn_x(x)), (DQuat::from_rotation_z(x), DQuat::from_rotation_x(x)));
                assert_eq!(angle(a, b), a.angle_between(b));
                assert_eq!(angle_turned(turn_z(x), turn(a, x)), turn_z(x).angle_between(turn(a, x)));
            }
        });
    }

    /// An old map's bake asks the system on every thread it uses, pools of its own among them, and leaves none so after.
    #[test]
    fn an_old_bake_asks_the_system_on_all_its_threads() {
        use rayon::prelude::*;
        static STARTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let _ = THREAD_START.set(|| drop(STARTED.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        assert!(!is_system());
        let all = |want: bool| (0..1000).into_par_iter().all(|_| is_system() == want);
        assert!(system(|| is_system() && all(true) && pool(2).install(|| all(true)) && system(|| all(true))));
        assert!(STARTED.load(std::sync::atomic::Ordering::SeqCst) > 0, "its threads do `THREAD_START` first");
        assert!(!is_system() && all(false) && pool(2).install(|| all(false)));
        assert!(system(|| on_this_thread(false, || !is_system()) && is_system()));
    }

    /// The engine asks no system for its maths: a `.sin()` anywhere in it but in its tests is a world that differs between
    /// Windows and Linux. glam's own trigonometry asks it too: `turn` and `angle` stand in for that.
    #[test]
    fn the_engine_asks_no_system_for_its_maths() {
        const STD: [&str; 26] = ["sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "exp", "exp2", "exp_m1", "ln", "ln_1p", "log", "log2", "log10", "powf", "powi", "cbrt", "hypot"];
        const GLAM: [&str; 16] = ["angle_between", "from_axis_angle", "from_rotation_x", "from_rotation_y", "from_rotation_z", "from_euler", "from_scaled_axis", "to_axis_angle", "to_euler", "slerp", "rotate_towards", ".rotate_x(", ".rotate_y(", ".rotate_z(", ".rotate_axis(", "from_angle"];
        // (only drawn, or a ship's path that the server works out for everyone)
        const DRAWN: [&str; 3] = ["models.rs", "hand.rs", "ship.rs"];
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut todo, mut bad, mut seen) = (vec![src.clone()], Vec::new(), 0);
        while let Some(p) = todo.pop() {
            if p.is_dir() {
                todo.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            let name = p.file_name().unwrap().to_str().unwrap().to_string();
            if !name.ends_with(".rs") || name == "same.rs" || name.ends_with("tests.rs") {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n");
            // (all but its test modules, which end at the first brace that stands alone)
            let mut tests = false;
            let code: Vec<&str> = text.split('\n').zip(text.split('\n').skip(1).chain([""])).map(|(l, next)| {
                tests |= l.starts_with("#[cfg(all(test") || l == "#[cfg(test)]" && next.starts_with("mod ") && next.ends_with('{');
                let shown = if tests { "" } else { l };
                tests &= l != "}";
                shown
            }).collect();
            let drawn = DRAWN.contains(&name.as_str());
            for (i, line) in code.iter().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                let std = STD.iter().any(|f| [format!(".{f}("), format!("f32::{f}"), format!("f64::{f}")].iter().any(|w| line.match_indices(w.as_str()).any(|(at, _)| !line[at + w.len()..].starts_with(|c: char| w.ends_with(|e: char| e != '(') && (c.is_alphanumeric() || c == '_')))));
                if std || !drawn && GLAM.iter().any(|f| line.contains(f)) {
                    bad.push(format!("{}:{}: {}", p.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(seen > 80, "{seen} files read");
        assert!(bad.is_empty(), "use engine::same's (`x.sin_same()`), or this differs between Windows and Linux:\n{}", bad.join("\n"));
    }

    /// `exps` is `f32::exp` to the bit of Windows' library over all the saturation asks (|x| under 4.5): some of it here,
    /// every f32 with EXP_ALL=1 (2 billion, seconds on the play profile). An old map baked on Windows used the library's.
    #[cfg(windows)]
    #[test]
    fn the_exps_side_by_side_are_the_librarys() {
        use rayon::prelude::*;
        let step = if std::env::var_os("EXP_ALL").is_some() { 1 } else { 1009 };
        let off: usize = (0..=4.5f32.to_bits() / 4)
            .into_par_iter()
            .filter(|i| i % step == 0)
            .map(|i| {
                let x: [f32; 8] = std::array::from_fn(|k| f32::from_bits((i * 4 + k as u32 % 4) | ((k as u32 / 4) << 31)));
                exps_side_by_side(x).iter().zip(x).filter(|(e, x)| e.to_bits() != x.exp().to_bits()).count()
            })
            .sum();
        assert_eq!(off, 0, "of them differ");
    }
}
