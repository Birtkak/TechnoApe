
// ---- the air's scattering (ADR 0342) ----
// Single Rayleigh and Mie scattering of the sun through the planet's air, marched along the view, with the sun's
// light to each step from Schüler's approximation of the Chapman function (no tables) and a soft term for the
// light scattered more than once. Far ground sinks into the air by `L + c * T`, the sky is `L` to the air's top,
// and from orbit the air is a lit rim round the planet. Shared by the sky (shader_sky_fx.wgsl `sky_colour`) and
// the composite (post.wgsl). The planet is small (a 3.9 km sea radius against Earth's 6371 km), so the air is
// Earth's made thicker and lower (the developer's rule: realistic but exaggerated): scale heights of 500 m and
// 150 m, Rayleigh 12 and Mie 2 times Earth's, thinning to nothing 2500 m over the sea (frame.rs `SKY_TOP`). On a world this
// curved the sun's path through the air is at most ~4 air masses, too short to redden a sunset, so the sun's own
// path is taken as on a world ATMO_SUN_X times as wide (up to ~25 air masses, as the old tint's 28), and for an eye in
// the air the sun's height at every step is its height over the eye's horizon: on so curved a world the sun stands
// 45 degrees higher 3 km along the view, and the sky towards a setting sun would be white. From orbit each step keeps
// its own horizon, so the rim's day and night halves are where the sun lights the air.
const ATMO_HR: f32 = 500.0;
const ATMO_HM: f32 = 150.0;
const ATMO_BR: vec3f = vec3f(5.8e-6, 13.5e-6, 33.1e-6) * 12.0;
const ATMO_BM: f32 = 21e-6 * 2.0;
const ATMO_BME: f32 = 21e-6 * 2.0 * 1.11;
const ATMO_G: f32 = 0.6;
// the ozone's share of the sun's way in: it takes the green out of a low sun's long path, so a dusk is rose and
// lavender where the scattering alone leaves a yellow-green grey (Earth's numbers, as much thicker as the air's blue
// is, twice for its column against the air's, and 2.5 times over: a dusk on so small a world is short)
const ATMO_BO: vec3f = vec3f(0.65e-6, 1.88e-6, 0.085e-6) * 12.0 * 2.0 * 2.5;
const ATMO_TOP: f32 = 2500.0;
// exp(-ATMO_TOP / ATMO_HR), taken off the density so it is none at the top: cut off, the rim from space had a hard edge
const ATMO_END: f32 = 0.0067379;
const ATMO_SUN_X: f32 = 25.0;
// the light scattered more than once, as a share of the single scattering's with no preferred direction
const ATMO_MS: f32 = 0.3;
// the sky's brightness against the sun's light as the shaders hold it (0.65 at noon), rolled off softly per channel
// (`ATMO_ROLL * (1 - exp(-x))`, so the horizon's blue does not clip to cyan but pales): the zenith at noon about the
// old hand-made sky's (0.45, 0.65, 0.95)
const ATMO_GAIN: f32 = 72.0;
const ATMO_ROLL: f32 = 1.4;
// from outside the air its light is this share: the game's sky is drawn brighter than sunlit ground, so the whole
// column over the land at that brightness hid the land from orbit under a sheet of sky
const ATMO_SPACE: f32 = 0.35;
const ATMO_STEPS: u32 = 12u;

// Schüler (GPU Pro 3): the optical depth along a ray from height h (in scale heights) at cos mu from the zenith,
// in units of the scale height times the density at the bottom; x the radius in scale heights
fn atmo_chapman(x: f32, h: f32, mu: f32) -> f32 {
    let c = sqrt(x + h);
    if (mu >= 0.0) {
        return c / (c * mu + 1.0) * exp(-h);
    }
    // (rounding can take mu past 1; a sun far under the horizon takes x - x0 past what an f32 holds: capped, the
    // sun's light there is exp(-huge), nothing, and never inf * 0)
    let x0 = sqrt(max(1.0 - mu * mu, 0.0)) * (x + h);
    let c0 = sqrt(x0);
    return 2.0 * c0 * exp(min(x - x0, 80.0)) - c / (1.0 - c * mu) * exp(-h);
}

// the optical depth from p (from the centre) to the sun along s, for a sea radius rg, the sun's height taken over
// the horizon of `up`
fn atmo_sun_od(p: vec3f, up: vec3f, s: vec3f, rg: f32) -> vec3f {
    let r = length(p);
    let mu = dot(up, s);
    let h = max(r - rg, 0.0);
    return (ATMO_BR + ATMO_BO) * ATMO_HR * atmo_chapman(ATMO_SUN_X * rg / ATMO_HR, h / ATMO_HR, mu)
        + vec3f(ATMO_BME * ATMO_HM * atmo_chapman(ATMO_SUN_X * rg / ATMO_HM, h / ATMO_HM, mu));
}

// where a ray from o along d meets a sphere of radius r round the origin: (near, far), far < near for none
fn atmo_sphere(o: vec3f, d: vec3f, r: f32) -> vec2f {
    let b = dot(o, d);
    let disc = b * b - (dot(o, o) - r * r);
    if (disc < 0.0) { return vec2f(1.0, -1.0); }
    let q = sqrt(disc);
    return vec2f(-b - q, -b + q);
}

struct Atmo { light: vec3f, trans: vec3f };

struct AtmoStep { add: vec3f, step: vec3f };

// one step of the march at t along the ray (`atmo_ray`, and per direction `air_table`): the light it adds and its
// optical depth; od the depth before it
fn atmo_step(o: vec3f, d: vec3f, t: f32, dt: f32, s: vec3f, rg: f32, eye_up: vec3f, k: f32, ph: vec2f, od: vec3f) -> AtmoStep {
    let p = o + d * t;
    let r = length(p);
    let h = max(r - rg, 0.0);
    let rr = max(exp(-h / ATMO_HR) - ATMO_END, 0.0);
    let rm = exp(-h / ATMO_HM);
    let step = (ATMO_BR * rr + vec3f(ATMO_BME * rm)) * dt;
    let tv = exp(-(od + step * 0.5));
    let up = normalize(mix(p / r, eye_up, k));
    let ts = exp(-atmo_sun_od(p, up, s, rg));
    // the light scattered again: from a sun a little higher, so the twilight sky away from it is not black
    let ts2 = exp(-atmo_sun_od(p, up, normalize(s + up * 0.1), rg));
    let sc = ATMO_BR * rr;
    let sm = ATMO_BM * rm;
    return AtmoStep(tv * (ts * (sc * ph.x + vec3f(sm * ph.y)) + ts2 * (sc + vec3f(sm)) * (ATMO_MS / (4.0 * 3.14159265))) * dt, step);
}

// Rayleigh's and Mie's phase for the cosine mu between the view and the sun
fn atmo_phase(mu: f32) -> vec2f {
    let g2 = ATMO_G * ATMO_G;
    return vec2f(3.0 / (16.0 * 3.14159265) * (1.0 + mu * mu), 3.0 / (8.0 * 3.14159265) * (1.0 - g2) * (1.0 + mu * mu) / ((2.0 + g2) * pow(1.0 + g2 - 2.0 * ATMO_G * mu, 1.5)));
}

// where the ray from o along d is marched: the air's near and far side (t0, t1), where it ends (tc: tmax, the sea),
// and whether it has any air (an eye under the sea level out of the water, on a sea's dried floor or in a crater: the air
// goes on down as thick as at the sea; a ray down had none, and the haze ended in a line across the land)
struct AtmoSpan { t0: f32, t1: f32, tc: f32, any: bool };
fn atmo_span(o: vec3f, d: vec3f, tmax: f32, rg: f32) -> AtmoSpan {
    var out = AtmoSpan(0.0, 0.0, 0.0, false);
    let top = atmo_sphere(o, d, rg + ATMO_TOP);
    out.t0 = max(top.x, 0.0);
    out.t1 = top.y;
    out.tc = min(out.t1, tmax);
    let sea = atmo_sphere(o, d, rg);
    if (sea.y >= sea.x && sea.x > 0.0) { out.tc = min(out.tc, sea.x); }
    out.any = out.tc > out.t0;
    return out;
}

// the eye's horizon in the air (each step's own from orbit), eased between while the sky darkens
fn atmo_k(o: vec3f, rg: f32) -> f32 {
    return 1.0 - smoothstep(500.0, 1800.0, length(o) - rg);
}

// the sky's light on the screen's scale from the light x gathered along d: rolled off softly, and for an eye in the
// air under a low sun painted as a dusk (2026-12-07, the developer's picture): cream round the sun, rose along the
// horizon, lavender over it and a soft blue overhead, as bright as the scattering says but paler where it is dim, and lifted while the sun goes
// under, so it glows on. All that takes the sky's light takes this: far ground's haze, the clouds, the water.
fn atmo_tone(x: vec3f, o: vec3f, d: vec3f, s: vec3f, rg: f32) -> vec3f {
    let in_air = atmo_k(o, rg);
    let l = x * mix(ATMO_SPACE, 1.0, in_air);
    let c = ATMO_ROLL * (1.0 - exp(-l));
    let up = normalize(o);
    let mu = dot(up, s);
    let k = in_air * in_air * (1.0 - smoothstep(0.08, 0.36, mu)) * smoothstep(-0.4, -0.1, mu);
    if (k <= 0.0) { return c; }
    let y = dot(1.0 - exp(-l * (1.0 + 1.8 * (1.0 - smoothstep(-0.12, 0.12, mu)))), vec3f(0.35, 0.4, 0.25));
    let el = clamp(dot(d, up), 0.0, 1.0);
    // (straight across from the sun rounding takes the cosine a hair past -1, and a power of a number under 0 is no number: that
    // one ray of cloud blacked out those round it, bug 2026-12-25_06-34-31)
    let near = max(0.5 + 0.5 * dot(d, s), 0.0);
    var hue = mix(vec3f(1.17, 0.93, 0.93), vec3f(1.02, 0.95, 1.12), smoothstep(0.05, 0.35, el));
    hue = mix(hue, vec3f(0.87, 0.98, 1.22), smoothstep(0.3, 0.8, el));
    hue = mix(hue, vec3f(1.18, 1.0, 0.80), pow(near, 12.0));
    return mix(c, hue * pow(y, 0.6) * 0.92, 0.9 * k);
}

// The light the air adds along a ray from o (from the planet's centre) along d up to tmax metres, and what it lets
// through; s towards the sun, sun its light above the air, rg the sea radius. The ray stops at the sea's sphere
// (a sky pixel below the horizon is the ground's or the sea's) and outside the air there is nothing.
// A ray that ends in the air (on land, a cloud, the sea) takes the light the unbroken ray would give, as much of
// it as is gathered by where it ends: the whole ray is marched to the air's far side, through the sea's sphere
// too (so there is no seam where a ray stops meeting the sea), and what ends it sooner takes its share of each
// step. By the gain's curve of the short path alone, 300 m of air before land shone half as much again in blue as
// in red and a third of the whole sky's light: a blue wash over all that is seen from a hill (the developer,
// 2026-12-02: "make the blue less intense"; ADR 0353, gi.rs `the_air_scatters_as_air_does`).
// The frame reads the air from its table (`atmo_look`); this march is what the table is held to.
fn atmo_ray(o: vec3f, d: vec3f, tmax: f32, s: vec3f, sun: vec3f, rg: f32) -> Atmo {
    // (sun is the light above the air, an eclipse's share already taken off: the caller's)
    var out = Atmo(vec3f(0.0), vec3f(1.0));
    let sp = atmo_span(o, d, tmax, rg);
    if (!sp.any) { return out; }
    let dt = (sp.t1 - sp.t0) / f32(ATMO_STEPS);
    let ph = atmo_phase(dot(d, s));
    let eye_up = normalize(o);
    let k = atmo_k(o, rg);
    var od = vec3f(0.0);
    var l = vec3f(0.0);
    // the same up to where the ray ends, `tc`
    var odc = vec3f(0.0);
    var lc = vec3f(0.0);
    for (var i = 0u; i < ATMO_STEPS; i++) {
        let a = atmo_step(o, d, sp.t0 + (f32(i) + 0.5) * dt, dt, s, rg, eye_up, k, ph, od);
        let part = clamp((sp.tc - sp.t0) / dt - f32(i), 0.0, 1.0);
        l += a.add;
        lc += a.add * part;
        od += a.step;
        odc += a.step * part;
    }
    out.light = atmo_tone(l * sun * ATMO_GAIN, o, d, s, rg);
    out.trans = exp(-od);
    if (sp.tc < sp.t1) {
        out.light *= lc / max(l, vec3f(1e-12));
        out.trans = exp(-odc);
    }
    return out;
}

// ---- the air's table (the scattered air's cost, docs/perf-debt.md) ----
// Every ray the frame asks the air about starts at the eye, so the march is done once a frame per direction into
// a table, not once a pixel: the light gathered (times ATMO_GAIN) and the optical depth after each of the march's
// steps, ATMO_STEPS + 1 slices from none to the whole ray, so a ray that ends in the air reads between two slices
// exactly what the march's `part` gives it. A direction is its angle from the eye's up and its turn from the sun
// about it (the air is the same either side of the plane of the eye, the centre and the sun); the angle is
// squeezed towards the horizon as in Hillaire's sky-view table (EGSR 2020), where the air changes fastest.
const ATMO_TW: u32 = 128u;
// odd: the middle row is the horizon itself
const ATMO_TH: u32 = 97u;

struct AtmoFrame { up: vec3f, hs: vec3f, ws: vec3f, zh: f32, beta: f32 };

// the table's frame for an eye at o and a sun towards s: up, the sun's way across it and the third axis, the
// horizon's angle from up (zh) and how far the planet reaches under it (beta)
fn atmo_frame(o: vec3f, s: vec3f, rg: f32) -> AtmoFrame {
    let up = normalize(o);
    var hs = s - up * dot(s, up);
    if (dot(hs, hs) < 1e-12) {
        // the sun straight over or under the eye: any way across will do, the air is the same all round
        hs = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(up.x) > 0.9);
        hs = hs - up * dot(hs, up);
    }
    hs = normalize(hs);
    let beta = asin(clamp(rg / length(o), 0.0, 1.0));
    return AtmoFrame(up, hs, cross(up, hs), 3.14159265 - beta, beta);
}

// the table's coordinates (0..1 each) of direction d
fn atmo_uv(f: AtmoFrame, d: vec3f) -> vec2f {
    let th = acos(clamp(dot(d, f.up), -1.0, 1.0));
    var v: f32;
    if (th < f.zh) {
        v = 0.5 * (1.0 - sqrt(max(1.0 - th / f.zh, 0.0)));
    } else {
        v = 0.5 + 0.5 * sqrt(clamp((th - f.zh) / max(f.beta, 1e-6), 0.0, 1.0));
    }
    return vec2f(atan2(abs(dot(d, f.ws)), dot(d, f.hs)) / 3.14159265, v);
}

// the direction at the table's coordinates, `atmo_uv`'s inverse
fn atmo_dir(f: AtmoFrame, uv: vec2f) -> vec3f {
    var th: f32;
    if (uv.y < 0.5) {
        let c = 1.0 - 2.0 * uv.y;
        th = f.zh * (1.0 - c * c);
    } else {
        let c = 2.0 * uv.y - 1.0;
        th = f.zh + f.beta * c * c;
    }
    let ph = uv.x * 3.14159265;
    return f.up * cos(th) + (f.hs * cos(ph) + f.ws * sin(ph)) * sin(th);
}

// `atmo_ray` from the table (tl the light, to the depth, sm a clamped linear sampler) for an eye at o, the table's
fn atmo_look(tl: texture_3d<f32>, to: texture_3d<f32>, sm: sampler, o: vec3f, d: vec3f, tmax: f32, s: vec3f, sun: vec3f, rg: f32) -> Atmo {
    var out = Atmo(vec3f(0.0), vec3f(1.0));
    let sp = atmo_span(o, d, tmax, rg);
    if (!sp.any) { return out; }
    let uv = atmo_uv(atmo_frame(o, s, rg), d);
    // (texel centres at both ends: the first and last rows are the zenith and the nadir, the middle the horizon)
    let c = (uv * vec2f(f32(ATMO_TW - 1u), f32(ATMO_TH - 1u)) + 0.5) / vec2f(f32(ATMO_TW), f32(ATMO_TH));
    let n = f32(ATMO_STEPS + 1u);
    let fc = clamp((sp.tc - sp.t0) / (sp.t1 - sp.t0) * f32(ATMO_STEPS), 0.0, f32(ATMO_STEPS));
    let l = textureSampleLevel(tl, sm, vec3f(c, (f32(ATMO_STEPS) + 0.5) / n), 0.0).rgb;
    let lc = textureSampleLevel(tl, sm, vec3f(c, (fc + 0.5) / n), 0.0).rgb;
    out.light = atmo_tone(l * sun, o, d, s, rg) * lc / max(l, vec3f(1e-12));
    out.trans = exp(-textureSampleLevel(to, sm, vec3f(c, (fc + 0.5) / n), 0.0).rgb);
    return out;
}

// the sky's light on the clouds from overhead (0) and from round the horizon (1: across from the sun and square to it),
// and how far the eye is out of the air (2, where that sky is not the clouds' own)
fn cl_sky(tl: texture_3d<f32>, to: texture_3d<f32>, sm: sampler, o: vec3f, s: vec3f, sun: vec3f, rg: f32) -> array<vec3f, 3> {
    let up = normalize(o);
    let side = normalize(cross(up, s) + vec3f(1e-5, 0.0, 0.0));
    let back = cross(up, side);
    let a = atmo_look(tl, to, sm, o, up, 1e9, s, sun, rg).light;
    let b = atmo_look(tl, to, sm, o, normalize(side + up * 0.15), 1e9, s, sun, rg).light;
    let c = atmo_look(tl, to, sm, o, normalize(back + up * 0.15), 1e9, s, sun, rg).light;
    return array<vec3f, 3>(a, 0.5 * (b + c), vec3f(1.0 - atmo_k(o, rg)));
}
// ---- end of the air's scattering ----
