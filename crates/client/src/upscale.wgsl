// The upscale (ADR 0272, upscale.rs): EASU and RCAS after AMD's FidelityFX Super Resolution 1 (MIT licence),
// written again in WGSL with whole-texel loads in place of its gathers. Both read the swap chain's format, which
// gpu.rs picks non-sRGB where the surface offers one, so the colours are in the perceptual space FSR 1 wants
// (an sRGB-only surface upscales in linear light: a little softer, not wrong).

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn at(p: vec2i) -> vec3f {
    let m = vec2i(textureDimensions(src)) - 1;
    return textureLoad(src, clamp(p, vec2i(0), m), 0).rgb;
}

// luma times 2
fn luma(c: vec3f) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

// one of the four bilinear corners' share of the edge's direction and length:
//    a
//  b c d
//    e
fn easu_set(w: f32, la: f32, lb: f32, lc: f32, ld: f32, le: f32) -> vec3f {
    let dc = ld - lc;
    let cb = lc - lb;
    let dir_x = ld - lb;
    var len_x = clamp(abs(dir_x) / max(max(abs(dc), abs(cb)), 1e-5), 0.0, 1.0);
    len_x *= len_x;
    let ec = le - lc;
    let ca = lc - la;
    let dir_y = le - la;
    var len_y = clamp(abs(dir_y) / max(max(abs(ec), abs(ca)), 1e-5), 0.0, 1.0);
    len_y *= len_y;
    return vec3f(dir_x, dir_y, len_x + len_y) * w;
}

fn easu_tap(off: vec2f, dir: vec2f, len: vec2f, lob: f32, clp: f32) -> f32 {
    var v = vec2f(off.x * dir.x + off.y * dir.y, off.x * -dir.y + off.y * dir.x) * len;
    let d2 = min(dot(v, v), clp);
    // (25/16 * (2/5 * x^2 - 1)^2 - (25/16 - 1)) * (lob * x^2 - 1)^2: a Lanczos-2 shape, cheaper
    var wb = 0.4 * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    return (1.5625 * wb - 0.5625) * wa;
}

// the scene's twelve texels round this pixel's place in it:
//    b c
//  e f g h
//  i j k l
//    n o
// the window's size (upscale.rs sets it: the pipeline is made again with the targets)
override out_w: f32;
override out_h: f32;

@fragment
fn fs_easu(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // a pixel's centre in the scene's texels, f its texel above and left of it
    let s = vec2f(textureDimensions(src)) / vec2f(out_w, out_h);
    let pp0 = pos.xy * s - 0.5;
    let fp = floor(pp0);
    let pp = pp0 - fp;
    let o = vec2i(fp);
    let b = at(o + vec2i(0, -1));
    let c = at(o + vec2i(1, -1));
    let e = at(o + vec2i(-1, 0));
    let f = at(o);
    let g = at(o + vec2i(1, 0));
    let h = at(o + vec2i(2, 0));
    let i = at(o + vec2i(-1, 1));
    let j = at(o + vec2i(0, 1));
    let k = at(o + vec2i(1, 1));
    let l = at(o + vec2i(2, 1));
    let n = at(o + vec2i(0, 2));
    let oo = at(o + vec2i(1, 2));
    let bl = luma(b);
    let cl = luma(c);
    let el = luma(e);
    let fl = luma(f);
    let gl = luma(g);
    let hl = luma(h);
    let il = luma(i);
    let jl = luma(j);
    let kl = luma(k);
    let ll = luma(l);
    let nl = luma(n);
    let ol = luma(oo);
    let acc = easu_set((1.0 - pp.x) * (1.0 - pp.y), bl, el, fl, gl, jl)
        + easu_set(pp.x * (1.0 - pp.y), cl, fl, gl, hl, kl)
        + easu_set((1.0 - pp.x) * pp.y, fl, il, jl, kl, nl)
        + easu_set(pp.x * pp.y, gl, jl, kl, ll, ol);
    var dir = acc.xy;
    let dir_r = dot(dir, dir);
    let zero = dir_r < 1.0 / 32768.0;
    dir = select(dir * inverseSqrt(max(dir_r, 1e-30)), vec2f(1.0, 0.0), zero);
    var len = acc.z * 0.5;
    len *= len;
    // the kernel stretched from 1 along an axis to sqrt(2) on a diagonal, and narrowed across an edge
    let stretch = dot(dir, dir) / max(abs(dir.x), abs(dir.y));
    let len2 = vec2f(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = 1.0 / lob;
    let wb = easu_tap(vec2f(0.0, -1.0) - pp, dir, len2, lob, clp);
    let wc = easu_tap(vec2f(1.0, -1.0) - pp, dir, len2, lob, clp);
    let we = easu_tap(vec2f(-1.0, 0.0) - pp, dir, len2, lob, clp);
    let wf = easu_tap(vec2f(0.0, 0.0) - pp, dir, len2, lob, clp);
    let wg = easu_tap(vec2f(1.0, 0.0) - pp, dir, len2, lob, clp);
    let wh = easu_tap(vec2f(2.0, 0.0) - pp, dir, len2, lob, clp);
    let wi = easu_tap(vec2f(-1.0, 1.0) - pp, dir, len2, lob, clp);
    let wj = easu_tap(vec2f(0.0, 1.0) - pp, dir, len2, lob, clp);
    let wk = easu_tap(vec2f(1.0, 1.0) - pp, dir, len2, lob, clp);
    let wl = easu_tap(vec2f(2.0, 1.0) - pp, dir, len2, lob, clp);
    let wn = easu_tap(vec2f(0.0, 2.0) - pp, dir, len2, lob, clp);
    let woo = easu_tap(vec2f(1.0, 2.0) - pp, dir, len2, lob, clp);
    let ac = b * wb + c * wc + e * we + f * wf + g * wg + h * wh + i * wi + j * wj + k * wk + l * wl + n * wn + oo * woo;
    let aw = wb + wc + we + wf + wg + wh + wi + wj + wk + wl + wn + woo;
    // no ringing past the four nearest texels
    let mn = min(min(f, g), min(j, k));
    let mx = max(max(f, g), max(j, k));
    return vec4f(clamp(ac / aw, mn, mx), 1.0);
}

// the sharpen's strength, 0 none to 1 FSR's most (the Sharpness setting, upscale.rs; 0.85 is about 0.25 stops)
override sharp: f32;
const RCAS_LIMIT: f32 = 0.25 - 1.0 / 16.0;

//    b
//  d e f
//    h
@fragment
fn fs_rcas(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    let b = at(p + vec2i(0, -1));
    let d = at(p + vec2i(-1, 0));
    let e = at(p);
    let f = at(p + vec2i(1, 0));
    let h = at(p + vec2i(0, 1));
    let mn4 = min(min(b, d), min(f, h));
    let mx4 = max(max(b, d), max(f, h));
    let hit_min = min(mn4, e) / (4.0 * mx4 + 1e-5);
    let hit_max = (1.0 - max(mx4, e)) / (4.0 * mn4 - 4.0 - 1e-5);
    let lobe3 = max(-hit_min, hit_max);
    let lobe = max(-RCAS_LIMIT, min(max(lobe3.r, max(lobe3.g, lobe3.b)), 0.0)) * sharp;
    return vec4f((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), 1.0);
}

// FXAA (ADR 0277), after NVIDIA's FXAA 2 (Timothy Lottes): the edge's direction from the four corners' luma, two
// and four taps along it, the four kept unless they stray past the neighbourhood's range
const FXAA_REDUCE_MIN: f32 = 1.0 / 128.0;
const FXAA_REDUCE_MUL: f32 = 1.0 / 8.0;
const FXAA_SPAN: f32 = 8.0;

fn fx(uv: vec2f) -> vec3f {
    return textureSampleLevel(src, samp, uv, 0.0).rgb;
}

@fragment
fn fs_fxaa(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = 1.0 / vec2f(textureDimensions(src));
    let uv = pos.xy * px;
    let lw = vec3f(0.299, 0.587, 0.114);
    let nw = dot(fx(uv + vec2f(-0.5, -0.5) * px), lw);
    let ne = dot(fx(uv + vec2f(0.5, -0.5) * px), lw);
    let sw = dot(fx(uv + vec2f(-0.5, 0.5) * px), lw);
    let se = dot(fx(uv + vec2f(0.5, 0.5) * px), lw);
    let lm = dot(textureLoad(src, vec2i(pos.xy), 0).rgb, lw);
    let lo = min(lm, min(min(nw, ne), min(sw, se)));
    let hi = max(lm, max(max(nw, ne), max(sw, se)));
    var dir = vec2f(-((nw + ne) - (sw + se)), (nw + sw) - (ne + se));
    let reduce = max((nw + ne + sw + se) * 0.25 * FXAA_REDUCE_MUL, FXAA_REDUCE_MIN);
    dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + reduce), vec2f(-FXAA_SPAN), vec2f(FXAA_SPAN)) * px;
    let a = 0.5 * (fx(uv + dir * (1.0 / 3.0 - 0.5)) + fx(uv + dir * (2.0 / 3.0 - 0.5)));
    let b = a * 0.5 + 0.25 * (fx(uv - dir * 0.5) + fx(uv + dir * 0.5));
    let lb = dot(b, lw);
    return vec4f(select(b, a, lb < lo || lb > hi), 1.0);
}
