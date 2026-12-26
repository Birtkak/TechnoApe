// The shader, part 3 of 6 (gpu.rs joins them in order): the bounce, block texels and patterns, the terrain's fragments and the G-buffer.
// ---- the bounce (ADR 0022) ----
// One cosine-weighted ray per 2x2 pixels, from one of them in turn over four frames (BOUNCE_AT); what it
// sees is that pixel's light from around, noisy.
// post.wgsl gathers it over frames and smooths it, and the composite multiplies it by the albedo.
@group(1) @binding(0) var gb_t: texture_2d<u32>;
@group(1) @binding(1) var albedo_t: texture_2d<f32>;
@group(1) @binding(2) var noisy: texture_storage_2d<rgba16float, write>;

// what a cosine-weighted ray round n sees, from px's random numbers
fn bounce_ray(o: vec3f, n: vec3f, t: vec3f, bt: vec3f, body: u32, px: vec2u) -> vec3f {
    let u1 = hash2(px);
    let ph = 2.0 * PI * hash2(px + vec2u(4513u, 9157u));
    let r = sqrt(u1);
    let d = normalize(t * (r * cos(ph)) + bt * (r * sin(ph)) + n * sqrt(1.0 - u1));
    return seen(o, d, body, px, true, 400.0);
}

// the middle of the light's texel (ADR 0108) that a pixel shows: at `uv` on a screen of `size`, its normal n, its distance d on
// `body`, `held` in hand. The G-buffer has no texel, so it is found from the point on the body's grid and the face from the
// normal (the sides are planes of one column through the centre, the tops spheres of one layer)
fn texel_mid(uv: vec2f, size: vec2f, n: vec3f, d: f32, body: u32, held: bool) -> vec3f {
    let w = g.inv_vp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let vd = normalize(w.xyz / w.w);
    let bb = g.bodies[body];
    let gr = body_grid(bb);
    let p0 = vd * d;
    let tg = tx_grid_of(to_body(bb, p0), gr);
    let nb = n * mat3x3f(bb.rot0.xyz, bb.rot1.xyz, bb.rot2.xyz);
    let tf = tx_frame(tg.face, tg.g.xy, gr);
    let wi = abs(dot(nb, tf.si));
    let wj = abs(dot(nb, tf.sj));
    let wl = abs(dot(nb, tx_point(tg.face, tg.g, gr) / length(tx_point(tg.face, tg.g, gr))));
    var axis = 2u;
    if (wi > wj && wi > wl) { axis = 0u; } else if (wj > wl) { axis = 1u; }
    // a pixel's footprint there, longer on a face seen edge on (a column is about a metre: grid units)
    let w1 = g.inv_vp * vec4f(uv.x * 2.0 - 1.0 + 2.0 / size.x, 1.0 - uv.y * 2.0, 1.0, 1.0);
    // only a block face snaps: a slope, a plant, a model or an effect (a normal off the grid's axes) keeps its pixel's,
    // and so does what is in hand: the world's texels would slide over it
    var k = 0.0;
    if (!held && max(wi, max(wj, wl)) > 0.99) { k = tx_k(TEXELS, d * length(normalize(w1.xyz / w1.w) - vd) / max(abs(dot(n, vd)), 0.25)); }
    let gs = tx_snap(tg.g, axis, k);
    return p0 + brot(bb, tx_point(tg.face, gs, gr) - tx_point(tg.face, tg.g, gr));
}

@compute @workgroup_size(8, 8)
fn gi_trace(@builtin(global_invocation_id) id: vec3u) {
    let half = textureDimensions(noisy);
    if (id.x >= half.x || id.y >= half.y) { return; }
    let size = textureDimensions(gb_t);
    var at = array<vec2u, 4>(vec2u(0u, 0u), vec2u(1u, 1u), vec2u(1u, 0u), vec2u(0u, 1u));
    let q = min(id.xy * 2u + at[g.n_lamps.y % 4u], size - 1u);
    let ge = textureLoad(gb_t, q, 0).xy;
    let gb = vec4f(gb_normal(ge.x), bitcast<f32>(ge.y));
    if (gb.w <= 0.0) {
        textureStore(noisy, id.xy, vec4f(0.0));
        return;
    }
    let body = gb_body(textureLoad(albedo_t, q, 0).a);
    let n = gb.xyz;
    // the ray leaves from the middle of the texel this pixel shows, with the texel's random numbers (ADR 0108)
    let p = texel_mid((vec2f(q) + 0.5) / vec2f(size), vec2f(size), n, gb.w, body, (ge.y & 1u) == 1u);
    let f = g.n_lamps.y;
    // the direction from the pixel's own seed, not the texel's: a texel's pixels sharing one ray a frame left its
    // error whole over the texel, which the smoothing (it averages neighbours, all the same texel) could not take
    // out, so near faces lit mostly by the bounce showed blurred dark texel blotches (bug 2026-11-25_19-49-02)
    let px = q + vec2u(f * 7919u, f * 6271u);
    // a cosine-weighted direction around n
    let t = normalize(cross(n, select(vec3f(0., 1., 0.), vec3f(1., 0., 0.), abs(n.y) > 0.9)));
    let bt = cross(n, t);
    let o = p + n * (0.02 + length(p) * 2e-5);
    var sum = bounce_ray(o, n, t, bt, body, px);
    // (full: four rays, their mean; the first stands alone, as a loop of 1 or 4 slows the one)
    if ((g.opt.x & 131072u) != 0u) {
        for (var i = 3u; i > 0u; i--) { sum += bounce_ray(o, n, t, bt, body, px + vec2u(i * 2741u, i * 6907u)); }
        sum *= 0.25;
    }
    textureStore(noisy, id.xy, vec4f(sum, 1.0));
}


// ---- the volumetric fog (ADR 0275) ----
// One ray per 2x2 pixels from the camera to what the pixel shows (or `b.y` metres), `b.x` steps jittered by the
// pixel and the frame; at each the air's density (a low mist and a high haze over the planet's sea level), lit by
// the sun through a traced shadow ray (the shafts) and by the sky. rgb the light it adds, a what it lets through.
// The shadow rays are the march's cost (one a step was 2.9 of its 3.1 ms at 1440p, 20 steps): a ray is traced
// every `c.y`-th step and at the last; where the two ends of such a gap see the sun alike the steps between take
// that, else each is traced. So only a shadow that begins and ends between two traced steps (shorter than
// `c.y` steps along the view) is missed. `c.y` 1 traces every step (`fog_rays=all`, the reference).
// post.wgsl `fs_fog_up` lays it over the screen.
struct FogU {
    a: vec4f, // x the mist's density at sea level per m, y its scale height m; z the haze's, w its scale height
    b: vec4f, // x the steps, y the farthest it marches m, z the sun's forward scatter (Henyey-Greenstein g), w the sky's share
    c: vec4f, // x the ground's height over the sea under the camera, m: the mist lies on it; y a shadow ray every y steps; w a lightning's flash, for the gas
    d: vec4f, // the flat air's colour and density per m (post.wgsl `u.air`), for the gas alone (`cs_puff`)
    e: vec4u, // the gas's first billow in the effects' buffer and how many there are
};
@group(1) @binding(3) var fog_out: texture_storage_2d<rgba16float, write>;
@group(1) @binding(4) var<uniform> fog_u: FogU;

fn fog_density(h: f32) -> f32 {
    // under the sea level the eye looks at the sea's surface, which the G-buffer does not hold: no air there
    if (h < 0.0) { return 0.0; }
    return fog_u.a.x * exp(-max(h - fog_u.c.x, 0.0) / fog_u.a.y) + fog_u.a.z * exp(-max(h, 0.0) / fog_u.a.w);
}

@compute @workgroup_size(8, 8)
fn fog_march(@builtin(global_invocation_id) id: vec3u) {
    let half = textureDimensions(fog_out);
    if (id.x >= half.x || id.y >= half.y) { return; }
    let size = textureDimensions(gb_t);
    let q = min(id.xy * 2u, size - 1u);
    let dist = bitcast<f32>(textureLoad(gb_t, q, 0).y);
    let tmax = select(fog_u.b.y, min(dist, fog_u.b.y), dist > 0.0);
    let uv = (vec2f(q) + 0.5) / vec2f(size);
    let w = g.inv_vp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let vd = normalize(w.xyz / w.w);
    let b = g.bodies[0];
    let rs = b.r0 * exp(b.sea * b.lnq);
    let n = u32(fog_u.b.x);
    let dt = tmax / f32(n);
    // interleaved gradient noise, moved each frame: the upsample's four rays and the eye average the grain
    let f = f32(g.n_lamps.y % 64u) * 5.588238;
    let j = fract(52.9829189 * fract(0.06711056 * (f32(id.x) + f) + 0.00583715 * (f32(id.y) + f)));
    // Henyey-Greenstein, 1 for no preference: the sun's light scattered towards the eye
    let gg = fog_u.b.z;
    let ph = (1.0 - gg * gg) / pow(1.0 + gg * gg - 2.0 * gg * dot(vd, normalize(g.sun_pos.xyz)), 1.5);
    let k = clamp(u32(fog_u.c.y), 1u, 4u);
    var tr = 1.0;
    var l = vec3f(0.0);
    // the lit untraced steps since the last traced step i0 (their sun light unshadowed, summed); tr0 what came
    // through to just past i0, to march the gap again at a shadow's edge (no arrays: they went to slow memory)
    var psum = vec3f(0.0);
    var np = 0u;
    var i0 = 0u;
    var tr0 = 1.0;
    // the last traced step's sight of the sun, -1 unknown (no sun there)
    var vprev = -1.0;
    for (var i = 0u; i < n; i++) {
        let p = vd * ((f32(i) + j) * dt);
        let r = length(p - b.ctr.xyz);
        let s = fog_density(r - rs);
        let traced = i % k == 0u || i == n - 1u;
        // (a traced step goes on even in clear air: its gap's ends are needed)
        if (s < 1e-7 && !(traced && k > 1u)) { continue; }
        let up = (p - b.ctr.xyz) / r;
        let sd = normalize(g.sun_pos.xyz - p);
        let sun = g.sun_col.rgb * sunset(up, sd, 0u) * ph;
        let lit = max(sun.r, max(sun.g, sun.b)) > 1e-4;
        let st = exp(-s * dt);
        let c = tr * sun * (1.0 - st);
        l += tr * sky_light(p, 0u) * fog_u.b.w * (1.0 - st);
        tr *= st;
        if (!traced) {
            if (!lit) { l += c; } else if (s >= 1e-7) { psum += c; np++; }
            continue;
        }
        // (an `if`, not `select`: select evaluates both, so it traced unlit steps too, at night every one)
        var v = -1.0;
        // vl: the light that got through, leaves' share too (`ray_tint`); v stays 0 or 1 for the gap's test
        var vl = 0.0;
        if (lit) { v = ray(p, sd, sd, 0u, 256.0); vl = v * dot(ray_tint, vec3f(1.0 / 3.0)); }
        if (np > 0u) {
            if (v >= 0.0 && v == vprev) {
                l += psum * vl;
            } else {
                // the ends differ: the gap's lit steps again, each with its own ray
                var t = tr0;
                for (var m = i0 + 1u; m < i; m++) {
                    let pm = vd * ((f32(m) + j) * dt);
                    let rm = length(pm - b.ctr.xyz);
                    let sm = fog_density(rm - rs);
                    if (sm < 1e-7) { continue; }
                    let dm = normalize(g.sun_pos.xyz - pm);
                    let sunm = g.sun_col.rgb * sunset((pm - b.ctr.xyz) / rm, dm, 0u) * ph;
                    let stm = exp(-sm * dt);
                    if (max(sunm.r, max(sunm.g, sunm.b)) > 1e-4) { l += t * sunm * (1.0 - stm) * ray(pm, dm, dm, 0u, 256.0) * dot(ray_tint, vec3f(1.0 / 3.0)); }
                    t *= stm;
                }
            }
            psum = vec3f(0.0);
            np = 0u;
        }
        l += c * select(1.0, vl, lit);
        vprev = v;
        i0 = i;
        tr0 = tr;
    }
    textureStore(fog_out, id.xy, vec4f(l, tr));
}

fn hash(p: vec3i) -> f32 {
    var h = u32(p.x) * 73856093u ^ u32(p.y) * 19349663u ^ u32(p.z) * 83492791u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return f32(h & 1023u) / 1023.0;
}

// Block look: 16 texels per 1 m block (ADR 0033) (ADR 0002, prototypes/block-look/).
// shortcut: texels are hashed here instead of read from 16x16 images, until content brings a texture atlas.
const TEXELS: f32 = 16.0;
const PLAIN: u32 = 0u;
const GRASS: u32 = 1u;
const STONE: u32 = 2u;

// The patterns with parts (ADR 0039), the port of `part` in tools/review/workbench.html: which part texel
// (x, y) of a 16 x 16 face is (0 the colour, 1 colour2, 2 colour3), the part it blends towards, how far, and a
// shade. y counts down from a side's top edge, as on the page. Whole numbers and `hash` only.
fn part(look: Look, pattern: u32, dir: u32, cell: vec3i, x: i32, y: i32) -> vec4f {
    let s = i32(look.size);
    let amt = look.amount;
    let cz = cell.x * 7 + cell.y * 13 + cell.z * 5 + i32(dir);
    let e = min(min(x, y), min(15 - x, 15 - y));
    switch (pattern) {
        case 3u: { // pebbles
            let h = hash(vec3i(x + cz * 16, y, 31));
            if (h < amt * 0.25) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            if (h > 1.0 - amt * 0.1) { return vec4f(2.0, 2.0, 0.0, 1.0); }
        }
        case 4u: { // speckle
            let cx = x / s;
            let cy = y / s;
            if (hash(vec3i(cx + cz, cy, 91)) < amt) {
                let ox = cx * s + i32(floor(hash(vec3i(cx + cz, cy, 17)) * f32(s)));
                let oy = cy * s + i32(floor(hash(vec3i(cx + cz, cy, 23)) * f32(s)));
                let ax = f32(abs(x - ox));
                let ay = f32(abs(y - oy));
                let dist = max(ax, ay) + min(ax, ay) / 2.0;
                let r = f32(s) * 0.42;
                if (dist <= r * 0.4) { return vec4f(2.0, 2.0, 0.0, 1.0); }
                if (dist <= r) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            }
        }
        case 5u: { // frame
            if (e < s) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            let t = min(1.0, f32(e - s) / f32(max(1, 7 - s)));
            // floor(v + 0.5): the page's Math.round, not WGSL's round half to even
            return vec4f(0.0, 2.0, floor(t * amt * 4.0 + 0.5) / 4.0, 1.0);
        }
        case 6u: { // weave
            let off = i32(floor(hash(vec3i(cz, y, 5)) * f32(s)));
            if (hash(vec3i((x + off) / s + cz * 3, y, 9)) < amt) { return vec4f(1.0, 1.0, 0.0, 1.0); }
        }
        case 7u: { // planks
            let board = x / s + cz;
            if (x % s == 0 || y == i32(floor(hash(vec3i(board, 0, 3)) * 16.0))) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            return vec4f(0.0, 1.0, select(0.0, 0.35, hash(vec3i(board, y, 4)) < amt * 0.3), 0.92 + 0.16 * hash(vec3i(board, 1, 4)));
        }
        case 8u: { // tiles
            if (x % s == 0 || y % s == 0) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            if (hash(vec3i(x + cz * 16, y, 41)) < amt * 0.3) { return vec4f(2.0, 2.0, 0.0, 1.0); }
        }
        case 9u: { // bricks
            let h = max(2, s);
            let row = y / h;
            let xo = x + (row % 2) * h;
            if (y % h == 0 || xo % (2 * h) == 0) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            return vec4f(0.0, 2.0, select(0.0, amt, y % h == 1), 0.94 + 0.12 * hash(vec3i(xo / (2 * h) + cz, row, 6)));
        }
        case 10u: { // rings
            if ((e / s) % 2 == 1) { return vec4f(1.0, 1.0, 0.0, 1.0); }
        }
        case 11u: { // leaves (their holes are `leaf_hole`'s)
            let h = hash(vec3i(x / 2 + cz * 8, y / 2, 71));
            if (h < 0.3) { return vec4f(1.0, 1.0, 0.0, 1.0); }
            if (h > 0.9) { return vec4f(2.0, 2.0, 0.0, 1.0); }
        }
        default: {}
    }
    return vec4f(0.0, 0.0, 0.0, 1.0);
}

// The season of the looks at p (from the camera, its frame) on body b, the port of engine `sky::season_at`:
// x the year's phase in quarter turns (0 spring, 1 summer, 2 autumn, 3 winter; the south half a year on), y how
// much of a season the place has, 0 near the equator to 1 from 35 degrees on (the sines of 10 and 35 degrees);
// z the column's own share of its block's stagger, -1..1, 0 until `stagger` sets it.
fn season(b: Body, p: vec3f) -> vec3f {
    return season_in(b, to_body(b, p));
}

// the same at a point of body b's own frame (`to_body`)
fn season_in(b: Body, bp: vec3f) -> vec3f {
    if (b.year < 0.0) { return vec3f(0.0); }
    // the Studio's year slider at a latitude (view.rs `season_year`): that phase, whole, everywhere
    if (b.year >= 8.0) { return vec3f(b.year - 8.0, 1.0, 0.0); }
    let z = normalize(bp).z;
    return vec3f(b.year + select(0.0, 2.0, z < 0.0), smoothstep(0.1736, 0.5736, abs(z)), 0.0);
}
// How far the column `col` (columns of level 0, so a tree keeps its season as its chunk's level changes) of
// face `face` runs ahead of or behind its place's season, -1..1: two thirds by its patch of 4 x 4 columns, a
// third its own, so a tree turns nearly as one and trees turn one by one.
fn stagger(col: vec2i, face: u32) -> f32 {
    let f = i32(face);
    return (hash(vec3i(col.x >> 2u, col.y >> 2u, 77 + f)) * 2.0 + hash(vec3i(col.x, col.y, 87 + f)) - 1.5) / 1.5;
}
// Block m's look in season sn (ADR 0061): the two nearest seasons' rows mixed by the phase, and that with its
// own look by the place's share of a season; sn.z of the block's stagger ahead or behind. A block without
// seasons, or a place without, is its row untouched.
fn look_in(m: u32, sn: vec3f) -> Look {
    var a = looks[m];
    let seasons = a.size >> 8u;
    a.size &= 255u;
    if (seasons == 0u || sn.y == 0.0) { return a; }
    let r = season_rows(seasons, sn);
    let f = r.f;
    let x = looks[r.x + m];
    let y = looks[r.y + m];
    a.colour = mix(a.colour, mix(x.colour, y.colour, f), sn.y);
    a.colour2 = mix(a.colour2, mix(x.colour2, y.colour2, f), sn.y);
    a.colour3 = mix(a.colour3, mix(x.colour3, y.colour3, f), sn.y);
    a.amount = mix(a.amount, mix(x.amount, y.amount, f), sn.y);
    a.contrast = mix(a.contrast, mix(x.contrast, y.contrast, f), sn.y);
    return a;
}

// winter's look rows, the bare crown's (`season_rows`)
const WINTER_ROW: u32 = 3u * IDS;
// The two nearest seasons' look rows (their offsets, IDS a season) and how far from the first to the second,
// for a block's `seasons` (`Look::size` from bit 8: its stagger from bit 16) in season sn
struct SeasonRows { x: u32, y: u32, f: f32 };
fn season_rows(seasons: u32, sn: vec3f) -> SeasonRows {
    let q = fract((sn.x + sn.z * f32(seasons >> 8u) / 1024.0) * 0.25) * 4.0;
    let i = min(u32(q), 3u);
    let j = (i + 1u) & 3u;
    // phase 0 is spring's row (1), 1 the block's own (0), then autumn's and winter's
    return SeasonRows(select(i, 1u - i, i < 2u) * IDS, select(j, 1u - j, j < 2u) * IDS, q - f32(i));
}

// look row r's paint of face `dir` (16 bits: layer | variants - 1 << 12 | painted << 15, and the layer's bits 12-15
// from bit 16), 0 for none (a season's row without paint of its own has the base's, `looks_of`)
fn face_paint(r: u32, dir: u32) -> u32 {
    let k = select(select(0u, 1u, dir < 4u), 2u, dir == 5u);
    let face = (select(looks[r].tex, looks[r].tex2, k == 2u) >> select(0u, 16u, k == 1u)) & 65535u;
    return face | (((looks[r].tex2 >> (16u + 4u * k)) & 15u) << 16u);
}

fn part_colour(look: Look, i: f32) -> vec3f {
    return select(select(look.colour, look.colour2, i > 0.5), look.colour3, i > 1.5);
}

// `texel_a`'s colour
fn texel(mat: u32, dir: u32, cell: vec3i, t: vec2f, hgt: f32, sn: vec3f) -> vec3f {
    return texel_a(mat, dir, cell, t, hgt, sn).rgb;
}

// a joining block's texel `t` of `last + 1` a side, its painted frame `rim` texels wide, read as its joined sides have it (`mat`:
// bits 24-27 u-, u+, v-, v+, bits 20-23 the corners whose diagonal is open; mesh.rs, ADR 0085): over a joined side's frame the
// painting just inside it drawn out, or mirrored when it is `grain` (engine `blocks::Def::grain`), so it runs on; in such a corner the
// frames of the two sides, mitred
fn join_texel(mat: u32, t: vec2i, rim: i32, grain: bool, last: i32) -> vec2i {
    let far = t > vec2i(last / 2);
    let deep = select(t, vec2i(last) - t, far);
    let side = vec2u(select(1u, 2u, far.x), select(4u, 8u, far.y)) << vec2u(24u);
    var on = vec2<bool>((mat & side.x) != 0u && deep.x < rim, (mat & side.y) != 0u && deep.y < rim);
    let corner = 1u << (20u + select(0u, 1u, far.x) + select(0u, 2u, far.y));
    if (on.x && on.y && (mat & corner) != 0u) {
        on = vec2<bool>(deep.y >= deep.x, deep.y < deep.x);
    }
    let inner = select(vec2i(rim), vec2i(2 * rim - 1) - deep, grain);
    return select(t, select(inner, vec2i(last) - inner, far), on);
}
const LEAVES: u32 = 11u;
// (m a block id: a quad's is `quad_id`)
fn is_glass(m: u32) -> bool { return ((looks[m].info >> 26u) & 1u) == 1u; }
// an unpainted glass block's alpha at texel (x, y): a clear middle, a rim one texel wide, so a wall reads as panes
fn glass_pane(x: i32, y: i32) -> f32 {
    return select(0.3, 0.8, x == 0 || y == 0 || x == 15 || y == 15);
}
// floor(a / b) for b > 0, as Rust's div_euclid (the Studio's `pattern::hole`)
fn fdiv(a: i32, b: i32) -> i32 { return (a - select(0, b - 1, a < 0)) / b; }
// a hole of the leaves pattern at texel ti of face dir of the block at cell (ADR 0069, studio `pattern::hole`):
// hashed by the texel's place on the face's plane, so the two faces between neighbouring leaf blocks agree
fn leaf_hole(look: Look, dir: u32, cell: vec3i, ti: vec2i) -> bool {
    // flat colours: one texel a face, never a hole (a face whose middle is a hole would be all hole colour)
    if ((look.info & 255u) != LEAVES || (g.opt.x & 4u) != 0u) { return false; }
    let a = dir / 2u;
    let s = max(i32(look.size & 255u), 1);
    let pu = cell[(a + 1u) % 3u] * 16 + ti.x;
    let pv = cell[(a + 2u) % 3u] * 16 + ti.y;
    let plane = cell[a] + select(0, 1, (dir & 1u) == 0u);
    return hash(vec3i(fdiv(pu, s), fdiv(pv, s), plane * 4 + i32(a) + 61)) < look.amount;
}

// a pixel-art texel on an N x N grid per block face: 3 tones of noise, grass tops, a grass fringe on the
// upper rows of a grass block's sides, dark crack texels in stone, the patterns with parts; a block with a
// `side` takes that block's look on its sides and foot. a: 0 for an empty texel (a painting's alpha 0, a leaves
// hole, ADR 0069), whose colour is what an opaque block or fast leaves show there: the block's colour, darker
fn texel_a(mat: u32, face: u32, cell: vec3i, at: vec2f, hgt: f32, sn: vec3f) -> vec4f {
    let n = TEXELS;
    let m0 = quad_id(mat);
    // a laid log (bits 28-29 of its look: 1 along i, 2 along j) is its upright log turned: its two ends show the
    // top's rings, its four sides the bark, whose height runs along the log
    let laid = (looks[m0].info >> 28u) & 3u;
    let end = face / 2u + 1u == laid;
    let dir = select(face, select(0u, 4u, end), laid != 0u);
    let t = select(at, at.yx, laid != 0u && !end && (face / 2u + 1u) % 3u + 1u == laid);
    var ti = vec2i(floor(t * n));
    // a joining block's sides that meet its own kind (bits 24-27 of the quad, u-, u+, v-, v+; mesh.rs, ADR 0085):
    // the frame there is read from inside, so a wall of lamps glows, or of casings stands, as one surface with the frame round it
    let joins = ((looks[m0].info >> 27u) & 1u) == 1u;
    // the same at 32 texels a metre, for a fine painting (ADR 0090)
    var fi = clamp(vec2i(floor(t * 32.0)), vec2i(0), vec2i(31));
    if (joins && ((mat >> 24u) & 15u) != 0u) {
        let rim = i32((looks[m0].info >> 8u) & 15u);
        let grain = ((looks[m0].info >> 12u) & 1u) == 1u;
        ti = join_texel(mat, ti, (rim + 1) / 2, grain, 15);
        fi = join_texel(mat, fi, rim, grain, 31);
    }
    let h = hash(cell * i32(n) + vec3i(ti.x, ti.y, i32(dir)));
    let tone = 0.82 + 0.12 * floor(h * 3.0);
    var m = m0;
    // a painted face: its own file, else the block its side and foot take (ADR 0045)
    var painted = face_paint(m, dir);
    if (painted == 0u && (looks[m].info & 255u) == GRASS && dir != 4u) {
        // a side of a grass block takes its side block's look, with 2-4 rows of grass over the top edge
        // hashed by the texel's column along the side: t is (z, x) on a y face, so ti.x there is the row, and
        // the fringe came out as stray rows of grass down the side (bug 2026-11-11_17-48-16, ADR 0041)
        let along = select(ti.x, ti.y, dir / 2u == 1u);
        let fringe = 2.0 + floor(hash(cell * i32(n) + vec3i(along, 7, i32(dir))) * 3.0);
        if (floor(hgt * n) < n - fringe) { m = looks[m].side & 0xffffu; }
    } else if (painted == 0u && dir != 4u) {
        // any other block's side is its own id unless it names one (the mask drops metal and light)
        m = looks[m].side & 0xffffu;
    }
    painted = face_paint(m, dir);
    // on a side, x runs left to right as seen from outside and y down from its top edge (t is (y, z) on an x
    // face, (z, x) on a y face; along +y on +x and along +x on -y read rightwards, the other two are turned)
    let root = (mat >> 20u) & 7u;
    let cutout = ((looks[m0].info >> 25u) & 1u) == 1u;
    let turn = select(0u, root, cutout);
    let xy = face_xy(ti, t, dir, turn, 15);
    let x = xy.x;
    let y = xy.y;
    let fxy = face_xy(fi, t, dir, turn, 31);
    var c: vec4f;
    if (painted != 0u) {
        c = paint_texel(painted, cell, xy, fxy, -1);
        if (c.a < 0.5 && !is_glass(m)) { c = vec4f(row_seen(m) * 0.6, 0.0); }
    } else {
        let lk = look_in(m, sn);
        if (leaf_hole(lk, dir, cell, ti)) {
            c = vec4f(lk.colour * 0.6, 0.0);
        } else {
            c = vec4f(pattern_texel(lk, dir, cell, x, y, h, tone), select(1.0, glass_pane(x, y), is_glass(m)));
        }
    }
    // (the cracks' lines along a rock face's edges and its bedding planes across it, ADR 0094, are no longer
    // drawn: the developer did not like the seams, bug 2026-11-26_14-47-28; the mesher still marks them)
    // a block a season paints (bit 9 of its size, `looks_of`): the two nearest seasons' rows, each its paint of
    // this face or else the look above, mixed as look_in mixes; a row without paint is the summer look's face,
    // so a grass side a season does not paint stays its side block's
    let size = looks[m0].size;
    if ((size & 512u) == 0u || sn.y == 0.0) { return c; }
    let r = season_rows(size >> 8u, sn);
    var cx = c;
    var cy = c;
    let px = face_paint(r.x + m0, dir);
    let py = face_paint(r.y + m0, dir);
    // a bare crown's winter painting picks its variant by the block's place in the crown (ADR 0090, part D's
    // layout): beside the wood 0 or 1, a step on 2 (a limb through to the next block), two on 3 (tips)
    let steps = (mat >> 23u) & 3u;
    let role = cutout && root != 0u;
    if (px != 0u) { cx = paint_texel(px, cell, xy, fxy, select(-1, i32(steps), role && r.x == WINTER_ROW)); }
    if (py != 0u) { cy = paint_texel(py, cell, xy, fxy, select(-1, i32(steps), role && r.y == WINTER_ROW)); }
    let mixed = mix(c, mix(cx, cy, r.f), sn.y);
    var a = select(select(0.0, 1.0, mixed.a >= 0.5), mixed.a, is_glass(m0));
    // a bare crown is its winter painting alone: bark-coloured twigs, no leaf tint mixed in (a crown turns bare
    // at once where winter outweighs the rest); a block with no way to wood within three steps draws no twigs
    if (cutout && bare_of(r, sn) > 0.5) {
        let w = select(cy, cx, r.x == WINTER_ROW);
        return vec4f(w.rgb, select(0.0, 1.0, w.a >= 0.5 && root != 0u));
    }
    // the empty texels of the season nearest in the mix
    return vec4f(mixed.rgb, a);
}

// how much winter's bare look weighs in a season mix (`season_rows`, rows from WINTER_ROW the winter look)
fn bare_of(r: SeasonRows, sn: vec3f) -> f32 {
    return sn.y * (select(0.0, 1.0 - r.f, r.x == WINTER_ROW) + select(0.0, r.f, r.y == WINTER_ROW));
}

// whether block m0 at season sn is bare (a cutout block a season paints, winter outweighing the rest)
fn is_bare(m0: u32, sn: vec3f) -> bool {
    let size = looks[m0].size;
    if ((size & 512u) == 0u || sn.y == 0.0 || ((looks[m0].info >> 25u) & 1u) == 0u) { return false; }
    return bare_of(season_rows(size >> 8u, sn), sn) > 0.5;
}

// a face's texel in its painting (`last` 15, or 31 for a fine one): on a side, x runs left to right as seen
// from outside and y down from its top edge (t is (y, z) on an x face, (z, x) on a y face; along +y on +x and
// along +x on -y read rightwards, the other two are turned). A cutout block's twigs grow from its wood (ADR 0090,
// mesh.rs `twig_bits`): its paintings have them rooted on the bottom edge, turned here so that edge lies on the
// side of the face the wood is on (`root` 1..4: u-, u+, v-, v+), or folded about the middle when the wood is
// behind the face (5); 0 turns nothing
fn face_xy(ti: vec2i, t: vec2f, dir: u32, root: u32, last: i32) -> vec2i {
    if (root == 5u) {
        return vec2i(ti.x, last - i32(floor(abs(t.y - 0.5) * f32(2 * last + 2))));
    }
    if (root != 0u) {
        let d = select(ti.y, ti.x, root < 3u);
        return vec2i(select(ti.x, ti.y, root < 3u), select(d, last - d, (root & 1u) == 1u));
    }
    var x = ti.x;
    var y = ti.y;
    if (dir < 4u) {
        let on_y = dir / 2u == 1u;
        x = select(ti.x, ti.y, on_y);
        y = last - select(ti.y, ti.x, on_y);
        if (dir == 1u || dir == 2u) { x = last - x; }
    }
    return vec2i(x, y);
}

// texel (x, y) of a painted face (`face_paint`): one of its variants by the cell's hash, the same on every face;
// a 0 for an empty pixel (a cutout block's, ADR 0069). A fine painting (bit 14, 32 x 32 a variant as four 16 x 16
// quarters in turn, ADR 0090) reads `fxy` instead. `steps` >= 0: a bare crown's winter painting of four variants
// takes its variant by the block's place in the crown (ADR 0090, part D's layout): beside the wood 0 or 1 by the
// hash, a step on 2 (a limb through), two on 3 (tips)
fn paint_texel(painted: u32, cell: vec3i, xy: vec2i, fxy: vec2i, steps: i32) -> vec4f {
    let nv = ((painted >> 12u) & 3u) + 1u;
    let layer = (painted & 4095u) | ((painted >> 4u) & 0xf000u);
    let hv = hash(cell + vec3i(0, 0, 4099));
    var v = min(u32(hv * f32(nv)), nv - 1u);
    if (steps > 0 && nv == 4u) { v = u32(steps) + 1u; } else if (steps == 0 && nv == 4u) { v = min(u32(hv * 2.0), 1u); }
    if (((painted >> 14u) & 1u) == 1u) {
        let f = vec2u(clamp(fxy, vec2i(0), vec2i(31)));
        let q = (f.y >> 4u) * 2u + (f.x >> 4u);
        return unpack4x8unorm(tex[(layer + v * 4u + q) * 256u + (f.y & 15u) * 16u + (f.x & 15u)]);
    }
    let p = vec2u(clamp(xy, vec2i(0), vec2i(15)));
    return unpack4x8unorm(tex[(layer + v) * 256u + p.y * 16u + p.x]);
}

// a look's pattern texel (x, y) of face `dir`; h the texel's hash, tone its noise
fn pattern_texel(look: Look, dir: u32, cell: vec3i, x: i32, y: i32, h: f32, tone: f32) -> vec3f {
    let pattern = look.info & 255u;
    // contrast 1 is exactly the look before ADR 0039
    let k = select(1.0 + look.contrast * (tone - 1.0), tone, look.contrast == 1.0);
    var c = look.colour * k;
    if (pattern == STONE && h > 0.94) { c *= 0.6; }
    if (pattern == GRASS && h > 0.9) { c *= 1.15; }
    if (pattern > STONE) {
        let q = part(look, pattern, dir, cell, x, y);
        c = mix(part_colour(look, q.x), part_colour(look, q.y), q.z) * (k * q.w);
    }
    return c;
}

// the terrain: opaque quads (`fs`), with early depth; the cutout blocks' quads of level 0 (`fs_cut`, ADR 0069),
// which leave an empty texel out. A cutout block on a coarse level is its one colour (no stretched holes), and
// through `fs` (fast leaves) an empty texel shows the block's colour, darker
// a metal's reflection ray a pixel (0), a pixel pair across (1) or a 2 x 2 quad (2) (gpu.rs sets it from
// `refl_share=`); only where no lane of the quad was discarded (`fs`), so every lane is there to swap with
const REFL_SHARE: u32 = 0u;
var<private> refl_quad_ok: bool = false;

@fragment
@early_depth_test(force)
fn fs(i: VOut) -> GOut {
    refl_quad_ok = true;
    sk_late = true;
    // (a rebuilt picture's pixel is the window's, not the scene's)
    let dx = dpdx(i.local) * g.jit.z;
    let dy = dpdy(i.local) * g.jit.z;
    let o = terrain_lit(i, canopy_mix(i, texels_under(i, dx, dy)), foot(i.rel));
    sk_keep(i.clip, sk_mine);
    return o;
}

// `fs` for the far land, drawn with no depth pass first: its fragments over each other would keep their answers in no
// fixed order, so it keeps none
@fragment
@early_depth_test(force)
fn fs_far(i: VOut) -> GOut {
    refl_quad_ok = true;
    let dx = dpdx(i.local) * g.jit.z;
    let dy = dpdy(i.local) * g.jit.z;
    return terrain_lit(i, canopy_mix(i, texels_under(i, dx, dy)), foot(i.rel));
}

// the paint a pixel covers (dx, dy: its sides on the face, in cells): near, where a texel is two pixels or more, the one
// texel at its middle; from there to a texel a pixel the mean of four places in it, each on a row and a column of its
// own. One place a pixel skipped texels and doubled others, so a far cactus's ribs broke into patterns that swam over
// it as one walked (bug 2026-12-12_09-06-15)
fn texels_under(i: VOut, dx: vec3f, dy: vec3f) -> vec3f {
    // (a fine painting's texels are half as wide, ADR 0090)
    let texels = select(TEXELS, 2.0 * TEXELS, ((face_paint(quad_id(i.mat), i.dir) >> 14u) & 1u) == 1u);
    let k = smoothstep(0.35, 0.75, texels * max(length(dx), length(dy)));
    let info = looks[quad_id(i.mat)].info;
    // a coarse level's leaves: their one colour in patches of a quarter cell, darker and lighter (from afar a painting is
    // no more than that), and the one colour where a patch is smaller than a pixel, or it would shimmer
    // (under `k`: with dx and dy first read inside a branch, an RTX 3070 lost the trees' shadows on the ground)
    let c = chunks[i.ci];
    let level = (c.info >> 3u) & 31u;
    if (((info >> 25u) & 1u) == 1u && level > 0u) {
        let out = axis(i.dir / 2u) * select(0.5, -0.5, (i.dir & 1u) == 1u);
        let tone = mix(0.65, 1.35, hash(vec3i(floor(i.local * 4.0 - out)) + (c.base >> vec3u(level)) * 4));
        let fade = select(smoothstep(0.75, 1.5, 4.0 * max(length(dx), length(dy))), 1.0, (g.opt.x & 4u) != 0u);
        return terrain_texel(i).rgb * mix(tone, 1.0, fade);
    }
    if (k == 0.0) { return ground_tint(i, terrain_texel(i).rgb); }
    // (where they are all the same, one: far grass has the meadow's colour, so has the
    // ground under a far wood, which hides half of it or more, `canopy_mix`)
    if (((chunks[i.ci].info >> 3u) & 31u) > 0u && (i.mat >> 24u) != 0u && ((i.mat >> 20u) & 15u) >= 8u) { return ground_tint(i, terrain_texel(i).rgb); }
    if (i.dir == 4u && (info & 255u) == GRASS && length(i.rel) > max(300.0, still_far())) {
        let c = terrain_texel(i).rgb;
        if (leafy(c)) { return ground_tint(i, c); }
    }
    var at = array<vec2f, 4>(vec2f(-0.125, -0.375), vec2f(0.375, -0.125), vec2f(0.125, 0.375), vec2f(-0.375, 0.125));
    var sum = vec3f(0.0);
    for (var s = 0; s < 4; s++) {
        var q = i;
        q.local += (dx * at[s].x + dy * at[s].y) * k;
        sum += ground_tint(q, terrain_texel(q).rgb);
    }
    return sum * 0.25;
}

// a grass block's top takes the climate's tint (ADR 0091), as the plants on it do: its green texels by the
// chunk's climate at the place, no season (its paintings have theirs)
fn ground_tint(i: VOut, c: vec3f) -> vec3f {
    if (i.dir > 4u || (looks[quad_id(i.mat)].info & 255u) != GRASS) { return c; }
    let ch = chunks[i.ci];
    let cl = chunk_climate(ch, i.local.xy / 32.0);
    let tint = climate_tint(cl.x, cl.y, 2u, 0.0);
    // where the plants have thinned out (from half their far distance) the ground takes the meadow ground's
    // painting (the textures session's three tiles, one by its column's hash): tall-grass greens, a few
    // flowers, so from a hill there is no line where plants end
    let gp = grid(ch, i.local);
    let d = length(i.rel);
    let far = smoothstep(still_far() * 0.5, still_far(), d);
    // past 150 m a pixel spans many texels: the painting fades to its mean colour, no crawling noise
    let blur = smoothstep(150.0, 300.0, d);
    if (i.dir == 4u) {
        if (!leafy(c)) { return c; }
        if (far <= 0.0) { return c * tint; }
        let m = mix(meadow_texel(gp.xy), meadow_mean(), blur);
        return mix(c * tint, m * select(vec3f(1.0), tint, leafy(m)), far);
    }
    // a side: the meadow hangs over the step's top third as a fringe, reaching further down with distance until
    // a far step (and a coarse chunk's, all of whose steps are far) is a grassy ledge, not a band of dirt, so
    // terraces seen from above read as meadow
    let low = mix(0.55, 0.0, smoothstep(still_far(), 3.0 * still_far(), d));
    let t = smoothstep(low, low + 0.3, fract(i.local.z)) * far;
    if (t <= 0.0) { return c; }
    let m = mix(meadow_texel(vec2f(gp.x + gp.y, gp.z)), meadow_mean(), blur);
    return mix(c, m * select(vec3f(1.0), tint, leafy(m)), t);
}

fn meadow_mean() -> vec3f {
    return unpack4x8unorm(sfaces[0].mean).rgb;
}

// const: face 0's flag when it is the meadow ground (engine clutter::MEADOW)
const MEADOW: u32 = 4u;
// the meadow ground's texel at grid point p (metres across, 32 px a metre), the tile picked per column
fn meadow_texel(p: vec2f) -> vec3f {
    let f = sfaces[0];
    let w = f.wh & 65535u;
    let h = f.wh >> 16u;
    let tiles = max(w / 32u, 1u);
    let col = vec2i(floor(p)) + vec2i(1 << 20);
    let tile = min(u32(hash2(vec2u(col)) * f32(tiles)), tiles - 1u);
    let px = min(vec2u(fract(p) * 32.0), vec2u(min(w, 32u) - 1u, h - 1u)) + vec2u(tile * 32u, 0u);
    // its painting's top row is the far side: y down
    let t = unpack4x8unorm(spaint[f.base + (h - 1u - min(px.y, h - 1u)) * f.pw + px.x]);
    return select(vec3f(0.3, 0.58, 0.2), t.rgb, (f.flags & MEADOW) != 0u);
}

@fragment
fn fs_cut(i: VOut) -> GOut {
    // (before the discard: the derivatives need every pixel of the quad)
    let fpx = foot(i.rel);
    let c = terrain_texel(i);
    if (c.a < 0.5) {
        discard;
    }
    return terrain_lit(i, c.rgb, fpx);
}

// the opaque terrain's depth pass: the land is lit (`fs`, its 2 to 4 sun rays a pixel) only where it is seen,
// under `Equal`, not once for every face drawn over another
@fragment
fn fs_land_depth(i: VOut) -> GOut {
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}

// the cutout blocks' depth pass (ADR 0090): the same holes as `fs_cut`, nothing written but the depth
@fragment
fn fs_cut_depth(i: VOut) -> GOut {
    if (terrain_texel(i).a < 0.5) {
        discard;
    }
    // the targets are masked off: what is returned is never written
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}

// their G-buffer after the opaque terrain, where the depth pass left theirs (`Equal`): no discard, early depth
@fragment
@early_depth_test(force)
fn fs_cut_lit(i: VOut) -> GOut {
    sk_late = true;
    let o = terrain_lit(i, terrain_texel(i).rgb, foot(i.rel));
    sk_keep(i.clip, sk_mine);
    return o;
}

// the fluff (`vs_fluff`, ADR 0099): the card keeps the face (its corners rounded) and, past its edges, lobes of
// leaves up to its overhang (`i.plane.z`) from a smooth field of the place about 0.3 m across, in whole texels with
// a ragged rim, so a crown's outline is bumpy leaves, not a square
fn fluff_in(i: VOut) -> bool {
    let tx = (floor(i.plane.xy * 32.0) + 0.5) / 32.0;
    let c = chunks[i.ci];
    // in the chunk's own cells (a coarse level's are larger), as `terrain_texel`, so the field has no seam at its edge
    let cell = vec3i(floor(i.local * 32.0)) + (c.base >> vec3u((c.info >> 3u) & 31u)) * 32;
    let h = hash(cell + vec3i(3, 9, 27 + i32(i.dir)));
    let out = length(max(abs(tx) - 0.38, vec2f(0.0))) - 0.12;
    let lobe = vnoise(vec3f(cell) / 32.0 * 3.3 + vec3f(f32(i.dir & 6u) * 5.1));
    return out < i.plane.z * smoothstep(0.25, 0.75, lobe) * 1.15 + 0.035 * (h - 0.5);
}

@fragment
fn fs_fluff_depth(i: VOut) -> GOut {
    if (!fluff_in(i) || terrain_texel(i).a < 0.5) {
        discard;
    }
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}

@fragment
@early_depth_test(force)
fn fs_fluff_lit(i: VOut) -> GOut {
    sk_late = true;
    let o = terrain_lit(i, terrain_texel(i).rgb, foot(i.rel));
    sk_keep(i.clip, sk_mine);
    return o;
}

// far colour's spike (engine world::FAR_COVER): a far cell under trees is its ground, and its quads carry the
// canopy over it: its cover in bits 20-23, 1..15, and its leaves' place among the cutout blocks in bits 24-31
// (`Look.leaf`; a crack's, a join's and a slope's bits at level 0 only). The ground's colour as drawn, `ground`
// (after `ground_tint`, which takes any green top for meadow), and the leaves' are mixed by the cover
fn canopy_mix(i: VOut, ground: vec3f) -> vec3f {
    let ch = chunks[i.ci];
    let cover = (i.mat >> 20u) & 15u;
    let code = i.mat >> 24u;
    if (((ch.info >> 3u) & 31u) == 0u || code == 0u) { return ground; }
    let sn = season(g.bodies[(ch.info >> 8u) & 255u], i.rel);
    if (cover == 0u) {
        // under no canopy the byte is the biome's patch (engine `biomes::Rows::far_code`): a far cell's top holds
        // many 3 m patches, so it is its commonest block with the next one's share of colour mixed in, and a far
        // alpine slope keeps its stone without one cell in three being all stone
        let other = looks[256u + (code >> 4u)].leaf;
        if (i.dir != 4u || other == 0u) { return ground; }
        return mix(ground, seen_colour(other, vec3f(sn.xy, 0.0)), f32(code & 15u) / 16.0);
    }
    let id = looks[code].leaf;
    if (id == 0u) { return ground; }
    // such a cell holds many trees, each ahead of or behind the season by its own `stagger`: its leaves are their
    // mean, not one tree's (the eighths of stagger's spread), or a season's turn is a speckle of all its colours
    let leaf = (seen_colour(id, vec3f(sn.xy, -0.529)) + seen_colour(id, vec3f(sn.xy, -0.167)) + seen_colour(id, vec3f(sn.xy, 0.167)) + seen_colour(id, vec3f(sn.xy, 0.529))) * 0.25;
    return mix(ground, leaf, f32(cover) / 15.0);
}

// how much of its row's metal a look mirrors (bugs/2026-12-23_19-46-12: "way too reflective"); the rest is lit as any block
const METAL_MIRRORS: f32 = 0.45;

fn terrain_texel(i: VOut) -> vec4f {
    let a = i.dir / 2u;
    let sgn = select(1.0, -1.0, (i.dir & 1u) == 1u);
    let c = chunks[i.ci];
    let cell = vec3i(floor(i.local - axis(a) * sgn * 0.5)) + (c.base >> vec3u((c.info >> 3u) & 31u)) + vec3i(i32(c.info & 7u) * 977);
    let f = fract(i.local);
    // flat colours: every pixel of a face takes its middle texel
    let t = select(vec2f(f[(a + 1u) % 3u], f[(a + 2u) % 3u]), vec2f(0.5), (g.opt.x & 4u) != 0u);
    let body = (c.info >> 8u) & 255u;
    var sn = season(g.bodies[body], i.rel);
    let level = (c.info >> 3u) & 31u;
    sn.z = stagger((vec2i(floor(i.local.xy - axis(a).xy * sgn * 0.5)) + (c.base.xy >> vec2u(level))) << vec2u(level), c.info & 7u);
    if (level > 0u && ((looks[quad_id(i.mat)].info >> 25u) & 1u) == 1u) { return vec4f(seen_colour(quad_id(i.mat), sn), 1.0); }
    // far glass: its one colour, half clear (ADR 0081)
    if (level > 0u && is_glass(quad_id(i.mat))) { return vec4f(seen_colour(quad_id(i.mat), sn), 0.45); }
    // a joining block far off has no frame: its cells stand for several blocks, and its quads carry no sides there (mesh.rs)
    let whole = level > 0u && ((looks[quad_id(i.mat)].info >> 27u) & 1u) == 1u;
    let col = texel_a(select(i.mat, (i.mat & 0xfffffu) | (15u << 24u), whole), i.dir, cell, t, f.z, sn);
    // flat colours: one texel a face, never a hole; glass keeps its clearness
    return vec4f(col.rgb, select(col.a, 1.0, (g.opt.x & 4u) != 0u && !is_glass(quad_id(i.mat))));
}

// how steep the painting is at this pixel's texel, by its brightness as a height (the look pass): the rise to the next
// texel along the face's two axes (back from the last texel of a face), in brightness a texel
fn texel_heights(i: VOut) -> vec2f {
    let a = i.dir / 2u;
    let sgn = select(1.0, -1.0, (i.dir & 1u) == 1u);
    let c = chunks[i.ci];
    let cell = vec3i(floor(i.local - axis(a) * sgn * 0.5)) + (c.base >> vec3u((c.info >> 3u) & 31u)) + vec3i(i32(c.info & 7u) * 977);
    let f = fract(i.local);
    let tx = floor(vec2f(f[(a + 1u) % 3u], f[(a + 2u) % 3u]) * TEXELS);
    let tc = (tx + 0.5) / TEXELS;
    let s = select(vec2f(1.0), vec2f(-1.0), tx >= vec2f(TEXELS - 1.0));
    let body = (c.info >> 8u) & 255u;
    var sn = season(g.bodies[body], i.rel);
    sn.z = stagger((vec2i(floor(i.local.xy - axis(a).xy * sgn * 0.5)) + (c.base.xy >> vec2u(0u))), c.info & 7u);
    let lum = vec3f(0.3, 0.5, 0.2);
    let h0 = dot(texel_a(i.mat, i.dir, cell, tc, f.z, sn).rgb, lum);
    // a side's neighbour across the layer's height reads its own row (the grass fringe), not the pixel's
    let tu = tc + vec2f(s.x / TEXELS, 0.0);
    let tv = tc + vec2f(0.0, s.y / TEXELS);
    let hu = dot(texel_a(i.mat, i.dir, cell, tu, select(f.z, tu.x, a == 1u), sn).rgb, lum);
    let hv = dot(texel_a(i.mat, i.dir, cell, tv, select(f.z, tv.y, a == 0u), sn).rgb, lum);
    return vec2f(hu - h0, hv - h0) * s;
}

// a pixel's footprint on the surface (`terrain_lit`'s `fpx`): taken where every pixel of the quad is still there
fn foot(p: vec3f) -> f32 { return max(length(dpdx(p)), length(dpdy(p))); }

// Where a terrain pixel's light is worked out and by what (`terrain_lit`, and the light texels' requests).
// `fpx` the pixel's footprint (`foot`), or below 0 for a pixel lit where it is: a still's `local` and `dir` are its
// painting's and its face's index, not the grid's. `ok`: lit at its light texel's middle, so the same as every
// pixel of that texel (`key`); `emits`: a face that gives light, which takes none
struct LitPt { key: vec4u, ok: bool, emits: bool, at: vec3f, ln: vec3f, bn: vec3f, n: vec3f, body: u32, k: f32, sg: vec3f, keep: bool, sf: u32 };
fn lit_point(i: VOut, fpx: f32) -> LitPt {
    let c = chunks[i.ci];
    let body = (c.info >> 8u) & 255u;
    let look = looks[quad_id(i.mat)];
    let sloped = i.slope.w > 0.5;
    let n = normalize(select(i.normal, i.slope.xyz, sloped));
    // where its light is worked out (ADR 0108): the middle of the painting's texel this pixel shows, found on the
    // grid from `local` (the painting's own point: a swaying crown's light rides with its texels) and moved there
    // from the pixel's point along the face (`sun_seen` and `lamp_seen` take no random numbers). A coarse level's texels are as large
    // as it draws them; far away, where a texel is smaller than a pixel, the light's are larger (`tx_k`). A slope
    // (its face is not the grid's) and a still keep the pixel's point.
    let b = g.bodies[body];
    var o: LitPt;
    o.at = i.rel;
    o.bn = vec3f(0.0);
    o.key = vec4u(0u);
    o.k = 0.0;
    let k = tx_k(TEXELS / f32(1u << ((c.info >> 3u) & 31u)), max(fpx, 0.0));
    // (the kept shadows' texel: the light's own, or past a block a pixel the grid's cells of about a pixel)
    o.keep = false;
    if (fpx >= 0.0 && !sloped && g.sk.x != 0u) {
        let ks = select(exp2(-max(ceil(log2(max(fpx, 1e-6))), 0.0)), k, k > 0.0);
        o.sg = tx_snap(grid(c, i.local), i.dir / 2u, ks);
        o.keep = true;
        o.sf = ((c.info & 7u) << 3u) | i.dir | (body << 6u);
    }
    // (k 0: the pixel's own point, nothing to find)
    if (fpx >= 0.0 && !sloped && k > 0.0) {
        let gr = body_grid(b);
        let gp = grid(c, i.local);
        let gs = tx_snap(gp, i.dir / 2u, k);
        o.key = vec4u(bitcast<vec3u>(gs), (i.ci << 3u) | i.dir);
        o.k = k;
        let at = tx_point(c.info & 7u, gs, gr);
        o.at = i.rel + brot(b, at - tx_point(c.info & 7u, gp, gr));
        // the texel's tilt (the look pass): on level 0, near (a texel a light texel), not a plant lit as a mass
        if ((g.opt.x & 132u) == 128u && k == TEXELS && ((look.info >> 25u) & 1u) == 0u) {
            let a = i.dir / 2u;
            let h = texel_heights(i);
            // the face's two axes on the warped grid, from the texel's middle a texel along each
            let eu = vec3f(f32(a == 2u), f32(a == 0u), f32(a == 1u)) / TEXELS;
            let ev = vec3f(f32(a == 1u), f32(a == 2u), f32(a == 0u)) / TEXELS;
            let tu = normalize(brot(b, tx_point(c.info & 7u, gs + eu, gr) - at));
            let tv = normalize(brot(b, tx_point(c.info & 7u, gs + ev, gr) - at));
            o.bn = normalize(n - (h.x * tu + h.y * tv) * f32((g.opt.x >> 8u) & 15u) * 0.5);
        }
    }
    o.ok = fpx >= 0.0 && !sloped;
    o.emits = ((look.info >> 24u) & 1u) == 1u;
    // a plant lit as one mass (ADR 0090): the direct light takes its normal bent half way toward up, so the sun
    // side is not lime and the far side not black (its volume is its shade, `ao`); the G-buffer keeps the true
    // normal for the bounce and the denoiser
    o.ln = n;
    if (((look.info >> 25u) & 1u) == 1u) { o.ln = normalize(n + normalize(i.rel - b.ctr.xyz) * 0.5); }
    o.n = n;
    o.body = body;
    return o;
}

// ---- the light texels' table (ADR 0433) ----
// Every pixel of one light texel works out the same light (ADR 0108), and near the ground a texel covers tens to
// hundreds of pixels, each tracing the same shadow and lamp rays. So the land's pixels first ask for their texel
// (`fs_land_request`, after the depth prepass, where they are seen): the first to ask puts it in the table, and
// `tl_light` works each asked texel's light out once; the lit pass then takes it from there (`tl_find`). A texel not
// in the table (full, too long a probe, a pixel lit where it is) works its own out as before.
// tl_h: [0] the texels asked for, then a hash a slot (0 empty); tl_idx: a slot's texel, plus one (0 none)
@group(0) @binding(29) var<storage, read_write> tl_h: array<atomic<u32>>;
@group(0) @binding(30) var<storage, read_write> tl_idx: array<u32>;
struct TlEnt { key: vec4u, at: vec4f, ln: vec4f, bn: vec4f, r: vec4f };
@group(0) @binding(31) var<storage, read_write> tl_ent: array<TlEnt>;
// slots (a power of two) and texels; gpu.rs TL_SLOTS and TL_TEXELS
const TL_SLOTS: u32 = 2097152u;
const TL_TEXELS: u32 = 524288u;
// the slots tried from a texel's own on
const TL_PROBE: u32 = 8u;
fn tl_hash(k: vec4u) -> u32 {
    var h = k.x * 0x9e3779b1u ^ (k.y + 0x7f4a7c15u) * 0x85ebca77u;
    h = (h ^ (h >> 15u)) * 0xc2b2ae3du ^ k.z * 0x27d4eb2fu;
    h = (h ^ (h >> 13u)) * 0x165667b1u ^ k.w * 0x9e3779b1u;
    return (h ^ (h >> 16u)) | 1u;
}
// a texel asked for: put in the table with what its light needs, unless it is there already
fn tl_request(lp: LitPt) {
    let h = tl_hash(lp.key);
    for (var j = 0u; j < TL_PROBE; j++) {
        let s = 1u + ((h + j) & (TL_SLOTS - 1u));
        let was = atomicCompareExchangeWeak(&tl_h[s], 0u, h);
        if (was.exchanged) {
            let e = atomicAdd(&tl_h[0], 1u);
            if (e < TL_TEXELS) {
                tl_ent[e] = TlEnt(lp.key, vec4f(lp.at, bitcast<f32>(lp.body)), vec4f(lp.ln, select(0.0, f32(lp.sf + 1u), lp.keep)), vec4f(lp.bn, 0.0), vec4f(0.0));
                tl_idx[s - 1u] = e + 1u;
            } else {
                tl_idx[s - 1u] = 0u;
            }
            return;
        }
        // there already (or another texel of the same hash, which `tl_find` tells apart)
        if (was.old_value == h) { return; }
    }
}
// its texel's light from the table, if it was asked for there
fn tl_find(key: vec4u, l: ptr<function, Light>) -> bool {
    let h = tl_hash(key);
    for (var j = 0u; j < TL_PROBE; j++) {
        let s = 1u + ((h + j) & (TL_SLOTS - 1u));
        let v = atomicLoad(&tl_h[s]);
        if (v == 0u) { return false; }
        if (v == h) {
            let e = tl_idx[s - 1u];
            if (e != 0u && all(tl_ent[e - 1u].key == key)) {
                let r = tl_ent[e - 1u].r;
                *l = Light(r.xyz, r.w, tl_ent[e - 1u].bn.w);
                sk_word = bitcast<u32>(tl_ent[e - 1u].ln.w);
                return true;
            }
        }
    }
    return false;
}
// whether a pixel's texel goes through the table: lit at the texel's middle, and the light texel two pixels or
// more across (smaller ones gain little from it and would fill it; the far land, drawn without a depth prepass,
// never asks, so it does not look either). Where lamps reach (`tl=2`, ADR 0444) one of one to two pixels too: a
// lamp's shadow rays cost more than the table's look-up, which does not pay for the sun's alone
fn tl_worth(lp: LitPt, fpx: f32) -> bool {
    if (!lp.ok || lp.k <= 0.0) { return false; }
    return lp.k * fpx < 0.5 || (g.n_lamps.w >= 2u && lamps_reach(lp.at));
}
// any lamp in the lamp grid's cell of a point (`light`'s own test, before its distance and side tests)
fn lamps_reach(p: vec3f) -> bool {
    let gc = vec3i(floor(p / LAMP_CELL)) + LAMP_G / 2;
    if (g.n_lamps.x == 0u || any(gc < vec3i(0)) || any(gc >= vec3i(LAMP_G))) { return false; }
    let ci = u32((gc.z * LAMP_G + gc.y) * LAMP_G + gc.x);
    return lamp_cells[ci + 1u] > lamp_cells[ci];
}
// a land pixel asks for its texel; after the depth prepass, so only what is seen asks
@fragment
@early_depth_test(force)
fn fs_land_request(i: VOut) -> GOut {
    let fpx = foot(i.rel);
    let lp = lit_point(i, fpx);
    let ask = tl_worth(lp, fpx) && !lp.emits;
    if (ask) { tl_request(lp); }
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}
// each texel asked for, its light worked out once
@compute @workgroup_size(64)
fn tl_light(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= min(atomicLoad(&tl_h[0]), TL_TEXELS)) { return; }
    let e = tl_ent[id.x];
    bump_n = e.bn.xyz;
    // (its middle may be a pixel no one showed last frame: then it is traced)
    if (e.ln.w > 0.0) { sk_ask(bitcast<vec3f>(e.key.xyz), u32(e.ln.w) - 1u, e.at.xyz, id.x >> 6u, false); }
    let l = light(e.at.xyz, e.ln.xyz, bitcast<u32>(e.at.w));
    tl_ent[id.x].r = vec4f(l.l, l.sun);
    tl_ent[id.x].bn.w = l.day;
    tl_ent[id.x].ln.w = bitcast<f32>(sk_word);
}
// ---- end of the light texels' table ----

// the light texel of this pixel, for `sk_keep`
var<private> sk_mine: u32 = 0u;
// a terrain pixel lit (`fpx` as `lit_point`'s)
fn terrain_lit(i: VOut, col_in: vec3f, fpx: f32) -> GOut {
    let lp = lit_point(i, fpx);
    let body = lp.body;
    let n = lp.n;
    let look = looks[quad_id(i.mat)];
    var col = col_in;
    // the planet's lying snow (ADR 0076, the air grid's per column): white over what faces up, the face's own
    // pattern showing through where it lies thin
    if (body == 0u && g.cloud.w > 0.0) {
        let b0 = g.bodies[0];
        let up = normalize(i.rel - b0.ctr.xyz);
        let flat = smoothstep(0.55, 0.85, dot(n, up));
        var lie = 0.0;
        if (flat > 0.0) { lie = cl_snow(up * mat3x3f(b0.rot0.xyz, b0.rot1.xyz, b0.rot2.xyz), g.cloud) * flat; }
        if (lie > 0.0) {
            let lum = dot(col, vec3f(0.3, 0.5, 0.2));
            col = mix(col, vec3f(0.9, 0.92, 0.96), clamp(lie * 1.6 - (0.5 - lum) * 0.6, 0.0, 1.0));
        }
    }
    var o: GOut;
    o.gbuf = gb_pack(n, length(i.rel));
    if (((look.info >> 24u) & 1u) == 1u) {
        // it gives light: it shows its own, and takes none from around
        o.direct = vec4f(col * 1.15 * f32((look.info >> 30u) + 1u), 1.0);
        o.albedo = vec4f(0.0, 0.0, 0.0, gb_alpha(body));
        return o;
    }
    let px = vec2u(i.clip.xy);
    // a plant lit as one mass (ADR 0090): the direct light takes its normal bent half way toward up, so the sun
    // side is not lime and the far side not black (its volume is its shade, `ao`); the G-buffer keeps the true
    // normal for the bounce and the denoiser
    // (from the light texels' table when its texel was asked for there, `tl_find`)
    var l: Light;
    let found = refl_quad_ok && g.n_lamps.w != 0u && tl_worth(lp, fpx) && tl_find(lp.key, &l);
    if (!found) {
        bump_n = lp.bn;
        // (the soft edge of a tree's shadow is some 0.15 m)
        sun_soft = 1.0 - smoothstep(0.1, 0.2, fpx);
        if (lp.keep) {
            let q = vec2u(i.clip.xy) >> vec2u(3u);
            sk_ask(lp.sg, lp.sf, i.rel, q.x + q.y * 5u, fpx > 0.01);
        } else if (still_tag != 0u) {
            let q = vec2u(i.clip.xy) >> vec2u(3u);
            sk_ask_tag(still_tag, i.rel, q.x + q.y * 5u, true);
        }
        l = light(lp.at, lp.ln, body);
        sk_tag = 0u;
        bump_n = vec3f(0.0);
    }
    if (lp.keep) { sk_mine = sk_hash(lp.sg, lp.sf); }
    var out = col * l.l;
    // its own shade darkens its sunlit side too, so a plane facing the sun keeps the painting's greens
    if (((look.info >> 25u) & 1u) == 1u) { out *= i.ao; }
    var diffuse = 1.0;
    let metal = f32((look.info >> 16u) & 255u) / 255.0 * METAL_MIRRORS;
    if (metal > 0.0 && (g.opt.x & 2u) == 0u) {
        // a metal mirrors what is around it, tinted by its colour, more so at a grazing angle
        let v = -normalize(i.rel);
        let fres = metal + (1.0 - metal) * pow(1.0 - max(dot(n, v), 0.0), 5.0);
        // shared across the pixel quad (`REFL_SHARE`): one lane traces, its neighbours take its answer (a quad's
        // lanes are one primitive's, so one face and one metal; uniform here, as the quad ops need)
        let qp = px & vec2u(1u);
        let share = select(0u, REFL_SHARE, refl_quad_ok);
        var r = vec3f(0.0);
        if (share == 0u || (qp.x == 0u && (share == 1u || qp.y == 0u))) {
            // (low: what is within 48 m of a metal within 96 m, else the sky)
            let low = (g.opt.x & 32768u) != 0u;
            if (low && dot(i.rel, i.rel) > 96.0 * 96.0) { r = sky_colour(reflect(-v, n)); }
            else { r = seen(i.rel + n * (0.02 + length(i.rel) * 2e-5), reflect(-v, n), body, px, false, select(4000.0, 48.0, low));
                // (who stands before a dark metal finds themself in it: not physical, at 0.04 of their light nobody would)
                if (met_player) { r *= max(1.0, 0.3 / fres); }
            }
        }
        if (share != 0u) {
            r = select(r, quadSwapX(r), qp.x == 1u);
            if (share == 2u) { r = select(r, quadSwapY(r), qp.y == 1u); }
        }
        out = mix(out, r * mix(vec3f(1.0), col, metal), fres);
        diffuse = 1.0 - fres;
        // and the sun's glint, where the sun reaches
        out += col * g.sun_col.rgb * 3.0 * l.sun * metal * pow(max(dot(reflect(-v, n), normalize(g.sun_pos.xyz - i.rel)), 0.0), 48.0);
    }
    // another world's ground, seen through this one's air or as small as its point of light
    var before = vec3f(0.0);
    if (body != u32(g.sun_col.w)) { before = air_before(normalize(i.rel)) + own_point(body, i.rel); }
    out += before + molten_disc(body);
    // (that light is not its paint's: with no albedo the post pass leaves it as it is, `direct_smooth`; faded, so the ground's own
    // light from around does not go out at once in the first thin air)
    diffuse *= 1.0 - smoothstep(0.0, 0.03, max(before.r, max(before.g, before.b)));
    o.direct = vec4f(out, 1.0);
    // the corner occlusion darkens the light from around a little more, in detail the bounce smooths away
    o.albedo = vec4f(col * diffuse * mix(1.0, i.ao, 0.5), gb_alpha(body));
    return o;
}

// glass (ADR 0081): after the light, blended over the frame as the water is, lit by the same direct light and
// the flat light from around; the sky in it at a grazing angle, the sun's glint
@fragment
fn fs_glass(i: VOut) -> @location(0) vec4f {
    let t = terrain_texel(i);
    if (t.a < 0.01) { discard; }
    let body = (chunks[i.ci].info >> 8u) & 255u;
    let v = normalize(-i.rel);
    let n = normalize(i.normal);
    let l = light(i.rel, n, body);
    let fres = 0.04 + 0.96 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
    var col = t.rgb * (l.l + ambient(l.day) + 0.1 * l.day);
    col = mix(col, g.sky.rgb + vec3f(0.17, 0.13, 0.01) * l.day, fres * 0.6);
    col += g.sun_col.rgb * 1.5 * l.sun * pow(max(dot(reflect(-g.sun.xyz, n), v), 0.0), 200.0);
    let a = clamp(t.a + fres * 0.5 * (1.0 - t.a), 0.0, 0.97);
    var lit = shoulder(col);
    if (g.opt.y != 1000u) { lit = pow(lit, vec3f(1000.0 / f32(g.opt.y))); }
    return vec4f(lit, a);
}

// the G-buffer: direct light; albedo, a the body / 3; normal (camera frame) and distance from the camera,
// 0 for the sky, packed by `gb_pack`
struct GOut {
    @location(0) direct: vec4f,
    @location(1) albedo: vec4f,
    @location(2) gbuf: vec2u,
};

// the normal folded onto an octahedron as two 16-bit numbers, and the distance's f32 bits: 8 bytes a pixel
// instead of 16 (ADR 0025, J2). The distance's last bit says whether this is the first person's hand or what it holds
// (`fs_model` sets it; post.wgsl `temporal`), which moves with the camera and not with the world
fn gb_pack(n: vec3f, d: f32) -> vec2u {
    var o = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    if (n.z < 0.0) { o = (1.0 - abs(o.yx)) * select(vec2f(-1.0), vec2f(1.0), o >= vec2f(0.0)); }
    return vec2u(pack2x16snorm(o), bitcast<u32>(d) & ~1u);
}

// the G-buffer's normal, folded onto an octahedron as two 16-bit numbers (ADR 0025, J2; `gb_pack` in shader.wgsl)
fn gb_normal(e: u32) -> vec3f {
    let o = unpack2x16snorm(e);
    var n = vec3f(o, 1.0 - abs(o.x) - abs(o.y));
    let t = max(-n.z, 0.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}

// bright light rolls off above 0.8 instead of clipping; everything under it is left as it is
fn shoulder(c: vec3f) -> vec3f {
    let k = 0.8;
    return select(c, k + (1.0 - k) * (1.0 - exp(-(c - k) / (1.0 - k))), c > vec3f(k));
}

