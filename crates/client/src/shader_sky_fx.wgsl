// The shader, part 5 of 6 (gpu.rs joins them in order): the sky, the stars and the effects.
// ---- the sky (ADR 0022) ----
// A triangle over the screen at the far plane, drawn first: the sky's colour here, the sun as a sphere 0.53
// degrees across with the air's glow around it by day. Bodies in front of it (the moon in an eclipse, the
// planet from space) are terrain, drawn over it.
struct SkyOut { @builtin(position) clip: vec4f, @location(0) ndc: vec2f };

@vertex
fn vs_sky(@builtin(vertex_index) vi: u32) -> SkyOut {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    var o: SkyOut;
    o.clip = vec4f(uv, 0.0, 1.0);
    o.ndc = uv;
    return o;
}

// a far body's point: the most its brightest channel shows (frame.rs `far_lights`, engine `sky::point_light`)
const POINT_CAP: f32 = 1.0;

@fragment
fn fs_sky(i: SkyOut) -> GOut {
    let w = g.inv_vp * vec4f(i.ndc, 1.0, 1.0);
    let d = normalize(w.xyz / w.w);
    // a pixel's width as an angle, before any branch (derivatives need uniform control flow)
    let px = max(length(fwidth(d)), 1e-5);
    var o: GOut;
    var st = vec3f(0.0);
    let sky = sky_colour(d);
    if ((g.opt.x & 8u) == 0u) { st = stars(d, px, sky); }
    if (g.comet[0].w > 0.0) { st += comet(d, px, sky); }
    if (g.comet[3].w > 0.0) { st += falling_star(d, px, sky); }
    // the gas giants' discs and rings (step 6a), and every far body's point of light, hidden by those nearer than it
    let sd = length(g.sun_pos.xyz);
    let in_sun = dot(d, g.sun_pos.xyz / sd) > cos(g.sun_pos.w / sd);
    let giants = u32(g.gas.x);
    var gi: array<GiantSeen, 4>;
    for (var k = 0u; k < giants; k++) {
        gi[k] = giant(k, d, px);
        // the sun's disc hides what is farther than it (a point or a disc behind it at conjunction)
        if (in_sun && gi[k].t > sd) { gi[k].a = 0.0; gi[k].l = vec3f(0.0); }
    }
    var c = sky + st;
    // every lit point in the view, slotted or past the slots (frame.rs `far_lights`; ADR 0359): a giant's own (w its place
    // in `giants` and 1) never hidden by its disc
    for (var i = 0u; i < g.n_lamps.z; i++) {
        let own = u32(farp[i].col.w);
        let ls = length(farp[i].pos.xyz);
        var hid = 0.0;
        for (var k = 0u; k < giants; k++) {
            if (k + 1u != own && ls > gi[k].t) { hid = max(hid, gi[k].a); }
        }
        c += far_point(farp[i].col.rgb, farp[i].pos.xyz, d, px, in_sun, sd, hid);
    }
    c += moon_aureole(d);
    // the air in front of them lightens them as it does the sky; in space they hide the sun and the stars behind them
    for (var k = 0u; k < giants; k++) {
        c = c * (1.0 - gi[k].a) + gi[k].l + g.sky.rgb * g.stars[0].w * gi[k].a;
    }
    o.direct = vec4f(dithered(c, i.clip.xy), 1.0);
    // (how much of its rings stands before the nearest giant's air: post.wgsl lays that air over the sky, and not over them)
    o.albedo = vec4f(0.0);
    if (giants > 0u) { o.albedo.r = gi[giants - 1u].before; }
    o.gbuf = vec2u(0u);
    return o;
}

// a colour on the steps the direct light's target keeps (Rg11b10Ufloat: 6 bits of mantissa in red and green, 5 in
// blue), up or down by the pixel's noise: rounded alike, a clear sky stood in bands up to four shades apart, lines
// across it (bug 2026-12-12_09-06-27). By the pixel alone, so it does not shimmer
fn dithered(c: vec3f, px: vec2f) -> vec3f {
    let m = max(c, vec3f(1e-4));
    let u = exp2(floor(log2(m)) - vec3f(6.0, 6.0, 5.0));
    let n = fract(52.9829189 * fract(dot(floor(px), vec2f(0.06711056, 0.00583715))));
    return floor(max(c, vec3f(0.0)) / u + n) * u;
}

// the bodies past the GPU's slots as points of light (gpu.rs `FarGpu`, frame.rs `far_lights`; ADR 0359): the centre
// from the camera, w the radius; the colour times the brightness
struct FarP { pos: vec4f, col: vec4f };
@group(0) @binding(23) var<storage, read> farp: array<FarP>;

// a far body's point of light `f` at `s` (from the camera) in direction d: none where the sun's disc (in_sun, at
// distance sd) is nearer, and hidden as far as `behind` says (the giants' cover before it)
fn far_point(f: vec3f, s: vec3f, d: vec3f, px: f32, in_sun: bool, sd: f32, behind: f32) -> vec3f {
    if (f.r + f.g + f.b <= 0.0) { return vec3f(0.0); }
    let ls = length(s);
    if (in_sun && ls > sd) { return vec3f(0.0); }
    // its brightest channel at most POINT_CAP, the others in their ratio: more light widens the glow, so a
    // bright point keeps its hue instead of burning white
    let m = max(f.r, max(f.g, f.b));
    let k = min(m, POINT_CAP);
    let r = length(cross(d, s / ls)) / (px * 1.4 * sqrt(m / k));
    return f * (k / m) * exp(-r * r * 1.2) * step(0.0, dot(d, s)) * (1.0 - behind);
}

// the point of light of body `b` (`Globals::far`), laid over its own ground at `rel` too: a moon two to four pixels wide has
// both, and with the light only in the sky it was a bright ring round a dark middle
fn own_point(b: u32, rel: vec3f) -> vec3f {
    let f = g.far[b].rgb;
    if (f.r + f.g + f.b <= 0.0) { return vec3f(0.0); }
    // (a pixel's width in the middle of the view, as `fs_sky` measures it; no derivatives, for this is in a branch)
    let a = g.inv_vp * vec4f(0.0, 0.0, 1.0, 1.0);
    let n = g.inv_vp * vec4f(2.0 / f32(g.opt.z), 0.0, 1.0, 1.0);
    let px = 1.414 * length(normalize(n.xyz / n.w) - normalize(a.xyz / a.w));
    return far_point(f, g.bodies[b].ctr.xyz, normalize(rel), px, false, 0.0, 0.0);
}

// what body `b`, molten (`Globals::far` w), glows over its whole disc from far off: its cracks and seas are smaller than a pixel
// there and its crust read as a black hole in its own shine; none within 4 radii, where they are seen themselves
fn molten_disc(b: u32) -> vec3f {
    let c = g.bodies[b].ctr;
    return vec3f(0.75, 0.2, 0.03) * g.far[b].w * smoothstep(4.0, 20.0, length(c.xyz) / max(c.w, 1.0));
}

// the moon's aureole at night in the air: its light scattered forward round its disc, as the sun's, by its lit
// share (to the 0.5th power, as the eye sees it: a crescent's glow is not a tenth of a full moon's) and the sunlight
// left at its centre (none in a lunar eclipse), so a crescent a few pixels wide is still found (bug
// 2026-11-25_20-06-42). Drawn on the sky only; the disc is the terrain over it.
const MOON_HALO: f32 = 0.5;
fn moon_aureole(d: vec3f) -> vec3f {
    let air = g.stars[0].w;
    let night = 1.0 - smoothstep(-0.1, 0.05, g.stars[1].w);
    let mi = u32(g.moon_col.w);
    let mc = g.bodies[mi].ctr;
    let ml = length(mc.xyz);
    if (air * night <= 0.0 || mc.w <= 0.0 || ml <= mc.w) { return vec3f(0.0); }
    let rm = asin(mc.w / ml);
    let am = acos(clamp(dot(d, mc.xyz / ml), -1.0, 1.0));
    if (am > rm * 12.0) { return vec3f(0.0); }
    let lit = 0.5 * (1.0 - dot(normalize(g.sun_pos.xyz - mc.xyz), mc.xyz / ml));
    var sun = 1.0;
    for (var i = 0u; i < u32(g.gas2.y); i++) {
        if (i != mi) { sun *= left_by(i, mc.xyz, g.sun_pos.xyz, g.sun_pos.w); }
    }
    // (a molten moon's own light, orange and whatever its phase: gpu.rs `MOLTEN_LIGHT`)
    let shine = vec3f(0.85, 0.9, 1.0) * sqrt(max(lit, 0.0)) * sun + vec3f(1.3, 0.36, 0.05) * sqrt(g.far[mi].w);
    return shine * MOON_HALO * air * night * exp(-max(am - rm, 0.0) / (rm * 2.5));
}

// the air the sun's light passes on its way down: white in space, yellow by day, orange to red low down
fn sun_tint() -> vec3f {
    let h = g.stars[1].w;
    let mass = min(1.0 / (max(h, 0.0) + 0.035), 28.0);
    return mix(vec3f(1.0), exp(-vec3f(0.02, 0.06, 0.16) * mass) / exp(-vec3f(0.02, 0.06, 0.16)), g.stars[0].w);
}

// the air's table (atmo.wgsl `atmo_look`, gpu.rs `AirTable`), read through the clouds' sampler (clamped, linear)
@group(0) @binding(25) var air_l: texture_3d<f32>;
@group(0) @binding(26) var air_o: texture_3d<f32>;

// how high d looks over the horizon seen: 0 on it, 1 straight up
fn sky_height(d: vec3f) -> f32 {
    // up is away from the nearest body (their centres are from the camera; an unused slot has radius 0)
    var ctr = g.bodies[0].ctr;
    for (var i = 1u; i < u32(g.gas2.y); i++) {
        if (g.bodies[i].ctr.w > 0.0 && dot(g.bodies[i].ctr.xyz, g.bodies[i].ctr.xyz) < dot(ctr.xyz, ctr.xyz)) { ctr = g.bodies[i].ctr; }
    }
    // from the horizon seen, which lies lower the higher the eye is: from the level the sky was one flat band under it
    let dip = sqrt(max(1.0 - ctr.w * ctr.w / dot(ctr.xyz, ctr.xyz), 0.0));
    return clamp((dot(d, normalize(-ctr.xyz)) + dip) / (1.0 + dip), 0.0, 1.0);
}
// the light of the air itself, `el` as `sky_height` has it: lighter and a little warmer towards the horizon and deeper overhead
fn air_light(el: f32) -> vec3f {
    return g.sky.rgb * mix(1.0, 0.8, el * g.stars[0].w) + vec3f(0.55, 0.60, 0.62) * g.sky.w * pow(1.0 - el, 5.0) * 0.45;
}
// the sky `c` with what glows in the air towards d, all but the sun's disc and the glare round it; `scattered`: as in `sky_colour`
fn air_glows(c0: vec3f, d: vec3f, el: f32, ang: f32, tint: vec3f, scattered: bool) -> vec3f {
    let air = g.stars[0].w;
    var c = c0;
    // a night in the air is never black: airglow and starlight, a faint blue, brighter towards the horizon,
    // on every night, so one with neither Sol nor Luna up is not black either (the developer's call on bug
    // 2026-11-11_17-47-11, ADR 0041); frame.rs `haze` takes its horizon value, so far ground fades into it
    c += NIGHT_GLOW * air * (1.0 - smoothstep(0.0, 0.15, g.sky.w)) * (0.5 + pow(1.0 - el, 3.0));
    // over a molten world (frame.rs `ember` reddens g.sky, no other sky is as red) the glow stands along the horizon
    c += vec3f(1.0, 0.24, 0.05) * max(g.sky.r - 2.5 * g.sky.b, 0.0) * pow(1.0 - el, 4.0);
    let glow = exp(-ang * 12.0) * 0.35 + exp(-ang * 80.0) * 0.6;
    c += g.sun_col.rgb * tint * vec3f(1.0, 0.9, 0.75) * glow * g.sky.w;
    // a low sun reddens the sky around it
    let h = g.stars[1].w;
    let low = (1.0 - smoothstep(0.0, 0.3, h)) * smoothstep(-0.15, 0.0, h) * air * select(1.0, g.gas2.w, scattered);
    c = mix(c, vec3f(0.95, 0.45, 0.15) * max(g.sky.w, 0.15), 0.75 * exp(-ang * 1.6) * low);
    return c;
}
// what the air round the camera lays over another world's ground seen through it: a moon by day is pale, never a black hole in
// the sky. None where the air is scattered (post.wgsl has it there)
fn air_before(d: vec3f) -> vec3f {
    if (g.stars[0].w <= 0.0 || (g.gas2.z > 0.5 && g.bodies[0].sea >= 0.0)) { return vec3f(0.0); }
    let s = normalize(g.sun_pos.xyz);
    let el = sky_height(d);
    return air_glows(air_light(el), d, el, atan2(length(cross(d, s)), dot(d, s)), sun_tint(), false) * g.stars[0].w;
}

// the sky in direction d
fn sky_colour(d: vec3f) -> vec3f {
    let s = normalize(g.sun_pos.xyz);
    let rs = g.sun_pos.w / length(g.sun_pos.xyz);
    let ang = atan2(length(cross(d, s)), dot(d, s));
    let air = g.stars[0].w;
    let tint = sun_tint();
    let el = sky_height(d);
    var c = air_light(el);
    // the scattered air (ADR 0342, gas2.z): the planet's air marched to its top, the hand-made sky above only under
    // cloud (gas2.w the overcast's share, whose grey the scattering does not know)
    // (gas2.z is 1 plus the share of the sun's disc an eclipse leaves, minus that share for the flat sky)
    let scattered = g.gas2.z > 0.5 && g.bodies[0].sea >= 0.0;
    if (scattered) {
        let b0 = g.bodies[0];
        let a = atmo_look(air_l, air_o, cl_samp, -b0.ctr.xyz, d, 1e9, s, g.sun_col.rgb / max(tint, vec3f(1e-3)) * (g.gas2.z - 1.0), b0.r0 * exp(b0.sea * b0.lnq));
        c = mix(a.light + g.sky.rgb * (1.0 - air), c, g.gas2.w);
    }
    c = air_glows(c, d, el, ang, tint, scattered);
    // the disc is its own size, in the air too (its glare is the aureole round it, not a larger disc): drawn 2.3
    // times as wide in the air, it stood out round the moon in a total eclipse (bug 2026-11-25_19-53-55)
    let r = rs;
    let edge = mix(0.02, 0.12, air);
    // the glare is the disc's light scattered: as bright as the share of the disc no body hides (a moon in front
    // of it; the camera's own body leaves it, `left_by`), so a total eclipse leaves no white ring round the moon
    var left = 1.0;
    for (var w = 0u; w < 8u; w++) {
        var em = g.eclipse[w / 4u][w % 4u];
        while (em != 0u) {
            let i = w * 32u + firstTrailingBit(em);
            em &= em - 1u;
            left *= left_by(i, vec3f(0.0), g.sun_pos.xyz, g.sun_pos.w);
        }
    }
    // (under dust or cloud that lets next to none of its light straight through, neither the disc nor its halo is seen)
    left *= 1.0 - smoothstep(0.9, 0.97, g.stars[2].w);
    // the aureole: in the air a bright halo a few sun widths across, under the disc's soft edge too
    c += tint * vec3f(1.0, 0.85, 0.6) * exp(-max(ang - r, 0.0) / (rs * 3.0)) * 0.6 * air * left;
    // out of the air nothing softens it: a glare tight round the disc and a faint wide one, so it reads as a
    // light and not a grey dot (bug 2026-11-10_20-45-58)
    c += vec3f(1.0, 0.95, 0.88) * (exp(-max(ang - r, 0.0) / (rs * 1.5)) * 0.5 + exp(-ang * 25.0) * 0.05) * (1.0 - air) * left;
    let disc = (1.0 - smoothstep(1.0 - edge, 1.0, ang / r)) * (1.0 - smoothstep(0.9, 0.97, g.stars[2].w));
    if (disc > 0.0) {
        // limb darkening: the disc dims towards its edge
        let x = min(ang / r, 1.0);
        // brighter than anything around it; the air's colour shows through the glare
        let face = mix(0.8, 1.0, sqrt(1.0 - x * x)) * mix(vec3f(6.0, 5.9, 5.8), tint * vec3f(2.4, 2.1, 1.7), air);
        c = mix(c, face, disc);
    }
    return c;
}

// pcg3d (Jarzynski and Olano 2020): no rows or streaks where neighbouring cells' numbers correlate
fn pcg3d(p: vec3u) -> vec3u {
    var v = p * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return v;
}
fn hash4(p: vec3i) -> vec4f {
    let a = pcg3d(vec3u(p));
    let b = pcg3d(a ^ vec3u(0x9e3779b9u));
    return vec4f(vec4u(a, b.x) >> vec4u(8u)) / 16777215.0;
}

// one layer of stars: the sky in cells 1/n across, a star in `chance` of them, `faint` the faintest's light
// and `size` its glow's width in pixels
fn star_layer(d: vec3f, n: f32, chance: f32, px: f32, gain: f32, faint: f32, size: f32) -> vec3f {
    let c = vec3i(floor(d * n));
    let a = hash4(c);
    if (a.x > chance) { return vec3f(0.0); }
    let b = hash4(c + vec3i(7919, 104729, 1299709));
    let s = normalize(vec3f(c) + 0.25 + 0.5 * a.yzw);
    let r = length(cross(d, s)) / (px * size); // in glow widths
    // most stars are faint; their colours from red giants to blue-white
    let bright = pow(b.x, 7.0) * gain + faint;
    let col = mix(mix(vec3f(1.0, 0.72, 0.5), vec3f(1.0, 0.95, 0.88), smoothstep(0.0, 0.5, b.y)), vec3f(0.72, 0.82, 1.0), smoothstep(0.55, 1.0, b.y));
    return col * bright * exp(-r * r * 1.2) * step(0.0, dot(d, s));
}

fn vnoise(p: vec3f) -> f32 {
    let i = vec3i(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    var v = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let o = vec3i(i32(k & 1u), i32((k >> 1u) & 1u), i32(k >> 2u));
        let wgt = mix(1.0 - u, u, vec3f(o));
        v += hash4(i + o).x * wgt.x * wgt.y * wgt.z;
    }
    return v;
}

// three fields of noise for the price of one hash a corner
fn noise3(p: vec3f) -> vec3f {
    let i = vec3i(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    var v = vec3f(0.0);
    for (var k = 0u; k < 8u; k++) {
        let o = vec3i(i32(k & 1u), i32((k >> 1u) & 1u), i32(k >> 2u));
        let w = mix(1.0 - u, u, vec3f(o));
        v += vec3f(pcg3d(vec3u(i + o)) >> vec3u(8u)) / 16777215.0 * (w.x * w.y * w.z);
    }
    return v;
}

// the stars and the galaxy's band, fixed in the inertial frame, where the sky is dark enough to show them
// (`sky`: the sky's own colour that way, so they come out overhead first on a climb and never shine through the planet's lit rim)
fn stars(dc: vec3f, px: f32, sky: vec3f) -> vec3f {
    // (stars[2].w: the share of starlight the dust overhead takes, frame.rs `dusty`)
    let dark = (1.0 - smoothstep(0.07, 0.14, dot(sky, vec3f(0.3, 0.5, 0.2)))) * (1.0 - g.stars[2].w);
    // none in front of the sun's disc
    let to_sun = normalize(g.sun_pos.xyz);
    let behind = dot(dc, to_sun) > cos(g.sun_pos.w / length(g.sun_pos.xyz));
    if (dark <= 0.0 || behind) { return vec3f(0.0); }
    let d = normalize(mat3x3f(g.stars[0].xyz, g.stars[1].xyz, g.stars[2].xyz) * dc);
    var c = vec3f(0.0);
    // the galaxy's band: `lat` is how far off it, radians near it. Its light is its stars', so it is drawn as
    // them: fine points crowding toward its middle over a soft glow without grain of its own, split by lanes of dust
    // (it was three sizes of soft noise, which read as grey smoke: the developer, 2026-12-23)
    let gal = vec3f(0.31, -0.46, 0.83) / 0.99825;
    let lat = dot(d, gal);
    var band = 0.0;
    if (abs(lat) < 0.42) {
        let heart = normalize(cross(gal, vec3f(0.0, 0.8, 0.6)));
        let q = vec3f(dot(d, heart), dot(d, cross(gal, heart)), lat);
        let core = smoothstep(-0.3, 1.0, q.x); // how near its heart
        // noise drawn out along the band, each size bent by the one before it, so the dust branches
        let s = q * vec3f(5.0, 5.0, 12.0);
        let w = noise3(s);
        let n1 = noise3(s * 2.3 + 5.0 + w * 1.2);
        let n2 = noise3(s * 6.1 + 11.0 + n1 * 1.5);
        let n3 = noise3(s * 17.0 + 17.0);
        // the dust: thickest on the band's middle line, which wanders
        let off = (lat - 0.07 * (w.x - 0.5)) / (0.03 + 0.06 * w.y);
        let l2 = lat * lat;
        let dust = smoothstep(0.40, 0.78, n1.x * 0.5 + n2.x * 0.32 + n3.x * 0.18 + 0.24 * exp(-off * off)) * exp(-l2 / 0.022);
        band = exp(-l2 / mix(0.009, 0.03, core)) * mix(0.42, 1.0, core) * (0.7 + 0.6 * w.z) * (1.0 - 0.85 * dust);
        let warm = core * exp(-l2 / 0.012) * (1.0 - 0.3 * dust);
        c = mix(vec3f(0.080, 0.096, 0.140), vec3f(0.200, 0.168, 0.140), warm) * band * (0.65 + 0.42 * n2.y + 0.28 * n3.y);
        // its own stars, finer than the sky's; only where their cells are wide enough in pixels to hold a whole star (cut ones would flicker)
        c += star_layer(d, 330.0, 0.55 * band, px, 0.5, 0.05, 0.8) * smoothstep(0.0018, 0.0012, px);
        c += star_layer(d, 190.0, 0.4 * band, px, 0.8, 0.05, 0.9) * smoothstep(0.0030, 0.0018, px);
    }
    // a moonless night is rich, not empty (bug 2026-11-11_17-47-11, ADR 0072): a few dozen bright ones a third of the
    // sky's cells apart, the size of a named star, with a wider glow
    c += star_layer(d, 110.0, 0.09 * (1.0 + 2.0 * band), px, 0.9, 0.03, 1.0);
    c += star_layer(d, 45.0, 0.05, px, 2.5, 0.03, 1.0);
    c += star_layer(d, 9.0, 0.07, px, 3.0, 1.2, 1.6);
    return c * dark;
}

// how much of a light `bright` times a star's shows against the sky's own colour there: a bright one from dusk on
fn over_sky(sky: vec3f, bright: f32) -> f32 {
    let k = 0.07 * (1.0 + bright);
    return (1.0 - smoothstep(k, 2.0 * k, dot(sky, vec3f(0.3, 0.5, 0.2)))) * (1.0 - g.stars[2].w);
}

// one tail of the comet at direction d: from its head h to `end`, `w0` wide at the head and `w1` more at the end (shares of
// its length), its light by how far along and off its middle
fn comet_tail(d: vec3f, h: vec3f, end: vec3f, w0: f32, w1: f32) -> f32 {
    let far = dot(end, h);
    let t = normalize(end - h * far + vec3f(1e-6, 0.0, 0.0));
    let long = max(acos(clamp(far, -1.0, 1.0)), 1e-3);
    let x = atan2(dot(d, t), dot(d, h));
    let s = x / long;
    if (s < -0.02 || s > 1.0) { return 0.0; }
    let y = asin(clamp(dot(d, cross(h, t)), -1.0, 1.0));
    let w = 0.0022 + long * (w0 + w1 * max(s, 0.0));
    let v = y / w;
    // (streaks along it, finer towards its end)
    let grain = 0.72 + 0.56 * vnoise(vec3f(v * 2.6 + 40.0, s * 3.0, 9.0));
    return exp(-v * v) * pow(1.0 - max(s, 0.0), 1.6) * smoothstep(-0.02, 0.01, s) * grain * (0.0022 + long * w0) / w * 2.2;
}

// the comet (ADR 0633; frame.rs `comet_sky`): a hard bright point in a green coma, a thin blue tail straight
// away from the sun and a broad pale one bent behind it
fn comet(d: vec3f, px: f32, sky: vec3f) -> vec3f {
    let h = g.comet[0].xyz;
    let k = g.comet[0].w;
    let seen = over_sky(sky, k);
    if (dot(d, h) < 0.3 || seen <= 0.0) { return vec3f(0.0); }
    let r = length(cross(d, h));
    var c = vec3f(1.0, 0.97, 0.9) * 2.2 * exp(-pow(r / (px * 1.7), 2.0));
    c += vec3f(0.55, 1.0, 0.80) * (0.55 * exp(-r / 0.0035) + 0.16 * exp(-r / 0.012));
    c += vec3f(0.34, 0.58, 1.0) * 0.30 * comet_tail(d, h, g.comet[1].xyz, 0.018, 0.05);
    c += vec3f(1.0, 0.90, 0.72) * 0.34 * comet_tail(d, h, g.comet[2].xyz, 0.035, 0.20);
    return c * k * seen;
}

// a shooting star: a white head and a trail thinning behind it
fn falling_star(d: vec3f, px: f32, sky: vec3f) -> vec3f {
    let a = g.comet[4].xyz;
    let b = g.comet[3].xyz;
    if (dot(d, b) < 0.7) { return vec3f(0.0); }
    let ab = b - a;
    let s = clamp(dot(d - a, ab) / max(dot(ab, ab), 1e-9), 0.0, 1.0);
    let r = length(d - normalize(a + ab * s)) / (px * (0.6 + 0.9 * s));
    let k = g.comet[3].w;
    let head = exp(-pow(length(d - b) / (px * 2.4), 2.0));
    return (mix(vec3f(0.45, 0.85, 0.75), vec3f(1.0, 0.97, 0.88), s) * exp(-r * r) * s * s * 1.4 + vec3f(1.6) * head) * k * over_sky(sky, 0.5 * k);
}

// ---- the gas giants and their rings (step 6a; frame.rs `far_lights` fills `g.giants` from their rows) ----
// A sphere of the body's radius, hit by the view ray analytically: nothing streamed. Its bands are blocky cells as
// the stars and the aurora are, `cell` metres (a power of two, about two pixels of its surface, at least 1 m), so
// they hold detail from any distance: belts and zones by latitude in its frame, their edges torn by turbulence
// down to the cell, a great storm, a string of white ovals and a many-sided jet round the north pole where its row has them, all
// turning with its day; lit by the sun with
// a soft terminator and a darker limb; its aurora a ring round each pole on the night side.

// an oval at (lon, lat) radians of semi-axes (a, b) radians: its distance in radii of it, and the angle round it
fn gi_oval(lon: f32, lat: f32, at: vec2f, ab: vec2f) -> vec2f {
    let dl = (fract((lon - at.x) / 6.2831853 + 0.5) - 0.5) * 6.2831853 * cos(at.y);
    let v = vec2f(dl / ab.x, (lat - at.y) / ab.y);
    return vec2f(length(v), atan2(v.y, v.x));
}

// how fast the clouds go east at `y` of the bands (0 at the south pole, one a band), m/s: the row's own winds (frame.rs `giant_gpu`)
fn gi_wind(i: u32, y: f32, last: u32) -> f32 {
    let x = clamp(y - 0.5, 0.0, f32(last));
    let k = u32(x);
    return mix(g.giants[i].bands[k].w, g.giants[i].bands[min(k + 1u, last)].w, fract(x));
}

// the eddies at `q`, a place in noise that is drawn out along the flow, down to cells of `cell` of the giant's radii: x the large ones,
// which tear the bands, y the threads between them, z the finest the cells show, each some -0.5 to 0.5. A fetch of the clouds' noise is three
// octaves, and each is bent by the one before
fn gi_eddies(q: vec3f, cell: f32) -> vec3f {
    let a = cl_puff(q) - 0.5;
    let b = cl_puff(q * 3.7 + vec3f(a.x * 0.35, -a.x * 0.3, a.x * 0.5)) - 0.5;
    var e = vec3f(a.x * 0.75 + b.x * 0.25, b.x * 0.7 + a.x * 0.3, 0.0);
    let k = smoothstep(0.012, 0.004, cell);
    if (k > 0.0) {
        let c = cl_puff(q * 17.0 + vec3f(b.x * 0.9, -b.x * 0.7, b.x * 1.1)) - 0.5;
        e += vec3f(0.0, c.x * 0.22, c.x * 0.7 + c.y * 0.3) * k;
        let l = smoothstep(0.0016, 0.0006, cell);
        if (l > 0.0) {
            let d = cl_puff(q * 97.0 + vec3f(c.x * 0.9, -c.x * 0.7, c.x * 1.1)) - 0.5;
            e += vec3f(0.0, d.x * 0.12, d.x * 0.45 + d.y * 0.3) * l;
        }
    }
    return e;
}

// the cloud tops' colour at unit point q of the giant's frame (turned with its day), radius rr m, cells `cell` m. The eddies are carried by
// the winds a ship there feels (engine deep.rs): along the bands, each at its own speed, round the great storm and past it on either
// side. Carried for ever they would be drawn out to threads, so there are two sets, each carried for `GI_CARRY` s and made anew
// while the other is at its strongest
const GI_CARRY: f32 = 240.0;
fn gi_bands(i: u32, q: vec3f, rr: f32, cell: f32) -> vec3f {
    let last = u32(g.giants[i].look.y) - 1u;
    let n_bands = f32(last + 1u);
    let wind = g.giants[i].wind;
    let u = normalize((floor(q * rr / cell) + 0.5) * cell);
    let lat = asin(clamp(u.z, -1.0, 1.0));
    let lon = atan2(u.y, u.x);
    // near the great storm: `s` in its own half sizes, and the latitude the bands have there, parted round it
    let storm = g.giants[i].storm;
    var s = vec2f(1e3, 0.0);
    var way = lat;
    if (storm.z > 0.0) {
        s = gi_oval(lon, lat, storm.xy, storm.zw);
        way = storm.y + (lat - storm.y) * (1.0 - smoothstep(4.5, 1.0, s.x) / max(s.x * s.x, 1.0));
    }
    // (the storm's own noise goes over into the bands' in its collar)
    let outer = smoothstep(1.05, 1.35, s.x);
    let here = (sin(way) + 1.0) * 0.5 * n_bands;
    let east = gi_wind(i, here, last) / (rr * max(cos(way), 0.15));
    // (the storm's wind as engine `Deep::wind` has it: fastest at its rim, still in its eye)
    let round = g.giants[i].collar.w / (rr * sqrt(storm.z * storm.w) + 1.0) * s.x * exp(1.0 - s.x * s.x);
    var e = vec3f(0.0);
    var sum = 0.0;
    for (var j = 0; j < 2; j++) {
        let clock = g.giants[i].eye.w + 0.5 * f32(j);
        let since = (fract(clock) - 0.5) * GI_CARRY;
        let full = 1.0 - abs(2.0 * fract(clock) - 1.0);
        // (the clock starts again at 256, for both sets at once)
        let made = (floor(clock) % 256.0) * vec3f(0.37, 0.61, 0.23) + f32(j) * 0.29;
        if (outer > 0.0) {
            // (threads along the wind: five times as long as they are wide)
            let to = lon - east * since;
            let p = vec3f(cos(to) * cos(way), sin(to) * cos(way), sin(way) * 5.0) * 1.1;
            e += full * outer * gi_eddies(p + made, cell / rr);
        }
        if (outer < 1.0) {
            let to = s.y - round * since;
            e += full * (1.0 - outer) * gi_eddies(vec3f(cos(to) * 0.16, sin(to) * 0.16, s.x * 0.55) + made, cell / rr);
        }
        sum += full * full;
    }
    e /= sqrt(sum * (outer * outer + (1.0 - outer) * (1.0 - outer)));
    // (past the storm's west side its wake: the air it threw up)
    let behind = vec2f((fract((storm.x - lon) / 6.2831853 + 0.5) - 0.5) * 6.2831853 / max(storm.z, 0.01) - 2.6, (lat - storm.y) / max(storm.w, 0.01) - 0.9);
    let wake = select(0.0, exp(-behind.x * behind.x / 2.2 - behind.y * behind.y / 0.5), storm.z > 0.0);
    let torn = wind.x * (1.0 + 1.2 * wake);
    let shade = wind.y * (1.0 + 0.8 * wake);
    // the bands, even in the sine of latitude (wide at the equator, narrow to the poles), their edges torn
    let y = clamp((sin(way) + (0.085 * e.x + 0.02 * e.y) * torn + 1.0) * 0.5 * n_bands, 0.0, f32(last) + 0.999);
    let k = u32(floor(y));
    let next = g.giants[i].bands[min(k + 1u, last)].rgb;
    let edge = smoothstep(0.6, 1.0, fract(y));
    var col = mix(g.giants[i].bands[k].rgb, next, edge);
    // the jet round the north pole at 78 degrees, a polygon (Saturn's hexagon): a dark eye in a darker cap in a pale rim
    if (wind.z > 0.0 && lat > 1.15) {
        let side = 6.2831853 / wind.z;
        let around = (fract(lon / side) - 0.5) * side;
        let e6 = (1.5707963 - lat) * cos(around) / cos(0.5 * side) / 0.21 + 0.25 * e.x * wind.x;
        col *= mix(1.0, 0.72, smoothstep(1.02, 0.94, e6)) * mix(1.0, 0.55, smoothstep(0.16, 0.08, e6));
        col = mix(col, vec3f(0.95, 0.90, 0.76), 0.45 * smoothstep(0.10, 0.03, abs(e6 - 1.05)));
    }
    // streaks of the next band's colour drawn into each one
    col = mix(col, mix(next, g.giants[i].bands[min(k + 2u, last)].rgb, edge), smoothstep(0.02, 0.42, e.y) * 0.5 * shade);
    // the great storm in a pale collar: arms wound inward, turning with its wind, to a darker eye
    if (s.x < 1.7) {
        let arm = smoothstep(0.15, 0.85, 0.5 + 0.5 * sin(s.x * 13.0 + (s.y - g.giants[i].arms.w) * 2.0 + e.x * 3.5 + e.y * 2.0));
        var inner = mix(g.giants[i].eye.rgb, g.giants[i].arms.rgb, clamp(arm * 0.85 + e.y * 0.6, 0.0, 1.0));
        inner *= mix(0.62, 1.0, smoothstep(0.05, 0.45, s.x)) * (1.0 + 0.45 * e.z * smoothstep(1.1, 0.7, s.x));
        let rim = s.x + e.x * 0.16;
        col = mix(col, g.giants[i].collar.rgb * (1.0 + 0.3 * e.y), smoothstep(1.55, 1.16, rim) * 0.9);
        col = mix(col, inner, smoothstep(1.06, 0.93, rim));
    }
    // a string of white ovals at its row's latitude, carried by the wind there
    let ol = g.giants[i].look.w;
    if (ol < 8.0) {
        let gap = 6.2831853 / 9.0;
        let to = lon - wind.w;
        let wl = floor(to / gap);
        let w = gi_oval(to, lat, vec2f((wl + 0.5) * gap, ol), vec2f(0.05, 0.03));
        let on = step(0.5, hash4(vec3i((i32(wl) + 18) % 9, 17, 5)).x);
        col = mix(col, vec3f(0.96, 0.94, 0.90) * (0.86 + 0.14 * smoothstep(0.2, 0.6, w.x)), smoothstep(1.0, 0.75, w.x + e.x * 0.25) * on);
    }
    // the eddies' light and shade
    return max(col * (1.0 + (0.38 * e.y + 0.24 * e.z) * shade), vec3f(0.0));
}

// what a pixel shows of a giant and its rings: their light, how much of what is behind they hide, how far off the nearer is
// (`before`: how much of its rings stands nearer than its air)
struct GiantSeen { l: vec3f, a: f32, t: f32, before: f32 };

// one number a ringlet's place, and those numbers as an uneven line: level with short slopes between, as ringlets lie
fn rg_hash(i: i32, k: u32) -> f32 {
    var h = (bitcast<u32>(i) * 2654435761u) ^ (k * 2246822519u + 374761393u);
    h = (h ^ (h >> 15u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777215.0;
}
fn rg_line(x: f32, k: u32) -> f32 {
    let i = i32(floor(x));
    return mix(rg_hash(i, k), rg_hash(i + 1, k), smoothstep(0.2, 0.8, fract(x)));
}
// and over a plane, smooth
fn rg_plane(p: vec2f, k: u32) -> f32 {
    let i = vec2i(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = bitcast<u32>(i.y) * 3266489917u + k;
    let b = bitcast<u32>(i.y + 1) * 3266489917u + k;
    return mix(mix(rg_hash(i.x, a), rg_hash(i.x + 1, a), u.x), mix(rg_hash(i.x, b), rg_hash(i.x + 1, b), u.x), u.y);
}
// the same round a circle of `n` places, `a` its turns
fn rg_round(a: f32, n: i32, k: u32) -> f32 {
    let x = fract(a) * f32(n);
    let i = i32(floor(x)) % n;
    return mix(rg_hash(i, k), rg_hash((i + 1) % n, k), smoothstep(0.0, 1.0, fract(x)));
}

// what a ring is made of at one place: its colour, its optical depth straight through, how much of that is fine dust, and which ring it is
struct RingAt { col: vec3f, tau: f32, dust: f32, k: u32 };

// the flat rings of giant i at `r` radii of it and `turns` round it, even over `w` radii (a pixel's width there)
fn ring_at(i: u32, r: f32, turns: f32, w: f32) -> RingAt {
    let n = u32(g.giants[i].look.z);
    var col = vec3f(0.0);
    var sum = 0.0;
    var dust = 0.0;
    var which = 0u;
    // (the thick clouds stand first in the list: `gi_dust`)
    for (var k = u32(g.giants[i].pole.w); k < n; k++) {
        let e = g.giants[i].rings[k];
        let more = g.giants[i].ring_more[k];
        let wide = e.y - e.x;
        // (a clumped one wanders past its edges)
        let reach = 0.5 * w + 0.175 * more.y * wide;
        if (r + reach <= e.x || r - reach >= e.y) { continue; }
        let c = g.giants[i].ring_col[k];
        var tau = e.z;
        var at = r;
        // clumps along it, going round with it, each a little out of line
        if (more.y > 0.0) {
            let a = turns - more.w;
            let m = rg_round(a, 37, k + 40u);
            tau *= mix(1.0, 0.12 + 3.6 * m * m * m, more.y);
            at += more.y * 0.35 * wide * (rg_round(a, 61, k + 60u) - 0.5) * clamp(wide / w, 0.0, 1.0);
        }
        // how much of the pixel's width lies in it: a ring thinner than a pixel is a faint line, not a flicker
        var cov = clamp((min(at + 0.5 * w, e.y) - max(at - 0.5 * w, e.x)) / w, 0.0, 1.0);
        // (dust has no edge: it thins out to either side)
        let x = clamp((at - e.x) / wide * 2.0 - 1.0, -1.0, 1.0);
        cov *= mix(1.0, 1.875 * (1.0 - x * x) * (1.0 - x * x), c.w * clamp(1.0 - w / wide, 0.0, 1.0));
        if (cov <= 0.0) { continue; }
        var shade = vec3f(1.0);
        if (e.w > 0.0) {
            // ringlets in ringlets, each size left out before it is finer than the pixels
            var f = 11.0;
            var amp = 0.42;
            var v = 0.0;
            for (var o = 0u; o < 10u; o++) {
                let seen = 1.0 - smoothstep(0.3, 0.7, f * w);
                if (seen <= 0.0) { break; }
                v += seen * amp * (rg_line(r * f, k * 16u + o) * 2.0 - 1.0);
                f *= 2.17;
                amp *= 0.8;
            }
            v *= e.w;
            // (a thick ring hides as much either way: its ringlets show by their own light too)
            tau *= exp(1.9 * v);
            // where the ice lies thick it is clean and warm, where thin grey with soot
            let warm = rg_line(r * 23.0, k * 16u + 11u) - 0.5;
            shade = clamp(0.88 + 1.05 * v, 0.28, 1.45) * mix(vec3f(0.90, 0.96, 1.04), vec3f(1.05, 0.99, 0.91), clamp(0.5 + 0.7 * v + 0.5 * warm, 0.0, 1.0));
        }
        let here = tau * cov;
        col += c.rgb * shade * here;
        dust += c.w * here;
        sum += here;
        which = k;
    }
    if (sum <= 0.0) { return RingAt(vec3f(0.0), 0.0, 0.0, 0u); }
    return RingAt(col / sum, sum, dust / sum, which);
}

// how much of the sun's light comes past the planet to `q` (radii, in its frame): none in its shadow, whose edge is red with its air
fn ring_sun(q: vec3f, s: vec3f) -> vec3f {
    let along = dot(q, s);
    if (along >= 0.0) { return vec3f(1.0); }
    let e = length(q - s * along);
    return smoothstep(vec3f(0.985, 0.988, 0.991), vec3f(1.012, 1.017, 1.022), vec3f(e));
}

// how strongly fine dust throws light on at `c`, the cosine between the look and the sun: 1 straight before the sun, next to nothing beside it
fn dust_glow(c: f32) -> f32 {
    let x = 0.0784 / (1.5184 - 1.44 * c);
    return x * sqrt(x) * 0.8 + 0.2 * pow(max(0.5 + 0.5 * c, 0.0), 6.0) * 0.25;
}

// what a ring's ice looks like from near: lumps of it, then single cells (`ring_near`): x how full, y its light, z a flash of the sun
// off a face that turns by. `at` its place in metres from the middle, `foot` a pixel's width on it, m
fn ring_near(i: u32, r: f32, turns: f32, rr: f32, foot: f32, tau: f32) -> vec3f {
    let R = r * rr;
    let go = g.giants[i].ring_go;
    // (turns a second here: the nearer to the planet the faster, and each lane slides past the next)
    let rate = go.x / (r * sqrt(r));
    var out = vec3f(tau, 1.0, 0.0);
    // lumps some hundred metres long, drawn out by that sliding: they gather and go in a minute, two sets by turns
    let lumps = 1.0 - smoothstep(20.0, 90.0, foot);
    if (lumps > 0.0) {
        var v = 0.0;
        for (var j = 0; j < 2; j++) {
            let clock = go.y / 128.0 + 0.5 * f32(j);
            let full = 1.0 - abs(2.0 * fract(clock) - 1.0);
            let along = fract(turns - rate * (fract(clock) - 0.5) * 128.0) * 6.2831853 * R;
            let p = vec2f(R / 26.0 + along / 190.0, along / 120.0);
            // (nothing where the circle closes: the lumps do not meet there)
            let shut = min(along, 6.2831853 * R - along);
            v += full * smoothstep(0.0, 400.0, shut) * (rg_plane(p, 200u + u32(floor(clock)) % 32u) * 0.65 + rg_plane(p * 3.7, 300u + u32(j)) * 0.35 - 0.5);
        }
        out.x *= exp(lumps * 1.7 * v);
        out.y *= 1.0 + lumps * 0.7 * v;
    }
    // cells of a metre or more, about two pixels wide, in lanes that go round at their own rate: near by a few are full and the rest empty
    let level = max(log2(max(foot * 2.0, 1e-3)), 0.0);
    if (level < 7.0) {
        let cell = exp2(floor(level));
        let lane = floor(R / cell);
        let n = floor(6.2831853 * lane);
        let mine = rate * inverseSqrt(pow((lane + 0.5) * cell / R, 3.0));
        let slot = fract(turns - fract(mine * go.y)) * n;
        let h = hash4(vec3i(i32(lane), i32(floor(slot)), i32(cell)));
        let near = 1.0 - smoothstep(1.0, 4.5, level);
        // (a round one somewhere in its cell, over what is too fine to see)
        let off = length(vec2f(fract(R / cell), fract(slot)) - 0.5 - (h.wy - 0.5) * 0.7);
        let soft = 0.7 * foot / cell;
        let one = 1.0 - smoothstep(-soft, soft, off - 0.12 - 0.25 * h.z);
        out.x = mix(out.x, 0.35 * out.x + 5.0 * one * step(h.x, 0.6 * (1.0 - exp(-1.6 * out.x))), near);
        out.y *= 1.0 + 0.9 * (h.y - 0.5) * (1.0 - smoothstep(3.0, 7.0, level));
        // a face of ice in some, turning over: it flashes as it meets the sun
        let turn = sin(h.w * 6.2831853 + go.y * (0.4 + h.y));
        out.z = step(0.988, h.z) * pow(max(turn, 0.0), 24.0) * (1.0 - smoothstep(5.0, 7.0, level));
    }
    return out;
}

// dark fingers of dust over a thick ring, carried round with the planet's field: strongest as they come out of its shadow, gone by noon
fn ring_spokes(i: u32, k: u32, r: f32, turns: f32, q: vec3f, s: vec3f) -> f32 {
    let e = g.giants[i].rings[k];
    let x = (r - e.x) / (e.y - e.x);
    if (x <= 0.0 || x >= 1.0) { return 0.0; }
    let a = turns - g.giants[i].at.y / 6.2831853 + 0.012 * (x - 0.5) * (rg_round(turns, 9, 71u) - 0.3);
    let one = rg_round(a, 131, 70u) * (0.55 + 0.45 * rg_round(a, 17, 72u));
    let long = smoothstep(0.12, 0.35, x) * (1.0 - smoothstep(0.55, 0.95, x + 0.3 * (rg_round(a, 47, 73u) - 0.5)));
    // (the ring goes round against the clock: the side of the shadow it comes out on, from there to under the sun)
    let to = normalize(q.xy);
    let sun = normalize(s.xy + vec2f(1e-6, 0.0));
    let dawn = smoothstep(0.05, -0.3, sun.x * to.y - sun.y * to.x) * smoothstep(0.95, -0.2, dot(to, sun));
    return smoothstep(0.48, 0.85, one) * long * dawn;
}

// giant i's flat rings along d, from `o` (the camera from its middle) in its own frame, radii `rr` m: seen from their lit side what they
// scatter back, from the dark one what comes through them, so there a thick ring is dark and a thin one glows
fn gi_rings(i: u32, o: vec3f, d: vec3f, s: vec3f, rr: f32, px: f32) -> GiantSeen {
    var out = GiantSeen(vec3f(0.0), 0.0, 1e30, 0.0);
    let t = -o.z / select(d.z, 1e-7, abs(d.z) < 1e-7);
    if (t <= 0.0) { return out; }
    let p = o + d * t;
    let r = length(p.xy) / rr;
    let far = g.giants[i].ring_go.w;
    let mu = max(abs(d.z), 0.002);
    // a pixel's width over them: along the view longer by how flat it falls, seen across a lane or along it
    let across = abs(dot(p.xy, d.xy)) / max(r * rr * length(d.xy), 1e-6);
    let foot = t * px;
    let w = max(foot * mix(1.0, 1.0 / mu, across) / rr, 1e-6);
    if (r > far * 1.005 + w || r < 1.0) { return out; }
    let turns = atan2(p.y, p.x) / 6.2831853;
    let e = ring_at(i, r, turns, w);
    if (e.tau <= 0.0) { return out; }
    var tau = e.tau;
    var col = e.col;
    var flash = 0.0;
    let ice = 1.0 - e.dust;
    // (a pixel lies long over them when they are seen flat: what would be finer than it is left out)
    let wide = foot / sqrt(mu);
    if (ice > 0.0 && wide < 90.0) {
        let near = ring_near(i, r, turns, rr, wide, tau);
        tau = mix(tau, near.x, ice);
        col *= mix(1.0, near.y, ice);
        flash = near.z * ice;
    }
    // where one stands there is no sheet: the rocks themselves are there (engine ringrocks.rs); dust stays
    let there = mix(1.0, smoothstep(40.0, 300.0, t), ice);
    let q = p / rr;
    // (the sun held 15 degrees over them at least: at a planet's equinox the real ones go dark, for years)
    let mu0 = max(abs(s.z), 0.26);
    // (at the equinox itself the light slides along them: both faces have half of it, and neither goes out at once)
    let lit_side = smoothstep(-0.03, 0.03, s.z * sign(o.z));
    let a = 1.0 - exp(-tau / mu);
    let back = mu0 / (mu + mu0) * (1.0 - exp(-tau * (1.0 / mu + 1.0 / mu0)));
    // (seen as slantwise as the sun falls: the limit of the same)
    let same = abs(mu0 - mu) < 0.004;
    let through = select(mu0 / select(mu0 - mu, 1.0, same) * (exp(-tau / mu0) - exp(-tau / mu)), tau / mu0 * exp(-tau / mu0), same);
    let c = dot(d, s);
    // straight away from the sun every grain hides its own shadow: a bright spot that goes along with the one who looks
    let away = acos(clamp(-c, -1.0, 1.0));
    let spot = 1.0 + 0.55 * exp(-away * 22.0) + 0.25 * exp(-away * 3.5);
    // (a little gets through even the thickest, from grain to grain)
    var l = vec3f(mix(1.5 * through + 0.06 * a, 1.5 * back * spot + a * flash * 4.0, lit_side));
    l += a * exp(-tau * 6.0) * 1.6 * dust_glow(c);
    // the fingers of dust: dark against the ice, bright before the sun
    let much = g.giants[i].ring_more[e.k].z;
    if (much > 0.0) {
        let sp = much * ring_spokes(i, e.k, r, turns, q, s);
        l = l * (1.0 - 0.42 * sp * smoothstep(0.5, -0.3, c)) + sp * 0.5 * dust_glow(c);
    }
    l = mix(l, vec3f(a * (0.5 + 14.0 * dust_glow(c))), e.dust);
    // the planet's shadow over them; its own night side shines on them a little
    l *= 0.012 + 0.988 * ring_sun(q, s);
    out.l = col * l * g.sun_col.rgb * there;
    out.a = a * there;
    out.t = t;
    return out;
}

// the light of giant i's thick clouds of dust along d, as `gi_rings` has it, up to `far` m: marched, for one may stand in them. They hide nothing
fn gi_dust(i: u32, o: vec3f, d: vec3f, s: vec3f, rr: f32, px: f32, far: f32) -> vec3f {
    var l = vec3f(0.0);
    // (the steps begin a part of one further on from pixel to pixel, else they show as stripes)
    let at = vec3i(floor(d / px));
    let off = rg_hash(at.x + at.y * 4096, bitcast<u32>(at.z));
    for (var k = 0u; k < u32(g.giants[i].pole.w); k++) {
        let thick = g.giants[i].ring_more[k].x;
        let e = g.giants[i].rings[k];
        // where the way is in its slab and within its edge, in radii
        let q0 = o / rr;
        let dz = select(d.z, 1e-5, abs(d.z) < 1e-5);
        let za = (-2.2 * thick - q0.z) / dz;
        let zb = (2.2 * thick - q0.z) / dz;
        let aa = max(dot(d.xy, d.xy), 1e-8);
        let bb = dot(q0.xy, d.xy);
        let h = bb * bb - aa * (dot(q0.xy, q0.xy) - e.y * e.y);
        if (h <= 0.0) { continue; }
        let t0 = max(max(min(za, zb), (-bb - sqrt(h)) / aa), 0.0);
        let t1 = min(min(max(za, zb), (-bb + sqrt(h)) / aa), far / rr);
        if (t1 <= t0) { continue; }
        let step = (t1 - t0) / 8.0;
        var sum = vec3f(0.0);
        for (var n = 0; n < 8; n++) {
            let q = q0 + d * (t0 + (f32(n) + off) * step);
            let x = clamp((length(q.xy) - e.x) / (e.y - e.x) * 2.0 - 1.0, -1.0, 1.0);
            let z = q.z / thick;
            sum += exp(-z * z) * (1.0 - x * x) * (1.0 - x * x) * ring_sun(q, s);
        }
        l += g.giants[i].ring_col[k].rgb * sum * step * e.z / (1.77 * thick) * 1.875;
    }
    return l * (0.5 + 14.0 * dust_glow(dot(d, s))) * g.sun_col.rgb;
}

// giant i along d (`g.giants`): its cloud tops and its rings, the nearer over the other
fn giant(i: u32, d: vec3f, px: f32) -> GiantSeen {
    let at = g.giants[i].at;
    let gb = g.bodies[u32(at.x)];
    let c = gb.ctr.xyz;
    let rr = gb.ctr.w;
    // into its frame (the rotation's columns are its axes in the camera's); its rings lie round its equator
    let m = mat3x3f(gb.rot0.xyz, gb.rot1.xyz, gb.rot2.xyz);
    var ring = GiantSeen(vec3f(0.0), 0.0, 1e30, 0.0);
    // (in its clouds there is no disc: what is round the camera is drawn there, not in the sky)
    if (dot(c, c) <= rr * rr) { return ring; }
    let ringed = g.giants[i].look.z > 0.0;
    var dust = vec3f(0.0);
    let ls0 = normalize(g.sun_pos.xyz - c);
    if (ringed) {
        ring = gi_rings(i, -c * m, d * m, ls0 * m, rr, px);
    }
    let b = dot(d, c);
    let x = cross(d, c);
    let h2 = dot(x, x);
    if (ringed) {
        let ends = select(1e30, b - sqrt(max(rr * rr - h2, 0.0)), b > 0.0 && h2 < rr * rr);
        dust = gi_dust(i, -c * m, d * m, ls0 * m, rr, px, ends) * at.z;
        ring.a *= at.z;
        ring.l *= at.z;
        if (ring.t < b - sqrt(max(rr * rr - h2, 0.0))) { ring.before = ring.a; }
    }
    // (the dust hides nothing: its light goes over whatever is there)
    let alone = GiantSeen(ring.l + dust, ring.a, ring.t, ring.before);
    if (b <= 0.0) { return alone; }
    // the limb smoothed over a pixel, the disc faded in from its point (`disc_share`)
    let cov = clamp(0.5 - (sqrt(h2) - rr) / (b * px), 0.0, 1.0) * at.z;
    if (cov <= 0.0) { return alone; }
    let t = b - sqrt(max(rr * rr - h2, 0.0));
    let p = d * t - c;
    let n = normalize(p);
    let qb = n * m;
    // then turned with its day about +z
    let cs = cos(at.y);
    let sn = sin(at.y);
    let q = vec3f(qb.x * cs + qb.y * sn, -qb.x * sn + qb.y * cs, qb.z);
    // a pixel's width on the cloud tops, longer where they are seen slant
    let v = max(dot(n, -d), 0.0);
    let foot = t * px / max(v, 0.08);
    let cell = exp2(max(ceil(log2(foot)), 0.0));
    let alb = gi_bands(i, q, rr, cell);
    // the sun from that point; a soft terminator (a deep air scatters past it) and a darker limb
    let ls = normalize(g.sun_pos.xyz - (c + p));
    let mu = dot(n, ls);
    var lit = smoothstep(-0.12, 0.2, mu) * (0.2 + 0.8 * max(mu, 0.0));
    let limb = 0.3 + 0.7 * pow(v, 0.45);
    // the rings' shadow on it
    if (ringed && lit > 0.0) {
        let lb = ls * m;
        let tall = select(lb.z, 1e-4, abs(lb.z) < 1e-4);
        let up = -qb.z / tall;
        // how much of the rings' width one pixel takes in: with the sun almost in their plane all of it falls in a line thinner
        // than a pixel, and read at one place it was a row of black dots along the equator
        let over = max(foot / rr * max(length(lb.xy) / abs(tall), 1.0), 0.002);
        if (up > -0.5 * over) {
            let h = qb.xy + lb.xy * up;
            // (past half a radius it is a line, as dark as its share of the pixel)
            let thin = max(over * 2.0, 1.0);
            let tau = ring_at(i, length(h), atan2(h.y, h.x) / 6.2831853, over).tau;
            lit *= 1.0 - 0.90 * (1.0 - exp(-tau * thin / max(abs(lb.z), 0.1))) / thin;
        }
    }
    // the sunlit face of its rings lights its night from over the equator, on the sun's side of them
    if (ringed) {
        let side = qb.z * smoothstep(-0.03, 0.03, dot(m[2], ls0) * sign(qb.z)) * sign(qb.z);
        lit += g.giants[i].ring_go.z * smoothstep(0.0, 0.25, side) * (1.0 - smoothstep(0.3, 0.95, side)) * smoothstep(0.1, -0.2, mu) * (0.4 + 0.6 * smoothstep(-1.0, -0.2, mu));
    }
    var col = alb * lit * limb * g.sun_col.rgb * 1.9;
    // the aurora: a ring round either magnetic pole at the oval's colatitude, on the night side
    let glow = g.giants[i].look.x;
    if (glow > 0.0) {
        let al = acos(min(abs(dot(qb, g.giants[i].pole.xyz)), 1.0));
        let oval = exp(-pow((al - at.w) / 0.02, 2.0)) * (0.6 + 0.4 * vnoise(qb * 40.0));
        col += g.giants[i].glow.rgb * oval * glow * 0.25 * (1.0 - smoothstep(-0.1, 0.05, mu));
    }
    if (ring.t < t) { return GiantSeen(dust + ring.l + col * cov * (1.0 - ring.a), 1.0 - (1.0 - ring.a) * (1.0 - cov), ring.t, ring.before); }
    return GiantSeen(dust + col * cov + ring.l * (1.0 - cov), 1.0 - (1.0 - ring.a) * (1.0 - cov), t, ring.before);
}

// ---- effects (ADR 0031, crates/client/src/fx.rs) ----
// One instanced draw into the G-buffer: 36 vertices a particle, a cube (debris, or a whole cell) or a square
// facing the camera (its last 30 vertices folded away). Lit by `light()` as the terrain is, so the sun, its
// shadows and the lamps fall on them, and the bounce light after the G-buffer. The billows of gas are not in that draw:
// `vs_puff`, over the finished frame. None is in the traced scene, so they cast no shadow. p: in its body's frame from the centre; info = block | look << 12 (0
// debris, 1 square, 2 block, 3 crack: a dig's cracks over a real cell, angle its share done, ADR 0034); a, b: a
// debris' texel seed, a square's colour (b, rgba8), a cell's columns (a = i | j << 15) and layer | face << 16 (b).
// body: its body's GPU slot (fx.rs `slot_word`, ADR 0359), NO_BODY for a body without one, whose particles and
// models are culled. (p in three floats, not a vec3f: nine words, a stride of 36 as fx.rs `FxGpu`.)
struct FxP { p: array<f32, 3>, size: f32, info: u32, angle: f32, a: u32, b: u32, body: u32 };
const NO_BODY: u32 = 0xffffffffu;
fn fx_p(q: FxP) -> vec3f { return vec3f(q.p[0], q.p[1], q.p[2]); }
// a particle's look in its info (fx.rs `look_bits`)
fn fx_look(info: u32) -> u32 { return (info >> 12u) & 3u; }
@group(0) @binding(10) var<storage, read> fxp: array<FxP>;

struct FxOut {
    // invariant: the models' depth and lit passes meet with Equal
    @builtin(position) @invariant clip: vec4f,
    @location(0) rel: vec3f,
    @location(1) normal: vec3f,
    @location(2) uvw: vec3f, // in the cube, 0..1 a side
    @location(3) @interpolate(flat) info: u32, // as FxP's
    @location(7) @interpolate(flat) dir: u32, // the cube's face
    @location(4) @interpolate(flat) a: u32,
    @location(5) @interpolate(flat) b: u32,
    @location(6) @interpolate(flat) k: f32, // a crack's share done
    @location(8) @interpolate(flat) body: u32, // its body's slot, as FxP's
};

// corner k (0..5) of face `dir` (axis dir / 2, negative when odd) of the unit cube, 0..1: CCW from outside,
// in quad_corner's order
fn cube_corner(dir: u32, k: u32) -> vec3f {
    var cu = array<f32, 6>(0., 1., 1., 0., 1., 0.);
    var cv = array<f32, 6>(0., 0., 1., 0., 1., 1.);
    var du = cu[k];
    var dv = cv[k];
    if ((dir & 1u) == 1u) { du = cv[k]; dv = cu[k]; }
    let a = dir / 2u;
    let side = select(1.0, 0.0, (dir & 1u) == 1u);
    return axis(a) * side + axis((a + 1u) % 3u) * du + axis((a + 2u) % 3u) * dv;
}

fn fx_hash(x: u32) -> u32 {
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return (h >> 22u) ^ h;
}

// the rotation by an angle (cos cs, sin sn) about unit axis ax
fn turn_about(ax: vec3f, cs: f32, sn: f32) -> mat3x3f {
    let t = 1.0 - cs;
    return mat3x3f(
        vec3f(t * ax.x * ax.x + cs, t * ax.x * ax.y + sn * ax.z, t * ax.x * ax.z - sn * ax.y),
        vec3f(t * ax.x * ax.y - sn * ax.z, t * ax.y * ax.y + cs, t * ax.y * ax.z + sn * ax.x),
        vec3f(t * ax.x * ax.z + sn * ax.y, t * ax.y * ax.z - sn * ax.x, t * ax.z * ax.z + cs),
    );
}

@vertex
fn vs_fx(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> FxOut {
    let q = fxp[ii];
    let qp = fx_p(q);
    let look = fx_look(q.info);
    let face = (q.info >> 16u) & 3u;
    let bi = q.body;
    // (clamped: a culled one's NO_BODY is read before it returns)
    let b = g.bodies[min(bi, MAX_BODIES - 1u)];
    let dir = vi / 6u;
    let k = vi % 6u;
    var o: FxOut;
    // (a billow is `vs_puff`'s)
    if (bi == NO_BODY) {
        o.clip = vec4f(0.0, 0.0, -1.0, 1.0);
        return o;
    }
    o.info = q.info;
    o.body = bi;
    o.dir = dir;
    o.a = q.a;
    o.b = q.b;
    o.k = q.angle;
    var pb: vec3f; // in the body's frame from its centre
    var nb: vec3f;
    if (look >= 2u) {
        // a whole cell, scaled about its middle, its corners from the grid as `vs` places the terrain's
        let cell = vec3f(f32(q.a & 0x7fffu), f32((q.a >> 15u) & 0x7fffu), f32(q.b & 0xffffu));
        let c = cube_corner(dir, k);
        // a loose block gliding into its cell (bit 19, ADR 0101): `p` is its offset in cells
        // a slab (snow, ice or rock in eighths, ADR 0189): a moved block cell whose `angle` is its height
        let moved = ((q.info >> 19u) & 1u) == 1u;
        let hz = select(1.0, q.angle, moved && look == 2u && q.angle > 0.0);
        let gp = cell + 0.5 + (c - 0.5) * q.size * vec3f(1.0, 1.0, hz) + select(vec3f(0.0), qp, moved);
        let f = frame_at(q.b >> 16u, b, gp.x, gp.y);
        pb = f.up * (b.r0 * exp(gp.z * b.lnq));
        let a = dir / 2u;
        nb = f.up;
        if (a == 0u) { nb = f.si; }
        if (a == 1u) { nb = f.sj; }
        if ((dir & 1u) == 1u) { nb = -nb; }
        o.uvw = c;
    } else if (look == 1u && face != 2u) {
        // a square facing the camera: corners along the camera's right and the body's up there, turned by
        // `angle`; along its flight (face 1, ADR 0050): its long side along the flight seen from the camera,
        // `angle` metres longer, trailing behind it
        if (dir > 0u) {
            o.clip = vec4f(0.0, 0.0, -1.0, 1.0);
            return o;
        }
        let rel = brot(b, (qp - b.cam_hi) - b.cam_lo);
        let fwd = normalize(rel);
        var along = brot(b, normalize(qp));
        if (face == 1u) {
            along = brot(b, vec3f(f32(q.a & 1023u), f32((q.a >> 10u) & 1023u), f32((q.a >> 20u) & 1023u)) / 511.5 - 1.0);
        }
        var right = cross(fwd, along);
        if (dot(right, right) < 1e-6) { right = cross(fwd, vec3f(0.0, 0.0, 1.0)); }
        right = normalize(right);
        let up = cross(right, fwd);
        var cx = array<f32, 6>(-1., 1., 1., -1., 1., -1.);
        var cy = array<f32, 6>(-1., -1., 1., -1., 1., 1.);
        if (face == 1u) {
            o.rel = rel - up * (0.5 * q.angle) + right * (cx[k] * 0.5 * q.size) + up * (cy[k] * 0.5 * (q.size + q.angle));
        } else {
            let cs = cos(q.angle);
            let sn = sin(q.angle);
            o.rel = rel + (right * (cx[k] * cs - cy[k] * sn) + up * (cx[k] * sn + cy[k] * cs)) * (0.5 * q.size);
        }
        o.clip = g.view_proj * vec4f(o.rel, 1.0);
        o.normal = -fwd;
        o.uvw = vec3f(cx[k], cy[k], 0.0) * 0.5 + 0.5;
        return o;
    } else {
        // debris: a cube turned by `angle` about an axis of its own; a tumbling square (face 2) the same, a
        // tenth as thick (a rigid body's a whole cube: a flame's, rigid.rs `plume`)
        let h = fx_hash(q.a);
        var ax = normalize(vec3f(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u)) - 127.25);
        if (((q.info >> 14u) & 1u) == 1u) {
            // a block of a rigid body (ADR 0226, rigid.rs): turned by its body's turn, the axis packed in `a`
            ax = normalize(vec3f(f32(q.a & 1023u), f32((q.a >> 10u) & 1023u), f32((q.a >> 20u) & 1023u)) / 511.5 - 1.0);
        }
        let c = cube_corner(dir, k);
        let turn = turn_about(ax, cos(q.angle), sin(q.angle));
        pb = qp + turn * ((c - 0.5) * q.size * vec3f(1.0, 1.0, select(1.0, 0.1, look == 1u && ((q.info >> 14u) & 1u) == 0u)));
        nb = turn * (axis(dir / 2u) * select(1.0, -1.0, (dir & 1u) == 1u));
        o.uvw = c;
    }
    let rel = brot(b, (pb - b.cam_hi) - b.cam_lo);
    o.rel = rel;
    o.clip = g.view_proj * vec4f(rel, 1.0);
    if (look >= 2u) {
        // a whole cell over the real one (its mesh is late on purpose while it grows): a centimetre nearer in
        // depth only, so it wins over the terrain's faces where they meet; cracks two, over the very same faces
        let near = g.view_proj * vec4f(rel * max(1.0 - select(0.01, 0.02, look == 3u) / length(rel), 0.0), 1.0);
        o.clip.z = near.z / near.w * o.clip.w;
    }
    o.normal = brot(b, nb);
    return o;
}

// the block a particle shows (fx.rs `block_bits`): bits 0-7 and 20-23 of its info
fn fx_id(info: u32) -> u32 { return (info & 255u) | ((info >> 12u) & 0xf00u); }

// the sides a rigid body's block meets its own kind on, +x, -x, +y, -y, +z, -z (bit 15: its seed's top six bits tell them)
fn met_on(i: FxOut) -> u32 { return select(0u, i.b >> 26u, ((i.info >> 15u) & 1u) == 1u); }
// and those round the face drawn, as a quad's u-, u+, v-, v+
fn met_round(i: FxOut) -> u32 {
    let a = i.dir / 2u;
    let mu = (met_on(i) >> (2u * ((a + 1u) % 3u))) & 3u;
    let mv = (met_on(i) >> (2u * ((a + 2u) % 3u))) & 3u;
    return (mu >> 1u) | ((mu & 1u) << 1u) | ((mv >> 1u) << 2u) | ((mv & 1u) << 3u);
}

// whether this texel of a rigid body's glass is clear: all but a rim where the pane ends, and all of a face
// against the same glass.
// shortcut: no tint and no mirrored sky, which the land's glass has (`fs_glass`): a pass over the lit frame for bodies too, when that is missed
fn clear_glass(i: FxOut) -> bool {
    if (((met_on(i) >> i.dir) & 1u) == 1u) { return true; }
    let a = i.dir / 2u;
    let x = clamp(i32(floor(i.uvw[(a + 1u) % 3u] * 16.0)), 0, 15);
    let y = clamp(i32(floor(i.uvw[(a + 2u) % 3u] * 16.0)), 0, 15);
    let m = met_round(i);
    let rim = (x == 0 && (m & 1u) == 0u) || (x == 15 && (m & 2u) == 0u) || (y == 0 && (m & 4u) == 0u) || (y == 15 && (m & 8u) == 0u);
    return !rim;
}

// a particle's colour: a square's own; a cell's texels as `fs` has them; a debris cube's 2 x 2 texels a side
// from a place of its block picked by its seed
fn fx_colour(i: FxOut) -> vec3f {
    let look = fx_look(i.info);
    // its block as a quad carries one, for `texel`
    let mat = id_bits(fx_id(i.info));
    let dir = i.dir;
    let a = dir / 2u;
    let uv = vec2f(i.uvw[(a + 1u) % 3u], i.uvw[(a + 2u) % 3u]);
    let flat_t = (g.opt.x & 4u) != 0u;
    let sn = season(g.bodies[i.body], i.rel);
    if (look == 1u) {
        // a square's colour; a texture's (ADR 0050): its block's top face times it (a billboard's uv is uvw.xy)
        if (((i.info >> 18u) & 1u) == 1u) {
            let st = select(uv, i.uvw.xy, ((i.info >> 16u) & 3u) != 2u);
            return texel(mat, 4u, vec3i(0), select(st, vec2f(0.5), flat_t), 0.5, sn) * unpack4x8unorm(i.b).rgb;
        }
        return unpack4x8unorm(i.b).rgb;
    }
    if (look >= 2u) {
        let cell = vec3i(i32(i.a & 0x7fffu), i32((i.a >> 15u) & 0x7fffu), i32(i.b & 0xffffu)) + vec3i(i32(i.b >> 16u) * 977);
        return texel(mat, dir, cell, select(uv, vec2f(0.5), flat_t), i.uvw.z, sn);
    }
    if (((i.info >> 14u) & 1u) == 1u) {
        // a rigid body's block (ADR 0226): its block's whole texture, its seed the cell its variation is picked by
        let cell = vec3i(i32(i.b & 0x3ffu), i32((i.b >> 10u) & 0x3ffu), i32(i.b >> 20u));
        return texel(mat | (met_round(i) << 24u), dir, cell, select(uv, vec2f(0.5), flat_t), i.uvw.z, sn);
    }
    let h = fx_hash(i.a);
    let base = vec2f(f32(h % 14u), f32((h >> 4u) % 14u));
    // a third of a grass block's pieces show its top, the others its side, some with the fringe
    let d = select(0u, 4u, (h >> 8u) % 3u == 0u);
    let hgt = f32((h >> 12u) & 15u) / 16.0;
    let cell = vec3i(i32(h & 0xfffu), i32((h >> 12u) & 0xfffu), 7);
    return texel(mat, d, cell, select((base + floor(uv * 2.0) + 0.5) / TEXELS, vec2f(0.5), flat_t), hgt, sn);
}

fn fx_out(i: FxOut, col: vec3f, l: vec3f) -> GOut {
    let body = i.body;
    var o: GOut;
    o.gbuf = gb_pack(normalize(i.normal), length(i.rel));
    let look = fx_look(i.info);
    if (((looks[fx_id(i.info)].info >> 24u) & 1u) == 1u && (look == 0u || look == 2u)) {
        // a piece of a lamp shows its own light
        o.direct = vec4f(col * 1.15, 1.0);
        o.albedo = vec4f(0.0, 0.0, 0.0, gb_alpha(body));
        return o;
    }
    if (look == 0u && ((i.info >> 14u) & 1u) == 1u && (i.info >> 24u) != 0u) {
        // a hull's block the air has heated (entry.rs `ember`): red hot whatever it is made of, its pattern still in it
        let hot = f32(i.info >> 24u) / 32.0;
        o.direct = vec4f(col * l + vec3f(1.0, 0.16 + 0.05 * hot, 0.02) * hot * (0.55 + 0.9 * dot(col, vec3f(0.33))), 1.0);
        o.albedo = vec4f(col, gb_alpha(body));
        return o;
    }
    // a glowing particle (ADR 0050) adds its own light, glow = info >> 24 over 32
    o.direct = vec4f(col * (l + f32(i.info >> 24u) / 32.0), 1.0);
    o.albedo = vec4f(col, gb_alpha(body));
    return o;
}

// whether this texel of a face is cracked, a share k of the way through its dig (ADR 0034): rays from near the
// face's middle, more and longer in ten steps, each a texel wide and wandering a little, picked by the cell
// and the face so no two faces crack alike
fn cracked(i: FxOut) -> bool {
    let dir = i.dir;
    let a = dir / 2u;
    let t = floor(vec2f(i.uvw[(a + 1u) % 3u], i.uvw[(a + 2u) % 3u]) * TEXELS);
    let p = (t + 0.5) / TEXELS - 0.5;
    let stage = floor(clamp(i.k, 0.0, 1.0) * 10.0) / 10.0;
    if (stage <= 0.0) { return false; }
    let seed = fx_hash(i.a ^ fx_hash(i.b ^ (dir * 0x9e3779b9u)));
    let rays = 2u + u32(stage * 5.0);
    let r = length(p);
    let tw = 1.0 / TEXELS;
    for (var n = 0u; n < rays; n++) {
        let h = fx_hash(seed + n * 7919u);
        let reach = stage * (0.35 + f32(h & 255u) / 255.0 * 0.4);
        if (r > reach || r < tw * 0.5) { continue; }
        // wanders by a texel or so every two texels out
        let wander = (f32(fx_hash(h ^ u32(r * 8.0)) & 255u) / 255.0 - 0.5) * 0.5;
        let ang = f32((h >> 8u) & 1023u) / 1024.0 * 6.2831853 + wander;
        let d = abs(dot(p, vec2f(-sin(ang), cos(ang))));
        if (d < tw * 0.55 && dot(p, vec2f(cos(ang), sin(ang))) > 0.0) { return true; }
    }
    return false;
}

// lit as the terrain is: its own sun ray (and the lamps' and the moon's) for every pixel; one visibility per
// particle was 20 % cheaper and lost the lamps, the moon and the soft edge (prototypes/effects/)
@fragment
fn fs_fx(i: FxOut) -> GOut {
    let look = fx_look(i.info);
    if (look == 3u && !cracked(i)) { discard; }
    // (bit 15: in its place in a body; a block lying loose or on a belt stays the cube it was)
    if (look == 0u && ((i.info >> 14u) & 3u) == 3u && is_glass(fx_id(i.info)) && clear_glass(i)) { discard; }
    let l = light(i.rel, normalize(i.normal), i.body);
    // a crack shows the block's own texel, dark, as a gap in it
    return fx_out(i, fx_colour(i) * select(1.0, 0.3, look == 3u), l.l);
}

// ---- billows of gas: smoke, steam, ash, dust (ADR 0395, 0397) ----
// A billow is a ball of cubes as the clouds are (clouds.wgsl): the ray through a pixel walks the cubes of the ball,
// the clouds' own noise says which are filled, and the first it meets is a pane of even gas, seen through. Drawn over
// the finished frame, far to near (fx.rs `gas_last`).
// The shadows, the lamps and the sky's light are traced at the corners of its square and blended between: traced at each
// cube, the light through a tree's leaves made a speckle of it, and every billow behind another would trace its own. That
// is done once a billow (`cs_puff`), before any of them is drawn.

// a billow's light: at the four corners of its square the sun's that reaches it and the lamps', the moon's and the sky's;
// the light of the air before it, and what that air lets through; the same of the fog, nearer than all of that; how far its shadow reaches down the sun's light (0:
// none); 1 when it is in view, else all but the shadow is stale
struct PuffL { sun: array<vec4f, 4>, around: array<vec4f, 4>, air: vec3f, shade: f32, thru: vec3f, seen: u32, fog: vec4f };
@group(1) @binding(5) var<storage, read_write> puff_w: array<PuffL>;
@group(1) @binding(6) var<storage, read> puff_l: array<PuffL>;

// where a billow is: its middle from the camera, its radius (0: not drawn), and its cubes' axes, which stand level on the
// ground under it whichever way the camera looks
const PUFF_R: f32 = 0.625; // a billow's radius by its size
const PUFF_HULL: f32 = 1.65; // the farthest its cubes reach out, in radii
struct PuffAt { c: vec3f, r: f32, up: vec3f, side: vec3f };
fn puff_place(q: FxP) -> PuffAt {
    var o: PuffAt;
    if (q.body == NO_BODY) { return o; }
    let qp = fx_p(q);
    let b = g.bodies[min(q.body, MAX_BODIES - 1u)];
    o.c = brot(b, (qp - b.cam_hi) - b.cam_lo);
    // (never round the eye: it draws in as the eye comes into it)
    o.r = max(min(PUFF_R * q.size, length(o.c) / (1.1 * PUFF_HULL)), 0.0);
    let up = normalize(qp);
    o.up = brot(b, up);
    // (along the blocks' columns, so its cubes lie as they do)
    let gr = body_grid(b);
    let at = tx_grid_of(qp, gr);
    let i = tx_point(at.face, at.g + vec3f(1.0, 0.0, 0.0), gr) - tx_point(at.face, at.g, gr);
    o.side = brot(b, normalize(i - up * dot(i, up)));
    return o;
}

// The gas's cubes are the world's: a share of a block, the same for every billow there, so those that overlap fill the
// same cubes and a plume is blocks, not a blur. They stand still and the gas drifts through them, as the clouds' do.
// `w` a cube's sides by the radius, `at` the billow's middle in cubes (mod 64, for the numbers' sake), both along side, up
// and their cross: two to four cubes across a small billow, up to about ten across a large one (smaller ones as it draws in
// before the eye)
struct PuffGrid { w: vec3f, at: vec3f };
// how far out cubes of sides w reach, in radii (`puff_at`'s 0.84 and half a cube's diagonal)
fn puff_hull(w: vec3f) -> f32 { return min(0.84 + 0.5 * length(w), PUFF_HULL); }
fn puff_grid(q: FxP, r: f32) -> PuffGrid {
    let b = g.bodies[min(q.body, MAX_BODIES - 1u)];
    let qp = fx_p(q);
    let gr = body_grid(b);
    let at = tx_grid_of(qp, gr);
    let o = tx_point(at.face, at.g, gr);
    let i = tx_point(at.face, at.g + vec3f(1.0, 0.0, 0.0), gr) - o;
    let j = tx_point(at.face, at.g + vec3f(0.0, 1.0, 0.0), gr) - o;
    let l = length(qp) * (exp(gr.lnq) - 1.0);
    // (by each side: near the planet's corners the columns are narrow)
    let m = vec3f(length(i), l, length(j));
    let k = max(r / m, vec3f(1e-3));
    // (a small billow's are a share of a block, a large one's whole blocks, and more only where it is ten of them across; twenty
    // across one over 6 blocks in radius: an impact's were cubes of 100 m)
    let c = max(min(exp2(ceil(log2(k * 0.45))), vec3f(1.0)), exp2(ceil(log2(k * select(vec3f(0.15), vec3f(0.07), k > vec3f(6.0))))));
    // (the columns j run along the cross or against it, by the face)
    let way = sign(dot(j, cross(i, qp)));
    let n = vec3f(at.g.x, at.g.z, at.g.y * way) / c;
    return PuffGrid(m * c / r, n - 64.0 * floor(n / 64.0));
}
// the way from its middle to corner k of its square, which faces the eye (its half side 1)
fn puff_corner(o: PuffAt, k: u32) -> vec3f {
    let fwd = normalize(o.c);
    let right = normalize(cross(fwd, select(o.up, o.side, abs(dot(fwd, o.up)) > 0.9)));
    return right * select(-1.0, 1.0, (k & 1u) == 1u) + cross(right, fwd) * select(-1.0, 1.0, k >= 2u);
}
// half the side of the square through its middle that hides all of it
fn puff_half(o: PuffAt) -> f32 {
    let d = length(o.c);
    let r = PUFF_HULL * o.r;
    return r * d / sqrt(d * d - r * r);
}

// the light on billow `o` of body `body` round corner k: the mean of four places in the ball, of a far small one its
// middle's, and of a large one (a ship's exhaust, an impact's: 40 of them cost 1.3 ms at four)
fn puff_light(o: PuffAt, body: u32, k: u32, size: f32) -> array<vec3f, 2> {
    var out = array<vec3f, 2>(vec3f(0.0), vec3f(0.0));
    let d = length(o.c);
    let fore = cross(o.side, o.up);
    let way = puff_corner(o, k);
    let n = normalize(way - o.c / d);
    let places = select(1u, 4u, o.r > 0.006 * d && size < 5.0);
    // (gas on the ground: the places are seen from over its middle, and one the ground hides is taken there)
    let top = o.c + o.up * (0.3 * o.r);
    one_ray = true;
    for (var i = 0u; i < places; i++) {
        let s = vec3f(select(-1.0, 1.0, (i & 1u) == 1u), select(-1.0, 1.0, (i & 2u) == 2u), select(-1.0, 1.0, i == 1u || i == 2u));
        var p = top;
        if (places > 1u) {
            let to = o.c + (way + o.side * s.x + o.up * s.y + fore * s.z) * (0.25 * o.r) - top;
            let len = length(to);
            if (len > 1e-4 && ray(top, to / len, to / len, body, len) > 0.0) { p = top + to; }
        }
        let sd = normalize(g.sun_pos.xyz - p);
        let l = light_by(p, n, sd, body);
        let sun = sun_on(body) * l.sun;
        out[0] += sun / f32(places);
        // the sky's light through what is overhead and the ground's under it; in a cave only the night's faint light
        let sky = normalize(o.up * 1.2 + o.side * s.x + fore * s.z);
        let open = ray(p, sky, sky, body, 64.0) * dot(ray_tint, vec3f(1.0 / 3.0));
        let round = mix(NIGHT_AMB, sky_light(p, body) + ambient(l.day), open);
        out[1] += (max(l.l - sun, vec3f(0.0)) + round) / f32(places);
    }
    out[1] += vec3f(0.8, 0.85, 1.0) * fog_u.c.w;
    one_ray = false;
    return out;
}

// six threads a billow: its four corners, the air before it, its shadow (one after another in one thread, a few billows
// took longer than many)
@compute @workgroup_size(48)
fn cs_puff(@builtin(global_invocation_id) id: vec3u) {
    let part = id.x % 6u;
    if (id.x / 6u >= fog_u.e.y) { return; }
    let ii = fog_u.e.x + id.x / 6u;
    let q = fxp[ii];
    let o = puff_place(q);
    let d = length(o.c);
    if (part == 5u) {
        // its shadow: down the sun's light to the ground there and as far on as a low sun draws it out
        let r = PUFF_HULL * PUFF_R * q.size;
        var reach = 0.0;
        let sd = normalize(g.sun_pos.xyz - o.c);
        let high = dot(o.up, sd);
        if (o.r > 0.0 && high > 0.02 && q.body < MAX_BODIES) {
            let b = g.bodies[q.body];
            let h = trace(to_body(b, o.c), -sd * mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz), q.body, 1500.0, 0u);
            if (h.kind != RAY_QUERY_INTERSECTION_NONE) { reach = h.t + r / max(high, 0.1) + 2.0; }
        }
        puff_w[ii].shade = reach;
        return;
    }
    // out of the view: none of the rays below
    var seen = o.r > 0.0;
    if (seen) {
        let half = puff_half(o);
        let vp = transpose(g.view_proj);
        for (var i = 0u; i < 4u; i++) {
            let pl = vp[3] + vp[i >> 1u] * select(-1.0, 1.0, (i & 1u) == 1u);
            seen = seen && dot(pl, vec4f(o.c, 1.0)) >= -1.5 * half * length(pl.xyz);
        }
    }
    if (part < 4u) {
        if (!seen) { return; }
        let c = puff_light(o, q.body, part, q.size);
        puff_w[ii].sun[part] = vec4f(c[0], 0.0);
        puff_w[ii].around[part] = vec4f(c[1], 0.0);
        return;
    }
    puff_w[ii].seen = select(0u, 1u, seen);
    if (!seen) { return; }
    let fwd = o.c / d;
    // the air between, once a billow: the composite's (post.wgsl), then the fog's
    let b0 = g.bodies[0];
    let sn = normalize(g.sun_pos.xyz);
    let rs = b0.r0 * exp(b0.sea * b0.lnq);
    // (the flat air only on the camera's own body, as there)
    let clear = exp(-d * select(0.0, fog_u.d.w, q.body == u32(g.sun_col.w)));
    var air = fog_u.d.rgb * (1.0 - clear);
    var thru = vec3f(clear);
    if (g.gas2.z > 0.5 && b0.sea >= 0.0) {
        let a = atmo_look(air_l, air_o, cl_samp, -b0.ctr.xyz, fwd, d, sn, g.sun_col.rgb / max(sun_tint(), vec3f(1e-3)) * (g.gas2.z - 1.0), rs);
        air = mix(a.light, air, g.gas2.w);
        thru = mix(a.trans, thru, g.gas2.w);
    }
    var fog = vec4f(0.0, 0.0, 0.0, 1.0);
    if (fog_u.a.x + fog_u.a.z > 0.0) {
        // (as far as `fog_march` goes, the sun scattered as there; unshadowed)
        let fd = min(d, fog_u.b.y);
        let f = exp(-fog_density(length(fwd * (0.5 * fd) - b0.ctr.xyz) - rs) * fd);
        let gg = fog_u.b.z;
        let ph = (1.0 - gg * gg) / pow(1.0 + gg * gg - 2.0 * gg * dot(fwd, sn), 1.5);
        fog = vec4f((sky_light(o.c, 0u) * fog_u.b.w + g.sun_col.rgb * sunset(-normalize(b0.ctr.xyz), sn, 0u) * ph) * (1.0 - f), f);
    }
    // the clouds before it, with the eye or the gas up among them
    if (g.cloud.y > 0.0 && g.cloud.w > 0.0) {
        let m = mat3x3f(b0.rot0.xyz, b0.rot1.xyz, b0.rot2.xyz);
        let eye = -b0.ctr.xyz * m;
        if (max(length(b0.ctr.xyz), length(o.c - b0.ctr.xyz)) > g.cloud.z + CL_BASE && length(eye) > g.cloud.z) {
            // (lit as post.wgsl's `cl_env` lights them)
            let sun = g.sun_col.rgb / max(sun_tint(), vec3f(1e-3)) * select(-g.gas2.z, g.gas2.z - 1.0, g.gas2.z > 0.5);
            let sd = sn * m;
            var e = ClEnv(sd, sun * mix(vec3f(1.0), cl_sun(g.stars[1].w), g.stars[0].w), vec3f(0.25, 0.33, 0.45), vec3f(0.25, 0.33, 0.45), fog_u.c.w, g.cloud, 1.0, 0.0);
            if (g.gas2.z > 0.5) {
                let s = cl_sky(air_l, air_o, cl_samp, eye, sd, sun, g.cloud.z);
                e.up = mix(s[0], e.up, s[2].x);
                e.side = mix(s[1], e.side, s[2].x);
            }
            let c = cl_march(eye, fwd * m, d, 0.0, 0.5, 64, e);
            air = air * c.tr + c.col;
            thru *= c.tr;
        }
    }
    if (g.water.y > 0.0) {
        // the eye under water
        let f = exp(-d * g.water.y);
        let oil = g.water.y > 0.2; // (methane, frame.rs `METHANE_FOG`)
        let dims = select(vec3f(0.55, 0.8, 0.9), vec3f(0.95, 0.7, 0.42), oil);
        air = air * dims * f + select(WATER_FOG, vec3f(0.10, 0.055, 0.02), oil) * g.water.z * (1.0 - f);
        thru *= dims * f;
    }
    puff_w[ii].air = air;
    puff_w[ii].thru = thru;
    puff_w[ii].fog = fog;
}

struct PuffOut {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f, // on the square round the ball
    @location(1) @interpolate(flat) c: vec3f, // as PuffAt's
    @location(2) @interpolate(flat) up: vec3f,
    @location(3) @interpolate(flat) side: vec3f,
    @location(4) @interpolate(flat) r: f32,
    @location(5) @interpolate(flat) age: f32, // the share of its life gone
    @location(6) @interpolate(flat) glow: f32,
    @location(7) @interpolate(flat) a: u32, // as FxP's
    @location(8) @interpolate(flat) b: u32,
    @location(9) sun: vec3f, // as PuffL's
    @location(10) around: vec3f,
    @location(11) @interpolate(flat) air: vec3f,
    @location(12) @interpolate(flat) thru: vec3f,
    @location(13) @interpolate(flat) w: vec3f, // as PuffGrid's
    @location(14) @interpolate(flat) at: vec3f,
};

@vertex
fn vs_puff(@builtin(vertex_index) k: u32, @builtin(instance_index) ii: u32) -> PuffOut {
    var o = puff_vert(k, ii);
    let f = puff_l[ii].fog;
    o.air = o.air * f.a + f.rgb;
    o.thru *= f.a;
    return o;
}
// (behind water or glass: the fog's own pass comes over those, and it)
@vertex
fn vs_puff_behind(@builtin(vertex_index) k: u32, @builtin(instance_index) ii: u32) -> PuffOut { return puff_vert(k, ii); }
fn puff_vert(k: u32, ii: u32) -> PuffOut {
    let q = fxp[ii];
    var o: PuffOut;
    o.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    let at = puff_place(q);
    if (at.r <= 0.0 || puff_l[ii].seen == 0u) { return o; }
    o.c = at.c;
    o.r = at.r;
    o.up = at.up;
    o.side = at.side;
    o.rel = at.c + puff_corner(at, k) * puff_half(at);
    o.clip = g.view_proj * vec4f(o.rel, 1.0);
    o.age = q.angle;
    o.glow = f32(q.info >> 24u) / 32.0;
    o.a = q.a;
    o.b = q.b;
    o.sun = puff_l[ii].sun[k].rgb;
    o.around = puff_l[ii].around[k].rgb;
    o.air = puff_l[ii].air;
    o.thru = puff_l[ii].thru;
    let cubes = puff_grid(q, at.r);
    o.w = cubes.w;
    o.at = cubes.at;
    return o;
}

// how far inside the gas a place p of the ball is (its radius 1; over 0: inside): round, with the clouds' billows, and
// eaten away from its thin places, `gone` of it, as it ages. At most 0.84 out, so a cube of it ends within PUFF_HULL
fn puff_at(p: vec3f, seed: vec3f, gone: f32) -> f32 {
    return 0.72 - 1.25 * length(p) + 0.65 * (cl_puff(p * 0.25 + seed).y - 0.5) - gone;
}

// how much of what is behind it a radius of gas hides, as a rate: a metre of gas and over by its size (an impact's dust
// hides the land, a fire's smoke does not); a glowing one (a fireball) hides more
const PUFF_THICK: f32 = 0.9;

// how much gas cube `cell` of a billow holds (0: none): by its middle, and always some in the one round the billow's own,
// else a small billow would blink as it drifts from cube to cube
fn puff_cube(cell: vec3f, at: vec3f, w: vec3f, seed: vec3f, gone: f32) -> f32 {
    return max(puff_at((cell + 0.5 - at) * w, seed, gone), select(0.0, 0.05, all(cell == floor(at))));
}

struct PuffG { @location(0) col: vec4f, @builtin(frag_depth) depth: f32 };

// how much light `thick` radii of a billow stop, as a rate
fn puff_stops(r: f32, glow: f32, thick: f32) -> f32 { return PUFF_THICK * max(r, 1.0) * (1.0 + 2.0 * glow) * thick; }
fn puff_seed(h: u32) -> vec3f { return vec3f(f32(h & 1023u), f32((h >> 10u) & 1023u), f32((h >> 20u) & 1023u)) / 1024.0; }
// what is left of one as it ages: it thins out as it widens, so a plume fades into the air and has no end
fn puff_left(age: f32) -> f32 { return pow(clamp(1.0 - age, 0.0, 1.0), 1.5); }

// the nearest water or glass of each pixel (gi.rs `veil`; 0: none), and how far it is
@group(1) @binding(7) var veil_t: texture_depth_2d;
fn veil_at(px: vec2f) -> f32 {
    let z = textureLoad(veil_t, vec2i(px), 0);
    if (z <= 0.0) { return 1e30; }
    let uv = px / vec2f(textureDimensions(veil_t));
    let w = g.inv_vp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0);
    return length(w.xyz / w.w);
}
// the gas before the water and the glass, drawn over them, and the gas behind, drawn before they are
@fragment
fn fs_puff(i: PuffOut) -> PuffG { return puff_seen(i, 0.0, veil_at(i.clip.xy)); }
@fragment
fn fs_puff_behind(i: PuffOut) -> PuffG {
    let v = veil_at(i.clip.xy);
    if (v >= 1e30) { discard; }
    return puff_seen(i, v, 1e30);
}

// a billow's gas, when the first of it is from `near` to `till` metres away
fn puff_seen(i: PuffOut, near: f32, till: f32) -> PuffG {
    let v = normalize(i.rel);
    let m = mat3x3f(i.side, i.up, cross(i.side, i.up));
    // the ray in the ball's own frame, its radius 1
    let o = (-i.c * m) / i.r;
    let d = v * m;
    let b = dot(o, d);
    // (by the ray's nearest point: a far small one's squares would lose the 1)
    let q = o - b * d;
    let hull = puff_hull(i.w);
    let disc = hull * hull - dot(q, q);
    if (disc <= 0.0) { discard; }
    var end = -b + sqrt(disc);
    var t = max(-b - sqrt(disc), 0.0);
    end = min(end, till / i.r);
    // only the gas before what the pixel shows
    let wall = bitcast<f32>(textureLoad(gb_t, vec2i(i.clip.xy), 0).y);
    if (wall > 0.0) { end = min(end, wall / i.r); }
    if (t >= end) { discard; }
    let w = i.w;
    let gone = 0.45 * smoothstep(0.4, 1.0, i.age);
    let h = fx_hash(i.a);
    let seed = puff_seed(h);
    let sg = select(vec3f(-1.0), vec3f(1.0), d >= vec3f(0.0));
    let inv = sg / max(abs(d), vec3f(1e-6));
    var face = normalize(o + d * t);
    var cell = floor((o + d * t) / w + i.at);
    var next = ((cell + max(sg, vec3f(0.0)) - i.at) * w - o) * inv;
    // the first cube of gas
    var mid = vec3f(0.0);
    var first = -1.0;
    // (a line crosses at most three walls a cube's width)
    for (var k = 0; k < 96; k++) {
        let on = min(min(next.x, min(next.y, next.z)), end);
        if (on - t > 0.01 * w.x && puff_cube(cell, i.at, w, seed, gone) > 0.0) { first = t; mid = (cell + 0.5 - i.at) * w; break; }
        t = on;
        if (t >= end) { break; }
        let s = select(vec3f(0.0), vec3f(1.0), next <= vec3f(t));
        face = -sg * s;
        cell += sg * s;
        next += s * w * abs(inv);
    }
    // (met before `near`: the other pass draws its pane)
    if (first < 0.0 || first * i.r < near) { discard; }
    let p = v * (first * i.r);
    let clip = g.view_proj * vec4f(p, 1.0);
    // (nearer than the near plane: cut as everything is)
    if (clip.z >= clip.w) { discard; }
    let sd = normalize(g.sun_pos.xyz - p);
    // the gas between it and the sun, then the light scattered once, a few times and many times (clouds.wgsl `cl_light`)
    let sl = sd * m;
    var od = 0.0;
    od += 0.3 * smoothstep(0.0, 0.2, puff_at(mid + sl * 0.24, seed, gone));
    od += 0.4 * smoothstep(0.0, 0.2, puff_at(mid + sl * 0.52, seed, gone));
    od += 0.5 * smoothstep(0.0, 0.2, puff_at(mid + sl * 0.88, seed, gone));
    let x = od * 2.5;
    let cg = dot(v, sd);
    let k = 0.6 * exp(-x) * (0.7 * cl_hg(cg, 0.6) + 0.3 * cl_hg(cg, -0.2)) + 0.4 * exp(-0.35 * x) * cl_hg(cg, 0.25) + 0.25 * exp(-0.1 * x);
    // a tone a cube, the same for every billow in it, and its faces apart as a block's are
    let ci = vec3u(cell + 64.0) & vec3u(63u);
    let tone = 0.92 + 0.16 * f32(fx_hash(ci.x + ci.y * 64u + ci.z * 4096u) & 255u) / 255.0;
    let l = i.sun * k * (0.75 + 0.5 * max(dot(face, sl), 0.0)) + i.around * (0.82 + 0.28 * face.y + 0.08 * abs(face.x)) + i.glow;
    let col = unpack4x8unorm(i.b).rgb * tone * l;
    // (one pane a cube, more of it the deeper in the gas: by the way through all of them the far cubes' edges drew lines
    // over the near ones)
    let thick = 0.5 + puff_cube(cell, i.at, w, seed, gone);
    // (thinner within a few cubes of the eye, else one pane fills the view; by the most a cube of this radius can be, as
    // `w` itself doubles at a step and the gas would jump)
    let a = (1.0 - exp(-puff_stops(i.r, i.glow, thick))) * puff_left(i.age) * smoothstep(0.5, 5.0, first / clamp(1.0 / i.r, 0.3, 0.9));
    var out: PuffG;
    out.depth = clip.z / clip.w;
    out.col = water_out(col * i.thru + i.air, a);
    return out;
}

// ---- the gas's shadows (ADR 0400) ----
// Each billow's shadow is a box from it down the sun's light to the ground (its far side drawn, so the eye may stand in
// it), and leaves in a target of its own the share of the sun's light that the gas lets through to what a pixel shows.
// Then the sun's share of the G-buffer's direct light is dimmed by that once a pixel, where the sun reaches it (`fs_puff_dim`): under a
// roof or in a cave the light is a lamp's.
// shortcut: the water's own surface, not in the G-buffer, takes none: shade it in `fs_water` when that shows
struct PuffShade {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) c: vec3f,
    @location(1) @interpolate(flat) up: vec3f,
    @location(2) @interpolate(flat) side: vec3f,
    @location(3) @interpolate(flat) r: f32,
    @location(4) @interpolate(flat) age: f32,
};
@vertex
fn vs_puff_shade(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> PuffShade {
    let q = fxp[ii];
    var o: PuffShade;
    o.clip = vec4f(0.0, 0.0, -1.0, 1.0);
    var at = puff_place(q);
    let reach = puff_l[ii].shade;
    // (a fireball lights, it does not shade)
    if (at.r <= 0.0 || reach <= 0.0 || q.info >> 24u > 0u) { return o; }
    // (its own size, however near the eye)
    at.r = PUFF_R * q.size;
    let sd = normalize(g.sun_pos.xyz - at.c);
    let x = normalize(cross(sd, select(at.up, at.side, abs(dot(sd, at.up)) > 0.9)));
    let k = cube_corner(vi / 6u, vi % 6u) * 2.0 - 1.0;
    // (x, y, sd: right-handed, as the cube's corners are)
    let y = cross(sd, x);
    let p = at.c + (x * k.x + y * k.y) * (PUFF_HULL * at.r) + sd * select(-reach, 0.0, k.z > 0.0);
    o.clip = g.view_proj * vec4f(p, 1.0);
    o.c = at.c;
    o.up = at.up;
    o.side = at.side;
    o.r = at.r;
    o.age = q.angle;
    return o;
}
@fragment
fn fs_puff_shade(i: PuffShade) -> @location(0) f32 {
    let px = vec2i(i.clip.xy);
    let dist = bitcast<f32>(textureLoad(gb_t, px, 0).y);
    if (dist <= 0.0) { discard; }
    let uv = i.clip.xy / vec2f(textureDimensions(gb_t));
    let w = g.inv_vp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let sd = normalize(g.sun_pos.xyz - i.c);
    let m = mat3x3f(i.side, i.up, cross(i.side, i.up));
    // the way from there to the sun, in the ball's own frame
    let o = ((normalize(w.xyz / w.w) * dist - i.c) * m) / i.r;
    let d = sd * m;
    let b = dot(o, d);
    let q = o - b * d;
    let disc = 1.0 - dot(q, q);
    if (disc <= 0.0) { discard; }
    let t0 = max(-b - sqrt(disc), 0.0);
    let t1 = -b + sqrt(disc);
    if (t1 <= t0) { discard; }
    // a soft ball's: its cubes, looked for at a few places on the way, threw crossing streaks on the ground
    // (bugs/2026-12-25_06-46-52)
    let full = 0.6 * (1.0 - 0.45 * smoothstep(0.4, 1.0, i.age)) * smoothstep(0.0, 0.7, disc);
    // (much of what gas scatters goes on down: a thick one's shade is not black)
    let a = (1.0 - exp(-0.6 * puff_stops(i.r, 0.0, full * (t1 - t0)))) * puff_left(i.age) * 0.85;
    return 1.0 - a * smoothstep(0.02, 0.1, dot(i.up, sd));
}

@group(1) @binding(8) var alb_t: texture_2d<f32>;
@group(1) @binding(9) var dim_t: texture_2d<f32>;
@vertex
fn vs_puff_dim(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    return vec4f(f32(vi & 1u) * 4.0 - 1.0, f32(vi >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}
// the lamps' light at p with no shadows, as `light_by` adds it up
fn lamps_open(p: vec3f, n: vec3f, body: u32) -> vec3f {
    let gc = vec3i(floor(p / LAMP_CELL)) + LAMP_G / 2;
    if (g.n_lamps.x == 0u || any(gc < vec3i(0)) || any(gc >= vec3i(LAMP_G))) { return vec3f(0.0); }
    let ci = u32((gc.z * LAMP_G + gc.y) * LAMP_G + gc.x);
    var sum = vec3f(0.0);
    for (var e = lamp_cells[ci]; e < lamp_cells[ci + 1u]; e++) {
        let lp = lamps[lamp_cells[e]];
        let v = lp.pos.xyz - p;
        let d2 = dot(v, v);
        if (u32(lp.pos.w) == body && d2 <= LAMP_R * LAMP_R) { sum += lamp_light(lp, d2) * lamp_side(lp, v) * max(dot(n, v) * inverseSqrt(d2), 0.0); }
    }
    return lamp_knee(sum);
}
@fragment
fn fs_puff_dim(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let left = textureLoad(dim_t, px, 0).x;
    if (left > 0.995) { discard; }
    let al = textureLoad(alb_t, px, 0);
    // what gives its own light keeps it
    if (max(al.r, max(al.g, al.b)) < 0.004) { discard; }
    let ge = textureLoad(gb_t, px, 0).xy;
    let dist = bitcast<f32>(ge.y);
    let body = gb_body(al.a);
    if (dist <= 0.0 || body >= MAX_BODIES) { discard; }
    let uv = pos.xy / vec2f(textureDimensions(gb_t));
    let n = gb_normal(ge.x);
    // (at the texel's middle, as the light it takes from: by the pixel, a shadow's edge got a bright rim)
    let p = texel_mid(uv, vec2f(textureDimensions(gb_t)), n, dist, body, (ge.y & 1u) == 1u);
    let sd = normalize(g.sun_pos.xyz - p);
    let ndl = dot(n, sd);
    if (ndl <= 0.0) { discard; }
    var seen = sun_rays(p, n, sd, g.sun_pos.w / length(g.sun_pos.xyz - p), body) * sunset(normalize(p - g.bodies[body].ctr.xyz), sd, body);
    if (body == 0u && seen > 0.0 && g.cloud.y > 0.0) {
        let b0 = g.bodies[0];
        let m = mat3x3f(b0.rot0.xyz, b0.rot1.xyz, b0.rot2.xyz);
        seen *= cl_shadow((p - b0.ctr.xyz) * m, sd * m, g.cloud.z, g.cloud);
    }
    // the sun's share of the light alone: a torch's stays, and was dimmed with it (bugs/2026-12-25_06-46-52). A share and not
    // the sun's light taken off: what lies there has its own shade, tilt or eclipse in it, and would go under nothing
    let sun = sun_on(body) * ray_tint * (ndl * seen);
    let share = sun / max(sun + lamps_open(p, n, body), vec3f(1e-4));
    return vec4f(1.0 - (1.0 - left) * share, 1.0);
}
