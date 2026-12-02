
// ---- the air's scattering (ADR 0342) ----
// Single Rayleigh and Mie scattering of the sun through the planet's air, marched along the view, with the sun's
// light to each step from Schüler's approximation of the Chapman function (no tables) and a soft term for the
// light scattered more than once. Far ground sinks into the air by `L + c * T`, the sky is `L` to the air's top,
// and from orbit the air is a lit rim round the planet. Shared by the sky (shader_sky_fx.wgsl `sky_colour`) and
// the composite (post.wgsl). The planet is small (a 3.9 km sea radius against Earth's 6371 km), so the air is
// Earth's made thicker and lower (the developer's rule: realistic but exaggerated): scale heights of 500 m and
// 150 m, Rayleigh 12 and Mie 2 times Earth's, its top 1500 m over the sea (engine `AIR_TOP_M`). On a world this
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
const ATMO_TOP: f32 = 1500.0;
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
    return ATMO_BR * ATMO_HR * atmo_chapman(ATMO_SUN_X * rg / ATMO_HR, h / ATMO_HR, mu)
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

// The light the air adds along a ray from o (from the planet's centre) along d up to tmax metres, and what it lets
// through; s towards the sun, sun its light above the air, rg the sea radius. The ray stops at the sea's sphere
// (a sky pixel below the horizon is the ground's or the sea's) and outside the air there is nothing.
// A ray that ends in the air (on land, a cloud, the sea) takes the light the unbroken ray would give, as much of
// it as is gathered by where it ends: the whole ray is marched to the air's far side, through the sea's sphere
// too (so there is no seam where a ray stops meeting the sea), and what ends it sooner takes its share of each
// step. By the gain's curve of the short path alone, 300 m of air before land shone half as much again in blue as
// in red and a third of the whole sky's light: a blue wash over all that is seen from a hill (the developer,
// 2026-12-02: "make the blue less intense"; ADR 0353, gi.rs `the_air_scatters_as_air_does`).
fn atmo_ray(o: vec3f, d: vec3f, tmax: f32, s: vec3f, sun: vec3f, rg: f32) -> Atmo {
    // (sun is the light above the air, an eclipse's share already taken off: the caller's)
    var out = Atmo(vec3f(0.0), vec3f(1.0));
    // an eye under the sea level out of the water (a dry crater, a cave): a ray down goes into the planet, no air
    if (dot(o, o) < rg * rg && dot(o, d) < 0.0) { return out; }
    let top = atmo_sphere(o, d, rg + ATMO_TOP);
    let t0 = max(top.x, 0.0);
    let t1 = top.y;
    var tc = min(t1, tmax);
    let sea = atmo_sphere(o, d, rg);
    if (sea.y >= sea.x && sea.x > 0.0) { tc = min(tc, sea.x); }
    if (tc <= t0) { return out; }
    let dt = (t1 - t0) / f32(ATMO_STEPS);
    let mu = dot(d, s);
    let pr = 3.0 / (16.0 * 3.14159265) * (1.0 + mu * mu);
    let g2 = ATMO_G * ATMO_G;
    let pm = 3.0 / (8.0 * 3.14159265) * (1.0 - g2) * (1.0 + mu * mu) / ((2.0 + g2) * pow(1.0 + g2 - 2.0 * ATMO_G * mu, 1.5));
    // the eye's horizon in the air, each step's own from orbit, eased between over the air's top half
    let eye_up = normalize(o);
    let k = 1.0 - smoothstep(ATMO_TOP * 0.5, ATMO_TOP, length(o) - rg);
    var od = vec3f(0.0);
    var l = vec3f(0.0);
    // the same up to where the ray ends, `tc`
    var odc = vec3f(0.0);
    var lc = vec3f(0.0);
    for (var i = 0u; i < ATMO_STEPS; i++) {
        let p = o + d * (t0 + (f32(i) + 0.5) * dt);
        let r = length(p);
        let h = max(r - rg, 0.0);
        let rr = exp(-h / ATMO_HR);
        let rm = exp(-h / ATMO_HM);
        let step = (ATMO_BR * rr + vec3f(ATMO_BME * rm)) * dt;
        let tv = exp(-(od + step * 0.5));
        let up = normalize(mix(p / r, eye_up, k));
        let ts = exp(-atmo_sun_od(p, up, s, rg));
        // the light scattered again: from a sun a little higher, so the twilight sky away from it is not black
        let ts2 = exp(-atmo_sun_od(p, up, normalize(s + up * 0.1), rg));
        let sc = ATMO_BR * rr;
        let sm = ATMO_BM * rm;
        let part = clamp((tc - t0) / dt - f32(i), 0.0, 1.0);
        let add = tv * (ts * (sc * pr + vec3f(sm * pm)) + ts2 * (sc + vec3f(sm)) * (ATMO_MS / (4.0 * 3.14159265))) * dt;
        l += add;
        lc += add * part;
        od += step;
        odc += step * part;
    }
    out.light = ATMO_ROLL * (1.0 - exp(-l * sun * ATMO_GAIN * mix(ATMO_SPACE, 1.0, k)));
    out.trans = exp(-od);
    if (tc < t1) {
        out.light *= lc / max(l, vec3f(1e-12));
        out.trans = exp(-odc);
    }
    return out;
}
// ---- end of the air's scattering ----
