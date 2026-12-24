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
    for (var i = 0; i < DP_STEPS; i++) {
        if (tr < 0.03 || t >= end) { break; }
        let z0 = rr - length(d * (t + 0.05) - ctr);
        var k = -1;
        for (var j = 0; j < decks; j++) {
            if (z0 >= u.deep[4 + 2 * j].x && z0 < u.deep[4 + 2 * j].y) { k = j; }
        }
        let next = min(dp_next(b, h2, t), end);
        var dt = min(7.0 + 0.05 * t, 90.0);
        if (k < 0) { dt = select(150.0 + 0.35 * t, 14.0 + 0.05 * t, z0 > 2400.0); }
        if (k != was) { dt *= 0.25 + 0.75 * dither; }
        was = k;
        dt = clamp(min(dt, next - t + 0.02), 0.02, 4000.0);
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
        let near_flash = u.deep[10].w * exp(-length(d * (t + 0.5 * dt) - u.deep[10].xyz) / 260.0);
        let bolt = vec3f(0.75, 0.82, 1.0) * near_flash;
        var lit = dp_air(z) * light * (0.62 + 0.8 * halo) + glow + bolt * 0.5;
        var sigma = hz;
        if (k >= 0) {
            let q = u.deep[2].xyz + murk_turn(u.deep[1], d * (t + 0.5 * dt));
            let deck = u.deep[4 + 2 * k];
            let h = clamp((deck.y - z) / (deck.y - deck.x), 0.0, 1.0);
            let heap = dp_heap(k, h, q);
            let cl = dp_cloud(heap, h, q, t);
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
                lit = (lit * hz + (col + glow + bolt) * s) / (hz + s);
                sigma = hz + s;
            }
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
    return mix(c, l + tr * behind, u.deep[3].w);
}
