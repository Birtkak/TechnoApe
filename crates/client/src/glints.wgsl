// The lights seen from far (glints.rs): the light a far lamp throws on what is round it, the bulbs of the machines' signal lights, and the
// points of light themselves with a soft glow round them. Drawn in the screen's pass, laid over the finished picture.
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
// shader.wgsl's Globals to `stars`, field for field (as overlay.wgsl)
struct Globals {
    view_proj: mat4x4f,
    sun: vec4f,
    bodies: array<Body, 256>, // shader_vertex.wgsl MAX_BODIES
    inv_vp: mat4x4f,
    sun_pos: vec4f,
    sun_col: vec4f,
    moon_col: vec4f,
    sky: vec4f,
    n_lamps: vec4u,
    stars: array<vec4f, 3>,
};
struct Light {
    // from its body's centre, in the body's frame; the body's slot, bits 8-11 what it is, 12-15 how it shines, 16-23 where in its beat
    at: vec3f,
    what: u32,
    // w: how many lights it stands for
    col: vec4f,
    // two sides of its cell (`oct`), and how many cells are free to the wall: 4 bits a side (+x, -x, +up, -up, +z, -z), 15 none near
    x: u32,
    z: u32,
    room: u32,
    _p: u32,
};
struct View {
    // x: the clock, s; y: the haze a metre; z: how large a pixel is at 1 m; w: how bright all of it is
    v: vec4f,
    // the scene's width and height, px
    size: vec4f,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var<storage, read> lights: array<Light>;
@group(1) @binding(1) var<uniform> view: View;
@group(2) @binding(0) var albedo: texture_2d<f32>;
@group(2) @binding(1) var gbuf: texture_2d<u32>;

// what a light is (glints.rs `Is`)
const LAMP: u32 = 0u;
const SIGN: u32 = 1u;
const PANE: u32 = 2u;
// how it shines
const STILL: u32 = 0u;
const FLICKERS: u32 = 1u;
const BREATHES: u32 = 2u;
const BLINKS: u32 = 3u;

fn oct(e: u32) -> vec3f {
    let o = unpack2x16snorm(e);
    var n = vec3f(o, 1.0 - abs(o.x) - abs(o.y));
    let t = max(-n.z, 0.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}
fn turn(b: u32, v: vec3f) -> vec3f {
    return g.bodies[b].rot0.xyz * v.x + g.bodies[b].rot1.xyz * v.y + g.bodies[b].rot2.xyz * v.z;
}
// where light `l` is from the camera, in its frame
fn place(l: Light) -> vec3f {
    let b = l.what & 255u;
    return turn(b, (l.at - g.bodies[b].cam_hi) - g.bodies[b].cam_lo);
}
fn is_a(l: Light) -> u32 { return (l.what >> 8u) & 15u; }
// how bright it is now, by its beat
fn beat(l: Light) -> f32 {
    let t = view.v.x + f32((l.what >> 16u) & 255u) / 16.0;
    switch (l.what >> 12u) & 15u {
        case 1u: { return 0.86 + 0.09 * sin(t * 9.0) + 0.05 * sin(t * 23.0 + 1.0); }
        case 2u: { return 0.45 + 0.55 * (0.5 + 0.5 * cos(view.v.x * 2.1)); }
        // (two short blinks a turn, all of them together: a hall that stopped calls as one)
        case 3u: {
            let s = fract(view.v.x / 1.6);
            return select(0.12, 1.0, s < 0.14 || (s > 0.26 && s < 0.40));
        }
        default: { return 1.0; }
    }
}
// 1 by night at the light, 0 by day
fn dark(l: Light) -> f32 {
    return 1.0 - smoothstep(-0.14, 0.12, dot(turn(l.what & 255u, normalize(l.at)), normalize(g.sun_pos.xyz)));
}

// ---- the light thrown on what is round a far lamp ----
// The near ones are traced (shader_light.wgsl `lamp_light`, to 48 m): this takes over from there, without a ray. A room keeps its light in by the
// distance to its walls along the six sides of the lamp's cell.
const NEAR_M: f32 = 40.0;
const TRACED_M: f32 = 48.0;
const REACH: f32 = 14.0;
const SIGN_REACH: f32 = 2.2;

struct PoolOut {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
    @location(1) @interpolate(flat) at: vec3f,
    @location(2) @interpolate(flat) col: vec3f,
    @location(3) @interpolate(flat) i: u32,
    @location(4) @interpolate(flat) reach: f32,
};
fn corner(v: u32) -> vec2f {
    return vec2f(select(-1.0, 1.0, v == 1u || v == 2u || v == 4u), select(-1.0, 1.0, v == 2u || v == 4u || v == 5u));
}

@vertex
fn pool_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> PoolOut {
    let l = lights[i];
    let p = place(l);
    let d = length(p);
    let sign = is_a(l) == SIGN;
    let r = select(REACH, SIGN_REACH, sign);
    var o: PoolOut;
    o.i = i;
    o.at = p;
    o.reach = r;
    // (a lamp past the traced ones; a signal light has no traced light at any distance, and is lost in the picture at 70 m)
    let k = select(smoothstep(NEAR_M, TRACED_M, d) * (1.0 - smoothstep(320.0, 400.0, d)), 1.0 - smoothstep(45.0, 70.0, d), sign);
    o.col = l.col.rgb * k * beat(l) * exp(-d * view.v.y);
    if (k <= 0.0 || is_a(l) == PANE || l.col.w == 0.0) {
        o.clip = vec4f(0.0, 0.0, 2.0, 1.0);
        return o;
    }
    let f = p / max(d, 1e-3);
    if (d < r * 1.3) {
        // the camera is in its light, or about: the whole screen
        let q = corner(v);
        let far = g.inv_vp * vec4f(q, 0.5, 1.0);
        o.ray = far.xyz / far.w;
        o.clip = vec4f(q, 1.0, 1.0);
        return o;
    }
    let side = normalize(cross(f, select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(f.z) > 0.9)));
    let up = cross(side, f);
    let wide = r * d / sqrt(d * d - r * r);
    let c = corner(v);
    let q = p + (side * c.x + up * c.y) * wide;
    o.ray = q;
    o.clip = g.view_proj * vec4f(q, 1.0);
    // (tested as near as its light comes: hidden behind a hill, none of it is worked out)
    let near = g.view_proj * vec4f(p - f * r, 1.0);
    o.clip.z = near.z / near.w * o.clip.w;
    return o;
}

fn gb_normal(e: u32) -> vec3f { return oct(e); }

@fragment
fn pool_fs(o: PoolOut) -> @location(0) vec4f {
    let px = vec2i(o.clip.xy);
    let e = textureLoad(gbuf, px, 0).xy;
    let dist = bitcast<f32>(e.y);
    if (dist <= 0.0) { discard; }
    let q = normalize(o.ray) * dist - o.at;
    let d2 = dot(q, q);
    if (d2 > o.reach * o.reach) { discard; }
    let l = lights[o.i];
    // to its cell's walls
    let b = l.what & 255u;
    let up = turn(b, normalize(l.at));
    let c = vec3f(dot(q, turn(b, oct(l.x))), dot(q, up), dot(q, turn(b, oct(l.z))));
    var out_by = -1.0;
    for (var a = 0u; a < 3u; a++) {
        let hi = f32((l.room >> (a * 8u)) & 15u);
        let lo = f32((l.room >> (a * 8u + 4u)) & 15u);
        if (hi < 15.0) { out_by = max(out_by, c[a] - hi - 0.5); }
        if (lo < 15.0) { out_by = max(out_by, -c[a] - lo - 0.5); }
    }
    // (a far wall is drawn half a metre off, by its coarse cells)
    let slack = 0.35 + dist * 0.002;
    let kept = 1.0 - smoothstep(slack, slack + 0.4, out_by);
    if (kept <= 0.0) { discard; }
    let n = gb_normal(e.x);
    let ndl = clamp(dot(n, -q) / sqrt(max(d2, 0.01)) * 0.85 + 0.15, 0.0, 1.0);
    let x = 1.0 - d2 / (o.reach * o.reach);
    // (as `lamp_light` falls off; a signal light's in its small reach)
    let fall = select(x * x * 2.0 / (1.0 + 0.1 * d2), x * x * 0.55 / (0.25 + d2), is_a(l) == SIGN);
    // (dark ground by night shows a lamp's own colour more than its grass's green: a share of it by brightness alone; and brighter than the traced
    // ones, which have the light their walls throw back besides)
    let own = textureLoad(albedo, px, 0).rgb;
    let seen = mix(own, vec3f(dot(own, vec3f(0.3, 0.6, 0.1)) + 0.012), select(0.6, 0.0, is_a(l) == SIGN)) * select(4.0, 1.0, is_a(l) == SIGN);
    let c3 = o.col * fall * ndl * kept * seen;
    return vec4f(c3 / (1.0 + 0.35 * max(c3.r, max(c3.g, c3.b))) * view.v.w, 0.0);
}

// ---- the bulb of a machine's signal light, a small glass cube on its top ----
struct BulbOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(flat) col: vec3f,
};
@vertex
fn bulb_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> BulbOut {
    let l = lights[i];
    var o: BulbOut;
    let p = place(l);
    if (is_a(l) != SIGN || length(p) > 90.0 || l.col.w == 0.0) {
        o.clip = vec4f(0.0, 0.0, 2.0, 1.0);
        return o;
    }
    let b = l.what & 255u;
    let axes = mat3x3f(turn(b, oct(l.x)), turn(b, normalize(l.at)), turn(b, oct(l.z)));
    // (face v / 6: its axis and side)
    let f = v / 6u;
    let a = f / 2u;
    let s = select(-1.0, 1.0, (f & 1u) == 0u);
    let c = corner(v % 6u);
    var q = vec3f(0.0);
    q[a] = s;
    q[(a + 1u) % 3u] = c.x;
    q[(a + 2u) % 3u] = c.y;
    let half = l.col.w * vec3f(0.05, 0.04, 0.05);
    o.clip = g.view_proj * vec4f(p + axes * (q * half), 1.0);
    // its glass by its own light, the sides a little darker than the top so it has a shape
    let shade = select(select(0.62, 0.78, a == 0u), 1.0, f == 2u);
    let on = beat(l);
    o.col = mix(l.col.rgb * 0.16, l.col.rgb * 0.8 + vec3f(0.22), on) * shade;
    return o;
}
@fragment
fn bulb_fs(o: BulbOut) -> @location(0) vec4f {
    return vec4f(o.col * view.v.w, 1.0);
}

// ---- the points of light ----
struct GlintOut {
    @builtin(position) clip: vec4f,
    // in pixels from its middle
    @location(0) off: vec2f,
    @location(1) @interpolate(flat) col: vec3f,
    // its hard middle's half width and its glow's, px; how bright each is
    @location(2) @interpolate(flat) size: vec4f,
};
@vertex
fn glint_vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> GlintOut {
    let l = lights[i];
    let kind = is_a(l);
    var o: GlintOut;
    let p = place(l);
    let d = length(p);
    let night = dark(l);
    let px = 1.0 / (view.v.z * max(d, 0.1));
    let many = l.col.w;
    // (the least sizes are a 900-line screen's)
    let fine = clamp(view.size.y / 900.0, 0.8, 2.5);
    var core = 0.0;
    var glow = 0.0;
    var bright = vec2f(0.0);
    if (kind == SIGN) {
        // near, the bulb is there itself and has only a glow; far, a point that stays two pixels wide
        core = clamp(0.06 * px * many, 1.0 * fine, 3.0 * fine);
        glow = clamp(0.55 * px * many, 3.5 * fine, 90.0 * fine);
        let far = 1.0 - smoothstep(700.0, 1100.0, d);
        bright = vec2f(smoothstep(25.0, 80.0, d) * mix(0.75, 1.0, night), mix(0.10, 0.42, night) * mix(1.0, 0.8, smoothstep(100.0, 700.0, d))) * far * beat(l);
    } else {
        let far = smoothstep(NEAR_M, TRACED_M + 8.0, d);
        // (many in one point: larger and brighter, not by their number but as the eye takes it)
        let k = 1.0 + 0.45 * log2(max(many, 1.0));
        // (past the thrown light the glow is the lit ground round it: a base from orbit is a warm patch with sparks in it)
        let ground = smoothstep(250.0, 400.0, d);
        core = clamp(0.2 * px, 1.0 * fine, 3.0 * fine) * min(k, 1.0 + 0.18 * log2(max(many, 1.0)));
        glow = clamp(mix(2.4, 9.0, ground) * px, 6.0 * fine, 70.0 * fine) * min(k, 2.6);
        // (from orbit a base is a spark, a big one a small town's)
        let dim = 1.0 / (1.0 + d / 60000.0);
        bright = vec2f(0.95, 0.42 * min(k, 2.0)) * far * night * sqrt(dim) * beat(l);
        if (kind == PANE) { bright *= vec2f(0.6, 0.8); core = clamp(0.45 * px, 1.0 * fine, 14.0 * fine); }
    }
    // (under a roof: not seen from over it, whatever the far land's coarse roof hides)
    if (kind == LAMP && ((l.room >> 8u) & 15u) < 15u) {
        bright *= 1.0 - smoothstep(0.25, 0.5, dot(-p / max(d, 0.1), turn(l.what & 255u, normalize(l.at))));
    }
    bright *= exp(-min(d, 5000.0) * view.v.y);
    // (none of a body without a slot: glints.rs `upload`)
    if (max(bright.x, bright.y) < 0.004 || many == 0.0) {
        o.clip = vec4f(0.0, 0.0, 2.0, 1.0);
        return o;
    }
    // stood out of its own block towards the eye
    let out = select(0.95, 0.12, kind == SIGN) + d * 0.0015;
    let c = g.view_proj * vec4f(p * max(1.0 - out / max(d, 0.1), 0.05), 1.0);
    let q = corner(v);
    let half = max(glow, core + 1.0);
    o.off = q * half;
    let mid = g.view_proj * vec4f(p, 1.0);
    if (mid.w <= 0.0) {
        o.clip = vec4f(0.0, 0.0, 2.0, 1.0);
        return o;
    }
    o.clip = vec4f(mid.xy / mid.w + q * half * 2.0 / view.size.xy, c.z / c.w, 1.0);
    o.col = l.col.rgb / max(max(l.col.r, max(l.col.g, l.col.b)), 1e-3);
    o.size = vec4f(core, glow, bright);
    return o;
}
@fragment
fn glint_fs(o: GlintOut) -> @location(0) vec4f {
    let r = length(o.off);
    let mid = clamp(o.size.x + 0.5 - r, 0.0, 1.0) * o.size.z;
    let x = max(1.0 - r / o.size.y, 0.0);
    let glow = x * x * x * o.size.w;
    let c = mix(o.col, vec3f(1.0), 0.35) * mid + o.col * glow;
    return vec4f(c * view.v.w, 0.0);
}
