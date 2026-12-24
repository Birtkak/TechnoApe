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
struct View {
    // x: the clock, s; y: the haze a metre
    v: vec4f,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<storage, read> jets: array<Jet>;
@group(1) @binding(1) var<uniform> view: View;
@group(2) @binding(0) var gbuf: texture_2d<u32>;

// the cells' edge and the farthest step, in radii of the bell
const CELL: f32 = 0.2;
const STEPS: f32 = 40.0;
// how fast the gas goes, radii a second
const FLOW: f32 = 46.0;
// how much a jet in a vacuum opens, radii a radius
const OPENS: f32 = 0.42;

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

fn hash(p: vec3f) -> f32 {
    var q = vec3u(vec3i(p)) * vec3u(1597334673u, 3812015801u, 2798796415u);
    var h = q.x ^ q.y ^ q.z;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    return f32((h >> 8u) & 65535u) / 65535.0;
}
// smooth noise, 0 to 1
fn noise(p: vec3f) -> f32 {
    let i = floor(p);
    var f = p - i;
    f = f * f * (3.0 - 2.0 * f);
    let e = vec2f(0.0, 1.0);
    let a = mix(mix(hash(i + e.xxx), hash(i + e.yxx), f.x), mix(hash(i + e.xyx), hash(i + e.yyx), f.x), f.y);
    let b = mix(mix(hash(i + e.xxy), hash(i + e.yxy), f.x), mix(hash(i + e.xyy), hash(i + e.yyy), f.x), f.y);
    return mix(a, b, f.z);
}

// the gas at `p`, in radii from the mouth: its light a radius, and how much it hides
fn gas(j: Jet, p: vec3f) -> vec4f {
    let t = view.v.x;
    let rho = length(p.xy);
    let q = p.z / j.len;
    // the blast over the ground: a sheet that runs outward from under the jet and is torn as it goes
    var sheet = 0.0;
    var hot = 0.0;
    if (j.len > j.open) {
        let out = blast(j);
        let way = p.xy / max(rho, 0.1);
        let n = noise(vec3f(way * 2.2 + j.seed, rho * 0.35 - t * FLOW * 0.30)) * 0.6 + noise(vec3f(way * 5.0 - j.seed, rho * 0.9 - t * FLOW * 0.45)) * 0.4;
        let far = clamp(rho / max(out, 0.1), 0.0, 1.0);
        let high = (j.open - p.z) / thick(rho, n);
        let torn = 1.0 - far - 1.5 * (n - 0.30) * sqrt(far);
        sheet = smoothstep(0.0, 0.45, torn) * exp(-high * high * 2.2) * min(out, 1.0) * 1.3 * (1.0 - smoothstep(0.8, 1.0, rho / max(out, 0.1)));
        hot = clamp(torn * 1.1, 0.0, 1.0);
    }
    // the jet: frayed by gas torn off its edge, in tongues that run down it, longer and looser further out
    let w = wide(j, max(p.z, 0.0));
    let loose = mix(1.0 + 0.15 * p.z, 1.0 + 0.6 * q, j.air);
    let big = noise(vec3f(p.xy * 1.1 / loose + j.seed, (p.z - t * FLOW) * 0.26));
    let small = noise(vec3f(p.xy * 2.6 / loose - j.seed, (p.z - t * FLOW * 0.8) * 0.7));
    let n = big * 0.6 + small * 0.4;
    let fray = mix(0.25, mix(1.0, 1.7, j.air), sqrt(clamp(q, 0.0, 1.0))) * (n - 0.45);
    // in the air it swells, then narrows to its end, in a vacuum it only thins out
    let taper = mix(1.0, (1.0 + 0.9 * q) * (1.0 - 0.7 * q * q * q), j.air);
    let x = rho / (w * taper) + fray;
    let body = 1.0 - smoothstep(0.30, 1.0, x);
    // the same gas over a wider and wider cone
    let cone = p.z * OPENS;
    let thin = mix(1.0 / (1.0 + 0.55 * cone * cone + 0.5 * cone), 1.0, j.air);
    let left = smoothstep(0.0, mix(0.9, 0.35, j.air), 1.0 - q - mix(0.35, 0.55, j.air) * max(fray, 0.0));
    // (over the mouth there is only the blast)
    let mouth = step(-0.6, p.z);
    let d = body * left * thin * mouth;
    // the heart: whole at the bell, gone halfway out; in it, in air, the bright knots of a jet squeezed by that
    let far = p.z / (j.len * mix(0.30, 0.55, j.air));
    let heart = (1.0 - smoothstep(0.10, 0.75, rho / max(1.0 - far, 0.02) + fray * 0.35)) * step(far, 1.0) * mix(0.55, 1.0, j.air) * mouth;
    let k = fract(p.z / 2.6 - 0.55) - 0.5;
    let knot = exp(-k * k * 38.0 - rho * rho * 7.0) * j.air * exp(-p.z * 0.13) * step(1.0, p.z) * step(q, 0.8);
    // how hot: white at the heart, its own colour round that, darker where it is torn and at its end
    let warm = clamp(body * 1.25 - 0.75 * q * j.air - 0.35 * max(fray, 0.0) + 0.1, 0.0, 1.0);
    var c = mix(j.edge.rgb, j.mid.rgb, smoothstep(0.05, 0.55, warm));
    c = mix(c, j.hot.rgb, smoothstep(0.6, 1.05, warm) * 0.75 * j.air);
    c = c * d * mix(0.85, 1.5, j.air) + j.hot.rgb * (heart * 4.0 + knot * 5.0);
    c += mix(mix(j.edge.rgb, j.mid.rgb, smoothstep(0.1, 0.6, hot)), j.hot.rgb, smoothstep(0.55, 1.05, hot) * 0.8) * sheet * 1.4;
    return vec4f(c * j.mid.w * 0.5, d * mix(0.25, 1.1, j.air) + heart * 0.9 + sheet * 0.6);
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
    let step = max((till - near) / STEPS, CELL * 0.8);
    var s = near + step * ign;
    var light = vec3f(0.0);
    var left = 1.0;
    for (var k = 0; k < 41 && s < till && left > 0.02; k++) {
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
