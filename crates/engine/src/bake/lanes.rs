//! Four numbers side by side for the air model's sweeps (`air`): AVX's registers where the build has them, else arrays
//! of the same operations, so the same bits on either (each is one correctly rounded operation; no fused
//! multiply-add, whose bits another CPU would not give). Written out because the compiler left half of each sweep's
//! arithmetic scalar and the rest in halves of a register.
//!
//! A mask is a lane of all ones or all zeros.

#[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
mod imp {
    use std::arch::x86_64::*;

    #[derive(Clone, Copy)]
    pub struct F4(__m128);
    #[derive(Clone, Copy)]
    pub struct D4(__m256d);

    // SAFETY (every block here): the build has AVX2 (this module's `cfg`), and loads and stores go through arrays of
    // the register's size, unaligned.
    macro_rules! op {
        ($t:ident, $trait:ident, $f:ident, $x:ident) => {
            impl std::ops::$trait for $t {
                type Output = $t;
                #[inline(always)]
                fn $f(self, o: $t) -> $t {
                    $t(unsafe { $x(self.0, o.0) })
                }
            }
        };
    }
    op!(F4, Add, add, _mm_add_ps);
    op!(F4, Sub, sub, _mm_sub_ps);
    op!(F4, Mul, mul, _mm_mul_ps);
    op!(F4, Div, div, _mm_div_ps);
    op!(D4, Add, add, _mm256_add_pd);
    op!(D4, Sub, sub, _mm256_sub_pd);
    op!(D4, Mul, mul, _mm256_mul_pd);
    op!(D4, Div, div, _mm256_div_pd);

    impl F4 {
        #[inline(always)]
        pub fn of(x: &[f32; 4]) -> F4 {
            F4(unsafe { _mm_loadu_ps(x.as_ptr()) })
        }
        #[inline(always)]
        pub fn all(x: f32) -> F4 {
            F4(unsafe { _mm_set1_ps(x) })
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            let mut x = [0.0; 4];
            unsafe { _mm_storeu_ps(x.as_mut_ptr(), self.0) };
            x
        }
        #[inline(always)]
        pub fn abs(self) -> F4 {
            F4(unsafe { _mm_andnot_ps(_mm_set1_ps(-0.0), self.0) })
        }
        /// The lesser (of no NaN).
        #[inline(always)]
        pub fn min(self, o: F4) -> F4 {
            F4(unsafe { _mm_min_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn max(self, o: F4) -> F4 {
            F4(unsafe { _mm_max_ps(self.0, o.0) })
        }
        #[inline(always)]
        pub fn gt(self, o: F4) -> F4 {
            F4(unsafe { _mm_cmp_ps::<_CMP_GT_OQ>(self.0, o.0) })
        }
        #[inline(always)]
        pub fn ge(self, o: F4) -> F4 {
            F4(unsafe { _mm_cmp_ps::<_CMP_GE_OQ>(self.0, o.0) })
        }
        /// The mask `self` where `keep`, else its opposite.
        #[inline(always)]
        pub fn same(self, keep: bool) -> F4 {
            F4(unsafe { _mm_xor_ps(self.0, _mm_castsi128_ps(_mm_set1_epi32(keep as i32 - 1))) })
        }
        #[inline(always)]
        pub fn and(self, o: F4) -> F4 {
            F4(unsafe { _mm_and_ps(self.0, o.0) })
        }
        /// `a` where this mask is set, else `b`.
        #[inline(always)]
        pub fn pick(self, a: F4, b: F4) -> F4 {
            F4(unsafe { _mm_blendv_ps(b.0, a.0, self.0) })
        }
        /// This mask, for `D4`s.
        #[inline(always)]
        pub fn mask(self) -> D4 {
            D4(unsafe { _mm256_castsi256_pd(_mm256_cvtepi32_epi64(_mm_castps_si128(self.0))) })
        }
        #[inline(always)]
        pub fn wide(self) -> D4 {
            D4(unsafe { _mm256_cvtps_pd(self.0) })
        }
        /// Rows for columns.
        #[inline(always)]
        pub fn turned([a, b, c, d]: [F4; 4]) -> [F4; 4] {
            unsafe {
                let (p, q, r, s) = (_mm_unpacklo_ps(a.0, b.0), _mm_unpacklo_ps(c.0, d.0), _mm_unpackhi_ps(a.0, b.0), _mm_unpackhi_ps(c.0, d.0));
                [F4(_mm_movelh_ps(p, q)), F4(_mm_movehl_ps(q, p)), F4(_mm_movelh_ps(r, s)), F4(_mm_movehl_ps(s, r))]
            }
        }
    }

    impl D4 {
        #[inline(always)]
        pub fn of(x: &[f64; 4]) -> D4 {
            D4(unsafe { _mm256_loadu_pd(x.as_ptr()) })
        }
        #[inline(always)]
        pub fn all(x: f64) -> D4 {
            D4(unsafe { _mm256_set1_pd(x) })
        }
        #[inline(always)]
        pub fn get(self) -> [f64; 4] {
            let mut x = [0.0; 4];
            unsafe { _mm256_storeu_pd(x.as_mut_ptr(), self.0) };
            x
        }
        /// Whole units, exact.
        #[inline(always)]
        pub fn units(x: &[u32; 4]) -> D4 {
            // (the low bits of 2^52's f64 are the whole number added to it)
            unsafe {
                let two52 = _mm256_set1_pd(4503599627370496.0);
                let x = _mm256_cvtepu32_epi64(_mm_loadu_si128(x.as_ptr().cast()));
                D4(_mm256_sub_pd(_mm256_or_pd(_mm256_castsi256_pd(x), two52), two52))
            }
        }
        /// Whole numbers from 0 to a u32's most, back as units.
        #[inline(always)]
        pub fn to_units(self) -> [u32; 4] {
            let mut x = [0; 4];
            unsafe {
                let b = _mm256_castpd_ps(_mm256_add_pd(self.0, _mm256_set1_pd(4503599627370496.0)));
                let low = _mm_shuffle_ps::<0b10_00_10_00>(_mm256_castps256_ps128(b), _mm256_extractf128_ps::<1>(b));
                _mm_storeu_si128(x.as_mut_ptr().cast(), _mm_castps_si128(low));
            }
            x
        }
        #[inline(always)]
        pub fn trunc(self) -> D4 {
            D4(unsafe { _mm256_round_pd::<{ _MM_FROUND_TO_ZERO | _MM_FROUND_NO_EXC }>(self.0) })
        }
        #[inline(always)]
        pub fn ceil(self) -> D4 {
            D4(unsafe { _mm256_ceil_pd(self.0) })
        }
        #[inline(always)]
        pub fn sqrt(self) -> D4 {
            D4(unsafe { _mm256_sqrt_pd(self.0) })
        }
        /// The lesser (of no NaN).
        #[inline(always)]
        pub fn min(self, o: D4) -> D4 {
            D4(unsafe { _mm256_min_pd(self.0, o.0) })
        }
        #[inline(always)]
        pub fn max(self, o: D4) -> D4 {
            D4(unsafe { _mm256_max_pd(self.0, o.0) })
        }
        #[inline(always)]
        pub fn gt(self, o: D4) -> D4 {
            D4(unsafe { _mm256_cmp_pd::<_CMP_GT_OQ>(self.0, o.0) })
        }
        /// This where the mask `m` is set, else 0.
        #[inline(always)]
        pub fn only(self, m: D4) -> D4 {
            D4(unsafe { _mm256_and_pd(self.0, m.0) })
        }
        /// `a` where this mask is set, else `b`.
        #[inline(always)]
        pub fn pick(self, a: D4, b: D4) -> D4 {
            D4(unsafe { _mm256_blendv_pd(b.0, a.0, self.0) })
        }
        #[inline(always)]
        pub fn narrow(self) -> F4 {
            F4(unsafe { _mm256_cvtpd_ps(self.0) })
        }
        /// Rows for columns.
        #[inline(always)]
        pub fn turned([a, b, c, d]: [D4; 4]) -> [D4; 4] {
            unsafe {
                let (p, q, r, s) = (_mm256_unpacklo_pd(a.0, b.0), _mm256_unpackhi_pd(a.0, b.0), _mm256_unpacklo_pd(c.0, d.0), _mm256_unpackhi_pd(c.0, d.0));
                [D4(_mm256_permute2f128_pd::<0x20>(p, r)), D4(_mm256_permute2f128_pd::<0x20>(q, s)), D4(_mm256_permute2f128_pd::<0x31>(p, r)), D4(_mm256_permute2f128_pd::<0x31>(q, s))]
            }
        }
    }
}

/// The same on any CPU (compiled in the tests too, which hold the two together).
#[cfg(any(test, not(all(target_arch = "x86_64", target_feature = "avx2"))))]
mod plain {
    use std::array::from_fn;

    #[derive(Clone, Copy)]
    pub struct F4([f32; 4]);
    #[derive(Clone, Copy)]
    pub struct D4([f64; 4]);

    macro_rules! op {
        ($t:ident, $trait:ident, $f:ident, $x:tt) => {
            impl std::ops::$trait for $t {
                type Output = $t;
                #[inline(always)]
                fn $f(self, o: $t) -> $t {
                    $t(from_fn(|i| self.0[i] $x o.0[i]))
                }
            }
        };
    }
    op!(F4, Add, add, +);
    op!(F4, Sub, sub, -);
    op!(F4, Mul, mul, *);
    op!(F4, Div, div, /);
    op!(D4, Add, add, +);
    op!(D4, Sub, sub, -);
    op!(D4, Mul, mul, *);
    op!(D4, Div, div, /);

    const fn f(on: bool) -> f32 {
        f32::from_bits(if on { u32::MAX } else { 0 })
    }
    const fn d(on: bool) -> f64 {
        f64::from_bits(if on { u64::MAX } else { 0 })
    }

    #[rustfmt::skip]
    impl F4 {
        #[inline(always)] pub fn of(x: &[f32; 4]) -> F4 { F4(*x) }
        #[inline(always)] pub fn all(x: f32) -> F4 { F4([x; 4]) }
        #[inline(always)] pub fn get(self) -> [f32; 4] { self.0 }
        #[inline(always)] pub fn abs(self) -> F4 { F4(self.0.map(f32::abs)) }
        #[inline(always)] pub fn min(self, o: F4) -> F4 { F4(from_fn(|i| if self.0[i] < o.0[i] { self.0[i] } else { o.0[i] })) }
        #[inline(always)] pub fn max(self, o: F4) -> F4 { F4(from_fn(|i| if self.0[i] > o.0[i] { self.0[i] } else { o.0[i] })) }
        #[inline(always)] pub fn gt(self, o: F4) -> F4 { F4(from_fn(|i| f(self.0[i] > o.0[i]))) }
        #[inline(always)] pub fn ge(self, o: F4) -> F4 { F4(from_fn(|i| f(self.0[i] >= o.0[i]))) }
        #[inline(always)] pub fn same(self, keep: bool) -> F4 { F4(self.0.map(|x| f((x.to_bits() != 0) == keep))) }
        #[inline(always)] pub fn and(self, o: F4) -> F4 { F4(from_fn(|i| f32::from_bits(self.0[i].to_bits() & o.0[i].to_bits()))) }
        #[inline(always)] pub fn pick(self, a: F4, b: F4) -> F4 { F4(from_fn(|i| if self.0[i].to_bits() != 0 { a.0[i] } else { b.0[i] })) }
        #[inline(always)] pub fn mask(self) -> D4 { D4(self.0.map(|x| d(x.to_bits() != 0))) }
        #[inline(always)] pub fn wide(self) -> D4 { D4(self.0.map(|x| x as f64)) }
        #[inline(always)] pub fn turned(r: [F4; 4]) -> [F4; 4] { from_fn(|i| F4(from_fn(|j| r[j].0[i]))) }
    }
    #[rustfmt::skip]
    impl D4 {
        #[inline(always)] pub fn of(x: &[f64; 4]) -> D4 { D4(*x) }
        #[inline(always)] pub fn all(x: f64) -> D4 { D4([x; 4]) }
        #[inline(always)] pub fn get(self) -> [f64; 4] { self.0 }
        #[inline(always)] pub fn units(x: &[u32; 4]) -> D4 { D4(x.map(|x| x as f64)) }
        #[inline(always)] pub fn to_units(self) -> [u32; 4] { self.0.map(|x| x as u32) }
        #[inline(always)] pub fn trunc(self) -> D4 { D4(self.0.map(f64::trunc)) }
        #[inline(always)] pub fn ceil(self) -> D4 { D4(self.0.map(f64::ceil)) }
        #[inline(always)] pub fn sqrt(self) -> D4 { D4(self.0.map(f64::sqrt)) }
        #[inline(always)] pub fn min(self, o: D4) -> D4 { D4(from_fn(|i| if self.0[i] < o.0[i] { self.0[i] } else { o.0[i] })) }
        #[inline(always)] pub fn max(self, o: D4) -> D4 { D4(from_fn(|i| if self.0[i] > o.0[i] { self.0[i] } else { o.0[i] })) }
        #[inline(always)] pub fn gt(self, o: D4) -> D4 { D4(from_fn(|i| d(self.0[i] > o.0[i]))) }
        #[inline(always)] pub fn only(self, m: D4) -> D4 { D4(from_fn(|i| if m.0[i].to_bits() != 0 { self.0[i] } else { 0.0 })) }
        #[inline(always)] pub fn pick(self, a: D4, b: D4) -> D4 { D4(from_fn(|i| if self.0[i].to_bits() != 0 { a.0[i] } else { b.0[i] })) }
        #[inline(always)] pub fn narrow(self) -> F4 { F4(self.0.map(|x| x as f32)) }
        #[inline(always)] pub fn turned(r: [D4; 4]) -> [D4; 4] { from_fn(|i| D4(from_fn(|j| r[j].0[i]))) }
    }
}

#[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
pub use imp::{D4, F4};
#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
pub use plain::{D4, F4};

#[cfg(all(test, target_arch = "x86_64", target_feature = "avx2"))]
mod tests {
    /// The registers' operations are the arrays' to the bit: the bake is the same on a CPU without them.
    #[test]
    fn the_registers_and_the_arrays_give_the_same_bits() {
        macro_rules! all {
            ($m:ident, $a:expr, $b:expr, $u:expr, $nan:expr) => {{
                use super::$m::{D4, F4};
                let (a, b, u): ([f64; 4], [f64; 4], [u32; 4]) = ($a, $b, $u);
                let (x, y) = (D4::of(&a), D4::of(&b));
                let (p, q) = (F4::of(&a.map(|x| x as f32)), F4::of(&b.map(|x| x as f32)));
                let n = D4::units(&u);
                let f = [p + q, p - q, p * q, p / q, p.abs(), p.min(q), p.max(q), p.gt(q), p.ge(q), p.gt(q).same(true), p.ge(q).same(false), p.gt(q).and(q), p.gt(q).pick(p, q), x.narrow(), F4::all(u[0] as f32)];
                let m = p.gt(q).mask();
                let d = [x + y, x - y, x * y, x / y, x.min(y), x.max(y), x.gt(y), x.trunc(), x.ceil(), (x * x).sqrt(), m, x.only(m), m.pick(x, y), p.wide(), n, D4::all(a[0])];
                let turned = (F4::turned([p, q, p + q, p - q]).map(F4::get), D4::turned([x, y, x + y, x - y]).map(D4::get));
                // (a NaN's own bits are the CPU's affair: one is as good as another where there are any)
                let b4 = |x: f32| if $nan && x.is_nan() { f32::NAN.to_bits() } else { x.to_bits() };
                let b8 = |x: f64| if $nan && x.is_nan() { f64::NAN.to_bits() } else { x.to_bits() };
                (f.map(|v| v.get().map(b4)), d.map(|v| v.get().map(b8)), (n.to_units(), (n * D4::all(0.37)).trunc().to_units()), (turned.0.map(|v| v.map(b4)), turned.1.map(|v| v.map(b8))))
            }};
        }
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for k in 0..20_000 {
            // (numbers of 1e-3 to 1e6 either way, some pairs alike, some whole)
            let mut num = || {
                let x = (next() as i64 as f64) * 2f64.powi(-63) * 10f64.powi((next() % 10) as i32 - 3);
                if next() % 5 == 0 { x.round() } else { x }
            };
            let a: [f64; 4] = std::array::from_fn(|_| num());
            let b: [f64; 4] = std::array::from_fn(|i| if k % 7 == 0 { a[i] } else { num() });
            let u: [u32; 4] = std::array::from_fn(|i| if k < 8 { [0, 1, u32::MAX, 1 << 31][(i + k) % 4] } else { next() as u32 >> (k % 32) });
            assert_eq!(all!(imp, a, b, u, false), all!(plain, a, b, u, false), "{a:?} {b:?} {u:?}");
        }
        // every pair of the numbers that make trouble
        let odd = [0.0, -0.0, 1.5, -0.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 1e300, -1e300, 1e-310, f32::MAX as f64, 1e-40];
        for (i, &x) in odd.iter().enumerate() {
            for &y in &odd {
                let (a, b) = ([x, y, x, 1.0], [y, x, odd[(i + 1) % odd.len()], x]);
                assert_eq!(all!(imp, a, b, [7; 4], true), all!(plain, a, b, [7; 4], true), "{a:?} {b:?}");
            }
        }
    }
}
