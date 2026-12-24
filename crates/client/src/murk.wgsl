// The air of a world whose cloud never opens (Venus's, Titan's; frame.rs `Murk`): a haze from the ground up that thins with height,
// and a closed deck of cloud near `murk[3].x` to `murk[3].y` metres over the datum, seen from under it, from in it and from
// space. Along the view ray in three parts, near to far: the haze in closed form (its density falls by e over `murk[3].z` m),
// the deck marched through a few octaves of noise, the haze under it. rgb the light it adds, a what it lets through.

const MURK_STEPS: i32 = 20;

fn murk_turn(q: vec4f, v: vec3f) -> vec3f {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn murk_hash(p: vec3i) -> f32 {
    var v = vec3u(p) * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v = v ^ (v >> vec3u(16u));
    v.x += v.y * v.z;
    return f32(v.x >> 8u) / 16777215.0;
}

fn murk_noise(p: vec3f) -> f32 {
    let i = vec3i(floor(p));
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let e = vec2i(0, 1);
    let a = mix(murk_hash(i), murk_hash(i + e.yxx), s.x);
    let b = mix(murk_hash(i + e.xyx), murk_hash(i + e.yyx), s.x);
    let c = mix(murk_hash(i + e.xxy), murk_hash(i + e.yxy), s.x);
    let d = mix(murk_hash(i + e.xyy), murk_hash(i + e.yyy), s.x);
    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

// where a ray, `b` metres from its nearest point to the centre and `h2` off it squared, meets the ball of radius `r`: in, out
fn murk_ball(b: f32, h2: f32, r: f32) -> vec2f {
    let q = r * r - h2;
    if (q <= 0.0) { return vec2f(1.0, -1.0); }
    return vec2f(b - sqrt(q), b + sqrt(q));
}

// The thin haze between the low one and the deck's foot, a metre: what is far off in it, the deck's underside and the land alike, goes
// into one tone, so the two meet at the horizon without an edge.
const MURK_VEIL = 1.0 / 650.0;

// an octave of the deck's noise of wavelength `l`, gone to its mean where a step or a pixel (`foot`, m) spans most of a wave: far off
// and at a slant it would show as grain and torn streaks
fn murk_octave(p: vec3f, l: f32, foot: f32) -> f32 {
    let k = 1.0 - smoothstep(0.2, 0.75, foot / l);
    if (k <= 0.0) { return 0.5; }
    return mix(0.5, murk_noise(p / l), k);
}

// the haze's optical depth from `a` to `b` metres along the ray, both under the deck
fn murk_depth(d: vec3f, a: f32, b: f32) -> f32 {
    if (b <= a) { return 0.0; }
    let sh = u.murk[3].z;
    let foot = u.murk[0].w + u.murk[4].x;
    let ha = max(length(d * a - u.murk[0].xyz) - foot, 0.0) / sh;
    let hb = max(length(d * b - u.murk[0].xyz) - foot, 0.0) / sh;
    // (its density at the middle of a level stretch, the mean between the two heights on a slope)
    let mean = select((exp(-ha) - exp(-hb)) / (hb - ha), exp(-0.5 * (ha + hb)), abs(hb - ha) < 0.02);
    return (u.murk[2].w * mean + MURK_VEIL) * (b - a);
}

// how much of the sun's day is at x (from the camera): the deck is lit past the edge of night a little
fn murk_day(x: vec3f) -> f32 {
    return smoothstep(-0.12, 0.45, dot(normalize(x - u.murk[0].xyz), normalize(u.sun.xyz)));
}

fn murk_look(d: vec3f, dist: f32) -> vec4f {
    let ctr = u.murk[0].xyz;
    let ground = u.murk[0].w;
    let b = dot(ctr, d);
    let off = ctr - d * b;
    let h2 = dot(off, off);
    let far = select(1e9, dist, dist > 0.0);
    let top = murk_ball(b, h2, ground + u.murk[3].y);
    if (top.y <= 0.0 || top.x > top.y || top.x >= far) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    // (nothing is seen through the planet, whose ground may not be drawn from far off)
    let solid = murk_ball(b, h2, ground - 200.0);
    let end = min(min(top.y, far), select(1e9, solid.x, solid.x <= solid.y && solid.x > 0.0));
    let near = max(top.x, 0.0);
    let base = murk_ball(b, h2, ground + u.murk[3].x);
    let under = base.x <= base.y && base.y > near;
    // the haze lies between these two; the deck from `near` to the first and from the second to the end
    let lo = select(end, clamp(base.x, near, end), under);
    let hi = select(end, clamp(base.y, near, end), under);
    // (no disc of the sun comes through, only a broad brighter place in the haze where it stands)
    let glow = u.murk[2].rgb * (0.88 + 0.4 * pow(max(dot(d, normalize(u.sun.xyz)), 0.0), 3.0));
    var tr = 1.0;
    var l = vec3f(0.0);
    for (var part = 0; part < 2; part++) {
        let a = select(near, hi, part == 1);
        let z = select(lo, end, part == 1);
        if (part == 1) {
            let t = exp(-murk_depth(d, lo, hi));
            l += tr * glow * (1.0 - t);
            tr *= t;
        }
        if (z - a < 0.01 || tr < 0.004) { continue; }
        // (short steps near the eye, longer ones far on: along its top the way through it is kilometres of thin wisps)
        let way = min(z - a, 3000.0);
        for (var i = 0; i < MURK_STEPS; i++) {
            if (tr < 0.004) { break; }
            let k = vec3f(f32(i), f32(i) + 0.5, f32(i) + 1.0) / f32(MURK_STEPS);
            let t = way * k * mix(vec3f(0.25), vec3f(1.0), k);
            let dt = t.z - t.x;
            let x = d * (a + t.y);
            let r = length(x - ctr);
            let h = clamp((r - ground - u.murk[3].x) / (u.murk[3].y - u.murk[3].x), 0.0, 1.0);
            let at = murk_turn(u.murk[1], x - ctr);
            // streets of cloud drawn out along the wind (round the axis), billows, and wisps near the eye
            let wind = vec3f(at.xy, at.z * 3.5) + vec3f(u.murk[3].w * 1.5, 0.0, 0.0);
            // (what one sample stands for: its step, and a few pixels of the sheet at the slant it is seen at)
            let slant = max(abs(dot(d, (x - ctr) / r)), 0.04);
            let foot = max(dt * 0.6, (a + t.y) * 0.004 / slant);
            let big = murk_octave(wind, 900.0, foot) * 0.65 + murk_octave(wind, 330.0, foot) * 0.35;
            let n = 0.5 + u.murk[5].x * (big * 0.55 + murk_octave(at, 90.0, foot) * 0.28 + murk_octave(at, 31.0, foot) * 0.17 - 0.5);
            // its top and its foot are uneven, its middle closed
            let body = smoothstep(0.0, 0.16, h) * smoothstep(0.0, 0.3, 1.0 - h - (1.0 - n) * 0.55);
            let s = exp(-0.055 * body * (0.35 + 1.3 * n) * dt);
            // its top's colour (`murk[4].yzw`) where the sun reaches it, the haze's own from below
            let lit = smoothstep(0.08, 0.42, h + (n - 0.5) * 0.12);
            let day = murk_day(x);
            let cream = u.murk[4].yzw * (0.72 + 0.42 * big) * (0.02 + 0.98 * day);
            // (from below soft swells, no dark holes: the light comes through a closed deck from everywhere)
            let c = mix(glow * (0.6 + 0.8 * smoothstep(0.2, 0.8, n)), cream, lit);
            l += tr * c * (1.0 - s);
            tr *= s;
        }
        if (way < z - a) {
            l += tr * u.murk[4].yzw * 0.9 * (0.02 + 0.98 * murk_day(d * z));
            tr = 0.0;
        }
    }
    // (the planet's own ground behind it all, not drawn from far off)
    return vec4f(l, tr);
}
