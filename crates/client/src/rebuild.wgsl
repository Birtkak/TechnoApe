// The picture rebuilt over frames (temporal upscaling; upscale.rs `Stage::Rebuild`, gi.rs `Gi::rebuild`): after post.wgsl's
// head (its `Post`, `gload` and `moved`). Each frame's view is moved by a part of a pixel (frame.rs `jitter`), so its small
// scene samples other places than the last one's; each window pixel gathers them over frames in `rb_hist`, taken from where
// what it shows was last frame and kept within what this frame shows round it (else it leaves ghosts).
// The colours are the scene's as shown (perceptual); a is how much the history has gathered.
@group(1) @binding(0) var rb_scene: texture_2d<f32>;
@group(1) @binding(1) var rb_hist: texture_2d<f32>;
@group(1) @binding(2) var rb_samp: sampler;

@vertex
fn vs_rebuild(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn ycc(c: vec3f) -> vec3f {
    return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), c.r * 0.5 - c.b * 0.5, dot(c, vec3f(-0.25, 0.5, -0.25)));
}
fn rgb_of(c: vec3f) -> vec3f {
    let t = c.x - c.z;
    return vec3f(t + c.y, c.x + c.z, t - c.y);
}

// the history between its pixels, Catmull-Rom in five bilinear reads (the corners left out): bilinear alone would blur it
// a little more every frame
fn rb_was(uv: vec2f, size: vec2f) -> vec4f {
    let p = uv * size - 0.5;
    let f = fract(p);
    let c = floor(p) + 0.5;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let m = (c + w2 / w12) / size;
    let a = (c - 1.0) / size;
    let b = (c + 2.0) / size;
    let mid = textureSampleLevel(rb_hist, rb_samp, m, 0.0);
    let k = vec4f(w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y);
    let km = w12.x * w12.y;
    let sum = textureSampleLevel(rb_hist, rb_samp, vec2f(m.x, a.y), 0.0).rgb * k.x
        + textureSampleLevel(rb_hist, rb_samp, vec2f(a.x, m.y), 0.0).rgb * k.y
        + textureSampleLevel(rb_hist, rb_samp, vec2f(b.x, m.y), 0.0).rgb * k.z
        + textureSampleLevel(rb_hist, rb_samp, vec2f(m.x, b.y), 0.0).rgb * k.w
        + mid.rgb * km;
    return vec4f(clamp(sum / (k.x + k.y + k.z + k.w + km), vec3f(0.0), vec3f(1.0)), mid.a);
}

// the most a history counts, in whole samples
const RB_MOST: f32 = 10.0;

@fragment
fn fs_rebuild(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let out = vec2f(textureDimensions(rb_hist));
    let ss = vec2i(textureDimensions(rb_scene));
    let uv = pos.xy / out;
    // where this pixel's middle is in the moved view's scene
    let sp = (uv + u.jit.xy) * vec2f(ss);
    let grow = out / vec2f(ss);
    let mid = vec2i(floor(sp));
    var sum = vec3f(0.0);
    var wsum = 0.0;
    var near = 0.0;
    var m1 = vec3f(0.0);
    var m2 = vec3f(0.0);
    var lo = vec3f(1e9);
    var hi = vec3f(-1e9);
    // the nearest surface round it: an edge moves with what is in front
    var dist = 1e30;
    var held = 0u;
    for (var k = 0; k < 9; k++) {
        let q = clamp(mid + vec2i(k % 3 - 1, k / 3 - 1), vec2i(0), ss - 1);
        let c = ycc(textureLoad(rb_scene, q, 0).rgb);
        let d = (vec2f(q) + 0.5 - sp);
        let w = exp(-2.29 * dot(d, d));
        sum += c * w;
        wsum += w;
        near = max(near, exp(-1.2 * dot(d * grow, d * grow)));
        m1 += c;
        m2 += c * c;
        lo = min(lo, c);
        hi = max(hi, c);
        let g = textureLoad(gbuf, q, 0).y;
        let gd = bitcast<f32>(g);
        if (gd > 0.0 && gd < dist) { dist = gd; held = g & 1u; }
    }
    let now = sum / wsum;
    // where it was on the screen last frame
    let j = uv + u.jit.xy;
    var at = normalize(u.rays[0].xyz + j.x * u.rays[1].xyz + j.y * u.rays[2].xyz) * min(dist, 1e7);
    for (var k = 0; k < 16 && u.movers[k][0].w > 0.0; k++) {
        let m = moved(at, u.movers[k]);
        if (m.w > 0.0) { at = m.xyz; break; }
    }
    let c = u.was_vp * vec4f(at + u.was_move.xyz, 1.0);
    // (what is in hand goes along with the camera)
    let was = select(vec2f(c.x, -c.y) / c.w * 0.5 + 0.5 - u.jit.zw, uv, held == 1u);
    if (u.was_move.w != 0.0 || (c.w <= 0.0 && held == 0u) || any(was < vec2f(0.0)) || any(was > vec2f(1.0))) {
        return vec4f(rgb_of(now), near);
    }
    // uncovered since: all that was drawn round there stood nearer, so the history is of what hid this
    if (held == 0u) {
        let far = length(at + u.was_move.xyz);
        let q = vec2i(floor((was + u.jit.zw) * vec2f(ss)));
        var deep = 0.0;
        for (var k = 0; k < 9; k++) {
            let g = bitcast<f32>(textureLoad(gbuf_prev, clamp(q + vec2i(k % 3 - 1, k / 3 - 1), vec2i(0), ss - 1), 0).y);
            deep = max(deep, select(1e30, g, g > 0.0));
        }
        if (deep < 0.93 * min(far, 1e7) - 0.1) { return vec4f(rgb_of(now), near); }
    }
    let h = rb_was(was, out);
    m1 /= 9.0;
    let sd = sqrt(max(m2 / 9.0 - m1 * m1, vec3f(0.0)));
    // standing still the history may hold what this frame's few samples miss; moving, it is held closer
    let went = length((was - uv) * out);
    let k = mix(2.2, 1.0, clamp(went * 0.5, 0.0, 1.0));
    let old = ycc(h.rgb);
    let kept = clamp(old, max(m1 - sd * k, lo - 0.02), min(m1 + sd * k, hi + 0.02));
    // a history that had to be pulled far is another surface's: it counts for less
    let off = length(kept - old) / (0.02 + length(sd));
    let most = RB_MOST * mix(1.0, 0.6, clamp(went * 0.1, 0.0, 1.0));
    let had = min(h.a, most) / (1.0 + 0.5 * off);
    return vec4f(rgb_of((kept * had + now * near) / (had + near)), had + near);
}
