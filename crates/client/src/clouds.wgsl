// The planet's clouds from its air grid (ADR 0076), shared by shader.wgsl (their shadow on the ground, the
// snow lying on it) and post.wgsl (the clouds themselves, marched over the finished picture). Each declares
// `cl_tex` (texture_2d_array<f32>, frame.rs `Sky::upload`) and `cl_samp` (a linear sampler) before using these.
//
// The map is one texel per air column, CL_TEX texels a side: layers 0 to 5 the six faces' (cover, rain's
// root share, wind east, wind north; the winds biased by a half), layers 6 to 11 their (lying snow, the air's
// temperature + 128 / 255). Its columns are laid as the engine's cube-sphere grid (`bake::grid`): column i
// along a face's s axis, j along t, equal angles.
//
// A cloud is a slab of cells between CL_BASE and CL_BASE + CL_THICK over the sea, CL_SUB cells across an air
// column (16 m on Terra): a cell is filled where the column's cover at its middle beats the cell's own number
// (clumped by a coarser noise), its top higher the more it beats it, its edge soft where it barely does. The
// cells slide with the wind about them (`cl_wind`) in two phases half a period apart, faded across (as a river's flow), so
// the pattern never shears however long the wind blows; the cover itself moves as the grid carries it.

const CL_TEX: f32 = 128.0;
// over the hills, under the mountains: the 4 km planet's stretched peaks (up to 350 m over the sea, bake::land
// `stretch`) stand into and through the slab (ADR 0105; 0098 had 100 for the old 120 m peaks, 0076 300)
const CL_BASE: f32 = 250.0;
const CL_THICK: f32 = 64.0;
const CL_SUB: f32 = 8.0;
const CL_PI: f32 = 3.14159265;
// a filled cell's light falloff: 1 - exp(-CL_K * metres) of the light behind it is stopped
// (0.14, was 0.09: a cell's edge is crisper, less of it half seen through; bug 2026-11-13_14-38-44; 0.09 again
// with the softer edges of ADR 0108: "unforgivingly dense", bug 2026-11-14_02-03-05)
const CL_K: f32 = 0.09;
// How wide a filled cell's edge is, in margin (the share its cover beats its number by): a thin one, so a cell reads
// as the cube it is and not as a soft blob (2026-12-06; 0.15 before: the clouds smeared).
const CL_EDGE: f32 = 0.04;
// The layers a column's shading steps by up the slab (2026-12-06): the light of the cells in one reads flat, as a
// stack of blocks does, not a smooth height (the volumetric look keeps the smooth one).
const CL_LAYERS: f32 = 4.0;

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

// what every cell's number is raised by: the sky a little more open than the cover says (bug 2026-11-13_14-38-44)
const CL_OPEN: f32 = 0.06;

// the cover the cells fill to from the air grid's share: as it says up to 0.3, lower in the middle, so a fair sky
// is scattered heaps with blue between and only a share near 1 closes it (bug 2026-11-14_02-03-05: "bunched up and
// unforgivingly dense"; ADR 0108). 0.6 fills as 0.43 did, 0.8 as 0.66, 0.95 as 0.91. frame.rs greys the sky by the same.
fn cl_cover(c: f32) -> f32 {
    return c - 1.4 * max(c - 0.3, 0.0) * (1.0 - c);
}

// the cell's own number: a clump noise over four cells and the cell's own, so clouds come in heaps
fn cl_number(f: u32, c: vec2i) -> f32 {
    let q = c >> vec2u(2u);
    let t = (vec2f(c & vec2i(3)) + 0.5) / 4.0;
    let fi = i32(f) * 977;
    let a = mix(cl_hash(vec3i(q, fi)), cl_hash(vec3i(q + vec2i(1, 0), fi)), t.x);
    let b = mix(cl_hash(vec3i(q + vec2i(0, 1), fi)), cl_hash(vec3i(q + vec2i(1, 1), fi)), t.x);
    return 0.7 * mix(a, b, t.y) + 0.3 * cl_hash(vec3i(c, fi + 13)) + CL_OPEN;
}

// The clouds drift with the wind of places this many air columns apart, blended between (2026-12-07). A cell slides for
// minutes, so the columns' own winds, a metre a second apart side by side, drew it out into a ribbon of many cells.
const CL_DRIFT: f32 = 12.0;

// the map's wind at column coordinates xy of face f, body-frame metres a second (the planet spins about z: east is z x d)
fn cl_wind_at(f: u32, xy: vec2f, m: f32) -> vec3f {
    let at = clamp(xy, vec2f(0.5), vec2f(m - 0.5));
    let fa = cl_face(f);
    let a = tan((at / m * 2.0 - 1.0) * CL_PI * 0.25);
    let d = normalize(fa.n + fa.s * a.x + fa.t * a.y);
    let w = (cl_map(f, at, m, 0u).ba - 128.0 / 255.0) * 255.0 * 0.25;
    let east = normalize(cross(vec3f(0.0, 0.0, 1.0), d) + vec3f(1e-6, 0.0, 0.0));
    return east * w.x + cross(d, east) * w.y;
}

// the wind the clouds at body-frame direction d drift with
fn cl_wind(d: vec3f, m: f32) -> vec3f {
    let at = cl_locate(d, m);
    let g = at.xy / CL_DRIFT;
    let i = floor(g) * CL_DRIFT;
    let t = fract(g);
    return mix(mix(cl_wind_at(at.f, i, m), cl_wind_at(at.f, i + vec2f(CL_DRIFT, 0.0), m), t.x),
        mix(cl_wind_at(at.f, i + vec2f(0.0, CL_DRIFT), m), cl_wind_at(at.f, i + CL_DRIFT, m), t.x), t.y);
}

// a point's cloud: its density 0 to 1 and the rain its cell holds (the root share). q is body-frame metres from
// the centre; sea the sea's radius; wind the wind there (`cl_wind`, once a ray: it changes slowly); cfg as
// `Globals::cloud` (x the drift's phase 0 to 1, y its period s, w the map's columns a face edge).
struct ClS { d: f32, rain: f32, shade: f32 };
fn cl_sample(q: vec3f, sea: f32, wind: vec3f, cfg: vec4f) -> ClS {
    var o = ClS(0.0, 0.0, 1.0);
    let r = length(q);
    let h = (r - sea - CL_BASE) / CL_THICK;
    if (h < 0.0 || h > 1.0) { return o; }
    let m = cfg.w;
    let at = cl_locate(q / r, m);
    let fa = cl_face(at.f);
    // the wind in this face's cells a second (a column is a quarter turn over m of the sea's radius)
    let wf = vec2f(dot(wind, fa.s), dot(wind, fa.t)) / (sea * CL_PI * 0.5 / m) * CL_SUB;
    let p = at.xy * CL_SUB;
    var tone = 0.0;
    var wsum = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let ph = fract(cfg.x + 0.5 * f32(k));
        let wk = 1.0 - abs(2.0 * ph - 1.0);
        if (wk <= 0.0) { continue; }
        let off = wf * (ph * cfg.y);
        let c = vec2i(floor(p - off));
        let mid = (vec2f(c) + 0.5 + off) / CL_SUB;
        let t = cl_map(at.f, mid, m, 0u);
        let cover = cl_cover(t.r);
        // (a cell's number is CL_OPEN or more: under it no cell fills, and its hashes are skipped; exact)
        if (cover <= CL_OPEN) { continue; }
        let margin = cover - cl_number(at.f, c);
        // the more the cover beats the cell's number, the taller the cell; a thin cell is a soft one, and a cloud's
        // edge cells thin enough to see through (CL_EDGE wide: a thin rim, 2026-12-06; 0.15 before)
        if (margin > 0.0 && h < 0.3 + margin * 2.0) {
            // (a cube's own tone, so neighbouring cells read apart; its layer too, and blended across the wind's two
            // phases when both fill, so the tone does not jump at their hand-over)
            let layer = i32(floor(h * CL_LAYERS));
            let a = wk * smoothstep(0.0, CL_EDGE, margin);
            o.d += a;
            o.rain += wk * t.g;
            tone += wk * (0.78 + 0.4 * cl_hash(vec3i(c, i32(at.f) * 977 + 31 + layer * 7)));
            wsum += wk;
        }
    }
    o.shade = select(1.0, tone / max(wsum, 1e-6), wsum > 0.0);
    return o;
}

// `cl_number`'s clump read anywhere, not per cell: p in cells (a cell's middle gives its own clump)
fn cl_clump(f: u32, p: vec2f) -> f32 {
    let g = p / 4.0;
    let q = vec2i(floor(g));
    let t = fract(g);
    let fi = i32(f) * 977;
    let a = mix(cl_hash(vec3i(q, fi)), cl_hash(vec3i(q + vec2i(1, 0), fi)), t.x);
    let b = mix(cl_hash(vec3i(q + vec2i(0, 1), fi)), cl_hash(vec3i(q + vec2i(1, 1), fi)), t.x);
    return mix(a, b, t.y);
}

// a point's cloud as its shadow sees it, 0 to 1: `cl_sample`'s field made smooth (the cover and the clump read
// where the point is, the cells' own numbers by their mean, the edge as wide as those numbers spread), so a
// shadow takes the cloud's shape with a soft edge and no cell's square in it
fn cl_soft(q: vec3f, sea: f32, cfg: vec4f) -> f32 {
    let m = cfg.w;
    let up = normalize(q);
    let at = cl_locate(up, m);
    let fa = cl_face(at.f);
    let tx = cl_map(at.f, at.xy, m, 0u);
    let cover = cl_cover(tx.r);
    // (open sky: the margin below is -0.15 or less whatever the clump, so nothing; exact)
    if (cover <= CL_OPEN) { return 0.0; }
    let wind = cl_wind(up, m);
    let wf = vec2f(dot(wind, fa.s), dot(wind, fa.t)) / (sea * CL_PI * 0.5 / m) * CL_SUB;
    var d = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let ph = fract(cfg.x + 0.5 * f32(k));
        let wk = 1.0 - abs(2.0 * ph - 1.0);
        let margin = cover - (0.7 * cl_clump(at.f, at.xy * CL_SUB - wf * (ph * cfg.y)) + 0.15 + CL_OPEN);
        d += wk * smoothstep(-0.15, 0.15, margin);
    }
    return clamp(d, 0.0, 1.0);
}

// the share of the sun's light the clouds let through to a point p (body-frame metres from the centre) on its
// way from direction sd: the cloud where that ray crosses the slab's middle
fn cl_shadow(p: vec3f, sd: vec3f, sea: f32, cfg: vec4f) -> f32 {
    if (cfg.w <= 0.0) { return 1.0; }
    let rm = sea + CL_BASE + CL_THICK * 0.5;
    let b = dot(p, sd);
    let c = dot(p, p) - rm * rm;
    if (c > 0.0) { return 1.0; }
    let t = -b + sqrt(b * b - c);
    let q = p + sd * t;
    // (a cloud's thin edge lets the sun through: the shade deepens with the field, 0.8 under a thick body; ADR 0108)
    let s = cl_soft(q, sea, cfg);
    return 1.0 - 0.8 * s * s * (3.0 - 2.0 * s);
}

// lying snow at body-frame direction d, 0 to 1 (the share of SNOW_TOP in weather.rs)
fn cl_snow(d: vec3f, cfg: vec4f) -> f32 {
    if (cfg.w <= 0.0) { return 0.0; }
    let at = cl_locate(d, cfg.w);
    return cl_map(at.f, at.xy, cfg.w, 6u).r;
}

// the Clouds setting's "volumetric" (draft "Volumetric clouds"): its march takes this many steps at most, and the
// number tells `clouds` (post.wgsl) to take `cl_vol`'s soft shape and light it through itself
const CL_VOL_STEPS: f32 = 32.0;

// smooth value noise, 0 to 1, a lattice a unit apart (8 hashes)
fn cl_noise(p: vec3f, salt: i32) -> f32 {
    let i = vec3i(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let o = vec3i(salt, 0, 0);
    let a = mix(cl_hash(i + o), cl_hash(i + o + vec3i(1, 0, 0)), u.x);
    let b = mix(cl_hash(i + o + vec3i(0, 1, 0)), cl_hash(i + o + vec3i(1, 1, 0)), u.x);
    let c = mix(cl_hash(i + o + vec3i(0, 0, 1)), cl_hash(i + o + vec3i(1, 0, 1)), u.x);
    let d = mix(cl_hash(i + o + vec3i(0, 1, 1)), cl_hash(i + o + vec3i(1, 1, 1)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// a point's soft cloud (the volumetric look): where `cl_soft` says a cloud is, as tall as its field is thick (a
// flat base, a rounded top), its edges eaten by two octaves of noise riding the wind as the cells do (the same two
// phases), so heaps billow instead of standing as squares; an overcast field stays a closed deck. Same `ClS`
// as `cl_sample` (the rain the column holds), and the same `wind`.
fn cl_vol(q: vec3f, sea: f32, wind: vec3f, cfg: vec4f) -> ClS {
    var o = ClS(0.0, 0.0, 1.0);
    let r = length(q);
    let h = (r - sea - CL_BASE) / CL_THICK;
    if (h < 0.0 || h > 1.0) { return o; }
    let m = cfg.w;
    let up = q / r;
    let at = cl_locate(up, m);
    let fa = cl_face(at.f);
    let tx = cl_map(at.f, at.xy, m, 0u);
    let cover = cl_cover(tx.r);
    if (cover <= CL_OPEN) { return o; }
    let wf = vec2f(dot(wind, fa.s), dot(wind, fa.t)) / (sea * CL_PI * 0.5 / m) * CL_SUB;
    let fi = i32(at.f) * 977;
    // the slab's height in cells (16 m on Terra), the noise's third axis
    let z = h * CL_THICK / (sea * CL_PI * 0.5 / m) * CL_SUB;
    for (var k = 0u; k < 2u; k++) {
        let ph = fract(cfg.x + 0.5 * f32(k));
        let wk = 1.0 - abs(2.0 * ph - 1.0);
        let pc = at.xy * CL_SUB - wf * (ph * cfg.y);
        let margin = cover - (0.7 * cl_clump(at.f, pc) + 0.15 + CL_OPEN);
        let f = smoothstep(-0.15, 0.2, margin);
        if (f <= 0.0) { continue; }
        // a flat base, a top that rises with the field: thin wisps low, a thick heap's core the whole slab
        // (the noise changes faster up than across: the slab is low over the ground, and a heap's outline carried
        // straight up its height streaked to the zenith; so its sides billow out and in)
        let n1 = cl_noise(vec3f(pc * 0.16, z * 0.7), fi);
        let n2 = cl_noise(vec3f(pc * 0.55, z * 1.6), fi + 7);
        // a dome: its top as high as the field and the large noise say, its base rolling a little with them
        let top = 0.2 + 0.6 * f * (0.35 + 0.65 * n1);
        let base = 0.12 * n1;
        let prof = smoothstep(base, base + 0.12, h) * (1.0 - smoothstep(top - 0.35, top, h));
        var v = f * prof * 1.6 - 0.55 * (1.0 - (0.6 * n1 + 0.4 * n2));
        // a fine octave only where the edge is (the core is dense whatever it says): crisp wisps, not a blur
        if (v > -0.15 && v < 0.35) { v -= 0.18 * (1.0 - cl_noise(vec3f(pc * 1.8, z * 3.0), fi + 19)); }
        o.d += wk * clamp(v * 2.0, 0.0, 1.0);
    }
    o.rain = tx.g;
    return o;
}
