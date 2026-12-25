// An engine's fire (flame.rs): a jet of glowing gas, marched through a box of its own over the finished picture. The gas is told by the
// place in the jet, in cells as the game's other gas is, so it has the grain of the blocks round it.
struct Body {
    cam_hi: vec3f,
    r0: f32,
    cam_lo: vec3f,
    lnq: f32,
    theta: f32,
    half_n: f32,
    _p0: f32,
    _p1: f32,
    rot0: vec4f,
    rot1: vec4f,
    rot2: vec4f,
    ctr: vec4f,
    glow: vec4f,
};
// shader.wgsl's Globals to `bodies`, field for field (as glints.wgsl)
struct Globals {
    view_proj: mat4x4f,
    sun: vec4f,
    bodies: array<Body, 256>, // shader_vertex.wgsl MAX_BODIES
};
// flame.rs `Jet`
struct Jet {
    // the bell's mouth from its body's centre, in the body's frame, and the body's slot
    at: vec3f,
    body: u32,
    // the way it blows, and the bell's radius, m
    dir: vec3f,
    r: f32,
    // how long it is and how far under the mouth the ground, both in radii; the share of the air there; its own number
    len: f32,
    open: f32,
    air: f32,
    seed: f32,
    // its colours: at its heart, in its middle (w: how bright it is), at its edge
    hot: vec4f,
    mid: vec4f,
    edge: vec4f,
};
// flame.rs `Sheath`: the fire round what comes into the air fast, all lengths in its radii but where it says m
struct Sheath {
    // its middle from its body's centre, in the body's frame, and the body's slot
    at: vec3f,
    body: u32,
    // the way it goes, and its radius, m
    dir: vec3f,
    r: f32,
    // two ways across that, and how hot it is, 0 to 1, and how many times as thick it is drawn for an eye far off
    x: vec3f,
    heat: f32,
    y: vec3f,
    thick: f32,
    // how far the hull reaches ahead of its middle and behind it, how long the fire is from the hull's front, and how much gas has streamed by
    front: f32,
    back: f32,
    long: f32,
    gone: f32,
    // no gas nearer the eye than the first, all of it past the second, m; its own number
    near: f32,
    whole: f32,
    seed: f32,
    _p: f32,
    hot: vec4f,
    mid: vec4f,
    edge: vec4f,
    // how far out the hull reaches, at twelve places round it from `x` towards `y`
    round: array<vec4f, 3>,
};
struct View {
    // x: the clock, s; y: the haze a metre
    v: vec4f,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<storage, read> jets: array<Jet>;
@group(1) @binding(1) var<uniform> view: View;
// numbers by chance, one a texel, over and over (flame.rs `grain`)
@group(1) @binding(2) var grain: texture_3d<f32>;
@group(1) @binding(3) var smooth_s: sampler;
@group(1) @binding(4) var<storage, read> sheaths: array<Sheath>;
@group(2) @binding(0) var gbuf: texture_2d<u32>;

// the cells' edge, in radii of the bell; the most steps through the jet, and through the blast, which is wide and even
const CELL: f32 = 0.2;
const STEPS: f32 = 40.0;
const FEW: f32 = 20.0;
// how fast the gas goes, radii a second
const FLOW: f32 = 46.0;
// how much a jet in a vacuum opens, radii a radius
const OPENS: f32 = 0.42;
// `grain`'s texels a side
const GRAIN: f32 = 64.0;
// how many times its thickness over the ground the blast can still be seen
const FADES: f32 = 1.5;

fn turn(b: u32, v: vec3f) -> vec3f {
    return g.bodies[b].rot0.xyz * v.x + g.bodies[b].rot1.xyz * v.y + g.bodies[b].rot2.xyz * v.z;
}
// how wide the jet is `z` radii out
fn wide(j: Jet, z: f32) -> f32 {
    return mix(OPENS, 0.02, j.air) * z + mix(0.95, 1.1, j.air);
}
// how wide the blast lies over the ground it strikes
fn blast(j: Jet) -> f32 { return max(j.len - j.open, 0.0) * 0.75; }
// how thick the blast is `rho` radii from under the jet, `n` (0 to 1) its noise
fn thick(rho: f32, n: f32) -> f32 { return 0.45 + 0.16 * rho * (0.4 + 1.2 * n); }
// the box along the jet: from over the mouth, more where the blast rises past it, to its end or a little into the ground (which is told by the block, so the
// picture's own depth ends it)
fn span(j: Jet) -> vec2f {
    let up = select(0.6, max(0.6, 1.5 * thick(blast(j) * 0.7, 0.6) - j.open), j.len > j.open);
    return vec2f(-up, min(j.len, j.open + 0.6 / j.r));
}
fn half(j: Jet) -> f32 {
    // (`taper` at its widest, and what is torn off)
    let w = wide(j, min(j.len, j.open)) * mix(1.25, 2.0, j.air);
    return select(w, max(w, wide(j, j.open) + blast(j)), j.len > j.open);
}

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f,
    @location(1) @interpolate(flat) i: u32,
    @location(2) @interpolate(flat) at: vec3f,
    @location(3) @interpolate(flat) x: vec3f,
    @location(4) @interpolate(flat) y: vec3f,
    @location(5) @interpolate(flat) z: vec3f,
};

@vertex
fn flame_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Out {
    let j = jets[i];
    var o: Out;
    o.i = i;
    o.at = turn(j.body, (j.at - g.bodies[j.body].cam_hi) - g.bodies[j.body].cam_lo);
    o.z = turn(j.body, j.dir);
    o.x = normalize(cross(o.z, select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(o.z.z) > 0.9)));
    o.y = cross(o.z, o.x);
    // the box's far sides, so the eye may stand in it: two triangles a side
    let side = v / 6u;
    let c = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0))[v % 6u];
    let s = select(-1.0, 1.0, side % 2u == 0u);
    var p = vec3f(c.x * s, c.y, s);
    if (side / 2u == 1u) { p = p.zxy; }
    if (side / 2u == 2u) { p = p.yzx; }
    let w = half(j);
    let l = span(j);
    let q = vec3f(p.xy * w, mix(l.x, l.y, p.z * 0.5 + 0.5)) * j.r;
    o.rel = o.at + o.x * q.x + o.y * q.y + o.z * q.z;
    o.clip = g.view_proj * vec4f(o.rel, 1.0);
    return o;
}

// smooth noise, 0 to 1: the sampler mixes the eight numbers round `p`, the ease is put in its place between them
fn noise(p: vec3f) -> f32 {
    let i = floor(p);
    let f = p - i;
    return textureSampleLevel(grain, smooth_s, (i + 0.5 + f * f * (3.0 - 2.0 * f)) / GRAIN, 0.0).r;
}

// the gas at `p`, in radii from the mouth: its light a radius, and how much it hides
fn gas(j: Jet, p: vec3f) -> vec4f {
    let t = view.v.x;
    let rho = length(p.xy);
    let q = p.z / j.len;
    // the blast over the ground: a sheet that runs outward from under the jet and is torn as it goes
    var sheet = 0.0;
    var hot = 0.0;
    // (noise is what costs: none is asked for where the gas is nothing whatever it says)
    let out = blast(j);
    if (j.len > j.open && rho < out && j.open - p.z < FADES * thick(rho, 1.0)) {
        let way = p.xy / max(rho, 0.1);
        let far = rho / out;
        var n = noise(vec3f(way * 2.2 + j.seed, rho * 0.35 - t * FLOW * 0.30)) * 0.6;
        // (the finer noise only where the coarse leaves gas for it)
        if (1.0 - far > 1.5 * (n - 0.30) * sqrt(far) && j.open - p.z < FADES * thick(rho, n + 0.4)) {
            n += noise(vec3f(way * 5.0 - j.seed, rho * 0.9 - t * FLOW * 0.45)) * 0.4;
            let high = (j.open - p.z) / thick(rho, n);
            let torn = 1.0 - far - 1.5 * (n - 0.30) * sqrt(far);
            sheet = smoothstep(0.0, 0.45, torn) * exp(-high * high * 2.2) * min(out, 1.0) * 1.3 * (1.0 - smoothstep(0.8, 1.0, far));
            hot = clamp(torn * 1.1, 0.0, 1.0);
        }
    }
    var c = vec3f(0.0);
    var hides = sheet * 0.6;
    if (sheet > 0.0) {
        c = mix(mix(j.edge.rgb, j.mid.rgb, smoothstep(0.1, 0.6, hot)), j.hot.rgb, smoothstep(0.55, 1.05, hot) * 0.8) * sheet * 1.4;
    }
    // the jet: frayed by gas torn off its edge, in tongues that run down it, longer and looser further out
    let w = wide(j, max(p.z, 0.0));
    // in the air it swells, then narrows to its end, in a vacuum it only thins out
    let taper = mix(1.0, (1.0 + 0.9 * q) * (1.0 - 0.7 * q * q * q), j.air);
    let frays = mix(0.25, mix(1.0, 1.7, j.air), sqrt(clamp(q, 0.0, 1.0)));
    // (over the mouth there is only the blast)
    if (p.z < -0.6 || q > 1.0 || rho > w * taper * (1.0 + 0.45 * frays)) { return vec4f(c * j.mid.w * 0.5, hides); }
    let loose = mix(1.0 + 0.15 * p.z, 1.0 + 0.6 * q, j.air);
    let big = noise(vec3f(p.xy * 1.1 / loose + j.seed, (p.z - t * FLOW) * 0.26));
    let small = noise(vec3f(p.xy * 2.6 / loose - j.seed, (p.z - t * FLOW * 0.8) * 0.7));
    let n = big * 0.6 + small * 0.4;
    let fray = frays * (n - 0.45);
    let x = rho / (w * taper) + fray;
    let body = 1.0 - smoothstep(0.30, 1.0, x);
    // the same gas over a wider and wider cone
    let cone = p.z * OPENS;
    let thin = mix(1.0 / (1.0 + 0.55 * cone * cone + 0.5 * cone), 1.0, j.air);
    let left = smoothstep(0.0, mix(0.9, 0.35, j.air), 1.0 - q - mix(0.35, 0.55, j.air) * max(fray, 0.0));
    let d = body * left * thin;
    // the heart: whole at the bell, gone halfway out; in it, in air, the bright knots of a jet squeezed by that
    let far = p.z / (j.len * mix(0.30, 0.55, j.air));
    let heart = (1.0 - smoothstep(0.10, 0.75, rho / max(1.0 - far, 0.02) + fray * 0.35)) * step(far, 1.0) * mix(0.55, 1.0, j.air);
    let k = fract(p.z / 2.6 - 0.55) - 0.5;
    let knot = exp(-k * k * 38.0 - rho * rho * 7.0) * j.air * exp(-p.z * 0.13) * step(1.0, p.z) * step(q, 0.8);
    // how hot: white at the heart, its own colour round that, darker where it is torn and at its end
    let warm = clamp(body * 1.25 - 0.75 * q * j.air - 0.35 * max(fray, 0.0) + 0.1, 0.0, 1.0);
    var own = mix(j.edge.rgb, j.mid.rgb, smoothstep(0.05, 0.55, warm));
    own = mix(own, j.hot.rgb, smoothstep(0.6, 1.05, warm) * 0.75 * j.air);
    c += own * d * mix(0.85, 1.5, j.air) + j.hot.rgb * (heart * 4.0 + knot * 5.0);
    hides += d * mix(0.25, 1.1, j.air) + heart * 0.9;
    return vec4f(c * j.mid.w * 0.5, hides);
}

// where a ray from `e` along `d` (in it: `inv`, one through it) is within `r` of the jet's line and between `lo` and `hi` along it: nowhere, the second is the
// smaller
fn within(e: vec3f, d: vec3f, inv: f32, r: f32, lo: f32, hi: f32) -> vec2f {
    let a = max(dot(d.xy, d.xy), 1e-9);
    let b = dot(e.xy, d.xy) / a;
    let h = b * b - (dot(e.xy, e.xy) - r * r) / a;
    if (h <= 0.0) { return vec2f(1e9, -1e9); }
    let z = (vec2f(lo, hi) - e.z) * inv;
    return vec2f(max(-b - sqrt(h), min(z.x, z.y)), min(-b + sqrt(h), max(z.x, z.y)));
}

// how far the next step goes from `s`: `fine` in the jet, `thin` in the blast, else `coarse`, and never past where either begins: there each pixel comes in
// at its own place, or the steps show as shells
fn pace(s: f32, tube: vec2f, low: vec2f, fine: f32, thin: f32, coarse: f32, ign: f32) -> f32 {
    var step = coarse;
    if (s >= low.x && s < low.y) { step = thin; }
    if (s < low.x) { step = min(step, low.x + thin * ign - s); }
    if (s >= tube.x && s < tube.y) { return fine; }
    if (s < tube.x) { step = min(step, tube.x + fine * ign - s); }
    return max(step, 0.01);
}

@fragment
fn flame_fs(o: Out) -> @location(0) vec4f {
    let j = jets[o.i];
    let v = normalize(o.rel);
    // the ray in the jet's own frame, in radii
    let m = mat3x3f(o.x, o.y, o.z);
    let e = (-o.at * m) / j.r;
    let d = v * m;
    let w = half(j);
    let top = span(j);
    let inv = 1.0 / select(d, vec3f(1e-6), abs(d) < vec3f(1e-6));
    let a = (vec3f(-w, -w, top.x) - e) * inv;
    let b = (vec3f(w, w, top.y) - e) * inv;
    var near = max(max(min(a.x, b.x), max(min(a.y, b.y), min(a.z, b.z))), 0.05 / j.r);
    var till = min(max(a.x, b.x), min(max(a.y, b.y), max(a.z, b.z)));
    // only the gas before what the pixel shows
    let wall = bitcast<f32>(textureLoad(gbuf, vec2i(o.clip.xy), 0).y);
    if (wall > 0.0) { till = min(till, wall / j.r); }
    if (near >= till) { discard; }
    // (each pixel starts elsewhere in its first step, or the steps show as shells)
    let ign = fract(52.9829189 * fract(dot(floor(o.clip.xy), vec2f(0.06711056, 0.00583715))));
    let fine = max((till - near) / STEPS, CELL * 0.8);
    let coarse = max((till - near) / FEW, CELL * 0.8);
    // most of the box is empty: only the jet and the blast are walked through
    let out = blast(j);
    let tube = within(e, d, inv.z, wide(j, min(j.len, j.open)) * mix(1.25, 2.0, j.air), -0.6, top.y);
    var walk = tube;
    var low = vec2f(1e9, -1e9);
    if (j.len > j.open) {
        low = within(e, d, inv.z, out, j.open - FADES * thick(out, 1.0), top.y);
        walk = vec2f(min(tube.x, low.x), max(tube.y, low.y));
    }
    near = max(near, walk.x);
    till = min(till, walk.y);
    // (seen from above the blast is thin: its steps are told by the ray's own way through it)
    let thin = clamp((min(till, low.y) - max(near, low.x)) / FEW, CELL * 0.8, coarse);
    var s = near + pace(near, tube, low, fine, thin, coarse, ign) * select(1.0, ign, (near >= tube.x && near < tube.y) || (near >= low.x && near < low.y));
    var light = vec3f(0.0);
    var left = 1.0;
    for (var k = 0; k < 80 && s < till && left > 0.02; k++) {
        let step = pace(s, tube, low, fine, thin, coarse, ign);
        let p = (floor((e + d * s) / CELL) + 0.5) * CELL;
        let f = gas(j, p);
        light += f.rgb * left * step;
        left *= exp(-f.a * step);
        s += step;
    }
    let far = exp(-min(length(o.at), 5000.0) * view.v.y);
    // (bright gas goes towards white, never past it)
    let c = 1.0 - exp(-light);
    return vec4f(c * far, (1.0 - left) * far);
}

// ---- the fire of what comes into the air fast ----

// the most steps through it, and the shortest, in radii
const BURN_STEPS: f32 = 44.0;
const BURN_STEP: f32 = 0.07;
// how far ahead of the hull the air is already on fire
const CAP: f32 = 0.5;

// how thick the fire lies on the hull `u` behind its front, `deep` the hull's length
fn lies(h: Sheath, u: f32, deep: f32) -> f32 { return (0.16 + 0.34 * clamp(u / deep, 0.0, 1.0)) * h.thick; }
fn cap(h: Sheath) -> f32 { return CAP * h.thick; }
// the widest the hull is
fn widest(h: Sheath) -> f32 {
    let m = max(max(h.round[0], h.round[1]), h.round[2]);
    return max(max(m.x, m.y), max(m.z, m.w));
}
fn burn_wide(h: Sheath) -> f32 { return widest(h) + lies(h, 1.0, 1.0) * 1.7; }

struct Burnt {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f,
    @location(1) @interpolate(flat) i: u32,
    @location(2) @interpolate(flat) at: vec3f,
    @location(3) @interpolate(flat) x: vec3f,
    @location(4) @interpolate(flat) y: vec3f,
    @location(5) @interpolate(flat) z: vec3f,
};

@vertex
fn sheath_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Burnt {
    let h = sheaths[i];
    var o: Burnt;
    o.i = i;
    o.at = turn(h.body, (h.at - g.bodies[h.body].cam_hi) - g.bodies[h.body].cam_lo);
    o.x = turn(h.body, h.x);
    o.y = turn(h.body, h.y);
    o.z = turn(h.body, h.dir);
    let side = v / 6u;
    let c = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0))[v % 6u];
    let s = select(-1.0, 1.0, side % 2u == 0u);
    var p = vec3f(c.x * s, c.y, s);
    if (side / 2u == 1u) { p = p.zxy; }
    if (side / 2u == 2u) { p = p.yzx; }
    let w = burn_wide(h);
    let q = vec3f(p.xy * w, mix(h.front - h.long, h.front + cap(h), p.z * 0.5 + 0.5)) * h.r;
    o.rel = o.at + o.x * q.x + o.y * q.y + o.z * q.z;
    o.clip = g.view_proj * vec4f(o.rel, 1.0);
    return o;
}

// how far out the hull reaches on the side of `p`
fn hull_at(h: Sheath, p: vec2f) -> f32 {
    let a = fract(atan2(p.y, p.x) / 6.2831853 + 1.0) * 12.0;
    let k = u32(a) % 12u;
    let n = (k + 1u) % 12u;
    return mix(h.round[k / 4u][k % 4u], h.round[n / 4u][n % 4u], fract(a));
}

// the gas at `p`, in radii from the middle, z the way it goes: its light a radius, and how much it hides
fn burnt(h: Sheath, p: vec3f) -> vec4f {
    let u = h.front - p.z;
    let deep = h.front - h.back;
    let rho = length(p.xy);
    let hull = hull_at(h, p.xy);
    let past = clamp((u - deep) / max(h.long - deep, 0.1), 0.0, 1.0);
    // from the hull's skin (0) to where the fire ends (1): before it a dome of pressed air, along it a layer, behind it all there is
    var x = 0.0;
    var warm = 1.0;
    var full = 1.0;
    if (u < 0.0) {
        let dome = (hull + 0.16 * h.thick) * sqrt(max(1.0 + u / cap(h), 0.0));
        x = rho / max(dome, 0.01);
        x = x * x * x;
        warm = 1.15 - 0.5 * x;
    } else if (u < deep) {
        if (rho < hull) { return vec4f(0.0); }
        x = (rho - hull) / lies(h, u, deep);
        warm = 1.05 - 0.5 * u / deep - 0.45 * x;
        full = 0.75;
    } else {
        // (it closes behind the hull, whose lee is empty for a little)
        let shut = smoothstep(0.0, 0.3, past);
        let lee = hull * (1.0 - shut);
        let end = (hull + lies(h, u, deep)) * pow(1.0 - past, 0.6);
        x = max(rho - lee, 0.0) / max(end - lee, 0.01);
        warm = 0.55 - 0.45 * past - 0.45 * x;
        full = smoothstep(0.4 * lee, lee + 0.01, rho) * pow(1.0 - past, 1.3) * 0.75;
    }
    if (x > 1.45) { return vec4f(0.0); }
    // streaks, drawn out along the way it goes and torn more the farther back
    let s = p.z + h.gone;
    let big = noise(vec3f(p.xy * 2.0 + h.seed, s * 0.35));
    let small = noise(vec3f(p.xy * 5.0 - h.seed, s * 1.1));
    let n = big * 0.6 + small * 0.4 - 0.5;
    let torn = mix(0.35, 1.9, clamp(u / deep, 0.0, 1.0)) + 1.2 * past;
    var d = 1.0 - smoothstep(0.15, 1.0, x + torn * n);
    d *= full;
    d *= smoothstep(0.0, 1.0, h.heat) * 0.85 + 0.15;
    warm = clamp(warm - 0.9 * n - 0.35 * (1.0 - h.heat), 0.0, 1.0);
    var own = mix(h.edge.rgb, h.mid.rgb, smoothstep(0.05, 0.5, warm));
    own = mix(own, h.hot.rgb, smoothstep(0.55, 1.0, warm));
    return vec4f(own * d * (1.6 + 3.0 * warm * warm) * h.mid.w, d * (0.9 + 1.6 * (1.0 - warm)));
}

@fragment
fn sheath_fs(o: Burnt) -> @location(0) vec4f {
    let h = sheaths[o.i];
    let v = normalize(o.rel);
    let m = mat3x3f(o.x, o.y, o.z);
    let e = (-o.at * m) / h.r;
    let d = v * m;
    let inv = 1.0 / select(d, vec3f(1e-6), abs(d) < vec3f(1e-6));
    let walk = within(e, d, inv.z, burn_wide(h), h.front - h.long, h.front + cap(h));
    var near = max(max(walk.x, 0.05 / h.r), h.near / h.r);
    var till = walk.y;
    let wall = bitcast<f32>(textureLoad(gbuf, vec2i(o.clip.xy), 0).y);
    if (wall > 0.0) { till = min(till, wall / h.r); }
    if (near >= till) { discard; }
    let ign = fract(52.9829189 * fract(dot(floor(o.clip.xy), vec2f(0.06711056, 0.00583715))));
    let step = max((till - near) / BURN_STEPS, BURN_STEP);
    var light = vec3f(0.0);
    var left = 1.0;
    for (var s = near + step * ign; s < till && left > 0.02; s += step) {
        // (not in cells as the jet is: seen along its length, as its pilot sees it, a row of them shows as a line)
        let f = burnt(h, e + d * s) * smoothstep(h.near, h.whole + 0.01, s * h.r);
        light += f.rgb * left * step;
        left *= exp(-f.a * step);
    }
    let far = exp(-min(length(o.at), 5000.0) * view.v.y);
    return vec4f((1.0 - exp(-light)) * far, (1.0 - left) * far);
}
