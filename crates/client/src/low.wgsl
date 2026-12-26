// What the gas of a gas planet is pressed to under its clouds (engine deep.rs `Layer` and `Bed`; deep.rs `Look::gpu` fills `u.deep` from 15 on):
// seas with no surface, rain that falls through them, liquid metal, and the bed at the bottom. All of it is hot, so all of it gives its
// own light; nobody has seen any of it, so how it looks is made up. A short march along the view ray, as one sees some hundred
// metres here, and one walk through a grid of cells for the drops and gems.

const LO_STEPS: i32 = 18;
// a drop or a gem to a cell of so many metres, at most, and how many cells a ray looks through
const LO_CELL: f32 = 32.0;
const LO_CELLS: i32 = 22;
// (so far a ray gets through them at the least, slantwise: what falls is gone from sight by then)
const LO_FAR: f32 = 390.0;
// the clock's turn (deep.rs `CLOCK`): what drifts goes a whole number of the noise's tiles in it, so it starts again unseen
const LO_CLOCK: f32 = 36000.0;

// how far noise that goes `rate` tiles a second has gone
fn lo_gone(rate: vec3f, time: f32) -> vec3f {
    return round(rate * LO_CLOCK) / LO_CLOCK * time;
}

// what a ray through what falls meets: the first gem, `t` m off (under 0: none), and the light of the drops it passes
struct LowHit { t: f32, col: vec3f, more: vec3f };

// curtains of light standing in layer k: `p` is the place under or over which all is one (m, on a ball in the planet's axes), `z` m down and `t` m
// off: the light they give (rgb) and how much they take, over the layer's own (a). `was`: the last step's place in the noise. The curtains are
// far thinner than a step, so what counts is the share of them between that and this step's, not whether a step falls in one
fn lo_stuff(k: i32, p: vec3f, z: f32, t: f32, time: f32, was: ptr<function, vec2f>) -> vec4f {
    let at = 18 + 4 * k;
    let dark = u.deep[at + 1].rgb;
    let glow = u.deep[at + 2].rgb;
    let fine = u.deep[at + 3].rgb;
    let flow = vec3f(0.31, -0.23, 0.17);
    let near = smoothstep(260.0, 60.0, t);
    let a = cl_puff(p / 4096.0 + lo_gone(flow * 5.0 / 4096.0, time) + vec3f(0.0, 0.0, z / 9000.0));
    let b = cl_puff(p / 2048.0 - lo_gone(flow * 7.0 / 2048.0, time) + vec3f(a.y, a.x, -a.x) * 0.55);
    let c = cl_puff(p / 512.0 + lo_gone(flow * 9.0 / 512.0, time) + vec3f(b.x, -b.x, b.y) * 0.5 + vec3f(0.0, z / 5000.0, 0.0));
    // each hangs along a line where the noise passes one height, thin as silk, in folds
    let at_line = (vec2f(b.x, b.y) + (c - 0.5) * vec2f(0.10, 0.12) - vec2f(0.60, 0.64)) / 0.014;
    let went = at_line - *was;
    let share = select((atan(at_line) - atan(*was)) / went, 1.0 / (1.0 + at_line * at_line), abs(went) < vec2f(0.02));
    *was = at_line;
    let sheet = share.x;
    let other = share.y;
    // and is drawn out up and down in rays
    var ray = 0.35 + 1.1 * smoothstep(0.35, 0.75, c.y);
    if (near > 0.0) { ray = mix(ray, 0.35 + 1.1 * smoothstep(0.35, 0.75, c.y) * smoothstep(0.25, 0.75, cl_puff(p / 128.0 + a.x).x) * 1.6, near); }
    let tall = 0.5 + 0.5 * sin(z / 170.0 + (a.y + b.x) * 14.0 + time * 0.062831853);
    let hem = sheet * ray * (0.25 + tall) + 0.6 * other * ray * (1.1 - tall);
    let haze = 0.10 * smoothstep(0.35, 0.7, a.x) + 0.05 * b.y;
    return vec4f(dark + glow * haze + (glow * 2.1 + fine * 1.2 * sheet * sheet * ray) * hem, 1.0 + 1.6 * hem);
}

// liquid metal hangs in folds: over 0 inside one
fn lo_fold(q: vec3f, time: f32) -> f32 {
    let flow = vec3f(0.31, -0.23, 0.17);
    let a = cl_puff(q / 2048.0 + lo_gone(flow * 6.0 / 2048.0, time)).x;
    return cl_puff(q / 1024.0 - lo_gone(flow * 9.0 / 1024.0, time) + vec3f(a, -a, a * 0.5) * 0.35).x + 0.35 * (cl_puff(q / 512.0 + lo_gone(flow * 12.0 / 512.0, time) + a * 0.3).y - 0.5) - 0.595;
}

// a fold's face at `q`, seen along `g`, up being `up` (all in the gas's axes): a mirror of the glow under it, the dark over it and the folds round it,
// and sparks along the lines where its currents meet
fn lo_mirror(k: i32, q: vec3f, g: vec3f, up: vec3f, t: f32, time: f32) -> vec3f {
    let at = 18 + 4 * k;
    // (wide, as the noise is held in 256 steps)
    let e = vec2f(110.0, -110.0);
    let n = -normalize(e.xyy * lo_fold(q + e.xyy, time) + e.yyx * lo_fold(q + e.yyx, time) + e.yxy * lo_fold(q + e.yxy, time) + e.xxx * lo_fold(q + e.xxx, time) + vec3f(1e-6));
    let ripple = (cl_puff(q / 128.0 + time * 0.01).xy - 0.5) * smoothstep(260.0, 40.0, t);
    let m = reflect(g, normalize(n + vec3f(ripple.x, ripple.y, -ripple.x) * 0.45));
    let high = dot(m, up);
    // (what it mirrors: the glare that comes up from the bed, the dark over it, a bright band between and the folds round it)
    let bands = 0.5 + 0.5 * sin(high * 7.0 + (m.x - m.y) * 4.0);
    let rim = pow(max(1.0 - abs(dot(n, g)), 0.0), 3.0);
    let under = smoothstep(0.15, -0.85, high);
    let bright = 0.03 + 0.62 * pow(bands, 4.0) * (1.0 - 0.5 * under) + 0.6 * rim;
    let lit = mix(u.deep[at + 1].rgb, u.deep[at + 2].rgb, min(bright, 1.3)) + u.deep[17].rgb * 0.75 * under * under;
    let line = 1.0 - abs(2.0 * cl_puff(q / 1024.0 + vec3f(ripple.x, 0.0, ripple.y) * 0.03 + time * 0.004).x - 1.05);
    let arc = smoothstep(0.90, 1.0, line);
    let beat = 0.35 + 0.65 * smoothstep(0.3, 0.9, fract(time * 0.7 + cl_puff(q / 2048.0).y * 6.0));
    return lit + u.deep[at + 3].rgb * (arc * arc * arc * 4.0 * smoothstep(0.0, 160.0, t) + 0.4 * smoothstep(0.70, 1.0, line)) * beat;
}

// what falls through layer k (drops or gems), the first of them the ray meets within `far` m; t under 0: none
fn lo_rain(k: i32, d: vec3f, far: f32, time: f32) -> LowHit {
    let at = 18 + 4 * k;
    let gems = u.deep[at].w > 2.5;
    let glow = u.deep[at + 2].rgb;
    let fine = u.deep[at + 3].rgb;
    let g = murk_turn(u.deep[1], d);
    let up = murk_turn(u.deep[1], -normalize(u.deep[0].xyz));
    // (they fall as one: the grid goes down, `Look::fell`)
    let q = u.deep[2].xyz + u.deep[15].xyz;
    var cell = floor(q / LO_CELL);
    let inv = 1.0 / select(g, vec3f(1e-5), abs(g) < vec3f(1e-5));
    let step = sign(g);
    let dt = abs(LO_CELL * inv);
    var side = ((cell + max(step, vec3f(0.0))) * LO_CELL - q) * inv;
    var t = 0.0;
    var more = vec3f(0.0);
    for (var i = 0; i < LO_CELLS; i++) {
        if (t > far) { break; }
        // (the noise's tile is a whole number of cells, so the grid starts again unseen)
        let wrapped = vec3i(cell - floor(cell * LO_CELL / DP_WRAP) * DP_WRAP / LO_CELL);
        let some = murk_hash(wrapped + vec3i(71, 3, 877));
        if (some < 0.62) {
            let h = vec3f(murk_hash(wrapped), murk_hash(wrapped + vec3i(911, 37, 5)), murk_hash(wrapped + vec3i(13, 701, 59)));
            // (a few large gems, many small)
            var size = select(0.10 + 0.22 * h.x, 0.45 + 2.6 * pow(h.y, 5.0), gems);
            let tall = select(5.0 + 6.0 * h.z, 0.0, gems);
            let mid = (cell + 0.5 + (h - 0.5) * (1.0 - 2.0 * (size + tall) / LO_CELL)) * LO_CELL - q;
            if (!gems) {
                // a drop with its trail over it: how near the ray comes to that line, wide enough to be seen far off
                let gu = dot(g, up);
                let across = max(1.0 - gu * gu, 1e-3);
                let along = clamp((dot(mid, g) * gu - dot(mid, up)) / across, -tall, tall);
                let on = mid + up * along;
                let b = max(dot(on, g), 0.0);
                let wide = size + b * 0.0022;
                let off = length(on - g * b) / wide;
                if (off < 1.0 && b < far && b > 0.5) {
                    let x = 1.0 - off * off;
                    let head = smoothstep(-0.2 * tall, -tall, along);
                    more += mix(glow * 0.5, fine, 0.4 + 0.6 * head) * x * (size / wide) * (0.30 * (1.0 - (along + tall) / (2.0 * tall)) + 1.5 * head * x) * exp(-b * u.deep[at].z) * smoothstep(LO_FAR, 0.6 * LO_FAR, b);
                }
            }
            let b = dot(mid, g);
            // (a gem far off is smaller than it is, to nothing where the walk ends)
            size *= smoothstep(LO_FAR, 0.6 * LO_FAR, b);
            let off = dot(mid, mid) - b * b;
            if (gems && b > 0.0 && off < size * size && b - size < far) {
                // an octahedron, turning as it falls
                let axis = normalize(h.yzx - 0.5 + vec3f(0.01, 0.02, 0.0));
                let turn = h.z * 6.2831853 + time * (0.2 + 0.6 * h.x);
                let rot = vec4f(axis * sin(turn * 0.5), cos(turn * 0.5));
                let o = murk_turn(rot, -mid);
                let e = murk_turn(rot, g);
                var enter = vec2f(-1e9, 0.0);
                var second = -1e9;
                var leave = 1e9;
                for (var f = 0; f < 4; f++) {
                    let n = vec3f(1.0, select(-1.0, 1.0, (f & 1) == 0), select(-1.0, 1.0, (f & 2) == 0)) * 0.57735;
                    let nd = dot(n, e);
                    let no = dot(n, o);
                    let reach = size * 0.57735;
                    let s = sign(nd) * max(abs(nd), 1e-5);
                    let t0 = (-reach * sign(s) - no) / s;
                    let t1 = (reach * sign(s) - no) / s;
                    if (t0 > enter.x) { second = enter.x; enter = vec2f(t0, f32(f) * sign(s)); if (f == 0) { enter.y = 0.5 * sign(s); } } else { second = max(second, t0); }
                    leave = min(leave, t1);
                }
                if (enter.x < leave && enter.x > 0.0) {
                    let f = i32(abs(enter.y));
                    let n = -sign(enter.y) * vec3f(1.0, select(-1.0, 1.0, (f & 1) == 0), select(-1.0, 1.0, (f & 2) == 0)) * 0.57735;
                    let sky = murk_turn(rot, up);
                    let mirror = reflect(e, n);
                    // each facet its own light: the glow of what is round it, a flash as it turns, and the light broken into colours inside
                    let flash = pow(max(dot(mirror, normalize(sky + vec3f(0.5, 0.2, -0.4))), 0.0), 24.0) + pow(max(dot(mirror, normalize(vec3f(-0.7, 0.5, 0.3) - sky)), 0.0), 40.0);
                    let deep = (leave - enter.x) / size;
                    let fire = 0.5 + 0.5 * cos(6.2831853 * (deep * 0.9 + dot(n, sky) * 0.4 + h.x + vec3f(0.0, 0.33, 0.67)));
                    let edge = smoothstep(0.10, 0.0, (enter.x - second) / size) + smoothstep(0.25, 0.0, deep);
                    let col = fine * (0.16 + 0.34 * (0.5 + 0.5 * dot(n, sky))) + mix(glow, fine * fire, 0.65) * (0.22 + 0.25 * deep) + fine * (flash * 2.2 + 0.45 * edge);
                    return LowHit(enter.x, col, more);
                }
            }
        }
        if (side.x < side.y && side.x < side.z) { t = side.x; side.x += dt.x; cell.x += step.x; }
        else if (side.y < side.z) { t = side.y; side.y += dt.y; cell.y += step.y; }
        else { t = side.z; side.z += dt.z; cell.z += step.z; }
    }
    return LowHit(-1.0, vec3f(0.0), more);
}

// the way out through the place `at` (angles from its middle) on face `side` of the cube a planet's ground lies on
fn lo_face(side: i32, at: vec2f) -> vec3f {
    let m = tan(at);
    let out = select(1.0, -1.0, side % 2 == 1);
    if (side / 2 == 0) { return normalize(vec3f(out, m)); }
    if (side / 2 == 1) { return normalize(vec3f(m.x, out, m.y)); }
    return normalize(vec3f(m, out));
}

// the bed at `q` (in the planet's own axes: it lies still in them, whatever blows over it), seen along `d` where up is `up`, `t` m off
fn lo_bed(q: vec3f, d: vec3f, up: vec3f, t: f32, time: f32) -> vec3f {
    let own = u.deep[16].rgb;
    let seam = u.deep[17].rgb;
    // (in blocks as all ground is, larger far off)
    let foot = exp2(max(ceil(log2(t * 0.004)), 0.0));
    // (on the cube's face the place lies on, as the blocks of all ground: square, not cut askew by the ball)
    let w = abs(q);
    let far = length(q);
    var side = 0;
    var on = vec2f(q.y, q.z) / w.x;
    if (w.y >= w.x && w.y >= w.z) { side = 1; on = vec2f(q.x, q.z) / w.y; } else if (w.z >= w.x) { side = 2; on = vec2f(q.x, q.y) / w.z; }
    side = side * 2 + i32(select(q.z, select(q.y, q.x, side == 0), side < 2) < 0.0);
    // (as wide in the face's middle as at its rim)
    let st = atan(on) * far;
    let block = floor(st / foot);
    let p = lo_face(side, (block + 0.5) * foot / far) * far;
    let a = cl_puff(p / 512.0).x;
    let b = cl_puff(p / 128.0 + a * 0.4);
    let c = cl_puff(p / 32.0 + b.x * 0.3);
    let wide = 1.0 - abs(2.0 * b.x - 1.0);
    let thin = 1.0 - abs(2.0 * c.x - 1.0);
    let beat = 0.8 + 0.2 * sin(time * 0.62831853 + a * 20.0);
    let grain = murk_hash(vec3i(vec2i(block), side));
    // (near, the block's own specks, eight a metre, and its edge)
    // (while a pixel is smaller than a speck: seen flat along the ground that ends sooner)
    let close = smoothstep(0.12, 0.03, t * 0.001 / max(dot(up, -d), 0.01));
    var speck = 0.5;
    var rim = 0.0;
    if (close > 0.0) {
        speck = mix(0.5, murk_hash(vec3i(vec2i(floor(st * 8.0)), side + 9)), close);
        let e = abs(fract(st) - 0.5);
        rim = close * smoothstep(0.455, 0.49, max(e.x, e.y));
    }
    if (u.deep[17].w > 0.5) {
        // black ice: glass-dark slabs that mirror the glow over them, light in the cracks between
        let look = pow(1.0 - max(dot(up, -d), 0.0), 3.0);
        let slab = own * (0.6 + 1.6 * grain) + u.deep[18 + 4 * (i32(u.deep[15].w) - 1) + 2].rgb * (0.03 + 0.30 * look) * (0.5 + 0.8 * step(0.72, grain) + 0.4 * b.y);
        let crack = smoothstep(0.90, 0.985, wide) + 0.45 * smoothstep(0.93, 0.99, thin) * smoothstep(0.4, 0.8, wide);
        // (near, hairs of the same light through the slabs, and a glow in the ice round them)
        var hair = 0.0;
        var deep = 0.0;
        if (close > 0.0) {
            let f = lo_face(side, (floor(st * 8.0) + 0.5) / 8.0 / far) * far;
            let h = cl_puff(f / 14.0 + b.x * 0.2);
            let line = 1.0 - abs(2.0 * h.x - 1.0);
            let some = close * smoothstep(0.35, 0.6, h.y * 0.5 + c.y * 0.5);
            hair = some * smoothstep(0.93, 0.98, line);
            deep = some * smoothstep(0.55, 0.95, line);
        }
        let ice = slab * (0.7 + 0.6 * speck) * (1.0 - 0.45 * rim) + seam * 0.16 * deep;
        return mix(ice, seam * (2.1 + 0.6 * speck) * beat, min(crack + 0.75 * hair, 1.0)) + seam * 0.22 * smoothstep(0.62, 0.95, wide);
    }
    // the core: floes of rock in a glare of metal
    let floe = smoothstep(0.46, 0.62, b.x * 0.62 + c.x * 0.28 + a * 0.10 + 0.05 * grain);
    // (its melt runs in slow threads, lighter and darker)
    var run = 0.0;
    if (floe < 1.0) { run = cl_puff(p / 64.0 + vec3f(b.y, a, -b.y) * 0.5 + lo_gone(vec3f(0.31, -0.23, 0.17) * 0.6 / 64.0, time)).x; }
    let melt = seam * (0.45 + 0.7 * wide + 1.1 * smoothstep(0.35, 0.75, run)) * beat * (0.86 + 0.28 * speck) * (1.0 - 0.14 * rim);
    return mix(melt, (own * (0.5 + grain) + seam * 0.10) * (0.65 + 0.7 * speck) * (1.0 - 0.45 * rim), floe);
}

// how much of what is under the clouds is seen from `z` m under their tops: 0 over it all, 1 in it
fn low_share(z: f32) -> f32 {
    if (u.deep[15].w < 0.5) { return 0.0; }
    let l = u.deep[18];
    return smoothstep(l.x - l.y, l.x - 0.55 * l.y, z);
}

// the light that comes up from under the dark between the clouds and the first layer, `z` m down
fn low_dawn(z: f32) -> vec3f {
    if (u.deep[15].w < 0.5) { return vec3f(0.0); }
    let l = u.deep[18];
    return u.deep[20].rgb * 0.30 * exp(min(z - (l.x - 0.6 * l.y), 0.0) / 330.0);
}

// the picture from an eye in the layers (`deep_look`'s): what stands at `dist` m (0: nothing) in colour `c`, seen through them along `d`
fn low_look(d: vec3f, dist: f32, c: vec3f, dither: f32) -> vec3f {
    let ctr = u.deep[0].xyz;
    let rr = u.deep[0].w;
    let time = u.deep[11].w;
    let n = i32(u.deep[15].w);
    let bed = u.deep[16].w;
    let g = murk_turn(u.deep[1], d);
    let z0 = rr - length(ctr);
    // where the ray ends: what stands there, or the bed
    let b = dot(ctr, d);
    let off = ctr - d * b;
    let floor_at = murk_ball(b, dot(off, off), rr - bed);
    var end = select(1e9, dist, dist > 0.0);
    var behind = c;
    if (floor_at.y > 0.0 && floor_at.x > 0.0 && floor_at.x < end) {
        end = floor_at.x;
        behind = lo_bed(murk_turn(u.deep[1], normalize(d * end - ctr)) * (rr - bed), d, normalize(d * end - ctr), end, time);
    }
    // the layer the eye is in, and the drops or gems falling round it
    var here = 0;
    var rain = vec3f(0.0);
    for (var k = 1; k < n; k++) { if (z0 > u.deep[18 + 4 * k].x - u.deep[18 + 4 * k].y) { here = k; } }
    for (var k = max(here - 1, 0); k <= here; k++) {
        let l = u.deep[18 + 4 * k];
        if (l.w < 1.5 || l.w > 3.5) { continue; }
        let hit = lo_rain(k, d, min(end, LO_FAR), time);
        var mine = smoothstep(l.x - l.y, l.x, z0);
        if (k + 1 < n) { let m = u.deep[18 + 4 * (k + 1)]; mine *= 1.0 - smoothstep(m.x - m.y, m.x, z0); }
        rain += hit.more * mine;
        if (hit.t > 0.0 && hit.t < end) {
            let z = rr - length(d * hit.t - ctr);
            // (none over the layer; under it the metal or the bed takes them in)
            var there = smoothstep(l.x - l.y, l.x, z);
            if (k + 1 < n) { let m = u.deep[18 + 4 * (k + 1)]; there *= 1.0 - smoothstep(m.x - m.y, m.x, z); }
            if (there > 0.35) { end = hit.t; behind = hit.col; }
        }
    }
    // (what is deeper is hotter: it is lightest under one)
    let up = -normalize(ctr);
    let warm = 0.55 + 0.75 * smoothstep(0.7, -0.9, dot(d, up));
    var tr = 1.0;
    var l = vec3f(0.0);
    var t = 0.0;
    var last = vec3f(0.0);
    var was = 0.0;
    var xwas = 0.0;
    // (the noise's places at the eye, for the first step)
    var line = vec2f(0.0);
    var line_over = vec2f(0.0);
    let p0 = murk_turn(u.deep[1], up) * rr;
    _ = lo_stuff(here, p0, z0, 0.0, time, &line);
    _ = lo_stuff(max(here - 1, 0), p0, z0, 0.0, time, &line_over);
    for (var i = 0; i < LO_STEPS; i++) {
        if (tr < 0.015 || t >= end) { break; }
        var dt = min(9.0 + 0.20 * t, 170.0);
        if (i == 0) { dt *= 0.7 + 0.3 * dither; }
        dt = min(dt, end - t + 0.01);
        let x = t + dt;
        let z = rr - length(d * x - ctr);
        let q = u.deep[2].xyz + g * x;
        let p = murk_turn(u.deep[1], normalize(d * x - ctr)) * rr;
        var k = 0;
        for (var j = 1; j < n; j++) { if (z > u.deep[18 + 4 * j].x - u.deep[18 + 4 * j].y) { k = j; } }
        let own = u.deep[18 + 4 * k];
        let share = smoothstep(own.x - own.y, own.x, z);
        var stuff = vec4f(0.0);
        if (own.w > 3.5) {
            // (the folds grow out of the rain, few at the top, and part round the eye)
            let fold = lo_fold(q, time) - (1.0 - share) * 0.35 - smoothstep(70.0, 12.0, x) * 0.3;
            if (fold > 0.0 && was < 0.0) {
                // (its face, between the two steps)
                var a = xwas;
                var b = x;
                for (var j = 0; j < 5; j++) {
                    let m = 0.5 * (a + b);
                    if (lo_fold(u.deep[2].xyz + g * m, time) - (1.0 - share) * 0.35 - smoothstep(70.0, 12.0, m) * 0.3 > 0.0) { b = m; } else { a = m; }
                }
                end = max(0.5 * (a + b), 0.05);
                behind = lo_mirror(k, u.deep[2].xyz + g * end, g, murk_turn(u.deep[1], up), end, time);
                dt = max(end - t, 0.0);
            }
            was = fold;
            xwas = x;
            stuff = vec4f(mix(u.deep[18 + 4 * k + 1].rgb, u.deep[18 + 4 * k + 2].rgb, 0.10), own.z);
        } else {
            stuff = lo_stuff(k, p, z, x, time, &line);
            stuff.a *= own.z;
        }
        if (share < 0.99) {
            // what is over it: the layer before, or the gas, dark and thin
            var over = vec4f(low_dawn(z) * 0.5, 0.004);
            if (k > 0) {
                over = lo_stuff(k - 1, p, z, x, time, &line_over);
                over.a *= u.deep[18 + 4 * (k - 1)].z;
            }
            stuff = mix(over, stuff, share);
        }
        // near the bed its glare
        stuff = vec4f(stuff.rgb * warm + u.deep[17].rgb * 0.35 * exp((z - bed) / 70.0), stuff.a);
        let left = exp(-stuff.a * dt);
        l += tr * stuff.rgb * (1.0 - left);
        last = stuff.rgb;
        tr *= left;
        t += dt;
    }
    return l + tr * select(last, behind, t >= end) + rain;
}
