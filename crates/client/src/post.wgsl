// The bounce light's denoiser and the composite (ADR 0022, at half resolution since ADR 0025 C). `gi_trace`
// (shader.wgsl) leaves one noisy sample per 2x2 pixels, traced from one of them in turn (`guide`). `temporal`
// adds it to that half-resolution pixel's history, found where the same point was last frame (checked by
// normal and distance); `atrous` smooths the result three times with a 3x3 kernel, 1, 2 and 4 half-pixels
// apart, across edges only where the guides' normals and planes agree; `fs_composite` takes the four nearest
// half-resolution values, weighted the same way against each full pixel, times albedo, onto the direct light.

struct Post {
    prev_vp: mat4x4f,
    rays: mat4x4f, // x: the view ray through the screen's top-left corner, y and z its change across x and y
    delta: vec4f,  // the camera's move since last frame, in the camera's frame; w 1 to drop the history
    cfg: vec4u,    // x the frames a history holds at most, y the smoothing step, z the frame number,
                   // w 1 when the bounce light is off
    tune: vec4f,   // rgb the flat fill that stands in for the bounce then; w the screen's brightness
    air: vec4f,    // rgb the air's colour at the horizon; w how fast the ground fades into it, per metre
    amb: vec4f,    // x how much stronger the bounce light is drawn (the sky's light in the shadows: it
                   // reaches only where the bounce rays did, so a cave stays dark); y the fog per metre with
                   // the camera under water, 0 above, negative inside lava, and z the light down there (ADR 0071); w the body the
                   // camera is on, whose ground alone fades into the air
    // the clouds (ADR 0076, clouds.wgsl): the planet's centre from the camera (w its sea's radius, 0 for no
    // clouds), its frame in the camera's (columns), the sun's direction (w the daylight at the camera), its
    // light over the air (w the Clouds setting), the sky's light on them (w a lightning flash), `Globals::cloud`
    ctr: vec4f,
    rot0: vec4f,
    rot1: vec4f,
    rot2: vec4f,
    sun: vec4f,
    sun_col: vec4f,
    sky_amb: vec4f,
    cloud: vec4f,
    // y how bright an aurora is in view (0: none; `aur` has the rest), z the home's sea radius, w the sky's clock in its hour, s
    aurora: vec4f,
    // the scattered air (ADR 0342, atmo.wgsl): x the planet's sea radius (0: the flat fade of ADR 0030 instead),
    // y the overcast's share (that flat fade's under cloud), z how much of the debris ring is drawn (`ring`), w how high
    // the smog lies and how much of it is drawn (0: none near, smog.wgsl); atmo_sun the sun's light above the air,
    // its w how much a molten world glows up at the clouds (frame.rs `ember`)
    atmo: vec4f,
    atmo_sun: vec4f,
    // the clouds' last half-resolution picture: the view it was drawn by, the camera's move since (w 1: there is none to use)
    cl_vp: mat4x4f,
    cl_move: vec4f,
    // the players and animals near the camera and how they moved since last frame (`moved`)
    movers: array<mat3x4f, 16>,
    // for rebuild.wgsl: last frame's view, the camera's move since (w 1: no last frame), and how far the view was moved
    // over the screen (a part of a pixel, as a share of it) this frame (xy) and last (zw)
    was_vp: mat4x4f,
    was_move: vec4f,
    jit: vec4f,
    // the air of a world whose cloud never opens (murk.wgsl, frame.rs `murk_post`): its centre from the camera and its datum's
    // radius; the turn from the camera's frame to its own; the haze's colour at the camera and how much it takes a metre at the
    // ground (0: there is none); the deck's foot and top over the datum, the haze's scale height, m, and the clock
    // (then x: how high over the datum the haze lies round the camera, yzw the deck's colour in the sun; then x: how heaped its billows are)
    murk: array<vec4f, 6>,
    // the monolith's light in the air round it (frame.rs `aura`): the middle of its foot and of its top from the camera; how
    // bright (0: there is none in view) and how far from its middle its sides are, m
    aura: array<vec4f, 4>,
    // the air of a gas planet near the camera (deep.wgsl, deep.rs `Look::gpu`): its middle from the camera and its radius (0: none
    // near); the turn from the camera's axes to the gas's; the camera's place in the drifting clouds and how many decks there are;
    // the heat at the cloud tops, C, and its rise a metre, the camera's height over them, m, and how far this look is faded in;
    // each deck's top and foot, m under the cloud tops, what it takes of the light a metre, its share of cloud; and its colour;
    // the stroke of lightning, from the camera, and its light
    // and the colours of its clear gas: what it takes of the light a metre of depth, and what it gives back high over the clouds, among
    // the top ones, and far down
    deep: array<vec4f, 32>,
    // the jets of the nearest world's geysers (plume.wgsl); in Europa's sea its lamps (`sea_lit`)
    jets: array<vec4f, 65>,
    // the air's veil (ADR 0633, frame.rs `veil`): the planet's centre from the camera and the radius the
    // fog lies on; the fog's colour and how much it takes a metre there (0: none); its scale height, how near it begins, m, the
    // clock it drifts by, and how bright a rainbow stands (0: none); the sun's light through the air, and the sea's radius
    veil: array<vec4f, 4>,
    // the auroras and the thin haze of the world the camera is at (aurora.rs `Gpu`)
    aur: array<vec4f, 10>,
    // the middle of a strike's fireball from the camera, and how far round it its light is as strong as day's (0: there is none)
    blaze: vec4f,
};

@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var gbuf: texture_2d<u32>;
@group(0) @binding(3) var gbuf_prev: texture_2d<u32>;
@group(0) @binding(4) var hist_prev: texture_2d<f32>;
@group(0) @binding(5) var dst: texture_storage_2d<rgba16float, write>;

// the G-buffer's normal, folded onto an octahedron as two 16-bit numbers (ADR 0025, J2; `gb_pack` in shader.wgsl)
fn gb_normal(e: u32) -> vec3f {
    let o = unpack2x16snorm(e);
    var n = vec3f(o, 1.0 - abs(o.x) - abs(o.y));
    let t = max(-n.z, 0.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}

// a G-buffer pixel as normal (xyz) and distance (w, 0 for the sky)
fn gload(t: texture_2d<u32>, q: vec2i) -> vec4f {
    let e = textureLoad(t, q, 0).xy;
    return vec4f(gb_normal(e.x), bitcast<f32>(e.y));
}

// the point a full-resolution pixel shows, from the camera: the view ray is affine across the screen
fn point_at(px: vec2i, dist: f32) -> vec3f {
    let uv = (vec2f(px) + 0.5) / vec2f(textureDimensions(gbuf));
    return normalize(u.rays[0].xyz + uv.x * u.rays[1].xyz + uv.y * u.rays[2].xyz) * dist;
}

// the full-resolution pixel a half-resolution one was traced from this frame (gi_trace's order)
fn guide(hp: vec2i) -> vec2i {
    var at = array<vec2i, 4>(vec2i(0, 0), vec2i(1, 1), vec2i(1, 0), vec2i(0, 1));
    return min(hp * 2 + at[u.cfg.z % 4u], vec2i(textureDimensions(gbuf)) - 1);
}

// how much a guide at q with G-buffer gq counts for the point p0 with normal n0 at distance d0
fn edge_w(n0: vec3f, p0: vec3f, d0: f32, q: vec2i, gq: vec4f) -> f32 {
    return edge_wp(n0, p0, d0, gq.xyz, point_at(q, gq.w));
}
// the same with the guide's normal nq and point pq already known
fn edge_wp(n0: vec3f, p0: vec3f, d0: f32, nq: vec3f, pq: vec3f) -> f32 {
    let wn = pow(max(dot(n0, nq), 0.0), 32.0);
    let plane = abs(dot(n0, pq - p0));
    return wn * exp(-plane / (0.03 + 0.004 * d0));
}

// ---- the movers (ADR 0451) ----
// Where point p (from the camera) on a moving body was last frame, in this frame's camera: m's columns are its feet
// from the camera and its radius (0: none), its up and its height, its feet's move and its turn about its up since
// last frame. w 0 where p is not on it (the ground it stands on is not)
fn moved(p: vec3f, m: mat3x4f) -> vec4f {
    let d = p - m[0].xyz;
    let up = m[1].xyz;
    let h = dot(d, up);
    if (h < 0.03 || h > m[1].w || dot(d, d) - h * h > m[0].w * m[0].w) { return vec4f(p, 0.0); }
    let side = d - up * h;
    let a = -m[2].w;
    return vec4f(m[0].xyz - m[2].xyz + up * h + side * cos(a) + cross(up, side) * sin(a), 1.0);
}
// ---- end of the movers ----

@compute @workgroup_size(8, 8)
fn temporal(@builtin(global_invocation_id) id: vec3u) {
    let hs = vec2i(textureDimensions(src));
    let size = vec2i(textureDimensions(gbuf));
    let hp = vec2i(id.xy);
    if (hp.x >= hs.x || hp.y >= hs.y) { return; }
    let s = guide(hp);
    let gb = gload(gbuf, s);
    let held = textureLoad(gbuf, s, 0).y & 1u;
    if (gb.w <= 0.0) {
        textureStore(dst, hp, vec4f(0.0));
        return;
    }
    let ns = textureLoad(src, hp, 0);
    let cur = ns.rgb;
    let usable = ns.a > 0.0;
    // where this point was on screen last frame
    var at = point_at(s, gb.w);
    var cap = f32(u.cfg.x);
    for (var k = 0; k < 16 && u.movers[k][0].w > 0.0; k++) {
        let m = moved(at, u.movers[k]);
        // (a shorter history while it moves: its limbs swing besides)
        if (m.w > 0.0) { at = m.xyz; if (any(abs(u.movers[k][2]) > vec4f(1e-4))) { cap = min(cap, 12.0); } break; }
    }
    let was = at + u.delta.xyz;
    let c = u.prev_vp * vec4f(was, 1.0);
    // what is in hand goes along with the camera: it was at this very pixel, not where the world there was, which
    // slid its old light over it at every step (the developer's clip, 2026-12-16)
    let far = select(length(was), gb.w, held == 1u);
    var len = 1.0;
    var out = cur;
    if (u.delta.w == 0.0 && (c.w > 0.0 || held == 1u)) {
        let uv = c.xy / c.w;
        let q = select(vec2i(vec2f((uv.x + 1.0) * 0.5, (1.0 - uv.y) * 0.5) * vec2f(size)), s, held == 1u);
        if (all(q >= vec2i(0)) && all(q < size)) {
            let pg = gload(gbuf_prev, q);
            let same = (textureLoad(gbuf_prev, q, 0).y & 1u) == held && abs(pg.w - far) < 0.04 * pg.w + 0.05 && dot(pg.xyz, gb.xyz) > 0.9;
            if (same) {
                let h = textureLoad(hist_prev, min(q / 2, hs - 1), 0);
                if (usable) {
                    len = min(h.a + 1.0, cap);
                    out = mix(h.rgb, cur, 1.0 / len);
                } else {
                    len = h.a;
                    out = h.rgb;
                }
            }
        }
    }
    textureStore(dst, hp, vec4f(out, len));
}

@compute @workgroup_size(8, 8)
fn atrous(@builtin(global_invocation_id) id: vec3u) {
    let hs = vec2i(textureDimensions(src));
    let hp = vec2i(id.xy);
    if (hp.x >= hs.x || hp.y >= hs.y) { return; }
    let s0 = guide(hp);
    let g0 = gload(gbuf, s0);
    let c0 = textureLoad(src, hp, 0);
    if (g0.w <= 0.0) {
        textureStore(dst, hp, c0);
        return;
    }
    let p0 = point_at(s0, g0.w);
    let step = i32(u.cfg.y);
    var k = array<f32, 3>(0.25, 0.5, 0.25);
    var sum = vec3f(0.0);
    var wsum = 0.0;
    // a young history is noisier: it is smoothed across larger differences of brightness
    let l0 = dot(c0.rgb, vec3f(0.3, 0.5, 0.2));
    let sl = 0.15 + 2.0 / sqrt(max(c0.a, 1.0));
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let hq = clamp(hp + vec2i(x, y) * step, vec2i(0), hs - 1);
            let q = guide(hq);
            let gq = gload(gbuf, q);
            if (gq.w <= 0.0) { continue; }
            let cq = textureLoad(src, hq, 0);
            let wl = exp(-abs(dot(cq.rgb, vec3f(0.3, 0.5, 0.2)) - l0) / (sl * (l0 + 0.02)));
            let w = k[x + 1] * k[y + 1] * edge_w(g0.xyz, p0, g0.w, q, gq) * wl;
            sum += cq.rgb * w;
            wsum += w;
        }
    }
    textureStore(dst, hp, vec4f(sum / max(wsum, 1e-6), c0.a));
}

// ---- the composite: a triangle over the screen ----
@group(0) @binding(6) var direct_t: texture_2d<f32>;
@group(0) @binding(7) var albedo_t: texture_2d<f32>;
@group(0) @binding(8) var bounce_t: texture_2d<f32>;
@group(0) @binding(9) var cl_tex: texture_2d_array<f32>;
@group(0) @binding(10) var cl_samp: sampler;
// the air's table (atmo.wgsl `atmo_look`, gpu.rs `AirTable`)
@group(0) @binding(11) var air_l: texture_3d<f32>;
@group(0) @binding(12) var air_o: texture_3d<f32>;
@group(0) @binding(13) var air_s: sampler;
// the clouds' noise (clouds.wgsl `cl_puff`)
@group(0) @binding(14) var cl_n: texture_3d<f32>;

// what lights the planet's clouds for an eye at o, the sun towards sd (its frame)
fn cl_env(o: vec3f, sd: vec3f, level: f32) -> ClEnv {
    let sea = u.ctr.w;
    var e = ClEnv(sd, u.sun_col.rgb * u.sun.w * mix(vec3f(1.0), cl_sun(dot(normalize(o), sd)), atmo_k(o, sea)), u.sky_amb.rgb, u.sky_amb.rgb, u.sky_amb.w, vec4f(u.cloud.xy, sea, u.cloud.w), level, u.atmo_sun.w);
    if (u.atmo.x > 0.0) {
        let s = cl_sky(air_l, air_o, air_s, o, sd, u.atmo_sun.rgb, u.atmo.x);
        e.up = mix(s[0], u.sky_amb.rgb, s[2].x);
        e.side = mix(s[1], u.sky_amb.rgb, s[2].x);
    }
    return e;
}

// how far the first cloud of the last `clouds` was (under 0: none)
var<private> cl_first: f32;

// the clouds between the camera and what a pixel shows `dist` metres away along view ray `dir` (0: the sky),
// premultiplied (rgb) with the share of what is behind them they hide (a): clouds.wgsl `cl_march`, sunk into the
// air. `a_near` gets the share hidden by the clouds nearer than `near` metres alone: the half-resolution pass keeps
// it for the pixels of its 2x2 that are nearer than the farthest (draft "Clouds at half resolution")
fn clouds(px: vec2i, dir: vec3f, dist: f32, near: f32, a_near: ptr<function, f32>) -> vec4f {
    cl_first = -1.0;
    *a_near = 0.0;
    let sea = u.ctr.w;
    if (sea <= 0.0 || u.sun_col.w <= 0.0 || u.cloud.w <= 0.0) { return vec4f(0.0); }
    let m = mat3x3f(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
    let o = (-u.ctr.xyz) * m;
    // shortcut: under the sea level the water hides them (the G-buffer has no water: from under it they would
    // show on its surface); a camera in a cave under the sea level loses them too, until the water is in the G-buffer
    if (dot(o, o) < sea * sea) { return vec4f(0.0); }
    let d = dir * m;
    let sd = normalize(u.sun.xyz * m);
    let e = cl_env(o, sd, u.sun_col.w);
    // by the pixel alone: a pixel is drawn on for three frames (`fs_clouds_join`), so a jitter by the frame would only shimmer
    let jit = fract(52.9829189 * fract(dot(vec2f(px), vec2f(0.06711056, 0.00583715))));
    let c = cl_march(o, d, select(1e9, dist, dist > 0.0), near, jit, 200, e);
    cl_first = c.first;
    var col = c.col;
    if (c.first > 0.0 && (u.air.w > 0.0 || u.atmo.x > 0.0)) {
        // far clouds fade into the air as far ground does (from orbit too, scattered)
        let flat = mix(col, u.air.rgb * (1.0 - c.tr), 1.0 - exp(-c.first * u.air.w));
        if (u.atmo.x > 0.0) {
            let a = atmo_look(air_l, air_o, air_s, o, d, c.first, sd, u.atmo_sun.rgb, u.atmo.x);
            col = mix(col * a.trans + a.light * (1.0 - c.tr), flat, u.atmo.y);
        } else {
            col = flat;
        }
    }
    if (c.first > 0.0 && u.atmo.w > 0.0) {
        let m = smog_look(dir, c.first);
        col = col * m.a + m.rgb * (1.0 - c.tr);
    }
    *a_near = c.near;
    return vec4f(col, 1.0 - c.tr);
}

// the direct light at a pixel, its light (without the albedo) smoothed over the 3x3 around it where the
// neighbours lie on the same surface (`edge_w`), the albedo put back: it turned the soft shadows' per-pixel
// dither into a gradient without blurring the paint (bug 2026-11-13_14-24-14). Since ADR 0108 the direct light
// has no dither (a texel's light is flat, shader.wgsl `sun_seen`, `lamp_seen`): this only softens a texel step's
// edge by a pixel. Kept until stills show it can go.
// (the 3x3's neighbours come from `cs_composite`'s tile: per texel its normal and whether it counts (w), its point
// and its light, direct over albedo; loaded once a workgroup instead of 27 loads a pixel)
fn direct_smooth(px: vec2i, t: vec2i, gb: vec4f) -> vec3f {
    let d0 = textureLoad(direct_t, px, 0).rgb;
    // (a pixel that glows or mirrors, its albedo near 0, keeps its own: its light over its albedo means nothing)
    let a0 = textureLoad(albedo_t, px, 0).rgb;
    if (gb.w <= 0.0 || max(a0.r, max(a0.g, a0.b)) < 0.05) { return d0; }
    let p0 = point_at(px, gb.w);
    var k = array<f32, 3>(0.25, 0.5, 0.25);
    var sum = vec3f(0.0);
    var ws = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let i = (t.y + y) * TILE_W + t.x + x;
            let nq = tile_n[i];
            if (nq.w == 0.0) { continue; }
            let w = k[x + 1] * k[y + 1] * edge_wp(gb.xyz, p0, gb.w, nq.xyz, tile_p[i].xyz);
            sum += tile_l[i].rgb * w;
            ws += w;
        }
    }
    return select(d0, sum / ws * a0, ws > 1e-4);
}

// the composite as a compute pass (16x16 pixels a workgroup and a pixel's apron round them in `tile_*`), into
// `comp_out`, which `fs_composite` puts on the screen under the water and the overlays
const TILE_W: i32 = 18;
// (3 x 324 x 16 = 15552 bytes of the 16384 wgpu gives a workgroup by default: no room for a fourth tile)
var<workgroup> tile_n: array<vec4f, 324>;
var<workgroup> tile_p: array<vec4f, 324>;
var<workgroup> tile_l: array<vec4f, 324>;
@group(1) @binding(3) var comp_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(4) var comp_in: texture_2d<f32>;

@compute @workgroup_size(16, 16)
fn cs_composite(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) li: u32) {
    let size = vec2i(textureDimensions(gbuf));
    let base = vec2i(wg.xy) * 16 - 1;
    for (var i = i32(li); i < TILE_W * TILE_W; i += 256) {
        let q = clamp(base + vec2i(i % TILE_W, i / TILE_W), vec2i(0), size - 1);
        let gq = gload(gbuf, q);
        let aq = textureLoad(albedo_t, q, 0).rgb;
        let ok = gq.w > 0.0 && max(aq.r, max(aq.g, aq.b)) >= 0.05;
        tile_n[i] = vec4f(gq.xyz, select(0.0, 1.0, ok));
        if (ok) {
            tile_p[i] = vec4f(point_at(q, gq.w), 0.0);
            tile_l[i] = vec4f(textureLoad(direct_t, q, 0).rgb / max(aq, vec3f(0.02)), 0.0);
        }
    }
    workgroupBarrier();
    let t = vec2i(i32(li % 16u), i32(li / 16u)) + 1;
    let px = base + t;
    if (any(px >= size)) { return; }
    textureStore(comp_out, px, composite(px, t));
}

@vertex
fn vs_composite(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return vec4f(uv, 0.0, 1.0);
}

@fragment
fn fs_composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(comp_in, vec2i(pos.xy), 0);
}

fn composite(px: vec2i, tp: vec2i) -> vec4f {
    let gb = gload(gbuf, px);
    var c = direct_smooth(px, tp, gb);
    if (gb.w > 0.0 && u.cfg.w == 1u) {
        c += textureLoad(albedo_t, px, 0).rgb * u.tune.rgb;
    } else if (gb.w > 0.0) {
        // the four half-resolution values around this pixel, bilinear and by normal and plane against it; the
        // nearest one where none fits
        let hs = vec2i(textureDimensions(bounce_t));
        let f = (vec2f(px) - 0.5) * 0.5;
        let h0 = vec2i(floor(f));
        let t = fract(f);
        let p0 = point_at(px, gb.w);
        var sum = vec3f(0.0);
        var ws = 0.0;
        for (var k = 0; k < 4; k++) {
            let o = vec2i(k & 1, k >> 1u);
            let hq = clamp(h0 + o, vec2i(0), hs - 1);
            let q = guide(hq);
            let gq = gload(gbuf, q);
            if (gq.w <= 0.0) { continue; }
            let bl = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
            let w = bl * edge_w(gb.xyz, p0, gb.w, q, gq);
            sum += textureLoad(bounce_t, hq, 0).rgb * w;
            ws += w;
        }
        let bounce = select(textureLoad(bounce_t, min(px / 2, hs - 1), 0).rgb, sum / ws, ws > 1e-4);
        c += textureLoad(albedo_t, px, 0).rgb * bounce * (1.0 + u.amb.x);
        // (the deep layers of a gas planet shine from every side, which no ray meets; nothing in `tune` over them: `deep::fill`)
        if (u.deep[0].w > 0.0) { c += textureLoad(albedo_t, px, 0).rgb * u.tune.rgb; }
    }
    // a lightning flash (ADR 0076) lights everything at once, the sky a little
    if (u.sky_amb.w > 0.0) {
        c += select(vec3f(0.25), textureLoad(albedo_t, px, 0).rgb, gb.w > 0.0) * vec3f(0.8, 0.85, 1.0) * u.sky_amb.w;
    }
    // a strike's fireball lights what is round it by its way off, from every side (it is wide, and the ground throws it back), and
    // the sky a little where there is air
    if (u.blaze.w > 0.0) {
        let there = gb.w > 0.0;
        let far = length(u.blaze.xyz - select(vec3f(0.0), point_at(px, gb.w), there));
        let k = u.blaze.w / max(far, u.blaze.w);
        c += select(vec3f(0.25 * min(u.air.w * 2500.0, 1.0)), textureLoad(albedo_t, px, 0).rgb, there) * vec3f(1.0, 0.94, 0.84) * k * k;
    }
    if (gb.w > 0.0) {
        // far ground fades into the air (ADR 0030). shortcut: by distance alone, so a long tunnel fades
        // too; the air's own grid (W3) will know where air is lit
        var flat = c;
        let murky = u.murk[2].w > 0.0 && length(u.murk[0].xyz) < u.murk[0].w + u.murk[3].y;
        if (u.air.w > 0.0 && !murky && round(textureLoad(albedo_t, px, 0).a * 255.0) == u.amb.w) {
            flat = mix(c, u.air.rgb, 1.0 - exp(-gb.w * u.air.w));
        }
        // (the monolith's dark metal holds against the haze, else it is as pale as the sky from where the game starts)
        let hold = monolith_hold(normalize(point_at(px, 1.0)), gb.w);
        // the scattered air (ADR 0342): what any body's ground lets through the planet's air, and the air's own light
        if (u.atmo.x > 0.0) {
            let a = atmo_look(air_l, air_o, air_s, -u.ctr.xyz, normalize(point_at(px, 1.0)), gb.w, normalize(u.sun.xyz), u.atmo_sun.rgb, u.atmo.x);
            c = mix(c * mix(a.trans, vec3f(1.0), hold) + a.light * (1.0 - hold), flat, u.atmo.y * (1.0 - hold));
        } else {
            c = mix(flat, c, hold);
        }
    }
    if (u.murk[2].w > 0.0) {
        let m = murk_look(normalize(point_at(px, 1.0)), gb.w);
        c = c * m.a + m.rgb;
    }
    if (u.atmo.w > 0.0) {
        // (shortcut: the water and glass are laid over this and are as clear as ever behind smog)
        let m = smog_look(normalize(point_at(px, 1.0)), gb.w);
        c = c * m.a + m.rgb;
    }
    if (u.deep[0].w > 0.0) {
        // (its rings, where they stand before its air, are drawn in the sky: shader_sky_fx.wgsl `fs_sky` leaves how much here)
        let before = select(textureLoad(albedo_t, px, 0).r, 0.0, gb.w > 0.0);
        if (before < 1.0) { c = mix(deep_look(normalize(point_at(px, 1.0)), gb.w, c, vec2f(px)), c, before); }
    }
    if (u.jets[0].x > 0.0) {
        let j = plume_look(normalize(point_at(px, 1.0)), gb.w, fract(52.9829189 * fract(dot(vec2f(px), vec2f(0.06711056, 0.00583715)))));
        c = c * j.a + j.rgb;
    }
    if (u.aura[0].w > 0.0) { c += aura(normalize(point_at(px, 1.0)), gb.w); }
    if (u.jets[0].z > 0.0 && gb.w > 0.0) { c += textureLoad(albedo_t, px, 0).rgb * sea_lit(point_at(px, gb.w), gb.xyz); }
    if (u.amb.y != 0.0) {
        // under water (ADR 0071): the light dims and turns blue with distance; past what is drawn, the fog
        let d = select(1e4, gb.w, gb.w > 0.0);
        if (u.amb.y < 0.0) {
            // inside lava (a negative fog, frame.rs): its own glow close around the eye, nothing through it
            c = mix(c, vec3f(2.2, 0.72, 0.06), 1.0 - exp(d * u.amb.y));
        } else {
            // (over 0.2: in methane, frame.rs `METHANE_FOG`)
            let oil = u.amb.y > 0.2;
            c = mix(c * select(vec3f(0.55, 0.8, 0.9), vec3f(0.95, 0.7, 0.42), oil), select(WATER_FOG, vec3f(0.10, 0.055, 0.02), oil) * u.amb.z, 1.0 - exp(-d * u.amb.y));
        }
    }
    if (u.jets[0].z + u.jets[0].w > 0.0 && u.amb.y > 0.0) {
        c += sea_glow(normalize(point_at(px, 1.0)), select(200.0, gb.w, gb.w > 0.0), fract(52.9829189 * fract(dot(vec2f(px), vec2f(0.06711056, 0.00583715)))));
    }
    c = shoulder(c);
    // the settings' brightness: a curve over the finished picture, 1 leaves it as it is
    if (u.tune.w != 1.0) { c = pow(c, vec3f(1.0 / u.tune.w)); }
    return vec4f(c, 1.0);
}

// The lamps in the sea under Europa's ice (client ocean.rs `sea_lights`), in `u.jets`: x stays 0 there, z how many beams, w how many glows; for each
// beam where it starts from the camera and how far to the rock before it, whither, its light; then for each glow its place and strength, its colour.
const SEA_BEAMS: u32 = 4u;
// how much of a beam goes `l` (a unit's) off its axis `a`: a bright heart and a soft edge, about 17 degrees to its side
fn sea_cone(l: vec3f, a: vec3f) -> f32 {
    let x = dot(l, a);
    return 0.75 * smoothstep(0.952, 0.975, x) + 0.6 * smoothstep(0.965, 0.998, x);
}
// how much of a beam is left `r` m on, whose middle meets the rock at `far`: its edge may go on by a slanting wall, but not through a floor.
// (shortcut: it casts no shadows else)
fn sea_ends(r: f32, far: f32) -> f32 { return smoothstep(1.7 * far + 9.0, 1.3 * far + 4.0, r); }
// The beams' light on what stands at `p` with normal `n`
fn sea_lit(p: vec3f, n: vec3f) -> vec3f {
    var sum = vec3f(0.0);
    for (var k = 0u; k < u32(u.jets[0].z); k++) {
        let v = p - u.jets[1u + 3u * k].xyz;
        let d = max(length(v), 0.3);
        let l = v / d;
        sum += u.jets[3u + 3u * k].rgb * sea_cone(l, u.jets[2u + 3u * k].xyz) * max(-dot(n, l), 0.0) * exp(-d * u.amb.y) / (1.0 + 0.003 * d * d) * sea_ends(d, u.jets[1u + 3u * k].w);
    }
    return sum;
}
// What the water itself sends back of them along the view ray `d` to what is seen at `dist`; `j` shifts the samples.
fn sea_glow(d: vec3f, dist: f32, j: f32) -> vec3f {
    var sum = vec3f(0.0);
    for (var k = 0u; k < u32(u.jets[0].z); k++) {
        let at = u.jets[1u + 3u * k].xyz;
        // (where the ray is within 55 m of the lamp)
        let m = dot(at, d);
        let h2 = 55.0 * 55.0 - max(dot(at, at) - m * m, 0.0);
        if (h2 <= 0.0) { continue; }
        let t0 = max(m - sqrt(h2), 0.0);
        let t1 = min(m + sqrt(h2), dist);
        if (t1 <= t0) { continue; }
        var s = 0.0;
        // (steps of one angle seen from the lamp, so that they lie closest where it is brightest: its fall, 1 / (1 + 0.02 r2), is in their width)
        let w = sqrt(max(dot(at, at) - m * m, 0.0) + 50.0);
        let a0 = atan((t0 - m) / w);
        let step = (atan((t1 - m) / w) - a0) / 24.0;
        for (var i = 0; i < 24; i++) {
            let t = m + w * tan(a0 + (f32(i) + j) * step);
            let v = d * t - at;
            let r = max(length(v), 0.2);
            s += sea_cone(v / r, u.jets[2u + 3u * k].xyz) * exp(-(r + t) * u.amb.y) * smoothstep(55.0, 35.0, r) * sea_ends(r, u.jets[1u + 3u * k].w);
        }
        sum += u.jets[3u + 3u * k].rgb * vec3f(0.55, 0.9, 1.0) * s * step * 50.0 / w * 0.016;
    }
    for (var k = 0u; k < u32(u.jets[0].w); k++) {
        let g = u.jets[1u + 3u * SEA_BEAMS + 2u * k];
        let m = dot(g.xyz, d);
        let h = sqrt(max(dot(g.xyz, g.xyz) - m * m, 0.0) + 0.12);
        // (none of one behind the rock)
        let seen = smoothstep(-3.0, -0.5, dist - m);
        // a lamp's light over its distance squared, added up along the ray; most of it kept near, so that it stays dark between them
        let s = (atan((dist - m) / h) + atan(m / h)) / h;
        sum += u.jets[2u + 3u * SEA_BEAMS + 2u * k].rgb * g.w * seen * max(s, 0.0) * (0.6 * exp(-h / 3.5) + 0.4 * exp(-h / 24.0)) * exp(-max(m, 0.0) * u.amb.y);
    }
    return sum;
}

// Where the view ray `d` passes the monolith's middle line nearest: how far along the ray (x) and how far off it (y), m, and how far up
// the line that is, 0 at its foot to 1 (z).
fn by_monolith(d: vec3f) -> vec3f {
    let a = u.aura[0].xyz;
    let up = u.aura[1].xyz - a;
    let along = dot(up, d);
    let s = clamp((dot(a, d) * along - dot(a, up)) / max(dot(up, up) - along * along, 1.0), 0.0, 1.0);
    let p = a + s * up;
    let t = max(dot(p, d), 0.0);
    return vec3f(t, length(p - t * d), s);
}

// What share of the haze before it the monolith does without where the view ray `d` ends on it at `dist`: none near by.
fn monolith_hold(d: vec3f, dist: f32) -> f32 {
    if (u.aura[0].w <= 0.0) { return 0.0; }
    // what is seen there, from the middle of its foot. (3 m: a coarse cell may stand out half its width)
    let p = d * dist - u.aura[0].xyz;
    let off = max(abs(dot(p, u.aura[2].xyz)) - u.aura[2].w, abs(dot(p, u.aura[3].xyz)) - u.aura[3].w);
    if (off > 3.0) { return 0.0; }
    // (less towards its foot, so it has no pale line where the ground beside it begins)
    let up = dot(p, normalize(u.aura[1].xyz - u.aura[0].xyz));
    return 0.7 * smoothstep(300.0, 2000.0, dist) * smoothstep(0.0, 30.0, up);
}

// What the air round the monolith sends of its light along the view ray `d`, up to what is seen at `dist` (0: the sky): by how
// near the ray passes its middle line, so it costs no samples.
fn aura(d: vec3f, dist: f32) -> vec3f {
    let q = by_monolith(d);
    let t = q.x;
    let w = u.aura[1].w;
    let off = max(q.y - w, 0.0);
    // (its own sides have half of that air before them, and one who stands at them little)
    let seen = select(1.0, smoothstep(t - 2.0 * w, t + 2.0 * w, dist), dist > 0.0);
    return vec3f(0.08, 0.68, 0.92) * u.aura[0].w * seen * (t / (t + 100.0)) * (0.65 * exp(-off / 14.0) + 0.35 * exp(-off / 70.0));
}

// the volumetric fog (ADR 0275, shader.wgsl `fog_march`) over the screen after the water and glass, under the
// clouds: the four half-resolution rays round the pixel, bilinear and by how near each one's distance is to its
// own (no halo of the sky's long fog round a near edge); blended as light added and what is let through
@group(1) @binding(2) var fog_t: texture_2d<f32>;
fn fog_d(w: f32) -> f32 { return select(1e4, w, w > 0.0); }
@fragment
fn fs_fog_up(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let size = vec2i(textureDimensions(gbuf));
    let d = fog_d(gload(gbuf, px).w);
    let hs = vec2i(textureDimensions(fog_t));
    // (a half-resolution ray was marched at pixel 2h, not at its 2x2 block's middle)
    let f = vec2f(px) * 0.5;
    let h0 = vec2i(floor(f));
    let t = fract(f);
    var sum = vec4f(0.0);
    var ws = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2i(k & 1, k >> 1u);
        let hq = clamp(h0 + o, vec2i(0), hs - 1);
        let dq = fog_d(gload(gbuf, min(hq * 2, size - 1)).w);
        let bl = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
        let w = bl * exp(-4.0 * abs(dq - d) / (0.1 * min(d, dq) + 1.0)) + 1e-5;
        sum += textureLoad(fog_t, hq, 0) * w;
        ws += w;
    }
    let v = sum / ws;
    // (the picture under it is already toned: the fog's light through the same shoulder and brightness curve)
    var c = shoulder(v.rgb);
    if (u.tune.w != 1.0) { c = pow(c, vec3f(1.0 / u.tune.w)); }
    return vec4f(c, v.a);
}

// the colour of the water's own light at noon (shader.wgsl has the same)
// the morning fog and the rainbow over the whole picture, clouds too (ADR 0633): drawn only on a frame with
// either. The fog in closed form over a few stretches of the ray, each thinner or thicker by a slow noise, so it lies in banks
const VEIL_STEPS: i32 = 6;
fn bow_colour(x: f32) -> vec3f {
    // red (0) to violet (1), each colour's light a soft bump
    let b = (vec3f(x) - vec3f(0.18, 0.47, 0.78)) / vec3f(0.23, 0.21, 0.20);
    let c = exp(-b * b);
    let v = (x - 0.98) / 0.10;
    return c + vec3f(0.35, 0.0, 0.0) * exp(-v * v);
}
@fragment
fn fs_veil(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let d = normalize(point_at(px, 1.0));
    let ctr = u.veil[0].xyz;
    let b = dot(ctr, d);
    let off = ctr - d * b;
    let h2 = dot(off, off);
    var far = gload(gbuf, px).w;
    far = select(1e9, far, far > 0.0);
    // (the sea is not in the G-buffer: its bed is)
    let sea = murk_ball(b, h2, u.veil[3].w);
    if (sea.x <= sea.y && sea.x > 0.0) { far = min(far, sea.x); }
    let sd = normalize(u.sun.xyz);
    let toward = dot(d, sd);
    var tr = 1.0;
    var l = vec3f(0.0);
    let sh = u.veil[2].x;
    let foot = u.veil[0].w;
    let lid = murk_ball(b, h2, foot + 6.0 * sh);
    if (u.veil[1].w > 0.0 && lid.x < lid.y) {
        let a = max(lid.x, 0.0) + u.veil[2].y;
        let way = min(min(lid.y, far), a + 3000.0) - a;
        if (way > 0.0) {
            var depth = 0.0;
            for (var i = 0; i < VEIL_STEPS; i++) {
                let k = vec3f(f32(i), f32(i) + 0.5, f32(i) + 1.0) / f32(VEIL_STEPS);
                let t = a + way * k * k;
                let ha = max(length(d * t.x - ctr) - foot, 0.0) / sh;
                let hb = max(length(d * t.z - ctr) - foot, 0.0) / sh;
                let mean = select((exp(-ha) - exp(-hb)) / (hb - ha), exp(-0.5 * (ha + hb)), abs(hb - ha) < 0.02);
                // (the planet's frame, so the banks stay with the land)
                let at = (d * t.y - ctr) * mat3x3f(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
                let bank = murk_noise(at / vec3f(70.0) + vec3f(u.veil[2].z * 0.011, 0.0, u.veil[2].z * 0.007));
                depth += mean * (t.z - t.x) * (0.45 + 1.1 * bank);
            }
            tr = exp(-u.veil[1].w * depth);
            // lit by the sky, and brighter round the sun, whose disc it hides
            let glow = u.veil[1].rgb + u.veil[3].rgb * (0.16 * pow(max(toward, 0.0), 4.0) + 0.35 * pow(max(toward, 0.0), 40.0));
            l = shoulder(glow) * (1.0 - tr);
        }
    }
    if (u.veil[2].w > 0.0) {
        // round the point straight away from the sun: the bright bow red outside, the second one over it turned about, the sky
        // paler inside the first and darker between the two
        let ang = degrees(acos(clamp(-toward, -1.0, 1.0)));
        if (ang < 56.0) {
            let one = (42.6 - ang) / 2.7;
            let two = (ang - 50.0) / 3.8;
            var c = vec3f(0.0);
            if (one > -0.4 && one < 1.5) { c += bow_colour(one); }
            if (two > -0.4 && two < 1.5) { c += 0.28 * bow_colour(two); }
            c += vec3f(0.10) * smoothstep(42.0, 38.0, ang) * smoothstep(8.0, 40.0, ang);
            // it stands in the rain: none on what is near
            let k = u.veil[2].w * (1.0 - exp(-far / 260.0)) * tr;
            l += c * u.veil[3].rgb * 0.34 * k;
        }
    }
    if (u.tune.w != 1.0) { l = pow(l, vec3f(1.0 / u.tune.w)); }
    return vec4f(l, tr);
}

const WATER_FOG: vec3f = vec3f(0.015, 0.09, 0.30);
// the clouds over the screen after the water (which is under them: they are over the sea level), blended as
// premultiplied; a pixel's distance is the G-buffer's, the water left out of it
@fragment
fn fs_clouds(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let dir = normalize(point_at(px, 1.0));
    let dist = gload(gbuf, px).w;
    var an: f32;
    let cl = clouds(px, dir, dist, 0.0, &an);
    return clouds_over(cl, aurora(px, dir, dist) + haze(px, dir, dist), ring(dir, dist));
}

// the clouds `cl` (premultiplied), the aurora's light and the ring `rg` (its colour and share) onto the screen: the aurora
// and the ring are far over the clouds, which hide them from under; from over them the ring hides the clouds
fn clouds_over(cl: vec4f, au: vec3f, rg: vec4f) -> vec4f {
    if (cl.a <= 0.0 && au.r + au.g + au.b <= 0.0 && rg.a <= 0.0) { discard; }
    var c = vec3f(0.0);
    if (cl.a > 0.0) { c = shoulder(cl.rgb / cl.a); }
    var a = shoulder(au);
    if (u.tune.w != 1.0) { c = pow(c, vec3f(1.0 / u.tune.w)); a = pow(a, vec3f(1.0 / u.tune.w)); }
    let under = vec4f(c * cl.a + a * (1.0 - cl.a), cl.a);
    if (rg.a <= 0.0) { return under; }
    var r = shoulder(rg.rgb);
    if (u.tune.w != 1.0) { r = pow(r, vec3f(1.0 / u.tune.w)); }
    let o = vec4f(r, 1.0) * rg.a;
    return select(under + o * (1.0 - under.a), o + under * (1.0 - o.a), length(u.ctr.xyz) > u.aurora.z * 1.2);
}

// the ring of debris a planet melter threw up (frame.rs `ring_post`), in the plane of the planet's equator: blocks in
// lanes, some lanes near empty, in the sun or in the planet's shadow. Its colour, and the share of what is behind it hidden.
fn ring(dir: vec3f, dist: f32) -> vec4f {
    let sea = u.aurora.z;
    if (u.atmo.z <= 0.0 || sea <= 0.0) { return vec4f(0.0); }
    let m = mat3x3f(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
    let o = (-u.ctr.xyz) * m;
    let d = dir * m;
    let t = -o.z / select(d.z, 1e-6, abs(d.z) < 1e-6);
    if (t <= 0.0 || (dist > 0.0 && t > dist)) { return vec4f(0.0); }
    let q = o + d * t;
    let r = length(q.xy) / sea;
    let k = smoothstep(1.4, 1.5, r) * (1.0 - smoothstep(2.0, 2.3, r));
    if (k <= 0.0) { return vec4f(0.0); }
    // (a lane is 1/160 of the radius wide, a block of it as long; the whole goes round once an hour)
    let lane = floor(r * 160.0);
    let n = floor(AU_TAU * lane);
    let turn = fract(atan2(q.y, q.x) / AU_TAU + u.aurora.w / 3600.0);
    let h = au_hash(u32(lane) * 8191u + u32(turn * n));
    let gap = 0.5 + 0.5 * sin(r * 47.0) * sin(r * 19.0 + 1.0);
    let a = k * u.atmo.z * (0.15 + 0.85 * gap) * (0.35 + 0.55 * h);
    let s = normalize(u.sun.xyz * m);
    let along = dot(q, s);
    let lit = select(1.0, smoothstep(0.97, 1.03, length(q - s * along) / sea), along < 0.0);
    return vec4f(mix(vec3f(0.46, 0.38, 0.32), vec3f(0.72, 0.66, 0.6), h) * (0.04 + 0.96 * lit), a);
}

// ---- the clouds at half resolution (ADR 0206) ----
// A quarter of the rays: `cl_half` marches one for each 2x2 pixels, to the farthest of the four (so no cloud
// is cut short behind a silhouette), and keeps on the way what the clouds hide up to the nearest of the four;
// `fs_clouds_up` blends the four nearest rays for each pixel, each at whichever of its two distances is the
// pixel's own. The aurora stays at full resolution in `fs_clouds_up`.
// The distance that stands for the sky in the half-resolution target (32-bit floats: Luna is 235 km away)
const CL_SKY: f32 = 1e30;
struct CloudsHalf {
    @location(0) col: vec4f,  // premultiplied, as `clouds` gives it
    // x the nearest and y the farthest of the 2x2's distances (CL_SKY: the sky), z the share hidden up to the
    // nearest, w up to the farthest (col's a again: the upsample reads it here before it reads any colour)
    @location(1) span: vec4f,
    @location(2) first: f32,  // how far the first cloud is (under 0: none)
};
// which of a ray's two results a pixel `d` metres away takes: (it counts at all, the far one, the share hidden)
struct ClTap { ok: bool, far: bool, a: f32 };
fn cl_tap(s: vec4f, d: f32) -> ClTap {
    // a ray that stopped short of this pixel (at a ridge in front of this sky) knows nothing of its clouds; the
    // pixel's own 2x2 never did, so one of the four always counts. The nearer of the two distances in proportion.
    let far = d / s.x >= s.y / d;
    return ClTap(s.y * 1.02 >= d, far, select(s.z, s.w, far));
}
@group(1) @binding(0) var clh_col: texture_2d<f32>;
@group(1) @binding(1) var clh_span: texture_2d<f32>;

// the nearest and the farthest of a half-resolution pixel's 2x2 distances
fn cl_span(hp: vec2i) -> vec2f {
    let size = vec2i(textureDimensions(gbuf));
    var s = vec2f(CL_SKY, 0.0);
    for (var k = 0; k < 4; k++) {
        let g = bitcast<f32>(textureLoad(gbuf, min(hp * 2 + vec2i(k & 1, k >> 1u), size - 1), 0).y);
        let d = select(CL_SKY, g, g > 0.0);
        s = vec2f(min(s.x, d), max(s.y, d));
    }
    return s;
}
// the ray through the middle of the four
fn cl_dir(hp: vec2i) -> vec3f {
    let uv = (vec2f(hp) * 2.0 + 1.0) / vec2f(textureDimensions(gbuf));
    return normalize(u.rays[0].xyz + uv.x * u.rays[1].xyz + uv.y * u.rays[2].xyz);
}
fn cl_half(hp: vec2i, s: vec2f) -> CloudsHalf {
    var an: f32;
    // jittered by the half-resolution pixel: the upsample blends four of them, which smooths the grain
    let cl = clouds(hp, cl_dir(hp), select(s.y, 0.0, s.y >= CL_SKY), s.x, &an);
    // a colour that is no number (or past what the target holds) would be blended into its neighbours by every join after it,
    // and black out the clouds as the view turns (bugs/2026-12-25_06-34-31): no cloud there till its next turn. By its bits: a
    // compiler may take it that no number is a NaN
    let bits = bitcast<vec4u>(cl) & vec4u(0x7fffffffu);
    if (any(bits > vec4u(bitcast<u32>(6e4)))) { return CloudsHalf(vec4f(0.0), vec4f(s, 0.0, 0.0), -1.0); }
    return CloudsHalf(cl, vec4f(s, an, cl.a), cl_first);
}

// every half-resolution pixel marched (`clouds_res=half`, the reference of the two passes below)
@fragment
fn fs_clouds_half(@builtin(position) pos: vec4f) -> CloudsHalf {
    let hp = vec2i(pos.xy);
    return cl_half(hp, cl_span(hp));
}

// One in four of them a frame, in turn, packed in a target a quarter of the size (a march beside pixels with none would
// wait for it all the same); `fs_clouds_join` puts them in their places and takes the others from the last picture,
// where the clouds they saw are now. The clouds' cubes stand still, so a camera that stands still sees what the march
// of every pixel gives, at most three frames old.
fn cl_turn() -> vec2i {
    var at = array<vec2i, 4>(vec2i(0, 0), vec2i(1, 1), vec2i(1, 0), vec2i(0, 1));
    return at[u.cfg.z % 4u];
}
@fragment
fn fs_clouds_part(@builtin(position) pos: vec4f) -> CloudsHalf {
    let hp = min(vec2i(pos.xy) * 2 + cl_turn(), (vec2i(textureDimensions(gbuf)) + 1) / 2 - 1);
    return cl_half(hp, cl_span(hp));
}

@group(1) @binding(2) var clp_col: texture_2d<f32>;
@group(1) @binding(3) var clp_span: texture_2d<f32>;
@group(1) @binding(4) var clp_first: texture_2d<f32>;
// the last picture
@group(1) @binding(5) var clo_col: texture_2d<f32>;
@group(1) @binding(6) var clo_span: texture_2d<f32>;
@group(1) @binding(7) var clo_first: texture_2d<f32>;

// where in the last picture (its half-resolution pixels) what is `d` metres away along `dir` was; under 0 outside it
fn cl_was(dir: vec3f, d: f32, hs: vec2f) -> vec2f {
    let c = u.cl_vp * vec4f(dir + u.cl_move.xyz / d, 0.0);
    if (c.w <= 0.0) { return vec2f(-1.0); }
    let q = (vec2f(c.x, -c.y) / c.w * 0.5 + 0.5) * vec2f(textureDimensions(gbuf)) * 0.5;
    // (the edge's own pixels too: a still camera finds each where it was, but for the last digit)
    if (any(q < vec2f(0.0)) || any(q >= hs)) { return vec2f(-1.0); }
    return q;
}

// What `fs_clouds_join` cannot take from the last picture is marched after it, by `fs_clouds_half` where the depth it leaves
// is 1 (`vs_clouds_left`): a march in the join itself made every pixel of it slower, though hardly any ran it.
struct CloudsJoin {
    @location(0) col: vec4f,
    @location(1) span: vec4f,
    @location(2) first: f32,
    @builtin(frag_depth) left: f32,
};
@vertex
fn vs_clouds_left(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 1.0, 1.0);
}

@fragment
fn fs_clouds_join(@builtin(position) pos: vec4f) -> CloudsJoin {
    let hp = vec2i(pos.xy);
    if (all((hp & vec2i(1)) == cl_turn())) {
        let q = hp / 2;
        return CloudsJoin(textureLoad(clp_col, q, 0), textureLoad(clp_span, q, 0), textureLoad(clp_first, q, 0).x, 0.0);
    }
    let s = cl_span(hp);
    if (u.cl_move.w == 0.0) {
        let hs = vec2f(textureDimensions(clo_col));
        let dir = cl_dir(hp);
        // the last picture that way, then where the cloud it shows was (clear sky: the one the ray beside it has just met, whose
        // edge may have moved here, else what is far off)
        var q = cl_was(dir, 1e6, hs);
        if (q.x >= 0.0) {
            var f = textureLoad(clo_first, vec2i(q), 0).x;
            let by = textureLoad(clp_first, hp / 2, 0).x;
            let away = select(select(min(s.y, 1e6), by, by > 0.0), f, f > 0.0);
            q = cl_was(dir, away, hs);
            // (too near for how far the camera moved: its sides turn)
            if (q.x >= 0.0 && length(u.cl_move.xyz) < 0.004 * away) {
                let o = textureLoad(clo_span, vec2i(q), 0);
                f = textureLoad(clo_first, vec2i(q), 0).x;
                // the same ground behind, or the sky
                let same = abs(o.xy - s) <= 0.03 * s;
                if (all(same)) {
                    // (between its pixels where all four round it are whole sky or ground far behind)
                    let h0 = vec2i(floor(q - 0.5));
                    var even = true;
                    for (var k = 0; k < 4; k++) {
                        let n = textureLoad(clo_span, h0 + vec2i(k & 1, k >> 1u), 0);
                        even = even && all(abs(n.xy - s) <= 0.03 * s);
                    }
                    if (even) {
                        let c = textureSampleLevel(clo_col, cl_samp, q / hs, 0.0);
                        return CloudsJoin(c, vec4f(s, select(o.z, c.a, o.z == o.w), c.a), f, 0.0);
                    }
                    return CloudsJoin(textureLoad(clo_col, vec2i(q), 0), vec4f(s, o.zw), f, 0.0);
                }
            }
        }
    }
    return CloudsJoin(vec4f(0.0), vec4f(s, 0.0, 0.0), -1.0, 1.0);
}

// The clouds as the water mirrors them (shader_water.wgsl `clouds_in`): every direction from the eye, in the planet's frame
// folded onto an octahedron, in cubes twice as wide. Drawn a strip a frame (gi.rs `clouds_mirror`): a march a pixel of
// water cost as much as the sky's own. rgb the light to add, a the share of the sky's own light that is left.
@fragment
fn fs_clouds_mirror(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let q = pos.xy / CL_MIRROR * 2.0 - 1.0;
    var d = vec3f(q, 1.0 - abs(q.x) - abs(q.y));
    let t = max(-d.z, 0.0);
    d = normalize(d + vec3f(select(vec2f(t), vec2f(-t), d.xy >= vec2f(0.0)), 0.0));
    let m = mat3x3f(u.rot0.xyz, u.rot1.xyz, u.rot2.xyz);
    let o = (-u.ctr.xyz) * m;
    let sd = normalize(u.sun.xyz * m);
    // (no flash: it is over before the strips come round)
    var e = cl_env(o, sd, 1.0);
    e.flash = 0.0;
    let c = cl_march(o, d, 1e9, 0.0, 0.5, 64, e);
    if (c.first < 0.0) { return vec4f(0.0, 0.0, 0.0, 1.0); }
    // sunk into the air as far as they are (as the sky that way, a share that grows over the air's height)
    let far = 1.0 - exp(-c.first / 2500.0);
    return vec4f(c.col * (1.0 - far), (1.0 - c.tr) * far + c.tr);
}

// Where `fs_clouds_up` will hide all of a pixel (every ray that counts there ended in a cloud that lets nothing through):
// the nearest depth, so the water and the glass under it are not shaded.
@vertex
fn vs_clouds_hide(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 1.0, 1.0);
}
@fragment
fn fs_clouds_hide(@builtin(position) pos: vec4f) {
    if (u.ctr.w <= 0.0 || u.sun_col.w <= 0.0 || u.cloud.w <= 0.0) { discard; }
    let px = vec2i(pos.xy);
    let dist = gload(gbuf, px).w;
    let d = select(CL_SKY, dist, dist > 0.0);
    let h0 = vec2i(floor((vec2f(px) - 0.5) * 0.5));
    for (var k = 0; k < 4; k++) {
        let tap = cl_tap(textureLoad(clh_span, clamp(h0 + vec2i(k & 1, k >> 1u), vec2i(0), vec2i(textureDimensions(clh_col)) - 1), 0), d);
        if (tap.ok && tap.a < 1.0) { discard; }
    }
}

@fragment
fn fs_clouds_up(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let dist = gload(gbuf, px).w;
    var cl = vec4f(0.0);
    // (as `clouds`: none this frame, and the half-resolution target is stale)
    if (u.ctr.w > 0.0 && u.sun_col.w > 0.0 && u.cloud.w > 0.0) {
        let d = select(CL_SKY, dist, dist > 0.0);
        let hs = vec2i(textureDimensions(clh_col));
        let f = (vec2f(px) - 0.5) * 0.5;
        let h0 = vec2i(floor(f));
        let t = fract(f);
        var sp: array<vec4f, 4>;
        var any = false;   // some ray's cloud is in front of this pixel
        var whole = true;  // every ray counts with its colour as it is stored
        for (var k = 0; k < 4; k++) {
            let s = textureLoad(clh_span, clamp(h0 + vec2i(k & 1, k >> 1u), vec2i(0), hs - 1), 0);
            sp[k] = s;
            let tap = cl_tap(s, d);
            any = any || (tap.ok && tap.a > 0.0);
            whole = whole && tap.ok && tap.a == s.w;
        }
        if (any && whole) {
            // (most of the sky: the four blended by the sampler, one read)
            cl = textureSampleLevel(clh_col, cl_samp, (vec2f(px) + 0.5) / vec2f(hs * 2), 0.0);
        } else if (any) {
            var ws = 0.0;
            for (var k = 0; k < 4; k++) {
                let o = vec2i(k & 1, k >> 1u);
                let tap = cl_tap(sp[k], d);
                if (!tap.ok) { continue; }
                let bl = select(1.0 - t.x, t.x, o.x == 1) * select(1.0 - t.y, t.y, o.y == 1);
                ws += bl;
                if (tap.a <= 0.0) { continue; }
                // (the nearer result has the ray's colour, less of it: a ridge in front of a bank takes only the
                // wisps in front of the ridge)
                cl += textureLoad(clh_col, clamp(h0 + o, vec2i(0), hs - 1), 0) * (tap.a / sp[k].w) * bl;
            }
            cl /= max(ws, 1e-6);
        }
    }
    let dir = normalize(point_at(px, 1.0));
    return clouds_over(cl, aurora(px, dir, dist) + haze(px, dir, dist), ring(dir, dist));
}

// ---- the aurora (0164-magnetic-field) ----
// Curtains of light in an oval round each magnetic pole of the world here (`u.aur`, aurora.rs), in a shell over its sea or ground: a curtain is a
// line of rays a cell wide along the oval, its folds drifting and its rays rippling by the sky's clock (whole turns an hour, so the hour's wrap has
// no jump), one colour low and another at the top, blocky as the clouds' cells are. A world without a field of its own glows evenly
// over its whole night instead. Light only: it adds to what is behind it and lights nothing. Seen where the sun is under its horizon.
const AU_BIG: f32 = 1e9;
const AU_TAU: f32 = 6.2831853;

// the t where a t^2 + b t + c >= 0, as two intervals (an empty one has x > y)
fn au_quad(a: f32, b: f32, c: f32) -> array<vec2f, 2> {
    let none = vec2f(1.0, 0.0);
    let all = vec2f(-AU_BIG, AU_BIG);
    if (abs(a) < 1e-6) {
        if (abs(b) < 1e-6) { return array(select(none, all, c >= 0.0), none); }
        let t = -c / b;
        return array(select(vec2f(-AU_BIG, t), vec2f(t, AU_BIG), b > 0.0), none);
    }
    let disc = b * b - 4.0 * a * c;
    if (disc <= 0.0) { return array(select(none, all, a > 0.0), none); }
    let s = sqrt(disc);
    let r = vec2f(-b - s, -b + s) / (2.0 * a);
    let lo = min(r.x, r.y);
    let hi = max(r.x, r.y);
    if (a > 0.0) { return array(vec2f(-AU_BIG, lo), vec2f(hi, AU_BIG)); }
    return array(vec2f(lo, hi), none);
}

// the ray o + d t's (p.z)^2 - k2 |p|^2 times `side`: >= 0 within acos(sqrt(k2)) of either spin pole for side 1,
// beyond it for -1
fn au_cone(o: vec3f, d: vec3f, k2: f32, side: f32) -> array<vec2f, 2> {
    return au_quad(side * (d.z * d.z - k2), side * 2.0 * (o.z * d.z - k2 * dot(o, d)), side * (o.z * o.z - k2 * dot(o, o)));
}

fn au_hash(x: u32) -> f32 {
    var h = x * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return f32(((h >> 22u) ^ h) & 0xffffffu) / 16777216.0;
}

// the light the curtains give at body-frame point q per metre of the ray; dt the ray's step (a curtain is drawn
// no thinner than it, its light kept, so a far one does not break into grain)
fn au_glow(q: vec3f, dt: f32) -> vec3f {
    let sea = u.aur[0].w;
    let cell = u.aur[5].w;
    let r = length(q);
    let up = q / r;
    let mu = dot(up, u.sun.xyz * mat3x3f(u.aur[1].xyz, u.aur[2].xyz, u.aur[3].xyz));
    // only where the sun is under the horizon there: from orbit, the night side's (or where a giant hides it)
    let night = max(1.0 - smoothstep(-0.12, 0.05, mu), u.aur[6].w);
    if (night <= 0.0) { return vec3f(0.0); }
    if (u.aur[4].w > 0.0) {
        // the glow over all of it: thick at its foot, in slow wide waves
        let e = (r - sea - u.aur[1].w) / (u.aur[2].w - u.aur[1].w);
        let hr = u.aur[6].z / 3600.0 * AU_TAU;
        let wave = 0.65 + 0.35 * sin(up.x * 5.0 + 9.0 * hr + 2.0 * sin(up.z * 4.0 - 5.0 * hr)) * sin(up.y * 6.0 - 7.0 * hr);
        return mix(u.aur[4].rgb, u.aur[5].rgb, smoothstep(0.2, 0.9, e)) * smoothstep(0.0, 0.08, e) * exp(-e * 2.2) * wave * night * 0.07;
    }
    let south = up.z < 0.0;
    let al = acos(min(abs(up.z), 1.0));
    let thc = u.aur[6].x;
    let hr = u.aur[6].z / 3600.0 * AU_TAU;
    // the oval in whole cells round it; a cell is a ray
    let n = max(round(AU_TAU * max(sin(thc), 0.02) * sea / cell), 8.0);
    let ph = atan2(up.y, up.x) * select(1.0, -1.0, south) + select(0.0, 2.1, south);
    let c = min(floor(fract(ph / AU_TAU) * n), n - 1.0);
    let phq = (c + 0.5) / n * AU_TAU;
    let hgt = (floor((r - sea) / cell) + 0.5) * cell;
    let sig = max(1.5 * cell, dt * 0.6);
    var col = vec3f(0.0);
    for (var k = 0u; k < 2u; k++) {
        let fk = f32(k);
        // the curtain's line: folds of a few sizes drifting along the oval, a second curtain poleward of the first
        let line = thc + u.aur[3].w * (0.3 * sin(3.0 * phq + 2.0 * hr + fk * 2.4) + 0.18 * sin(8.0 * phq - 5.0 * hr + 1.3 + fk) + 0.1 * sin(19.0 * phq + 11.0 * hr) - 0.35 * fk);
        let dd = (al - line) * sea;
        let dq = (floor(dd / cell) + 0.5) * cell;
        let across = exp(-(dq / sig) * (dq / sig)) * 1.5 * cell / sig;
        if (across < 0.01) { continue; }
        let id = u32(c) * 4u + k + select(0u, 2u, south);
        let h1 = au_hash(id);
        let h2 = au_hash(id ^ 0x68e31da4u);
        let h3 = au_hash(id ^ 0xb5297a4du);
        // each ray's own height and lower edge; it brightens and fades on its own beat (52 to 120 s), and a wave
        // of light runs along the curtain
        let base = u.aur[1].w + floor(h2 * 5.0) * cell;
        let top = u.aur[1].w + (u.aur[2].w - u.aur[1].w) * (0.4 + 0.6 * h1);
        let e = (hgt - base) / (top - base);
        if (e < 0.0 || e > 1.0) { continue; }
        let beat = 0.5 + 0.5 * sin(AU_TAU * h3 + hr * (30.0 + floor(h1 * 40.0)));
        let wave = 0.5 + 0.5 * sin(24.0 * phq - 60.0 * hr + fk * 3.0);
        let ray = (0.25 + 0.75 * beat) * (0.55 + 0.45 * wave);
        // bright just over the sharp lower edge, fading up the ray
        let prof = (1.0 - exp(-e * 30.0)) * exp(-e * 1.6) * smoothstep(1.0, 0.8, e);
        let hue = mix(u.aur[4].rgb, u.aur[5].rgb, smoothstep(0.35, 0.8, e));
        col += hue * prof * ray * across * (1.0 - 0.4 * fk);
    }
    return col * night;
}

// the aurora's light between the camera and what a pixel shows `dist` metres away (0: the sky): the ray marched
// only where it is in the shell and in the oval's band, from a point jittered per pixel
fn aurora(px: vec2i, dir: vec3f, dist: f32) -> vec3f {
    let sea = u.aur[0].w;
    if (u.aur[6].y <= 0.0 || sea <= 0.0) { return vec3f(0.0); }
    let m = mat3x3f(u.aur[1].xyz, u.aur[2].xyz, u.aur[3].xyz);
    let o = (-u.aur[0].xyz) * m;
    // as the clouds: under the sea level the water hides it (the G-buffer has no water: it would show on its
    // surface); a camera in a cave under the sea level loses it too
    if (dot(o, o) < sea * sea) { return vec3f(0.0); }
    let d = dir * m;
    var far = select(AU_BIG, dist, dist > 0.0);
    // the planet hides what is past it
    let b = dot(o, d);
    let hs = b * b - (dot(o, o) - sea * sea);
    if (hs > 0.0 && -b - sqrt(hs) > 0.0) { far = min(far, -b - sqrt(hs)); }
    let r1 = sea + u.aur[2].w;
    let h1 = b * b - (dot(o, o) - r1 * r1);
    if (h1 <= 0.0) { return vec3f(0.0); }
    let in_t = max(-b - sqrt(h1), 0.0);
    let out_t = min(-b + sqrt(h1), far);
    if (out_t <= in_t) { return vec3f(0.0); }
    // the shell: the outer sphere less the inner one
    var shell = array<vec2f, 2>(vec2f(in_t, out_t), vec2f(1.0, 0.0));
    let r0 = sea + u.aur[1].w;
    let h0 = b * b - (dot(o, o) - r0 * r0);
    if (h0 > 0.0) {
        shell[0] = vec2f(in_t, min(-b - sqrt(h0), out_t));
        shell[1] = vec2f(max(-b + sqrt(h0), in_t), out_t);
    }
    // the band: within its far edge of a pole, beyond its near edge (none near the pole when it reaches it)
    let lo = max(u.aur[6].x - u.aur[3].w, 0.0);
    let hi = min(u.aur[6].x + u.aur[3].w, 1.5707963);
    let inside = au_cone(o, d, cos(hi) * cos(hi), 1.0);
    let beyond = au_cone(o, d, cos(lo) * cos(lo), -1.0);
    let jit = fract(52.9829189 * fract(dot(vec2f(px), vec2f(0.06711056, 0.00583715))));
    var col = vec3f(0.0);
    for (var i = 0; i < 2; i++) {
        for (var j = 0; j < 2; j++) {
            for (var k = 0; k < 2; k++) {
                let s = vec2f(max(shell[i].x, max(inside[j].x, beyond[k].x)), min(shell[i].y, min(inside[j].y, beyond[k].y)));
                let len = s.y - s.x;
                if (len <= 0.0) { continue; }
                let n = clamp(ceil(len / (0.5 * u.aur[5].w)), 1.0, 48.0);
                let dt = len / n;
                for (var t = 0.0; t < n; t += 1.0) {
                    col += au_glow(o + d * (s.x + (t + jit) * dt), dt) * dt;
                }
            }
        }
    }
    return col * 0.02 * 6.0 / u.aur[5].w * u.aur[6].y;
}

// the thin haze of the world here (aurora.rs, `bodies::Haze`): what the sun lights of it along the ray, most looking towards the sun; a line of blue
// round its edge from space, a pale band along the horizon from the ground, next to nothing overhead, so the stars stay
fn haze(px: vec2i, dir: vec3f, dist: f32) -> vec3f {
    let much = u.aur[8].w;
    if (much <= 0.0) { return vec3f(0.0); }
    let o = -u.aur[7].xyz;
    let r = u.aur[7].w;
    let high = u.aur[9].x;
    let top = r + 6.0 * high;
    let b = dot(o, dir);
    let h1 = b * b - (dot(o, o) - top * top);
    if (h1 <= 0.0) { return vec3f(0.0); }
    var far = select(AU_BIG, dist, dist > 0.0);
    // (the ground under the datum is the terrain's to hide; past the horizon the ball does)
    let low = 0.97 * r;
    let hs = b * b - (dot(o, o) - low * low);
    if (hs > 0.0 && -b - sqrt(hs) > 0.0) { far = min(far, -b - sqrt(hs)); }
    let a = max(-b - sqrt(h1), 0.0);
    let z = min(-b + sqrt(h1), far);
    if (z <= a) { return vec3f(0.0); }
    let s = normalize(u.sun.xyz);
    // closer steps round the ray's lowest point, where the haze is
    let mid = clamp(-b, a, z);
    let jit = fract(52.9829189 * fract(dot(vec2f(px), vec2f(0.06711056, 0.00583715))));
    var sum = 0.0;
    for (var k = 0; k < 2; k++) {
        let len = select(z - mid, mid - a, k == 1);
        let way = select(1.0, -1.0, k == 1);
        if (len <= 0.0) { continue; }
        for (var i = 0.0; i < 14.0; i += 1.0) {
            let f = (i + jit) / 14.0;
            let p = o + dir * (mid + way * len * f * f);
            let up = max(length(p) - r, 0.0);
            var rho = exp(-up / high);
            if (u.aur[9].y > 0.0) { rho *= 0.7 + 0.6 * smoothstep(0.2, 0.9, 0.5 + 0.5 * sin(up / high * u.aur[9].y * 1.6)); }
            // lit unless the world stands between it and the sun
            let along = dot(p, s);
            let lit = select(1.0, smoothstep(r - high, r + high, length(p - s * along)), along < 0.0);
            sum += rho * lit * 2.0 * f * len / 14.0;
        }
    }
    let toward = max(dot(dir, s), 0.0);
    let phase = 0.4 + 0.5 * toward * toward + 1.4 * pow(toward, 12.0);
    let l = u.aur[8].rgb * (1.0 - exp(-much * sum / sqrt(AU_TAU * r * high))) * phase;
    return l;
}

// bright light rolls off above 0.8 instead of clipping; everything under it is left as it is
fn shoulder(c: vec3f) -> vec3f {
    let k = 0.8;
    return select(c, k + (1.0 - k) * (1.0 - exp(-(c - k) / (1.0 - k))), c > vec3f(k));
}
