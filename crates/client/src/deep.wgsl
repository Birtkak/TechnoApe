// The air of a gas planet (deep.rs `Look::gpu` fills `u.deep`; engine deep.rs says what it is): its haze and its decks of cloud, seen
// from over them, between them and in them, down to where the gas itself glows. One march along the view ray with steps that
// grow with the distance; between two decks one step crosses to the next. Noise tiles every `DP_WRAP` m, so its anchor, which
// drifts with the wind, can start again unseen.

const DP_STEPS: i32 = 84;
const DP_WRAP: f32 = 16384.0;

// how much of the sun's light is left `z` m under the cloud tops, by colour (deep.rs `light` is the same)
fn dp_light(z: f32) -> vec3f {
    return exp(-max(z, 0.0) * u.deep[11].rgb);
}

// the gas's own glow `z` m down (deep.rs `ember` is the same): none under some 350 C
fn dp_ember(z: f32) -> vec3f {
    let k = clamp((u.deep[3].x + u.deep[3].y * z - 350.0) / 800.0, 0.0, 1.0);
    return vec3f(1.7, 0.42, 0.06) * k * k;
}

// the clear gas between the decks `z` m down: how much of the light it takes a metre (deep.rs `haze`), and the colour of what it gives back
fn dp_haze(z: f32) -> f32 {
    // (it clears again towards the glow of the first layer under it, low.wgsl)
    let clear = 1.0 - 0.8 * f32(u.deep[15].w > 0.5) * smoothstep(-900.0, 0.0, z - (u.deep[18].x - u.deep[18].y));
    return select(min(exp(z / 900.0) / 2600.0, 0.008) * clear, exp(z / 380.0) / 2600.0, z < 0.0);
}
fn dp_air(z: f32) -> vec3f {
    let top = mix(u.deep[12].rgb, u.deep[13].rgb, smoothstep(-700.0, 250.0, z));
    return mix(top, u.deep[14].rgb, smoothstep(500.0, 1600.0, z));
}

// how high deck k's cloud stands over the height `h` (0 at its foot, 1 at its top) at `at` (the gas's own drifting axes), of the
// deck's height: under 0 there is none. (clouds.wgsl `cl_puff`: x where heaps stand, y their billows)
fn dp_heap(k: i32, h: f32, at: vec3f) -> f32 {
    let cover = u.deep[4 + 2 * k].w;
    return (cl_puff(at / 2048.0).x - 1.0 + cover) / cover * 1.25 + 0.05 - h;
}

// deck k's cloud there: 0 none, 1 thickest; torn by its billows, `t` m off, near by finer ones too
fn dp_cloud(heap: f32, h: f32, at: vec3f, t: f32) -> f32 {
    // (what is far from a heap's edge needs no more noise)
    if (heap < -0.35) { return 0.0; }
    var torn = (cl_puff(at / 256.0).y - 0.5) * 0.7 * (1.0 - smoothstep(2500.0, 7000.0, t));
    if (t < 400.0) { torn += (cl_puff(at / 64.0).y - 0.5) * 0.35; }
    return smoothstep(0.0, 0.3, heap + torn) * smoothstep(0.0, 0.1, h) * (0.75 + 0.5 * torn);
}

// where the ray (its nearest point to the centre `b` m on, `h2` off it squared) next crosses a deck's edge after `t`
fn dp_next(b: f32, h2: f32, t: f32) -> f32 {
    var best = 1e9;
    for (var k = 0; k < i32(u.deep[2].w) * 2; k++) {
        let deck = u.deep[4 + 2 * (k / 2)];
        let r = u.deep[0].w - select(deck.y, deck.x, (k & 1) == 0);
        let q = r * r - h2;
        if (q <= 0.0) { continue; }
        let s = sqrt(q);
        if (b - s > t + 0.05) { best = min(best, b - s); }
        if (b + s > t + 0.05) { best = min(best, b + s); }
    }
    return best;
}

// the picture `c` behind the gas (its far disc's colour, the sky, or what stands at `dist` m; 0: nothing) seen through it along `d`
fn deep_look(d: vec3f, dist: f32, c: vec3f, px: vec2f) -> vec3f {
    // under the clouds and the dark it is another world (low.wgsl)
    let low = low_share(-u.deep[3].z);
    if (low <= 0.0) { return deep_high(d, dist, c, px); }
    let under = low_look(d, dist, c, fract(52.9829189 * fract(dot(floor(px), vec2f(0.06711056, 0.00583715)))));
    if (low >= 1.0) { return under; }
    return mix(deep_high(d, dist, c, px), under, low);
}

// The great storm (deep.rs `STORM`: which way it blows and how it rages, 0 to 1; how far it has gone by). One in it is carried along, so what
// is seen to move is the torn cloud, the hail and the gusts that overtake him. Axes: along the wind, up, aside.
const RC_WRAP: f32 = 8192.0;
const RC_CELL: f32 = 8.0;
const RC_CELLS: i32 = 11;

// a ray or a place, from the camera, in the storm's axes
fn rc_axes(v: vec3f) -> vec3f {
    let up = -normalize(u.deep[0].xyz);
    return vec3f(dot(v, u.deep[30].xyz), dot(v, up), dot(v, cross(up, u.deep[30].xyz)));
}

// the torn cloud at `v` from the camera, `t` m off: how much light it takes a metre, and how light it is
fn rc_murk(v: vec3f, t: f32) -> vec2f {
    let p = rc_axes(v) + u.deep[31].xyz;
    let a = cl_puff(p / vec3f(2048.0, 512.0, 512.0));
    let b = cl_puff(p / vec3f(512.0, 128.0, 128.0) + vec3f(0.0, a.x, a.y) * 0.35);
    var rag = a.x * 0.55 + b.y * 0.45;
    var tone = b.x;
    if (t < 160.0) {
        let c = cl_puff(p / vec3f(128.0, 16.0, 16.0) + vec3f(0.0, b.x, b.y) * 0.5);
        let near = 1.0 - t / 160.0;
        rag += (c.y - 0.5) * 0.35 * near;
        tone = mix(tone, c.x, 0.5 * near);
    }
    // (thin gaps to see through between dark rolls and pale torn edges)
    let body = smoothstep(0.42, 0.62, rag);
    let edge = body * (1.0 - body) * 4.0;
    return vec2f(0.0014 + 0.050 * body, 0.07 + 1.5 * smoothstep(0.30, 0.85, tone) * (0.35 + 0.65 * body) + 0.35 * edge);
}

// the hail that streaks past within some 80 m: its light along the ray, up to `far` m
fn rc_hail(d: vec3f, far: f32) -> f32 {
    let g = rc_axes(d);
    // (it goes faster than the cloud: a whole number of times, so it starts again with it)
    let q = u.deep[31].xyz * vec3f(2.0, 1.0, 1.0);
    var cell = floor(q / RC_CELL);
    let inv = 1.0 / select(g, vec3f(1e-5), abs(g) < vec3f(1e-5));
    let step = sign(g);
    let dt = abs(RC_CELL * inv);
    var side = ((cell + max(step, vec3f(0.0))) * RC_CELL - q) * inv;
    var t = 0.0;
    var l = 0.0;
    let across = max(1.0 - g.x * g.x, 1e-3);
    for (var i = 0; i < RC_CELLS; i++) {
        if (t > far) { break; }
        let at = vec3i(cell - floor(cell * RC_CELL / RC_WRAP) * RC_WRAP / RC_CELL);
        if (murk_hash(at + vec3i(71, 3, 877)) < 0.8) {
            let h = vec3f(murk_hash(at), murk_hash(at + vec3i(911, 37, 5)), murk_hash(at + vec3i(13, 701, 59)));
            // a streak along the wind: how near the ray comes to it
            let tall = 1.0 + 2.2 * h.x;
            let mid = (cell + 0.5 + (h - 0.5) * vec3f(1.0 - 2.0 * tall / RC_CELL, 0.95, 0.95)) * RC_CELL - q;
            let along = clamp((dot(mid, g) * g.x - mid.x) / across, -tall, tall);
            let on = mid + vec3f(along, 0.0, 0.0);
            let b = dot(on, g);
            if (b > u.deep[12].w && b < far) {
                let size = 0.012 + 0.03 * h.y * h.y;
                let wide = size + b * 0.0011;
                let x = 1.0 - min(length(on - g * b) / wide, 1.0);
                l += x * (size / wide) * (1.0 - abs(along) / tall) * exp(-b / 28.0) * (0.5 + 1.5 * h.z);
            }
        }
        if (side.x < side.y && side.x < side.z) { t = side.x; side.x += dt.x; cell.x += step.x; }
        else if (side.y < side.z) { t = side.y; side.y += dt.y; cell.y += step.y; }
        else { t = side.z; side.z += dt.z; cell.z += step.z; }
    }
    return l;
}

// the bolt of the stroke under way: how brightly it burns along the ray `d`, and how far off
fn rc_bolt(d: vec3f) -> vec2f {
    let up = -normalize(u.deep[0].xyz);
    let mid = u.deep[10].xyz;
    // (a ray that passes the line it stands on by more than it and its forks reach, or goes the other way, needs no look)
    let by = cross(d, up);
    if (abs(dot(mid, by)) > 210.0 * length(by) || dot(mid, d) < -240.0) { return vec2f(0.0, 1e9); }
    let n = i32(u.deep[31].w);
    let e = normalize(cross(up, mid + vec3f(0.01, 0.02, 0.0)));
    let f = cross(e, up);
    var best = vec2f(0.0, 1e9);
    var a = mid + up * 240.0;
    for (var i = 0; i < 40; i++) {
        // (its trunk is twenty-four pieces, then two forks of eight, from a third and two thirds down)
        let trunk = i < 24;
        let j = select((i - 24) % 8, i, trunk);
        if (!trunk && j == 0) { a = select(mid - up * 80.0, mid + up * 80.0, i == 24) + rc_jag(n, select(16, 8, i == 24), e, f); }
        let way = select(select(-1.0, 1.0, i < 32) * e * 15.0 - up * 11.0, vec3f(0.0), trunk);
        var b = mid + up * (240.0 - 20.0 * f32(i + 1)) + rc_jag(n, i + 1, e, f);
        if (!trunk) { b = a + way + rc_jag(n, i + 60, e, f) * 0.4; }
        // the nearest the ray and this piece come
        let ab = b - a;
        let l2 = dot(ab, ab);
        let k = dot(ab, d);
        let s = clamp((dot(a, d) * k - dot(a, ab)) / max(l2 - k * k, 1e-3), 0.0, 1.0);
        let on = a + ab * s;
        let t = max(dot(on, d), 0.0);
        let off = length(on - d * t) / (0.12 + t * 0.0011) * select(2.0, 1.0, trunk);
        let burn = 9.0 / (1.0 + off * off * off) + 0.5 / (1.0 + off * off * 0.02);
        if (burn > best.x) { best = vec2f(burn, t); }
        a = b;
    }
    return best;
}
fn rc_jag(n: i32, i: i32, e: vec3f, f: vec3f) -> vec3f {
    // (wide bends, and small kinks in them)
    let k = f32(i & 3) / 4.0;
    let j = i >> 2u;
    let wide = mix(murk_hash(vec3i(n, j, 5)), murk_hash(vec3i(n, j + 1, 5)), k) - 0.5;
    return e * (wide * 70.0 + (murk_hash(vec3i(n, i, 3)) - 0.5) * 17.0) + f * (murk_hash(vec3i(n, i, 8)) - 0.5) * 30.0;
}

fn deep_high(d: vec3f, dist: f32, c: vec3f, px: vec2f) -> vec3f {
    let ctr = u.deep[0].xyz;
    let rr = u.deep[0].w;
    let b = dot(ctr, d);
    let off = ctr - d * b;
    let h2 = dot(off, off);
    let far = select(1e9, dist, dist > 0.0);
    let top = murk_ball(b, h2, rr + 1500.0);
    if (top.y <= 0.0 || top.x > top.y || top.x >= far) { return c; }
    let sun = normalize(u.sun.xyz);
    let sun_at = murk_turn(u.deep[1], sun);
    let decks = i32(u.deep[2].w);
    let over = u.deep[3].z;
    // the disc drawn behind the gas is its cloud tops' own colour there, bands, storm and all: from over them the top deck wears it
    let disc = select(0.0, smoothstep(1200.0, 5000.0, over), dist <= 0.0 && h2 < rr * rr && b > 0.0 && over > 0.0);
    let end = min(top.y, far);
    var t = max(top.x, 0.0);
    // (each pixel's steps, in a deck and between, begin with a part of one, so no step shows as a line)
    let dither = fract(52.9829189 * fract(dot(floor(px), vec2f(0.06711056, 0.00583715))));
    var tr = 1.0;
    var l = vec3f(0.0);
    var was = -2;
    let rage = u.deep[30].w;
    let fine = smoothstep(0.0, 0.2, rage);
    let give_up = 0.03 + 0.03 * fine;
    var bolt = vec2f(0.0, 1e9);
    if (rage > 0.0 && u.deep[10].w > 0.01) { bolt = rc_bolt(d); }
    for (var i = 0; i < DP_STEPS; i++) {
        if (tr < give_up || t >= end) { break; }
        let z0 = rr - length(d * (t + 0.05) - ctr);
        var k = -1;
        for (var j = 0; j < decks; j++) {
            if (z0 >= u.deep[4 + 2 * j].x && z0 < u.deep[4 + 2 * j].y) { k = j; }
        }
        let next = min(dp_next(b, h2, t), end);
        var dt = min(7.0 - 2.0 * fine + (0.05 + 0.03 * fine) * t, 90.0);
        if (k < 0) { dt = mix(select(150.0 + 0.35 * t, 14.0 + 0.05 * t, z0 > 2400.0), dt, fine * (1.0 - smoothstep(600.0, 900.0, t))); }
        if (k != was) { dt *= 0.25 + 0.75 * dither; }
        was = k;
        dt = clamp(min(dt, next - t + 0.02), 0.02, 4000.0);
        // (a bolt burns through more of the cloud than anything else does)
        if (bolt.x > 0.0 && t + dt > bolt.y && bolt.y < end) {
            // (to nothing where the march gives up)
            l += max(pow(tr, 0.3) - 0.43, 0.0) * 1.754 * vec3f(0.72, 0.80, 1.0) * bolt.x * u.deep[10].w * rage;
            bolt.x = 0.0;
        }
        let x = d * (t + 0.5 * dt) - ctr;
        let r = length(x);
        let z = rr - r;
        let up = x / r;
        let mu = dot(up, sun);
        let day = 0.015 + 0.985 * smoothstep(-0.12, 0.25, mu);
        let light = dp_light(z) * day;
        let hz = dp_haze(z);
        var glow = dp_ember(z) + low_dawn(z);
        // (deep down hot gas wells up through cooler: all there is to see there)
        if (z > 2400.0 && t < 1200.0) {
            let q = u.deep[2].xyz + murk_turn(u.deep[1], d * (t + 0.5 * dt));
            glow *= 0.25 + 1.5 * smoothstep(0.25, 0.8, cl_puff(q / 512.0).x * 0.7 + cl_puff(q / 128.0).y * 0.3);
        }
        // the gas between: its light, brighter towards the sun near the top
        let halo = pow(max(dot(d, sun), 0.0), 6.0) * exp(-max(z, 0.0) / 500.0);
        let near_flash = u.deep[10].w * exp(-length(d * (t + 0.5 * dt) - u.deep[10].xyz) / mix(260.0, 140.0, rage));
        let flash = vec3f(0.75, 0.82, 1.0) * near_flash;
        var lit = dp_air(z) * light * (0.62 + 0.8 * halo) + glow + flash * 0.5;
        var sigma = hz;
        if (k >= 0) {
            let q = u.deep[2].xyz + murk_turn(u.deep[1], d * (t + 0.5 * dt));
            let deck = u.deep[4 + 2 * k];
            let h = clamp((deck.y - z) / (deck.y - deck.x), 0.0, 1.0);
            // (in the thick of the storm its own torn cloud hides the deck's near ones: they are not looked up)
            let hid = smoothstep(0.4, 0.95, rage) * (1.0 - smoothstep(350.0, 600.0, t));
            var heap = -1.0;
            var cl = 0.0;
            if (hid < 1.0) {
                heap = dp_heap(k, h, q);
                cl = dp_cloud(heap, h, q, t) * (1.0 - hid);
            }
            if (cl > 0.002) {
                let own = u.deep[5 + 2 * k].rgb;
                // its sunny side: the heap is lower towards the sun, or it stands in its own shade
                // (far off, or behind much of it already, it is one tone)
                var side = 0.85;
                if (t < 5000.0 && tr > 0.12) {
                    let shade = dp_heap(k, h + 60.0 * mu / (deck.y - deck.x), q + sun_at * 60.0);
                    side = mix(clamp(0.72 + 0.9 * (heap - shade) + 0.35 * (cl - 0.6), 0.28, 1.35), 0.85, max(smoothstep(1500.0, 5000.0, t), smoothstep(0.3, 0.12, tr)));
                }
                let body = side * (0.45 + 0.55 * h);
                var col = own * light * body * 1.25;
                if (k == 0) { col = mix(col, c * (0.35 + 1.05 * body), disc); }
                let s = cl * deck.z;
                lit = (lit * hz + (col + glow + flash) * s) / (hz + s);
                sigma = hz + s;
            }
        }
        if (rage > 0.0 && t < 900.0) {
            let m = rc_murk(d * (t + 0.5 * dt), t);
            let s = m.x * rage * (1.0 - smoothstep(600.0, 900.0, t));
            // (the storm's own cloud, as its deck is coloured, in the thick of it as dark as under a thunder cloud)
            let own = u.deep[5].rgb;
            let col = mix(own * own, own * vec3f(1.0, 0.80, 0.66), clamp(m.y * 0.7, 0.0, 1.0)) * light * m.y * 0.72 + glow + flash * (0.08 + 0.45 * m.y);
            lit = (lit * sigma * mix(vec3f(1.0), vec3f(0.50, 0.34, 0.27), rage) + col * s) / (sigma + s);
            sigma += s;
        }
        let left = exp(-sigma * dt);
        l += tr * lit * (1.0 - left);
        tr *= left;
        t += dt;
    }
    // what is past the last step: the disc's colour from over the clouds, the deep gas's own from in them
    var behind = c;
    if (dist <= 0.0 && murk_ball(b, h2, rr - 170.0).y > 0.0) {
        let z = max(rr - length(d * t - ctr), 0.0);
        behind = mix(dp_air(z) * dp_light(z) * (0.015 + 0.985 * smoothstep(-0.12, 0.25, dot(normalize(d * t - ctr), sun))) * 0.62 + dp_ember(z) + low_dawn(z), c, disc);
    } else if (dist <= 0.0 && t < end - 1.0 && tr >= 0.01) {
        // (level through a deck's gaps the steps run out before the air does: the rest is its haze; not over the disc)
        let z = rr - length(d * t - ctr);
        let day = 0.015 + 0.985 * smoothstep(-0.12, 0.25, dot(normalize(d * t - ctr), sun));
        behind = mix(c, dp_air(z) * dp_light(z) * day * 0.62, (1.0 - exp(-dp_haze(z) * (end - t))) * (1.0 - disc));
    }
    var out = l + tr * behind;
    if (rage > 0.0) {
        let z = max(-over, 0.0);
        let day = 0.03 + 0.97 * smoothstep(-0.12, 0.25, dot(-normalize(ctr), sun));
        out += rc_hail(d, min(far, 90.0)) * rage * (dp_light(z) * day * 1.3 + vec3f(0.75, 0.82, 1.0) * u.deep[10].w * 0.25);
    }
    return mix(c, out, u.deep[3].w);
}
