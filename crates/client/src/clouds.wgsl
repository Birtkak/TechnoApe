// The planet's clouds from its air grid (ADR 0076), shared by shader.wgsl (their shadow on the ground, the
// snow lying on it) and post.wgsl (the clouds themselves, marched over the finished picture). Each declares
// `cl_tex` (texture_2d_array<f32>, frame.rs `Sky::upload`), `cl_samp` (a linear sampler) and `cl_n` (the noise,
// texture_3d<f32>).
//
// The map is one texel per air column, CL_TEX texels a side: layers 0 to 5 the six faces' (cover, rain's
// root share, wind east, wind north; the winds biased by a half), layers 6 to 11 their (lying snow, the
// smoke in the air: smog.wgsl, the winds' low bytes). Its columns are laid as the engine's cube-sphere grid (`bake::grid`): column i
// along a face's s axis, j along t, equal angles.
//
// The clouds are heaps of small cubes (2026-12-07): the air from CL_BASE up is cut in cubes CL_SUB across an air
// column (8 m on Terra), and a ray walks them one by one (`cl_march`), each cube's cloud and light read once at its
// middle, so it is one flat tone with a sharp edge. They stand in three decks (`cl_field`, CL_DECKS): the low one, whose
// base and height change from place to place (wide flat sheets, heaps, towers with an anvil), flakes over it and
// thin streaks high up. How much there is of each is the air grid's cover. They blow with the grid's wind, smoothed
// (weather.rs `Sky`), faster and turned to the right with height, and each lives a few minutes (`cl_col`).

const CL_TEX: f32 = 128.0;
// over the hills, under the mountains: the 4 km planet's stretched peaks (up to 350 m over the sea, bake::land
// `stretch`) stand into the slab (ADR 0105)
const CL_BASE: f32 = 250.0;
const CL_THICK: f32 = 390.0;
const CL_SUB: f32 = 16.0;
const CL_PI: f32 = 3.14159265;
// the mirror map's texels a side (gpu.rs `CL_MIRROR`; post.wgsl `fs_clouds_mirror`)
const CL_MIRROR: f32 = 1024.0;
// the light a full cube stops on its way to the eye, per metre, and on its way from the sun (less: what one drop
// scatters out of the sun's beam mostly goes on forward)
const CL_K: f32 = 0.13;
const CL_KS: f32 = 0.045;

// the night sky's own faint light on them, so they are not holes in the stars
const CL_NIGHT: vec3f = vec3f(0.010, 0.013, 0.024);

struct ClFace { n: vec3f, s: vec3f, t: vec3f };
// (axes by bits, not local arrays: an array indexed at run time spills to slow memory on most GPUs)
fn cl_axis(a: u32) -> vec3f { return vec3f(f32(a == 0u), f32(a == 1u), f32(a == 2u)); }
fn cl_face(f: u32) -> ClFace {
    let n = cl_axis(f >> 1u) * select(1.0, -1.0, (f & 1u) == 1u);
    // each face's s and t axes two bits a face (`bake::grid::AX`): s 1 2 2 0 0 1, t 2 1 0 2 1 0
    return ClFace(n, cl_axis((1065u >> (2u * f)) & 3u), cl_axis((390u >> (2u * f)) & 3u));
}

// the face of body-frame direction d and its continuous column coordinates there (x, y), m columns a face edge
struct ClAt { f: u32, xy: vec2f };
fn cl_locate(d: vec3f, m: f32) -> ClAt {
    let a = abs(d);
    var f = 4u + select(0u, 1u, d.z < 0.0);
    if (a.x >= a.y && a.x >= a.z) { f = select(0u, 1u, d.x < 0.0); } else if (a.y >= a.z) { f = 2u + select(0u, 1u, d.y < 0.0); }
    let fa = cl_face(f);
    let dn = dot(d, fa.n);
    let xy = (atan(vec2f(dot(d, fa.s), dot(d, fa.t)) / dn) / (CL_PI * 0.5) * 2.0 + 1.0) * 0.5 * m;
    return ClAt(f, xy);
}

// the map's texel of a face at column coordinates xy, bilinear between columns and held at the face's edge
// shortcut: the cover, the wind and the cells' pattern step at the cube's twelve edges (each face is sampled
// alone); pad each face with its neighbours' columns if the seam shows
fn cl_map(f: u32, xy: vec2f, m: f32, layer: u32) -> vec4f {
    let uv = clamp(xy, vec2f(0.5), vec2f(m - 0.5)) / CL_TEX;
    return textureSampleLevel(cl_tex, cl_samp, uv, f + layer, 0.0);
}

fn cl_hash(p: vec3i) -> f32 {
    var v = vec3u(p) * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    return f32((v.x + v.y * v.z) & 0xffffffu) / 16777216.0;
}

// what every heap's number is raised by: the sky a little more open than the cover says (bug 2026-11-13_14-38-44)
const CL_OPEN: f32 = 0.06;

// the cover the cells fill to from the air grid's share: as it says up to 0.3, lower in the middle, so a fair sky
// is scattered heaps with blue between and only a share near 1 closes it (bug 2026-11-14_02-03-05: "bunched up and
// unforgivingly dense"; ADR 0108). 0.6 fills as 0.43 did, 0.8 as 0.66, 0.95 as 0.91. frame.rs greys the sky by the same.
fn cl_cover(c: f32) -> f32 {
    return c - 1.4 * max(c - 0.3, 0.0) * (1.0 - c);
}

// the noise at p, its tile one unit wide: x where heaps stand, y billows, each spread evenly over 0 to 1 (so a cover
// of 0.4 fills 0.4 of the sky); the texture repeats its first texels after its last
fn cl_puff(p: vec3f) -> vec2f {
    return textureSampleLevel(cl_n, cl_samp, (fract(p) * 64.0 + 0.5) / 65.0, 0.0).xy;
}

// the decks' bottoms (x) and tops (y), metres over the sea, the lowest first
const CL_DECK0: vec2f = vec2f(CL_BASE, CL_BASE + CL_THICK);
const CL_DECK1: vec2f = vec2f(770.0, 820.0);
const CL_DECK2: vec2f = vec2f(1060.0, 1085.0);
fn cl_deck(z: f32) -> vec2f {
    return select(select(CL_DECK2, CL_DECK1, z < CL_DECK1.y), CL_DECK0, z < CL_DECK0.y);
}

// what the clouds over one place are made of: the cover and the rain (the root share), how tall they grow (0 a wide
// flat sheet, 1 a tower), the low deck's base over the sea, the wind (body-frame metres a second), and the two ages
// the pattern is in: a cloud is a place in the noise carried by the wind from half a life ago to half a life ahead,
// so it moves as the wind does and grows and dissolves on the way; two such, half a life apart, are blended before
// the cloud's edge is drawn, so no cube is ever half of two clouds. x seconds from the first's middle, y the second's,
// z the first's weight, w what keeps the blend as uneven as one noise is; s0, s1 where in the noise each life starts;
// r the base's metres from the centre
struct ClCol { cover: f32, rain: f32, tower: f32, base: f32, wind: vec3f, age: vec4f, s0: vec3f, s1: vec3f, r: f32 };
fn cl_col(e: vec3f, cfg: vec4f) -> ClCol {
    let at = cl_locate(e, cfg.w);
    let tx = cl_map(at.f, at.xy, cfg.w, 0u);
    let lo = cl_map(at.f, at.xy, cfg.w, 6u).ba;
    let w = ((tx.ba + lo / 256.0) * 255.0 - 128.0) * 0.25;
    let east = normalize(cross(vec3f(0.0, 0.0, 1.0), e) + vec3f(1e-6, 0.0, 0.0));
    var c: ClCol;
    c.r = cfg.z + CL_BASE;
    c.cover = cl_cover(tx.r);
    c.rain = tx.g;
    c.wind = east * w.x + cross(e, east) * w.y;
    let k = cl_puff(e / 1.1 + vec3f(0.0, 0.0, cfg.x / 64.0));
    let wet = smoothstep(0.1, 0.5, c.rain);
    c.tower = max(k.x, wet);
    // (level over most of it, with steps between: a slope of cubes showed its contour lines from below)
    let b = k.y * 3.0;
    c.base = CL_BASE + 40.0 * (floor(b) + smoothstep(0.42, 0.58, fract(b))) * (1.0 - wet);
    let f0 = fract(cfg.x);
    let f1 = fract(cfg.x + 0.5);
    let w0 = 1.0 - abs(2.0 * f0 - 1.0);
    c.age = vec4f((f0 - 0.5) * cfg.y, (f1 - 0.5) * cfg.y, w0, 1.0 / sqrt(w0 * w0 + (1.0 - w0) * (1.0 - w0)));
    c.s0 = floor(cfg.x) * vec3f(0.37, 0.61, 0.23);
    c.s1 = (floor(cfg.x + 0.5) % 64.0) * vec3f(0.37, 0.61, 0.23) + 0.5;
    return c;
}

// the noise at scale k metres a tile round p as the wind w carries it, billows rising `rise` m/s
fn cl_blown(p: vec3f, w: vec3f, rise: vec3f, k: f32, c: ClCol) -> vec2f {
    let a = cl_puff((p - (w + rise) * c.age.x) / k + c.s0);
    let b = cl_puff((p - (w + rise) * c.age.y) / k + c.s1);
    return 0.5 + (mix(b, a, c.age.z) - 0.5) * c.age.w;
}

// how far inside a cloud p is (over 0: inside), z metres over the sea in the air of `c`: x at most what the billows
// could make it (under 0: nothing near), y with them, z how thick the cloud is (1: the low deck's)
fn cl_field(p: vec3f, z: f32, c: ClCol, fine: bool) -> vec3f {
    var heap = CL_UNREAD;
    return cl_field_in(p, z, c, fine, &heap);
}
// the same, the low deck's heap number kept in `heap` for the column's next cube (CL_UNREAD: not read yet)
const CL_UNREAD: f32 = -1e9;
fn cl_field_in(p: vec3f, z: f32, c: ClCol, fine: bool, heap: ptr<function, f32>) -> vec3f {
    let up = normalize(p);
    if (z >= CL_DECK0.y) {
        // the higher the stronger the wind, and turned to the right of the low one (as friction lets go of it)
        let side = cross(c.wind, up);
        // (their weather is its own, wider than the heaps', and none in a clear sky)
        let some = smoothstep(0.02, 0.3, c.cover);
        if (z < CL_DECK1.y) {
            // flakes in patches, a cube or three thick
            let m = cl_blown(up * c.r, c.wind * 1.5 + side * 0.5, vec3f(0.0), 2600.0, c).x - 1.0 + 0.3 * some;
            if (m + 0.1 <= 0.0) { return vec3f(m + 0.1, m, 0.0); }
            let b = cl_blown(p, c.wind * 1.5 + side * 0.5, vec3f(0.0), 210.0, c).y - 0.5;
            return vec3f(m + 0.1, min(m, 0.12) - 0.08 + b * 0.36 - 0.004 * abs(z - 790.0), 0.35);
        }
        // streaks: the noise smeared along the wind
        let w = c.wind * 2.0 + side * 1.2;
        let m = cl_blown(up * c.r, w, vec3f(0.0), 3300.0, c).y - 1.0 + 0.45 * some;
        if (m + 0.1 <= 0.0) { return vec3f(m + 0.1, m, 0.0); }
        let along = normalize(w + vec3f(1e-3, 0.0, 0.0)) * 100.0;
        var b = 0.0;
        for (var i = -1; i < 2; i++) { b += cl_blown(p + along * f32(i), w, vec3f(0.0), 240.0, c).y / 3.0; }
        return vec3f(m + 0.1, min(m, 0.1) - 0.06 + (b - 0.5) * 0.9, 0.07);
    }
    // the low deck: its own height here, a sheet's 60 m to a tower's whole deck
    let t = smoothstep(0.25, 0.95, c.tower);
    let tall = min(60.0 + 330.0 * t, CL_DECK0.y - c.base);
    let h = (z - c.base) / tall;
    // (clear air over or under it: on by half as far as that is, since the next cloud may be taller)
    if (h < 0.0 || h > 1.0) { return vec3f(-0.01 - 0.5 / 160.0 * max(c.base - z, z - c.base - tall), -1.0, 0.0); }
    let sheet = 1.0 - smoothstep(0.2, 0.5, c.tower);
    // a heap stands straight up: its number is read under the point, at the base; a sheet spreads wider, and a tower's
    // top spreads out under the still air over it, an anvil
    if (*heap == CL_UNREAD) { *heap = cl_blown(up * c.r, c.wind, vec3f(0.0), 1350.0, c).x; }
    let m = c.cover - CL_OPEN + 0.05 * sheet * smoothstep(0.0, 0.2, c.cover) - *heap;
    let v = m - 0.42 * pow(h, 1.4) + 0.3 * smoothstep(0.7, 0.85, h) * smoothstep(0.8, 0.95, c.tower) - 2.0 * max(h - 0.9, 0.0);
    // the base is flat, the billows swell over it and rise
    let k = mix(0.25, 1.0, smoothstep(0.0, 0.2, h)) * mix(1.0, 0.55, sheet);
    let most = v + 0.28 * k;
    if (most <= 0.0) { return vec3f(most, most, 0.0); }
    var y = v + (cl_blown(p, c.wind, up * 0.8, 330.0, c).y - 0.5) * 0.40 * k;
    // (its finest billows only where they decide anything)
    if (fine && abs(y) < 0.14) { y += (cl_blown(p, c.wind, up * 0.8, 105.0, c).y - 0.5) * 0.16 * k; }
    return vec3f(most, y, 1.0);
}

// what lights the clouds: the way to the sun (body frame), its light, the sky's from overhead and from the horizon,
// the lightning's flash; `Globals::cloud`; the Clouds setting (1 low: cubes twice as wide, 2 high, 3 volumetric: no
// cubes, the field read where the ray is)
struct ClEnv { sd: vec3f, sun: vec3f, up: vec3f, side: vec3f, flash: f32, cfg: vec4f, level: f32, ember: f32 };
// the light the clouds send along a ray (premultiplied), the share of what is behind them that they let through, how
// far the first is (-1: none), and the share hidden up to `near`
struct ClRay { col: vec3f, tr: f32, first: f32, near: f32 };

// Henyey-Greenstein's phase for cos of the angle to the light c, its 4 pi times (1 where scattering is even)
fn cl_hg(c: f32, g: f32) -> f32 {
    let k = 1.0 + g * g - 2.0 * g * c;
    return (1.0 - g * g) / (k * sqrt(k));
}

// the share of the sun's light that comes through the air to the clouds with the sun h (a sine) over the horizon: the
// long way takes green and blue alike (the ozone, atmo.wgsl ATMO_BO, and less of the haze than at the ground), so a low
// sun lights them rose where it lights the ground orange
fn cl_sun(h: f32) -> vec3f {
    return exp(-vec3f(0.006, 0.028, 0.022) * (min(1.0 / (max(h, 0.0) + 0.035), 28.0) - 1.0));
}

// the light of a cube at p, z metres over the sea, v inside its cloud in the air of `c`; cg the cosine from the view
// to the sun
fn cl_light(p: vec3f, z: f32, v: f32, c: ClCol, cg: f32, e: ClEnv) -> vec3f {
    // by the sun's height where the cloud is: from orbit the night side's clouds are dark; the higher the longer lit
    let dayk = smoothstep(-0.25, 0.1, dot(normalize(p), e.sd) + z * 1e-4);
    let deck = cl_deck(z);
    let low = z < CL_DECK0.y;
    let h = select(0.9, clamp((z - c.base) / 320.0, 0.0, 1.0), low);
    var sun = vec3f(0.0);
    if (dayk > 0.0) {
        // the cloud between it and the sun, in five lengths, each about twice the last (three for the wide cubes)
        var od = 0.0;
        let few = e.level < 1.5;
        var at = select(6.0, 14.0, few);
        var len = select(12.0, 30.0, few);
        for (var i = select(0, 2, few); i < 5; i++) {
            let q = p + e.sd * at;
            let zq = length(q) - e.cfg.z;
            // (a thin deck is lit through and through)
            if (!low || zq > deck.y) { break; }
            if (zq > deck.x) { od += len * smoothstep(0.0, 0.08, cl_field(q, zq, c, i < 2).y); }
            if (od * CL_KS > 4.0) { break; }
            at += len * 1.4;
            len *= 1.8;
        }
        // scattered once, a few times and many times: each goes deeper and more evenly than the last, so a thin edge
        // against the sun is a bright rim and a thick heap's shade keeps a soft light
        let x = od * CL_KS;
        sun = e.sun * dayk * (0.6 * exp(-x) * (0.7 * cl_hg(cg, 0.6) + 0.3 * cl_hg(cg, -0.2))
            + 0.4 * exp(-0.35 * x) * cl_hg(cg, 0.25) + 0.25 * exp(-0.1 * x));
    }
    // the sky's light: from overhead on the tops, the horizon's on the sides, less of both deep in and underneath
    let open = mix(1.0, 0.6, smoothstep(0.0, 0.3, v)) * mix(0.6, 1.0, smoothstep(0.0, 0.5, h));
    let sky = mix(e.side, e.up * vec3f(1.05, 0.97, 1.08), 0.5 + 0.4 * h) * open * 0.7 * (0.06 + 0.94 * dayk) + CL_NIGHT;
    let albedo = select(0.6, mix(1.0, 0.32, smoothstep(0.15, 0.75, c.rain)), low);
    // (a molten world's glow from under them, day and night)
    let ember = vec3f(1.0, 0.24, 0.05) * e.ember * (1.0 - 0.75 * h);
    return albedo * (sun + sky + vec3f(0.9, 0.92, 1.0) * e.flash + ember);
}

// the clouds along the ray from o along d (body frame) up to `far` metres, at most `most` cubes of them; jit 0 to 1
// by the pixel. A cube's walls are the planes through the planet's centre along its face's grid and two spheres
// round it, so the way to the next one is exact.
fn cl_march(o: vec3f, d: vec3f, far_: f32, near: f32, jit: f32, most: i32, e: ClEnv) -> ClRay {
    var out = ClRay(vec3f(0.0), 1.0, -1.0, 0.0);
    let sea = e.cfg.z;
    let oo = dot(o, o);
    let b = dot(o, d);
    let r0 = sea + CL_BASE;
    let r1 = sea + CL_DECK2.y;
    var far = far_;
    // the planet hides what is past it: a ray ends at the sea's sphere. The sea is not in the G-buffer, so past
    // the ground drawn there the clouds of the planet's far side showed through it (bug 2026-11-13_14-26-57)
    let hs = b * b - (oo - sea * sea);
    if (hs > 0.0 && -b - sqrt(hs) > 0.0) { far = min(far, -b - sqrt(hs)); }
    let h1 = b * b - (oo - r1 * r1);
    if (h1 <= 0.0) { return out; }
    let t1 = min(-b + sqrt(h1), far);
    var t = max(-b - sqrt(h1), 0.0);
    if (t >= t1) { return out; }
    let cg = dot(d, e.sd);
    var an = -1.0;
    // the last column's air and heap: the cubes over one another in it share them
    var col: ClCol;
    var heap = CL_UNREAD;
    var was = vec4f(-1.0);
    for (var i = 0; i < most; i++) {
        if (t >= t1) { break; }
        if (an < 0.0 && t >= near) { an = 1.0 - out.tr; }
        // (a little past the wall: which cube that is)
        let p = o + d * (t + 0.02 + t * 2e-6);
        let r = length(p);
        let deck = cl_deck(r - sea);
        if (r - sea < deck.x) {
            // in the clear air under a deck: on to the next one the ray meets, the one below on its way down, else this
            let below = select(select(CL_DECK1.y, CL_DECK0.y, deck.x == CL_DECK1.x), -1e4, deck.x == CL_DECK0.x) + sea;
            let hb = b * b - (oo - below * below);
            if (b + t < 0.0 && below > sea && hb > 0.0) {
                t = max(-b - sqrt(hb), t + 0.1);
            } else {
                t = max(-b + sqrt(max(b * b - (oo - (sea + deck.x) * (sea + deck.x)), 0.0)), t + 0.1);
            }
            continue;
        }
        // cubes twice as wide for each doubling of the distance past where one is a pixel or so, dithered across
        let lod = floor(max(log2(max(t, 1.0) / 3000.0) + jit, 0.0)) + select(0.0, 1.0, e.level < 1.5);
        let n = max(floor(e.cfg.w * CL_SUB * exp2(-lod)), 4.0);
        let cell = sea * CL_PI * 0.5 / n;
        let at = cl_locate(p / r, n);
        let fa = cl_face(at.f);
        let c = floor(at.xy);
        let l = floor((r - r0) / cell);
        // the next wall across, along and up or down
        let pn = dot(p, fa.n);
        let dn = dot(d, fa.n);
        let on = dot(o, fa.n);
        let ps = vec2f(dot(p, fa.s), dot(p, fa.t));
        let ds = vec2f(dot(d, fa.s), dot(d, fa.t));
        let os = vec2f(dot(o, fa.s), dot(o, fa.t));
        let go = ds * pn - ps * dn;
        let w = tan(((c + select(vec2f(0.0), vec2f(1.0), go > vec2f(0.0))) / n * 2.0 - 1.0) * CL_PI * 0.25);
        let den = ds - w * dn;
        let tw = select((w * on - os) / den, vec2f(1e9), abs(den) < vec2f(1e-7));
        var rl = r0 + l * cell;
        var dl = b * b - (oo - rl * rl);
        var tl = -b - sqrt(max(dl, 0.0));
        if (b + t >= 0.0 || dl <= 0.0) {
            rl += cell;
            dl = b * b - (oo - rl * rl);
            tl = -b + sqrt(max(dl, 0.0));
        }
        var tn = min(min(select(1e9, tw.x, tw.x > t), select(1e9, tw.y, tw.y > t)), select(1e9, tl, tl > t));
        tn = min(max(tn, t + 0.05), t + 2.0 * cell);
        // the cube's middle
        var q = p;
        if (e.level < 2.5) {
            let m = tan(((c + 0.5) / n * 2.0 - 1.0) * CL_PI * 0.25);
            q = normalize(fa.n + fa.s * m.x + fa.t * m.y) * (r0 + (l + 0.5) * cell);
        } else {
            q = o + d * mix(t, tn, jit);
        }
        let z = clamp(length(q) - sea, deck.x, deck.y - 0.01);
        let e0 = normalize(q);
        let key = vec4f(c, n, f32(at.f));
        if (any(key != was) || e.level > 2.5) {
            was = key;
            col = cl_col(e0, e.cfg);
            heap = CL_UNREAD;
        }
        let v = cl_field_in(q, z, col, e.level > 1.5, &heap);
        if (v.x <= 0.0) {
            // nothing near: on by as far as the heaps' noise needs to make a cloud, less up or down (a sheet is thin)
            t = max(tn, t - v.x * 160.0 / (1.0 + 3.0 * abs(b + t) / r));
            continue;
        }
        if (v.y > 0.0) {
            let dens = smoothstep(0.0, 0.05, v.y) * v.z;
            // (a cube is met whole: at least its own width. By the way through it alone, a skin one cube thick that ran across the
            // grid was clear along every edge where two cubes meet, a net of bright lines on a cloud's thin side.
            // Not the nearest: in a cloud the view would clear in steps)
            let way = max(min(tn, t1) - t, select(0.0, cell * smoothstep(1.0, 4.0, t / cell), e.level < 2.5 && tn < t1));
            let a = 1.0 - exp(-CL_K * way * dens);
            if (a > 0.002) {
                if (out.first < 0.0) { out.first = max(t, 0.01); }
                // a cube's own tone, so it reads apart from its neighbours
                let tone = select(0.95 + 0.1 * cl_hash(vec3i(vec2i(c), i32(l) + i32(at.f) * 977)), 1.0, e.level > 2.5);
                out.col += out.tr * a * tone * cl_light(q, z, v.y, col, cg, e);
                out.tr *= 1.0 - a;
                if (out.tr < 0.04) { out.tr = 0.0; break; }
            }
        }
        t = tn;
    }
    out.near = select(an, 1.0 - out.tr, an < 0.0);
    return out;
}

// the share of the sun's light the clouds let through to a point p (body-frame metres from the centre) on its
// way from direction sd: the heap where that ray comes through the base, its edge soft
fn cl_shadow(p: vec3f, sd: vec3f, sea: f32, cfg: vec4f) -> f32 {
    if (cfg.w <= 0.0) { return 1.0; }
    let rm = sea + CL_BASE + 60.0;
    let b = dot(p, sd);
    let c = dot(p, p) - rm * rm;
    let z = length(p) - sea;
    if (z > CL_DECK0.y) { return 1.0; }
    // (a summit or a flyer up among the clouds: the cloud a little way on toward the sun)
    var q = p + sd * 30.0;
    if (c <= 0.0) { q = p + sd * (-b + sqrt(b * b - c)); }
    let col = cl_col(normalize(q), cfg);
    if (col.cover <= CL_OPEN) { return 1.0; }
    // (a cloud's thin edge lets the sun through: the shade deepens with the field, 0.8 under a thick body; ADR 0108. Read
    // a little over the clouds' own base there)
    let at = max(col.base + 12.0 + 30.0 * col.tower, select(0.0, length(q) - sea, c > 0.0));
    if (at >= CL_DECK0.y) { return 1.0; }
    return 1.0 - 0.8 * smoothstep(-0.06, 0.16, cl_field(q, at, col, false).y);
}

// lying snow at body-frame direction d, 0 to 1 (the share of SNOW_TOP in weather.rs)
fn cl_snow(d: vec3f, cfg: vec4f) -> f32 {
    if (cfg.w <= 0.0) { return 0.0; }
    let at = cl_locate(d, cfg.w);
    return cl_map(at.f, at.xy, cfg.w, 6u).r;
}
