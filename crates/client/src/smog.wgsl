// The smog over what burns (`engine::weather::Weather::smoke`), part of post.wgsl: a brown haze lying in the lowest air, as thick
// over each place as the smoke over that air column (clouds.wgsl's map, layers 6 to 11, green), seen from in it and from afar.
// `u.atmo.w` (weather.rs `smog_word`) holds the height over the sea its thickest part lies up to, whole metres (the ground's round
// the camera), and as its fraction how much of it is drawn; 0: there is none near, and nothing here is asked.

// how fast it thins above that, m, and how far off it is followed
const SMOG_H: f32 = 85.0;
const SMOG_FAR: f32 = 3000.0;
const SMOG_STEPS: i32 = 12;
// what share of an optical depth measured straight up is drawn along the view: the whole of it hid a works from its own gate
const SMOG_SEEN: f32 = 0.7;

// the smoke's optical depth straight up over body-frame direction d (engine `weather::dust_tau`), blended between the columns
fn smog_tau(d: vec3f) -> f32 {
    let at = cl_locate(d, u.cloud.w);
    return exp2(cl_map(at.f, at.xy, u.cloud.w, 6u).g * 10.0) - 1.0;
}

// what the smog between the camera and what is seen `dist` metres off along `d` (0: the sky) adds (rgb) and lets through (a)
fn smog_look(d: vec3f, dist: f32) -> vec4f {
    let m = mat3x3f(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
    let o = (-u.ctr.xyz) * m;
    let e = d * m;
    let sd = normalize(u.sun.xyz * m);
    let foot = u.cloud.z + floor(u.atmo.w);
    let seen = SMOG_SEEN * fract(u.atmo.w) / 0.95;
    // up to where the ray leaves the haze for good (an eye far over it looks down through it: from where it comes in)
    let top = foot + 4.0 * SMOG_H;
    let b = -dot(o, e);
    let disc = top * top - (dot(o, o) - b * b);
    if (disc <= 0.0) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    let near = max(b - sqrt(disc), 0.0);
    let far = min(b + sqrt(disc), min(select(1e9, dist, dist > 0.0), near + SMOG_FAR));
    if (far <= near) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    // brighter towards the sun, as smoke scatters forward
    let c = max(dot(e, sd), 0.0);
    let ph = 0.55 + 0.35 * c * c + 0.5 * pow(c, 16.0);
    var tr = 1.0;
    var l = vec3f(0.0);
    var was = 0.0;
    for (var i = 1; i <= SMOG_STEPS; i++) {
        // short steps near the eye, longer ones far on
        let k = f32(i) / f32(SMOG_STEPS);
        let t = (far - near) * k * k;
        let dt = t - was;
        let x = o + e * (near + was + 0.5 * dt);
        was = t;
        let r = length(x);
        let up = x / r;
        let tau = smog_tau(up);
        if (tau < 0.004) { continue; }
        // (a thick one no thicker to look through: it closes the view, not the screen; an impact's dust is hundreds deep)
        let s = seen * 1.6 * (1.0 - exp(-tau / 1.6)) / SMOG_H * exp(-max(r - foot, 0.0) / SMOG_H);
        let st = exp(-s * dt);
        let day = smoothstep(-0.08, 0.3, dot(up, sd));
        // the sun reddened by the smoke over it, and the sky's light: the day's own, not `sun_col`, which the smoke over the eye
        // has dimmed for what stands under it (lit by that, the haze was darker than the land in it)
        let sun = vec3f(0.88, 0.85, 0.79) * u.sun.w * exp(-tau * vec3f(0.22, 0.36, 0.6)) * ph;
        l += tr * (1.0 - st) * vec3f(0.92, 0.77, 0.56) * ((sun + vec3f(0.22, 0.24, 0.27)) * day + vec3f(0.006, 0.006, 0.008));
        tr *= st;
        if (tr < 0.01) { break; }
    }
    return vec4f(l, tr);
}
