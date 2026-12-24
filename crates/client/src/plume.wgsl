// The jets of a world's geysers (engine/src/geysers.rs, frame.rs `plumes`): columns of ice or soot that widen as they rise, thin out
// and fall back, lit by the sun and brightest with it behind them, so they stand over the world's edge from space. Marched
// only where a ray comes near a column. rgb the light it adds, a what it lets through.
// Post `jets`: x how many, y the clock and w how far their mouths lie from the world's middle; then for each: its mouth from the camera and how hard it blows; its axis, a metre
// up, and how high it is drawn; up there and its half width at the mouth; its colour and how much wider it gets a metre up.

const PLUME_STEPS: i32 = 14;

fn plume_look(d: vec3f, dist: f32, spread: f32) -> vec4f {
    let far = select(1e9, dist, dist > 0.0);
    var l = vec3f(0.0);
    var tr = 1.0;
    let sun = normalize(u.sun.xyz);
    for (var i = 0; i < i32(u.jets[0].x); i++) {
        let j = i * 4 + 1;
        let foot = u.jets[j].xyz;
        let blows = u.jets[j].w;
        let axis = u.jets[j + 1].xyz;
        let high = u.jets[j + 1].w;
        let up = u.jets[j + 2].xyz;
        let wide = u.jets[j + 2].w;
        let flare = u.jets[j + 3].w;
        // the ball round it first
        let mid = foot + axis * high * 0.5;
        let ball = high * (0.55 + 1.6 * flare) + 2.0 * wide;
        let b = dot(mid, d);
        let q = ball * ball - (dot(mid, mid) - b * b);
        if (q <= 0.0 || b + sqrt(q) <= 0.0) { continue; }
        let lo = max(b - sqrt(q), 0.0);
        let hi = min(b + sqrt(q), far);
        if (hi <= lo) { continue; }
        // where the ray passes its axis nearest, how high up that is and how wide the column is there
        let a2 = dot(axis, axis);
        let along = dot(axis, d);
        let y0 = clamp((dot(foot, d) * along - dot(foot, axis)) / max(a2 - along * along, 0.01), 0.0, high);
        let w0 = wide + flare * y0;
        let t0 = dot(foot + axis * y0, d);
        if (length(foot + axis * y0 - d * t0) > 2.6 * (w0 + flare * 0.25 * high)) { continue; }
        let half = 2.6 * w0 / max(sqrt(max(1.0 - along * along / a2, 0.0)), 0.12) + 0.1 * high * abs(along);
        let begin = max(lo, t0 - half);
        let to = min(hi, t0 + half);
        if (to <= begin) { continue; }
        let dt = (to - begin) / f32(PLUME_STEPS);
        var od = 0.0;
        var lit = 0.0;
        for (var s = 0; s < PLUME_STEPS; s++) {
            let p = d * (begin + dt * (f32(s) + 0.2 + 0.6 * spread)) - foot;
            let y = dot(p, up);
            if (y < -1.0 || y > high) { continue; }
            let w = wide + flare * max(y, 0.0);
            let side = p - axis * y;
            let x = length(side) / w;
            if (x > 2.6) { continue; }
            // billows that ride up it and grow with it
            let at = vec3f(side / w * 1.7) + up * (log(w / wide) * 7.0 - u.jets[0].y * 1.1) + vec3f(f32(i) * 17.0);
            let n = 0.65 * murk_noise(at) + 0.35 * murk_noise(at * 2.7);
            let k = y / high;
            let body = exp(-1.7 * x * x) * (wide / w) * (1.0 - k) * smoothstep(0.0, 0.03, blows - k * 0.9);
            let rho = 0.26 * body * smoothstep(0.12, 0.85, n + 0.35 * (1.0 - x)) * dt;
            od += rho;
            // (out of the world's shadow)
            let c = p + foot - (foot - up * u.jets[0].w);
            let day = dot(c, sun);
            lit += rho * smoothstep(-12.0, 25.0, max(day, length(c - sun * day) - u.jets[0].w));
        }
        if (od <= 0.0) { continue; }
        // (fine grains throw the light on past them: a jet with the sun behind it shines)
        let ahead = max(dot(d, sun), 0.0);
        let glow = u.sun_col.rgb * (0.75 + 2.2 * pow(ahead, 6.0)) * (lit / od);
        let t = exp(-od);
        l += tr * u.jets[j + 3].rgb * (glow + vec3f(0.012)) * (1.0 - t);
        tr *= t;
    }
    return vec4f(l, tr);
}
