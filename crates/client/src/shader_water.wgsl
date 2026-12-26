// The shader, part 4 of 6 (gpu.rs joins them in order): the water, its mesh and its look.
// ---- water (ADR 0020) ----
// The generated sea is drawn from the chunks' trailing quads (`vs_sea`), laid at the exact sea level; the
// water mesh of tiles that hold stored water (`vs_water`, crates/client/src/water.rs) moves its heights from
// `prev` to `cur` over one server tick. Both are blended over the terrain, seen from above and below.
struct WQuad { i: i32, j: i32, info: u32, t0: f32, prev: vec4f, cur: vec4f, slope: vec4u, flow: vec4u };
@group(0) @binding(4) var<storage, read> wq: array<WQuad>;
const MOVE_S: f32 = 0.05;

struct WOut {
    @builtin(position) @invariant clip: vec4f, // (the same in `vs_opaque`, whose depth `vs_water` meets)
    @location(0) rel: vec3f, // from the camera
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) side: u32,
    @location(3) @interpolate(flat) body: u32,
    // a river's flow (W5): xyz its direction from the camera times its speed (m/s), w the distance along it (m)
    @location(4) flow: vec4f,
    // where on its face (ADR 0071): the grid's columns i, j and the layer, for the ripples and the foam
    @location(5) grid: vec3f,
    // a river's flow in columns a second along i and j
    @location(6) gflow: vec2f,
    @location(7) @interpolate(flat) face: u32,
};

// the outward direction at grid point (gi, gj) of a face, the face's normal and in-face axes, the tangents, and the
// normals of its column's sides along i and along j (planes through the centre; the warp's surfaces, ADR 0131)
struct Frame { up: vec3f, n: vec3f, s: vec3f, t: vec3f, ta: f32, tb: f32, si: vec3f, sj: vec3f };
// a body's grid as the light's texels take it (`TxGrid`): the warp rides in rot0.w
fn body_grid(b: Body) -> TxGrid {
    return TxGrid(b.theta, b.half_n, b.r0, b.lnq, b.rot0.w);
}
// a vector in the body's frame, in the camera's
fn brot(b: Body, v: vec3f) -> vec3f {
    return mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz) * v;
}

fn frame_at(face: u32, b: Body, gi: f32, gj: f32) -> Frame {
    var fnv = array<vec3f, 6>(vec3f(1., 0., 0.), vec3f(-1., 0., 0.), vec3f(0., 1., 0.), vec3f(0., -1., 0.), vec3f(0., 0., 1.), vec3f(0., 0., -1.));
    var fsv = array<vec3f, 6>(vec3f(0., 1., 0.), vec3f(0., 0., 1.), vec3f(0., 0., 1.), vec3f(1., 0., 0.), vec3f(1., 0., 0.), vec3f(0., 1., 0.));
    var ftv = array<vec3f, 6>(vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.), vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.));
    var f: Frame;
    f.n = fnv[face];
    f.s = fsv[face];
    f.t = ftv[face];
    if (b.rot0.w != 0.0) {
        let x = tx_frame(face, vec2f(gi, gj), body_grid(b));
        f.ta = x.ta;
        f.tb = x.tb;
        f.up = x.up;
        f.si = x.si;
        f.sj = x.sj;
        return f;
    }
    f.ta = tan((gi - b.half_n) * b.theta);
    f.tb = tan((gj - b.half_n) * b.theta);
    f.up = normalize(f.n + f.s * f.ta + f.t * f.tb);
    f.si = normalize(f.s - f.n * f.ta);
    f.sj = normalize(f.t - f.n * f.tb);
    return f;
}

// ---- the wind sea (ADR 0255) ----
// The server's coarse field (engine waves.rs) gives each cell of the planet's open sea its significant height Hs, peak
// period and direction (gpu.rs `waves_tex`, blended between cells by the sampler). The surface is a fixed set of
// WAVE_BANDS wavelengths times WAVE_DIRS directions, the same everywhere so the phases never stretch across the map;
// the field only weights them: by how near a band lies to the local peak wavelength (Hs over the wind sea's steepness,
// as waves.rs `STEEP`), by cos^2 of its angle to the waves' direction (none against it), scaled so their variance is
// (Hs / 4)^2. Each runs at the deep water's speed, omega = sqrt(g k), on the world's clock: every client sees the
// same crests. The vertices move by the height, the pixels tilt by its slope.
@group(0) @binding(22) var waves_t: texture_2d_array<f32>;
const WAVE_BANDS: u32 = 4u;
const WAVE_DIRS: u32 = 6u;
const WAVE_STEEP: f32 = 0.0257;

// the field at face point gp (columns) of body bi: x Hs (m), y the peak wavelength (m), zw the direction along +i, +j
fn sea_field(bi: u32, face: u32, gp: vec2f) -> vec4f {
    let wv = g.waves[bi];
    if (wv.w == 0.0) { return vec4f(0.0, 1.0, 1.0, 0.0); }
    let b = g.bodies[bi];
    let m = wv.y;
    // (clamped to the face's own cells: past them the texture holds another size's or none)
    // shortcut: each face phases its waves in its own columns, so on the cube's 12 edges through open sea the crests
    // step (up to Hs); blend the two faces' surfaces near an edge when a seam is seen at sea
    let c = clamp(gp / (2.0 * b.half_n) * m, vec2f(0.5), vec2f(m - 0.5));
    // (its six layers from wv.z, the block it holds: ADR 0359)
    let t = textureSampleLevel(waves_t, cl_samp, c / f32(textureDimensions(waves_t).x), u32(wv.z) + face, 0.0);
    let d = t.zw * 2.0 - 1.0;
    let hs = t.x * 10.2;
    return vec4f(hs, max(hs / WAVE_STEEP, 1.0), select(vec2f(1.0, 0.0), normalize(d), length(d) > 0.01));
}

// The slow, giant waves of a world of lakes (engine swell.rs, whose numbers these are; a test holds them together): trains over
// the whole ball at the speed of deep liquid under its pull, as high as the field lets them stand at each place.
const SWELL = array<vec4f, 4>(vec4f(0.40, 170.0, 0.40, 0.3), vec4f(0.95, 118.0, 0.28, 2.1), vec4f(-0.25, 83.0, 0.19, 4.4), vec4f(1.55, 61.0, 0.13, 1.2));
// at face point gp of body bi in its direction `up`, sampled `foot` metres apart: x the height, m, yzw its slope in the body's frame
fn swell_at(bi: u32, face: u32, gp: vec2f, up: vec3f, foot: f32) -> vec4f {
    if (g.swell.z != f32(bi)) { return vec4f(0.0); }
    let high = sea_field(bi, face, gp).x / 10.2 * g.swell.x;
    if (high <= 0.0) { return vec4f(0.0); }
    var trains = SWELL;
    var h = 0.0;
    var slope = vec3f(0.0);
    let grav = g.waves[bi].x;
    for (var n = 0u; n < 4u; n++) {
        let w = trains[n];
        let k = 6.2831853 / w.y;
        let om = round(sqrt(grav * k) * (3600.0 / 6.2831853)) * (6.2831853 / 3600.0);
        let way = vec3f(cos(w.x), sin(w.x), 0.0);
        let ph = k * g.swell.y * dot(up, way) - om * g.swell.w + w.w;
        let a = w.z * (1.0 - smoothstep(0.2 * w.y, 0.5 * w.y, foot));
        h += a * cos(ph);
        slope -= a * k * sin(ph) * way;
    }
    return vec4f(h, slope - up * dot(slope, up)) * high;
}
// how far the lakes stand risen in valley `k` (from 1; 0 none) in direction `up`, m (engine floods.rs `Valley::share`, `SLOPE_M`)
fn flood_at(k: u32, up: vec3f) -> f32 {
    if (k == 0u || 2u * k > FLOODS) { return 0.0; }
    let a = g.floods[2u * k - 2u];
    let b = g.floods[2u * k - 1u];
    let far = min(distance(up, a.xyz), distance(up, b.xyz)) * g.swell.y;
    return a.w * smoothstep(b.w, b.w + 130.0, far);
}

// the wind sea at face point gp (columns) of body bi at time t, sampled `foot` metres apart (a pixel, or a mesh's
// vertices; 0: every band), its surface at `layer`:
// x its height (m), yz its slope along +i and +j (m a m)
fn sea_wave(bi: u32, face: u32, gp: vec2f, layer: f32, t: f32, foot: f32) -> vec3f {
    let f = sea_field(bi, face, gp);
    if (f.x <= 0.0 || g.swell.z == f32(bi)) { return vec3f(0.0); }
    let b = g.bodies[bi];
    // a column's width at the surface, m
    let colw = b.r0 * exp(layer * b.lnq) * b.theta;
    let x = gp * colw;
    var w2 = 0.0;
    var out = vec3f(0.0);
    // (the body's deep-water gravity, once: the loop's counter is the band, not the body)
    let grav = g.waves[bi].x;
    for (var band = 0u; band < WAVE_BANDS; band++) {
        let lam = 4.0 * f32(1u << band);
        let oct = log2(lam / f.y);
        let wb = exp(-oct * oct);
        let k = 6.2831853 / lam;
        // whole turns an hour, so the clock's hourly wrap (frame.rs) leaves no jump
        let om = round(sqrt(grav * k) * (3600.0 / 6.2831853)) * (6.2831853 / 3600.0);
        // shortcut: the stored water's tops (foot 1) and the chunks' sea (foot their spacing) fade different bands, so
        // their edge can step a little where they meet; give both the chunk spacing's fade when it shows
        let fade = select(1.0 - smoothstep(0.1 * lam, 0.5 * lam, foot), 1.0, foot <= 0.0);
        for (var di = 0u; di < WAVE_DIRS; di++) {
            let th = (f32(di) + 0.37 * f32(band)) * (6.2831853 / f32(WAVE_DIRS));
            let u = vec2f(cos(th), sin(th));
            let cd = max(dot(u, f.zw), 0.0);
            let wgt = wb * cd * cd;
            w2 += wgt * wgt;
            let ph = k * dot(u, x) - om * t + hash1(band * 7u + di) * 6.2831853;
            out += wgt * fade * vec3f(cos(ph), -k * u.x * sin(ph), -k * u.y * sin(ph));
        }
    }
    if (w2 <= 0.0) { return vec3f(0.0); }
    // the components' variance sum(a^2) / 2 is (Hs / 4)^2
    // shortcut: the longest band is 32 m, so a sea higher than its steepness allows (about 1.6 m) is drawn at that,
    // not as spikes; add longer bands when the air's storms raise such seas
    let hs = min(f.x, 2.0 * WAVE_STEEP * 4.0 * f32(1u << (WAVE_BANDS - 1u)));
    return out * (hs * 0.25 * sqrt(2.0 / w2));
}

fn hash1(n: u32) -> f32 {
    var h = n * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return f32((h >> 22u) ^ h) / 4294967295.0;
}

fn wout(bi: u32, up: vec3f, layer: f32, normal: vec3f, side: u32) -> WOut {
    let b = g.bodies[bi];
    let rel = brot(b, (up * (b.r0 * exp(layer * b.lnq)) - b.cam_hi) - b.cam_lo);
    var o: WOut;
    o.clip = g.view_proj * vec4f(rel, 1.0);
    o.rel = rel;
    o.normal = brot(b, normal);
    o.side = side;
    o.body = bi;
    o.flow = vec4f(0.0);
    o.gflow = vec2f(0.0);
    o.grid = vec3f(0.0);
    o.face = 0u;
    return o;
}

// A sea quad is drawn as SEA_SUB x SEA_SUB pieces: one flat chord sags under the sphere (0.25 m for a 90 m
// quad), and where a neighbour's corner meets its edge mid-way that sag opened a seam onto the seabed. In
// pieces the sag is SEA_SUB^2 times smaller (4 mm). Each piece is an instance: chunk * SEA_SUB^2 + piece
// (main.rs SEA_SUB is the same). Far off, where neither a wave nor the sag shows, coarser: the instance is
// chunk * SEA_STRIDE + local, local 0..63 the near grid (every quad in all SEA_SUB^2), else a far grid of n a side
// sized for the chunk's largest sea quad, `big` cells (gpu.rs sea_grid), in which a quad takes only as many pieces as
// its own size needs, the rest dropped before any work. At level 0 a piece is one column (the engine merges no more
// than SEA_SUB a side there, `merge_cap`), so neighbours of any size have their corners in the same places and no crack
// opens between them (bug 2026-12-12_09-07-42).
const SEA_SUB: u32 = 8u;
const SEA_STRIDE: u32 = 2048u;
// liquid methane's colour (data/fluids.toml has the same)
const METHANE: vec3f = vec3f(0.16, 0.10, 0.05);

@vertex
fn vs_sea(@builtin(vertex_index) vi: u32, @builtin(instance_index) inst: u32) -> WOut {
    // (indexed over `quad_index`, as the land: four corners a quad)
    let q = quads[vi / 4u];
    let k = corner_k(vi, false);
    let ii = inst / SEA_STRIDE;
    let local = inst % SEA_STRIDE;
    var n = SEA_SUB;
    var piece = local;
    var big = 32u;
    let far = local >= 64u;
    if (far) {
        let grid = (local - 64u) / 64u;
        piece = (local - 64u) % 64u;
        n = 1u << (grid % 4u);
        big = 1u << (grid / 4u);
    }
    let lo = q.x;
    let kind = (lo >> 28u) & 7u;
    // (the heights of the river's column before it)
    if (kind == 7u) { var o: WOut; o.clip = vec4f(0.0, 0.0, -1.0, 1.0); return o; }
    let p = vec2f(f32(lo & 63u), f32((lo >> 6u) & 63u));
    let wi = ((lo >> 18u) & 31u) + 1u;
    let hi = ((lo >> 23u) & 31u) + 1u;
    let w = f32(wi);
    let h = f32(hi);
    // far: this quad's share of the chunk's grid, its size against the largest, in a power of two
    var nq = n;
    if (far) {
        let need = (max(wi, hi) * n + big - 1u) / big;
        nq = 1u;
        while (nq < need) { nq *= 2u; }
    }
    let px_ = piece % n;
    let py_ = piece / n;
    let c = chunks[ii];
    let level = (c.info >> 3u) & 31u;
    var pieces = vec2u(nq);
    if (level == 0u && !far) { pieces = vec2u(wi, hi); }
    if (px_ >= pieces.x || py_ >= pieces.y) { var o: WOut; o.clip = vec4f(0.0, 0.0, -1.0, 1.0); return o; }
    let sub = vec2f(f32(px_), f32(py_));
    var cu = array<f32, 6>(0., 1., 1., 0., 1., 0.);
    var cv = array<f32, 6>(0., 0., 1., 0., 1., 1.);
    let b = g.bodies[(c.info >> 8u) & 255u];
    // the liquid metal sea's quads (kind 6, world/water.rs metal_quads) are laid as a lake's
    // (with bit 31 set the lava a melt left, world/water.rs lava_quads)
    let metal = kind == 6u;
    let river = kind == 5u || metal;
    // (a column's corners between whole cells, to the bit as its neighbour has them)
    var at = (sub + vec2f(cu[k], cv[k])) * select(vec2f(w, h) / f32(nq), vec2f(1.0), level == 0u && !far);
    if (river && w * h == 1.0) {
        // a river's column is small: one piece draws it, the others are empty
        if (piece != 0u) { var o: WOut; o.clip = vec4f(0.0, 0.0, -1.0, 1.0); return o; }
        at = vec2f(cu[k], cv[k]);
    }
    let s = f32(1u << level);
    // how far apart the surface is sampled for its waves, m
    let apart = select(max(w, h) * s / f32(nq), 1.0, level == 0u);
    let gp = vec2f(c.base.xy) + (p + at) * s;
    let f = frame_at(c.info & 7u, b, gp.x, gp.y);
    let bi = (c.info >> 8u) & 255u;
    if (river) {
        // its level over the chunk's base in 1/4096 cell (engine world/water.rs `river_quads`, FINE), or a sloped
        // column's at this corner, from the quad after it
        let sloped = !metal && (lo >> 31u) == 1u;
        // (water in a cave, world/water.rs `CAVE`: no wind blows on it)
        // (a level under the chunk's base is negative: its two top bits are set)
        let cave = !metal && !sloped && (q.y >> 30u) == 1u;
        var fine = select(q.y, q.y & 0x3fffffffu, cave);
        let corner = u32(cu[k]) + 2u * u32(cv[k]);
        if (sloped) {
            let hs = quads[vi / 4u + 1u];
            let two = select(hs.y, hs.x, corner >= 2u);
            fine = (two >> (14u * (corner & 1u))) & 0x3fffu;
            fine += (((lo >> 12u) & 63u) * 4096u) - 8192u;
        }
        var layer = f32(c.base.z) + f32(bitcast<i32>(fine)) / 4096.0 * s;
        if (!metal && !cave) {
            // the wind sea's height (ADR 0255), in layers at its surface; a river's too, which runs into the lake
            layer += sea_wave(bi, c.info & 7u, gp, layer, g.water.x, apart).x / (b.r0 * exp(layer * b.lnq) * b.lnq);
        }
        var o = wout(bi, f.up, layer, f.up, select(0u, select(2u, 6u, (lo >> 31u) == 1u), metal));
        if (metal) { o.flow = vec4f(LAVA_LIGHT, 0.0); }
        if (cave) { o.side |= 128u; }
        o.grid = vec3f(gp, layer);
        o.face = c.info & 7u;
        if (sloped) {
            // the flow at the corner (a byte: 4 bits signed along i, then j, in 3/7 m/s), shared with the columns round
            // it, and the surface's tilt there, which its speed was made of (`river_corner`)
            let v = unpack4x8snorm(((q.y & 0x0f0f0f0fu) << 4u)) * (127.0 / 16.0 * 3.0 / 7.0);
            let u = unpack4x8snorm(q.y & 0xf0f0f0f0u) * (127.0 / 16.0 * 3.0 / 7.0);
            o.gflow = vec2f(v[corner], u[corner]);
            let speed = length(o.gflow);
            if (speed > 0.0) {
                let g2 = select((speed - 0.5) / 30.0, speed / 60.0, speed < 1.0);
                o.normal = brot(b, normalize(f.up + (f.s * o.gflow.x + f.t * o.gflow.y) * (g2 / speed * b.lnq / b.theta)));
            }
            // (the old look's ripples run by one flow a column)
            let mean = vec2f(dot(v, vec4f(0.25)), dot(u, vec4f(0.25)));
            o.flow = vec4f(brot(b, f.s * mean.x + f.t * mean.y), dot(gp, mean / max(length(mean), 1e-6)));
            // its flow changes from place to place, as stored water's (16); it churns as a river (64)
            o.side |= 80u;
        }
        return o;
    }
    if (kind == 4u && (lo >> 31u) == 1u) {
        // a lake of another fluid than water (world/water.rs lake_quads: `lake_word`), its level over the chunk's base in 1/4096 cell, with its
        // slow waves, and risen where a valley floods; the ground between two floods has none
        let flood = flood_at((q.y >> 24u) & 63u, f.up);
        if (flood <= 0.0 && ((q.y >> 30u) & 1u) == 1u) { var o: WOut; o.clip = vec4f(0.0, 0.0, -1.0, 1.0); return o; }
        var lake = f32(c.base.z) + f32(bitcast<i32>(q.y << 8u) >> 8u) / 4096.0 * s;
        let wave = swell_at(bi, c.info & 7u, gp, f.up, apart);
        lake += (wave.x + flood) / (b.r0 * exp(lake * b.lnq) * b.lnq);
        var o = wout(bi, f.up, lake, normalize(f.up - wave.yzw), 136u);
        o.flow = vec4f(METHANE, 0.0);
        o.grid = vec3f(gp, lake);
        o.face = c.info & 7u;
        return o;
    }
    // a far coarse cell that holds the sea level but is solid: the water lies a layer over its top, or the
    // top face hides it
    var layer = b.sea;
    if (q.y == 1u) {
        layer = max(layer, f32(c.base.z + (i32((lo >> 12u) & 63u) << level)) + 1.0);
    }
    // the wind sea's height (ADR 0255), in layers at the sea (a layer is r lnq thick)
    // (bands finer than the pieces' spacing left out: they would alias)
    layer += sea_wave(bi, c.info & 7u, gp, layer, g.water.x, apart).x / (b.r0 * exp(layer * b.lnq) * b.lnq);
    var o = wout(bi, f.up, layer, f.up, 0u);
    o.grid = vec3f(gp, layer);
    o.face = c.info & 7u;
    return o;
}

// the depth of the fluids nothing shows through (every one but water), before `vs_water` shades them: a lava pool's
// hidden sheets were each shaded with their own shadow ray (a strike's pool: 25 ms of the screen pass)
@vertex
fn vs_opaque(@builtin(vertex_index) vi: u32) -> @builtin(position) @invariant vec4f {
    if (wq[vi / 6u].info >> 10u == 0u) { return vec4f(2.0, 2.0, 2.0, 1.0); }
    return water_vert(vi).clip;
}
@fragment
fn fs_opaque() -> @location(0) vec4f { return vec4f(0.0); }

@vertex
fn vs_water(@builtin(vertex_index) vi: u32) -> WOut { return water_vert(vi); }
fn water_vert(vi: u32) -> WOut {
    let q = wq[vi / 6u];
    var tri = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    let c = tri[vi % 6u];
    let hh = mix(q.prev, q.cur, clamp((g.sun.w - q.t0) / MOVE_S, 0.0, 1.0));
    let face = q.info & 7u;
    // (the body's high 4 bits in j's top byte, water.rs `col_j`)
    let bi = ((q.info >> 3u) & 15u) | ((u32(q.j) >> 24u) << 4u);
    let qj = f32(u32(q.j) & 0xffffffu);
    // the part of its column it covers (water.rs `WQuad`), in i's top byte
    let part = (u32(q.i) >> 24u) & 7u;
    let qi = f32(u32(q.i) & 0xffffffu);
    let b = g.bodies[bi];
    let kind = (q.info >> 7u) & 7u;
    var du = 0.0;
    var dv = 0.0;
    var z = 0.0;
    // a far tile's coarse cell (water.rs `FAR`): a flat top FAR_CELL columns a side
    let top = kind == 0u || kind == 5u;
    let wide = select(1.0, 4.0, kind == 5u);
    if (top) {
        var cu = array<f32, 4>(0., 1., 1., 0.);
        var cv = array<f32, 4>(0., 0., 1., 1.);
        du = cu[c] * wide;
        dv = cv[c] * wide;
        if (part != 0u) {
            du = (du + f32((part - 1u) & 1u)) * 0.5;
            dv = (dv + f32((part - 1u) >> 1u)) * 0.5;
        }
        z = hh[c];
        if (kind == 0u) {
            // the wind sea over the stored water near the players (ADR 0255), as `vs_sea` lays it; a point inside a
            // column takes the mean of the corners round it, as the whole quad beside it is drawn there
            let lo = vec2f(qi, qj) + floor(vec2f(du, dv));
            let hi = vec2f(qi, qj) + ceil(vec2f(du, dv));
            var wv = sea_wave(bi, face, lo, z, g.water.x, 1.0).x;
            if (any(lo != hi)) {
                wv = 0.5 * (wv + sea_wave(bi, face, hi, z, g.water.x, 1.0).x);
                if (all(lo != hi)) {
                    wv = 0.5 * wv + 0.25 * (sea_wave(bi, face, vec2f(lo.x, hi.y), z, g.water.x, 1.0).x + sea_wave(bi, face, vec2f(hi.x, lo.y), z, g.water.x, 1.0).x);
                }
            }
            // (or a world of lakes' slow waves)
            if (g.swell.z == f32(bi)) { wv = swell_at(bi, face, vec2f(qi + du, qj + dv), frame_at(face, b, qi + du, qj + dv).up, 1.0).x; }
            z += wv / (b.r0 * exp(z * b.lnq) * b.lnq);
        }
    } else {
        // the edge's two ends A and B; corners 0 A low, 1 B low, 2 B high, 3 A high
        var au = array<f32, 4>(0., 1., 0., 0.);
        var av = array<f32, 4>(0., 0., 0., 1.);
        var bu = array<f32, 4>(0., 1., 1., 1.);
        var bv = array<f32, 4>(1., 1., 0., 1.);
        let e = kind - 1u;
        let at_b = c == 1u || c == 2u;
        let along = (f32(part - 1u) + f32(at_b)) * 0.5;
        du = mix(au[e], bu[e], along);
        dv = mix(av[e], bv[e], along);
        var zs = array<f32, 4>(hh.z, hh.w, hh.y, hh.x);
        z = zs[c];
        if (c < 2u) {
            // a fall leaps clear of the rock it falls past, farther the deeper it falls
            let out = min(0.15 * max(select(hh.x, hh.y, at_b) - z, 0.0), 0.35);
            let turn = unpack2x16snorm(q.slope[c]) * 4.0; // (round a corner: along the next side's way out too)
            du += out * (f32(kind == 2u) - f32(kind == 1u) + turn.x);
            dv += out * (f32(kind == 4u) - f32(kind == 3u) + turn.y);
        }
    }
    let f = frame_at(face, b, qi + du, qj + dv);
    var normal = f.up;
    if (top) {
        // the surface's own slope at the corner: a layer is r * lnq high, a column r * theta wide
        let sl = unpack2x16snorm(q.slope[c]) * 4.0;
        normal = normalize(f.up - (f.s * sl.x + f.t * sl.y) * (b.lnq / b.theta));
    } else if (kind <= 2u) {
        normal = f.si * select(-1.0, 1.0, kind == 2u);
    } else {
        normal = f.sj * select(-1.0, 1.0, kind == 4u);
    }
    // a glowing fluid (lava, water.rs `glow`): drawn as the metal sea is, in its own light (side bits 2 and 4); another
    // fluid than water in its own colour (oil: info bit 31, side bit 8, `tinted`)
    let glow = q.info >> 10u;
    let tint = (glow >> 21u) != 0u;
    // (a tinted fluid a rainbow film spreads on says so in the last bit of its blue, water.rs `look`)
    let clear = tint && ((glow >> 14u) & 1u) == 0u;
    var o = wout(bi, f.up, z, normal, u32(!top) | select(select(0u, 6u, glow != 0u), select(8u, 136u, clear), tint));
    o.flow = vec4f(vec3f(f32(glow & 127u), f32((glow >> 7u) & 127u), f32((glow >> 14u) & 127u)) * select(4.0 / 127.0, 1.0 / 127.0, tint), 0.0);
    o.grid = vec3f(qi + du, qj + dv, z);
    o.face = face;
    if (top && glow == 0u) {
        o.gflow = unpack2x16snorm(q.flow[c]) * 4.0;
        o.side |= 16u;
    }
    // in under a roof (water.rs `ROOFED`), with ray tracing off: as a cave's own water (`sky_over` asks the rays else)
    if (glow == 0u && (u32(q.i) & 0x08000000u) != 0u && (g.opt.x & 64u) != 0u) { o.side |= 128u; }
    if (!top && q.flow[0] == 0u) { o.side |= 32u; }
    return o;
}

// ---- the water's look (ADR 0071) ----
// Clear and traced, on the blocks' pixel grid. The bed shows through, fading to blue by the length of the
// way through the water (one ray down the view); the sky, Sol, Luna and the near terrain are in it with a
// Fresnel term (one ray along the reflection); ripples of three octaves, flat over each 1/16 m texel, run with
// the sky's clock and along a river's flow and calm with distance, so from orbit the sea is one blue with
// the sun's glint; foam where the water thins to the shore and down falls. The
// settings' Water row: off draws the old sheet (`water_old`), simple shades without rays of its own.

// the colour of the water's own light at noon (post.wgsl has the same, for the fog under water)
const WATER_FOG: vec3f = vec3f(0.015, 0.09, 0.30);
// what the water takes of the light a metre: red first, blue last
// a deep blue that reads as water even a metre deep (the developer, 2026-11-26: darker, more defined)
const WATER_ABSORB: vec3f = vec3f(1.4, 0.6, 0.22);
// the ripples' texels a metre: the blocks' own
const RIPPLE_PX: f32 = 16.0;
// how often a second the ripples, foam and falls step on: they jump like pixel art, not glide (the developer)
const WATER_STEPS: f32 = 4.0;
// how far the way down the view is traced (a ray's cost grows with its length): deeper counts as deep
const WATER_SEE: f32 = 16.0;
// how far off the terrain is traced in it: farther, the far chunks are coarse cells that stand a layer over
// the sea at the coast, and a grazing reflection met them as a dark band along the horizon; the sky is enough there
const WATER_MIRROR: f32 = 250.0;
// and how far a reflected ray goes looking for it: past it the sky (a ray's cost grows with its length)
const WATER_REACH: f32 = 150.0;

fn wnoise(p: vec2f) -> f32 {
    let c = floor(p);
    let f = p - c;
    let u = f * f * (3.0 - 2.0 * f);
    let k = bitcast<vec2u>(vec2i(c));
    let a = mix(hash2(k), hash2(k + vec2u(1u, 0u)), u.x);
    let b = mix(hash2(k + vec2u(0u, 1u)), hash2(k + vec2u(1u, 1u)), u.x);
    return mix(a, b, u.y);
}

// the ripples' height at p (columns of the face), at time t: three octaves drifting apart
fn ripple(p: vec2f, t: f32) -> f32 {
    return wnoise(p * 0.45 + vec2f(0.21, 0.13) * t)
        + 0.5 * wnoise(p * vec2f(1.1, 0.9) + vec2f(-0.17, 0.29) * t + 17.0)
        + 0.25 * wnoise(p * 2.3 + vec2f(0.37, -0.31) * t + 41.0);
}

// the flat normal n0 tilted by the ripples at p (columns of the face) by k, flat over each texel, never turned away
// from the eye v; `run` how far they ran from where p's texel lies (a flow that differs from pixel to pixel would
// smear the texels themselves)
fn rippled(i: WOut, n0: vec3f, v: vec3f, p: vec2f, run: vec2f, t: f32, k: f32) -> vec3f {
    var fsv = array<vec3f, 6>(vec3f(0., 1., 0.), vec3f(0., 0., 1.), vec3f(0., 0., 1.), vec3f(1., 0., 0.), vec3f(1., 0., 0.), vec3f(0., 1., 0.));
    var ftv = array<vec3f, 6>(vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.), vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.));
    let b = g.bodies[i.body];
    let q = 1.0 / RIPPLE_PX;
    let cell = (floor(p * RIPPLE_PX) + 0.5) * q - run;
    let h0 = ripple(cell, t);
    let gr = vec2f(ripple(cell + vec2f(q, 0.0), t) - h0, ripple(cell + vec2f(0.0, q), t) - h0) * RIPPLE_PX;
    var n = normalize(n0 - (brot(b, fsv[i.face]) * gr.x + brot(b, ftv[i.face]) * gr.y) * k);
    if (dot(n, v) < 0.02) { n = normalize(n + n0 * (0.02 - dot(n, v))); }
    return n;
}

// the sky's light `sky` along a reflected ray d with the planet's clouds before it: the map of them round the eye
// (post.wgsl `fs_clouds_mirror`), which is near enough to the water for clouds hundreds of metres up
@group(0) @binding(28) var cl_mirror: texture_2d<f32>;
fn clouds_in(d: vec3f, sky: vec3f) -> vec3f {
    if (g.cloud.y <= 0.0 || g.cloud.w <= 0.0) { return sky; }
    let b = g.bodies[0];
    let q = d * mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz);
    var e = q.xy / (abs(q.x) + abs(q.y) + abs(q.z));
    if (q.z < 0.0) { e = (1.0 - abs(e.yx)) * select(vec2f(-1.0), vec2f(1.0), e >= vec2f(0.0)); }
    let c = textureSampleLevel(cl_mirror, cl_samp, e * 0.5 + 0.5, 0.0);
    return c.rgb + sky * c.a;
}

// what a reflected ray from p sees, lit without rays of its own (the water's pass is the dearest near water,
// and a shadow in a ripple's reflection is not missed): the terrain it hits in the sun as the water has it
// (`day`) and the light from around, else `sky`. `seen` traces the hit's light (a metal's mirror).
fn seen_lit(p: vec3f, d: vec3f, body: u32, day: f32, sun: f32, tmax: f32, sky: vec3f) -> vec3f {
    let bb = g.bodies[body];
    let h = trace(to_body(bb, p), d * mat3x3f(bb.rot0.xyz, bb.rot1.xyz, bb.rot2.xyz), body, tmax, 0u);
    if (h.kind == RAY_QUERY_INTERSECTION_NONE) { return sky; }
    let c = chunks[h.instance_custom_data];
    let q = hit_quad(h.instance_custom_data, h.geometry_index, h.primitive_index);
    let m = quad_id(q.y);
    if (((looks[m].info >> 24u) & 1u) == 1u) { return seen_colour(m, vec3f(0.0)) * f32((looks[m].info >> 30u) + 1u); }
    let b = g.bodies[(c.info >> 8u) & 255u];
    let hp = p + d * h.t;
    let up = normalize(hp - bb.ctr.xyz);
    let sd = normalize(g.sun_pos.xyz - hp);
    // a face's normal from its axis, as `seen` has it; a top's is the up, a bottom's down
    let dir = (q.x >> 28u) & 7u;
    var hn = up;
    if (dir == 5u) { hn = -up; }
    if (dir / 2u != 2u) { hn = normalize(-d - up * dot(-d, up)); }
    // no shadow ray there: the water's own sun stands in, so a pool under a roof mirrors it unlit
    return seen_colour(m, season(b, hp)) * (sun_on(body) * max(dot(hn, sd), 0.0) * sun * day + ambient(day));
}

// the moon's body where a reflected ray from p along d meets its sphere: lit by its phase
fn luna_in(p: vec3f, d: vec3f, body: u32) -> vec3f {
    let mi = u32(g.moon_col.w);
    let m = g.bodies[mi].ctr;
    if (mi == body || m.w <= 0.0) { return vec3f(0.0); }
    let oc = m.xyz - p;
    let tca = dot(oc, d);
    let d2 = dot(oc, oc) - tca * tca;
    if (tca < 0.0 || d2 > m.w * m.w) { return vec3f(0.0); }
    let hit = p + d * (tca - sqrt(m.w * m.w - d2));
    let lit = max(dot(normalize(hit - m.xyz), normalize(g.sun_pos.xyz - hit)), 0.0);
    return vec3f(0.65) * 0.5 * lit * moon_gain(mi) + molten_disc(mi);
}

@fragment
fn fs_water(i: WOut) -> @location(0) vec4f {
    return under_murk(i.rel, water_look(i));
}

// what `c`, blended over the composite, is behind the haze and the closed deck of Titan's or Venus's air (murk.wgsl, which laid them on
// the ground under it already): fainter by what they let through, so what lies there shows in its place.
// shortcut: the deck as its mean, not its billows; no lake is seen through one
fn under_murk(rel: vec3f, c: vec4f) -> vec4f {
    if (g.murk[2].w <= 0.0) { return c; }
    let ctr = g.murk[0].xyz;
    let ground = g.murk[0].w;
    let far = length(rel);
    let eye = length(ctr);
    let at = length(rel - ctr);
    // (another world's water: Terra's was tinted by the nearest such air, Venus's orange, from millions of metres off)
    if (at > ground + g.murk[3].y) { return c; }
    // (metres of the way that lie over the deck's foot, and in the deck)
    let climb = max(eye - at, 0.1);
    let over = far * clamp((eye - ground - g.murk[3].x) / climb, 0.0, 1.0);
    let decked = min(over, far * (g.murk[3].y - g.murk[3].x) / climb);
    let foot = ground + g.murk[4].x;
    let ha = max(min(eye, ground + g.murk[3].x) - foot, 0.0) / g.murk[3].z;
    let hb = max(at - foot, 0.0) / g.murk[3].z;
    let mean = select((exp(-ha) - exp(-hb)) / (hb - ha), exp(-0.5 * (ha + hb)), abs(hb - ha) < 0.02);
    let tr = exp(-g.murk[2].w * mean * (far - over) - 0.05 * decked);
    let glow = g.murk[2].rgb * (0.88 + 0.4 * pow(max(dot(rel / max(far, 0.01), normalize(g.sun_pos.xyz)), 0.0), 3.0));
    return vec4f(c.rgb + water_out(glow, 1.0).rgb * (1.0 - tr), c.a * tr);
}

// the water's surface at a pixel: its normal with the ripples and without, whether it is seen from below, how far its ripples show, and
// their place
struct Surface { n: vec3f, n0: vec3f, below: bool, calm: f32, p: vec2f };
fn surface(i: WOut, foot: f32) -> Surface {
    let b = g.bodies[i.body];
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    let v = normalize(-i.rel);
    var n0 = normalize(i.normal);
    let fall = (i.side & 1u) == 1u;
    // seen from behind: from under the water, or (the camera out of it) the sea past the horizon seen through
    // the nearer sea (water writes no depth), not drawn, else a dark band along the horizon; a fall or a front
    // seen from its dry side is drawn as its face. Before the rays, so what is dropped costs nothing.
    let behind = dot(n0, v) < 0.0;
    if (behind) { n0 = -n0; }
    let below = behind && g.water.y > 0.0;
    if (behind && !fall && !below) { discard; }
    let speed = length(i.gflow);
    // stored water (`vs_water`) and a river (`vs_sea`): its flow changes from place to place (and from tick to tick)
    let stored = (i.side & 16u) != 0u;
    if (!fall && (speed == 0.0 || stored) && (i.side & 128u) == 0u) {
        // the wind sea's slope (ADR 0255), its bands finer than a few pixels left out
        var fsv = array<vec3f, 6>(vec3f(0., 1., 0.), vec3f(0., 0., 1.), vec3f(0., 0., 1.), vec3f(1., 0., 0.), vec3f(1., 0., 0.), vec3f(0., 1., 0.));
        var ftv = array<vec3f, 6>(vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.), vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.));
        let sw = sea_wave(i.body, i.face, i.grid.xy, i.grid.z, g.water.x, foot);
        n0 = normalize(n0 - brot(b, fsv[i.face]) * sw.y - brot(b, ftv[i.face]) * sw.z);
        if (dot(n0, v) < 0.02) { n0 = normalize(n0 + normalize(i.normal) * (0.02 - dot(n0, v))); }
    }
    // the ripples: on the blocks' grid, calm where a pixel spans more than a few of its texels
    let calm = 1.0 - smoothstep(0.04, 0.4, foot);
    // a river's pattern runs with the clock for good; stored water's, whose flow turns and dies, runs 2 s and starts
    // again, two of them half a turn apart, each unseen as it starts (one clock would shear it to shreds)
    let turn = vec2f(fract(t * 0.5), fract(t * 0.5 + 0.5));
    let late = abs(2.0 * turn.x - 1.0);
    let p = i.grid.xy - select(i.gflow * t, vec2f(0.0), stored);
    var n = n0;
    if (!fall && calm > 0.0) {
        let k = (0.07 + 0.05 * min(speed, 3.0)) * calm;
        if (stored && speed > 0.02) {
            n = normalize(mix(rippled(i, n0, v, p, i.gflow * 2.0 * turn.x, t, k), rippled(i, n0, v, p, i.gflow * 2.0 * turn.y, t, k), late));
        } else {
            n = rippled(i, n0, v, p, vec2f(0.0), t, k);
        }
    }
    return Surface(n, n0, below, calm, p);
}

// the light on a cave's water (side bit 128) with ray tracing off, where nothing keeps the sun out of a cave: its lamps' alone
fn roofed(i: WOut, l: Light, n: vec3f) -> Light {
    if ((i.side & 136u) != 128u || (g.opt.x & 64u) == 0u) { return l; }
    return Light(lamps_open(i.rel, n, i.body), 0.0, 0.0);
}
// how much of the sky stands over the water at a pixel: 0 closed in under rock, where it mirrored a blue sky and lay in the
// day's light. A ray straight up, and where that meets a roof four more, one to each side, each leaning by its texel's own
// chance, so the dark comes on texel by texel from the rim inwards and no line shows. Half the sky, as at a wide roof's rim, is
// still the whole of it. All water alike, near by (a river, a lake and stored water lie side by side); a cave's at any
// distance, the rest far off as under the open sky, which saves its rays. A crown's leaves are no roof
// shortcut: with ray tracing off a roof is known over stored water alone (`vs_water`), in whole blocks; a river that was never
// touched still mirrors the sky under one
const ROOF_REACH: f32 = 120.0; // m
fn sky_over(i: WOut, l: Light, foot: f32) -> f32 {
    let cave = (i.side & 128u) != 0u;
    if ((g.opt.x & 64u) != 0u) { return select(1.0, 0.0, cave); }
    let far = smoothstep(0.7 * ROOF_REACH, ROOF_REACH, length(i.rel));
    // (where the sun slants in under a roof, all of it, through the soft edge of its shadow)
    let least = select(max(far, smoothstep(0.0, 0.3, l.sun)), 0.0, cave);
    if (least >= 1.0) { return 1.0; }
    let b = g.bodies[i.body];
    let up = normalize(i.rel - b.ctr.xyz);
    var n = normalize(i.normal);
    if (dot(n, i.rel) > 0.0) { n = -n; }
    let from_ = i.rel + up * 0.02 + n * select(0.0, 0.02, (i.side & 1u) == 1u);
    let s = normalize(cross(up, select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(up.x) > 0.7)));
    let t = cross(up, s);
    // (on half the ripples' texels, coarser far off, where one would be finer than a pixel)
    let px = exp2(floor(log2(clamp(1.0 / foot, 1.0, 2.0 * RIPPLE_PX))));
    let cell = bitcast<vec2u>(vec2i(floor(select(i.grid.xy, vec2f(i.grid.x + i.grid.y, i.grid.z), (i.side & 1u) == 1u) * px)));
    let turn = hash2(cell);
    let lean = hash2(cell + vec2u(17u, 31u));
    // (the first straight up; one call for all five: each is a ray walk to compile)
    var seen_ = 0.0;
    for (var k = 0u; k < 5u; k++) {
        // (by the share of the sky's light that comes from each height: the sine's square, even; one ray in each quarter of it,
        // those next to each other in height on opposite sides)
        let u = select((f32(k - 1u) + lean) * 0.25, 0.0, k == 0u);
        let a = 1.5708 * (turn + f32(((k - 1u) * 5u / 2u) & 3u));
        if (sky_seen(from_, up * sqrt(1.0 - u) + (s * cos(a) + t * sin(a)) * sqrt(u), i.body)) { seen_ += select(0.5, 1.0, k == 0u); }
        if (seen_ >= 1.0) { return 1.0; }
    }
    return mix(seen_, 1.0, least);
}
fn sky_seen(p: vec3f, d: vec3f, body: u32) -> bool {
    let b = g.bodies[body];
    let h = trace(to_body(b, p), d * mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz), body, 256.0, 0u);
    return h.kind == RAY_QUERY_INTERSECTION_NONE || looks[quad_id(hit_quad(h.instance_custom_data, h.geometry_index, h.primitive_index).y)].through > 0.0;
}

// whether a fast river breaks on something within `reach` m: a bank to either side of its run or a rock upstream, by up to three
// short rays just under the surface
const BREAK_REACH: f32 = 1.3; // m
fn breaks(i: WOut, n0: vec3f, reach: f32) -> bool {
    var fsv = array<vec3f, 6>(vec3f(0., 1., 0.), vec3f(0., 0., 1.), vec3f(0., 0., 1.), vec3f(1., 0., 0.), vec3f(1., 0., 0.), vec3f(0., 1., 0.));
    var ftv = array<vec3f, 6>(vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.), vec3f(0., 0., 1.), vec3f(0., 1., 0.), vec3f(1., 0., 0.));
    let b = g.bodies[i.body];
    let m = mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz);
    let run = brot(b, fsv[i.face]) * i.gflow.x + brot(b, ftv[i.face]) * i.gflow.y;
    let along = normalize(run - n0 * dot(run, n0));
    let side = cross(n0, along);
    let from_ = to_body(b, i.rel - n0 * 0.06);
    for (var k = 0; k < 3; k++) {
        let d = select(select(-along, -side, k == 1), side, k == 0);
        if (trace(from_, d * m, i.body, reach, 0u).kind != RAY_QUERY_INTERSECTION_NONE) { return true; }
    }
    return false;
}

fn water_look(i: WOut) -> vec4f {
    // a pixel's footprint on the water in metres, before any branch (derivatives need uniform control flow)
    let foot = max(length(fwidth(i.grid.xy)) * g.jit.z, 1e-4);
    let molten = (i.side & 4u) != 0u;
    if (molten) {
        // (the sea past the horizon, as below)
        if ((i.side & 1u) == 0u && dot(i.normal, i.rel) > 0.0 && dot(i.rel, i.rel) > 1e4) { discard; }
        if ((i.side & 1u) == 1u) { return lava_fall(i); }
    }
    if (!molten && (i.side & 2u) != 0u) { return metal_sea(i); }
    let mode = (g.opt.x >> 4u) & 3u;
    // each kind's own surface, then one light for them all: a call of `light` is eight ray walks to compile, and with four of them
    // the sea took a cold start 104 s
    let oily = !molten && (i.side & 8u) != 0u;
    let plain = !molten && !oily && mode >= 2u;
    var s: Surface;
    if (molten) { s.n = normalize(i.normal); }
    else if (oily) { s.n = tinted_n(i, foot); }
    else if (plain) { s.n = water_old_n(i); }
    else { s = surface(i, foot); }
    lamp_one = !molten && !oily && !plain && (g.opt.x & 1048576u) != 0u;
    let l = roofed(i, light(i.rel, s.n, i.body), s.n);
    lamp_one = false;
    if (molten) { return lava(i, foot, l); }
    if (oily) { return tinted(i, foot, s.n, l); }
    let open = sky_over(i, l, foot);
    if (plain) { return water_old(i, s.n, Light(l.l, l.sun, l.day * open), open); }
    let day = l.day * open;
    let b = g.bodies[i.body];
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    let q = 1.0 / RIPPLE_PX;
    let v = normalize(-i.rel);
    let dist = length(i.rel);
    let fall = (i.side & 1u) == 1u;
    let speed = length(i.gflow);
    let stored = (i.side & 16u) != 0u;
    let n = s.n;
    let n0 = s.n0;
    let below = s.below;
    let calm = s.calm;
    let p = s.p;
    let cosv = clamp(dot(n, v), 0.0, 1.0);
    let fres = 0.04 + 0.96 * pow(1.0 - cosv, 5.0); // a sheen even looking straight down: the surface shows
    // the water's own light, scattered back from inside it (a little of it under a roof too: black, it read as a hole)
    let inside = WATER_FOG * (l.l * 0.8 + ambient(day) * 2.0) + vec3f(0.012, 0.03, 0.035) * (1.0 - open);
    // texel noise for the foam, steady for a moment, then the next
    let grain = hash2(bitcast<vec2u>(vec2i(floor(p * RIPPLE_PX))) + vec2u(u32(t * 3.0) * 7u, 0u));
    if (below) {
        // from under it: the sky through a window overhead, the deep mirrored around it
        let window = smoothstep(0.6, 0.7, cosv);
        var col = mix(WATER_FOG * g.water.z, sky_colour(-v) * 0.8 * open, window);
        col = mix(col, WATER_FOG * g.water.z, 1.0 - exp(-dist * max(g.water.y, 0.02)));
        return water_out(col, mix(1.0, 0.4, window));
    }
    // the reflection: the terrain traced, else the sky; kept above the flat surface
    var r = reflect(-v, n);
    let rn = dot(r, n0);
    if (rn < 0.01) { r = normalize(r + n0 * (0.01 - rn)); }
    let sky = sky_colour(r);
    var refl = sky;
    // (only where the mirror shows, and not from out of the air: there a sea is a few pixels a wave)
    if (i.body == 0u && fres > 0.1 && g.stars[0].w > 0.5) { refl = clouds_in(r, refl); }
    // (a traced ray that leaves a cave by its mouth meets the whole sky, so it goes farther there; without one, a cave's water has none)
    let out = refl;
    // (what stands round it is not looked at: a faint grey-green, and more where lamps light the water, so it is no black hole)
    refl = refl * open + (vec3f(0.035, 0.05, 0.05) + l.l * 0.4) * (1.0 - open);
    // (low: a third as far, and what is within 48 m)
    let low = (g.opt.x & 32768u) != 0u;
    let mirror = select(WATER_MIRROR, WATER_MIRROR / 3.0, low);
    if (mode == 0u && (g.opt.x & 2u) == 0u && dist < mirror && fres > 0.08) {
        // only where it shows: looking down the water mirrors 2 to 8 %, and there the sky's colour does (the
        // ray was half the pass's cost on a lake); faded in from there and into the sky's over the last fifth
        // of its reach, so no line shows where the tracing starts or ends
        let traced = seen_lit(ray_origin(i.rel, n0), r, i.body, day, l.sun, select(select(WATER_REACH, 48.0, low), 256.0, open < 0.5), out);
        refl = mix(traced, refl, max(smoothstep(0.8 * mirror, mirror, dist), 1.0 - smoothstep(0.08, 0.16, fres)));
    }
    refl += luna_in(i.rel, r, i.body) * open;
    // the way through the water to what is under it: traced, or guessed as 3 m deep
    let cos0 = max(dot(n0, v), 0.05);
    var len = 3.0 / cos0;
    var foam = 0.0;
    if (fall) {
        // a fall or a front: water, with thin white streaks a texel wide running down it. A churned white wall
        // (35 % white everywhere, streaks 0.2 m wide) read as a pale fence across a river where it stepped down
        // (bug 2026-11-29_15-22-48) and as pale walls round water heaped on a beach (15-12-19)
        let fp = vec2f(i.grid.x + i.grid.y, i.grid.z + t * 2.5);
        let fc = floor(fp * RIPPLE_PX) * q;
        // (none on the low front of water that ends on the ground: vs_water's bit 32)
        foam = select(0.35 * step(0.68, wnoise(fc * vec2f(RIPPLE_PX, 4.0))), 0.0, (i.side & 32u) != 0u);
        len = 1.0;
    } else if (mode == 0u) {
        let m = mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz);
        // along the ray bent by the rippled surface (water's index 1.33): the depth, and so the bed's tint,
        // wobbles with the ripples as a refraction would (the bed itself is drawn before and blended under)
        let rd = refract(-v, n, 0.75);
        let h = trace(to_body(b, i.rel - v * 0.01), rd * m, i.body, WATER_SEE, 0u);
        len = select(WATER_SEE, h.t + 0.01, h.kind != RAY_QUERY_INTERSECTION_NONE);
        // far off the coarse terrain meets the ray at the surface (shelves from 400 m showed as dry grey rock):
        // there, where the ripples have calmed too, at least the simple mode's guessed 3 m
        len = mix(len, max(len, 3.0 / cos0), smoothstep(150.0, 300.0, dist));
        // the shore: surf where the water is thinnest over what the view meets (its depth there is the way
        // through times the cosine), in a band that laps in and out, broken into texels: dense where it is
        // thinnest, a few flecks over half a metre. (Four short rays across the surface to the banks were
        // tried first: a beach shelves in whole steps, and within a metre they met no bank.)
        let lap = 0.2 + 0.15 * sin(t * 1.3 + (i.grid.x + i.grid.y) * 0.7);
        // and where the way itself is short: the view meets the bank's wall just under the surface
        let thin = min(len * max(dot(-rd, n0), 0.05), 0.5 * len); // the bent ray's depth, as the view's was
        // Only where the view meets a wall (a bank, a step of the beach), never a floor: a sheet thinner than the
        // band over flat ground foamed white all over (bug 2026-11-29_15-12-19)
        let bank = h.kind != RAY_QUERY_INTERSECTION_NONE && ((hit_quad(h.instance_custom_data, h.geometry_index, h.primitive_index).x >> 28u) & 7u) / 2u < 2u;
        foam = select(0.0, 1.0, bank && abs(thin - lap) < 0.03 + 0.06 * grain && grain > 0.25) * (1.0 - smoothstep(0.1, 0.3, foot));
    }
    // rapids churn white in texels where they break, along the banks and behind a rock, with patches of flecks between; a poured bucket's
    // run down a slope only flecks. (White from bank to bank read as snow, not as water)
    let fast = smoothstep(1.5, 3.0, speed);
    if (fast > 0.0) {
        let churn = 0.2 * smoothstep(0.6, 0.85, wnoise(p * 0.7 + 0.25 * t));
        foam = max(foam, select(0.0, 1.0, grain < churn * fast));
        // the nearer the bank the more texels: each asks only as far as it would still be white, and those white already not at all
        let most = 0.75 * fast * (1.0 - smoothstep(80.0, 120.0, dist));
        if (mode == 0u && !fall && stored && (i.side & 64u) != 0u && foam < 1.0 && grain < most) {
            foam = select(foam, 1.0, breaks(i, n0, BREAK_REACH * (1.0 - grain / most)));
        }
    }
    // at least 2.5 m's tint: a shallow sheet over sand reads as water, not a wet floor (the developer, 2026-11-26)
    let tr = exp(-WATER_ABSORB * max(len, 2.5));
    let tm = dot(tr, vec3f(0.25, 0.45, 0.3));
    // blended over the terrain already drawn (the bed): what is left of it shows; the rest is the water
    var a = 1.0 - (1.0 - fres) * tm;
    var col = refl * fres + inside * (1.0 - tr) * (1.0 - fres);
    // the sun's glint where it reaches: sharp on the ripples near, a wide sheen far off where they are too
    // small to see. By the half vector on the surface's normal (Blinn), not a cone about the mirrored ray: a cone
    // drew a round blob with a sharp disc in it on a far calm sea, where the real glitter is a path drawn out
    // towards the eye under a low sun (bug 2026-11-26_14-52-46); 4x the exponent is the same lobe head on
    let sd = normalize(g.sun_pos.xyz - i.rel);
    let e = 4.0 * mix(60.0, 900.0, calm);
    col += g.sun_col.rgb * l.sun * pow(max(dot(n, normalize(v + sd)), 0.0), e) * mix(0.6, 2.0, calm);
    col /= max(a, 1e-3);
    let white = vec3f(0.85, 0.92, 1.0) * (l.l + ambient(day) * 1.3);
    col = mix(col, white, foam);
    a = mix(a, 1.0, foam * 0.9);
    return water_out(col, a);
}

// the liquid metal sea (draft the metal sea): its own white-hot light, opaque and calm, no sun nor shadow on it;
// large slow convection cells a little darker drift over it
const METAL_GLOW: vec3f = vec3f(4.0, 2.6, 0.9);
fn metal_sea(i: WOut) -> vec4f {
    let t = g.water.x * 0.04;
    let p = i.grid.xy / 7.0;
    let m = 0.6 * wnoise(p + vec2f(t, -0.7 * t)) + 0.4 * wnoise(p * 2.3 + vec2f(-0.6 * t, t) + 17.0);
    // (the shoulder rolls 4.0 and 2.6 both to white: the cells must fall to about a third to show at all)
    return water_out(METAL_GLOW * mix(0.3, 1.0, smoothstep(0.2, 0.7, m)), 1.0);
}

// lava (side bit 4, its row's light in `flow`, `vs_water`): a dark crust of plates, lit by the sun as rock is,
// broken by cracks that glow in the row's light, wider and brighter where a slow swell of heat runs under it; the
// plates drift and the swell wanders, a step at a time on the blocks' texels. A fall or a front runs molten down.
// shortcut: the plate size, drift and crust are lava's own constants here, not columns of its fluids.toml row
// (that schema is the engine's); move them there when a second glowing fluid wants other numbers.
// (data/fluids.toml's `light`, for the lava generation lays; the stored lava's comes with its quads)
const LAVA_LIGHT: vec3f = vec3f(2.2, 0.6, 0.08);
const LAVA_PLATE: f32 = 1.7; // a plate's width, m
const LAVA_DRIFT: vec2f = vec2f(0.035, 0.02); // the crust's drift, columns a second
const LAVA_CRUST: vec3f = vec3f(0.05, 0.043, 0.04); // basalt's colour, a little warm

// (F1, F2) of a jittered grid at p: the distances to the nearest and second nearest plate centre
fn plates(p: vec2f) -> vec2f {
    let c = floor(p);
    var d = vec2f(9.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let k = c + vec2f(f32(x), f32(y));
            let kb = bitcast<vec2u>(vec2i(k));
            let o = k + vec2f(hash2(kb), hash2(kb + vec2u(91u, 37u))) * 0.8 + 0.1;
            let e = length(p - o);
            if (e < d.x) { d = vec2f(e, d.x); } else if (e < d.y) { d.y = e; }
        }
    }
    return d;
}

fn lava_fall(i: WOut) -> vec4f {
    // running down a step: molten, streaked, the streaks falling a texel a step (lava is slow), on texels as
    // water's falls are
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    let q = 1.0 / RIPPLE_PX;
    let fc = floor(vec2f(i.grid.x + i.grid.y, i.grid.z + t * WATER_STEPS * q) * RIPPLE_PX) * q;
    let s = wnoise(fc * vec2f(3.0, 1.5));
    return water_out(i.flow.xyz * mix(0.7, 1.4, s), 1.0);
}

fn lava(i: WOut, foot: f32, l: Light) -> vec4f {
    let hot = i.flow.xyz;
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    let q = 1.0 / RIPPLE_PX;
    let p = (floor(i.grid.xy * RIPPLE_PX) + 0.5) * q;
    // the swell of heat: slow, larger than a plate
    // (far off a pixel spans many swells: slower ones, a hundred and more metres across, show instead)
    let far = smoothstep(0.04, 0.4, foot);
    let wide = smoothstep(0.3, 0.7, 0.6 * wnoise(p * 0.004 + vec2f(0.0004, -0.0003) * t) + 0.4 * wnoise(p * 0.013 + 5.0));
    let heat = mix(smoothstep(0.25, 0.8, wnoise(p * 0.18 + vec2f(0.013, -0.009) * t)), wide, smoothstep(0.4, 3.0, foot));
    let f = plates((p - LAVA_DRIFT * t) / LAVA_PLATE);
    let edge = (f.y - f.x) * LAVA_PLATE; // metres to the plate's border
    let fine = plates((p - LAVA_DRIFT * t) / (LAVA_PLATE * 0.4) + 7.3);
    let fedge = (fine.y - fine.x) * LAVA_PLATE * 0.4;
    // where the swell runs the plates melt away to open melt; a cool crack (and the fine net) is still a texel
    // across (`edge` grows about twice as fast as the way off the border), else a slanted one breaks into dashes
    let w = mix(0.13, 0.5, heat * heat);
    var crack = 1.0 - smoothstep(w * 0.5, w, edge);
    crack = max(crack, (1.0 - smoothstep(q, 0.1, fedge)) * smoothstep(0.3, 0.7, heat) * 0.6);
    // far off the cracks are finer than a pixel: their mean share at that heat (fitted to the pattern sampled on
    // texels, within 0.03), as one glow over the crust; from the same footprint as the water's ripples calm
    crack = mix(crack, 0.13 + 0.3 * heat * heat + 0.1 * smoothstep(0.3, 0.7, heat), far);
    // the crust: rough rock in the sun, the sky and the lake's own light, glowing dull red from under, most near
    // its cracks
    let grain = mix(0.6 + 0.8 * hash2(bitcast<vec2u>(vec2i(floor((p - LAVA_DRIFT * t) * RIPPLE_PX)))), 1.0, far);
    let crust = LAVA_CRUST * grain * (l.l + ambient(l.day) + hot * 0.6) + hot * (0.02 + 0.1 * exp(-edge * 5.0)) * (0.5 + heat);
    // a crack: the row's light, hotter at its core and where the swell runs
    let core = 1.0 - smoothstep(0.0, w * 0.5, edge);
    // (far: the cores' mean lift over the cracks, about 1.18 at every heat)
    let melt = hot * mix(0.55, 1.1, heat) * mix(1.0 + 0.6 * core, 1.18, far);
    var col = mix(crust, melt, crack);
    // the air before it, as the composite lays it on the ground (post.wgsl): a sea of it reaches the horizon
    let dist = length(i.rel);
    let flat = mix(col, g.sky.rgb, 1.0 - exp(-dist * g.stars[0].w / 2500.0));
    let b0 = g.bodies[0];
    if (i.body == 0u && g.gas2.z > 0.5 && b0.sea >= 0.0) {
        let a = atmo_look(air_l, air_o, cl_samp, -b0.ctr.xyz, i.rel / dist, dist, normalize(g.sun_pos.xyz), g.sun_col.rgb / max(sun_tint(), vec3f(1e-3)) * (g.gas2.z - 1.0), b0.r0 * exp(b0.sea * b0.lnq));
        col = mix(col * a.trans + a.light, flat, g.gas2.w);
    } else {
        col = flat;
    }
    return water_out(col, 1.0);
}

fn water_out(col: vec3f, a: f32) -> vec4f {
    var lit = shoulder(col);
    if (g.opt.y != 1000u) { lit = pow(lit, vec3f(1000.0 / f32(g.opt.y))); }
    return vec4f(lit, clamp(a, 0.0, 1.0));
}

// a fluid in its own colour (oil; `flow.xyz`, side bit 8): opaque and glossy. Long low swells, slower than
// water's (it is thicker); the sky in it by its Fresnel term, tinted where a thin film spreads over it, a sharp glint;
// no rays of its own.
// shortcut: the swell, gloss and film are oil's own numbers here, not columns of its fluids.toml row (that schema
// is the engine's); move them there when a second tinted fluid (sludge) wants other numbers.
fn tinted_n(i: WOut, foot: f32) -> vec3f {
    let v = normalize(-i.rel);
    var n0 = normalize(i.normal);
    if (dot(n0, v) < 0.0) { n0 = -n0; }
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    var n = n0;
    let calm = 1.0 - smoothstep(0.04, 0.4, foot);
    if ((i.side & 1u) == 0u && calm > 0.0) {
        n = rippled(i, n0, v, i.grid.xy * 0.5, vec2f(0.0), t * 0.35, 0.05 * calm);
    }
    return n;
}
fn tinted(i: WOut, foot: f32, n: vec3f, l: Light) -> vec4f {
    let v = normalize(-i.rel);
    var n0 = normalize(i.normal);
    if (dot(n0, v) < 0.0) { n0 = -n0; }
    let t = floor(g.water.x * WATER_STEPS) / WATER_STEPS;
    let calm = 1.0 - smoothstep(0.04, 0.4, foot);
    let cosv = clamp(dot(n, v), 0.0, 1.0);
    // (a refractive index of about 1.47 gives 3.6 % straight on; 6 % for a glossier slick)
    let fres = 0.06 + 0.94 * pow(1.0 - cosv, 5.0);
    var r = reflect(-v, n);
    let rn = dot(r, n0);
    if (rn < 0.01) { r = normalize(r + n0 * (0.01 - rn)); }
    // the film: bands of colour by its thickness (patches that drift) and the angle through it, strongest at a
    // slant, faint looking straight down
    let film_t = wnoise(i.grid.xy * 0.35 + vec2f(0.02, 0.013) * t) * 3.0 + wnoise(i.grid.xy * 1.3 - 0.01 * t + 9.0) * 0.6;
    let hue = film_t + (1.0 - cosv) * 0.9;
    let film = 0.5 + 0.5 * cos(6.2832 * (hue + vec3f(0.0, 0.33, 0.67)));
    // where the film is thin enough to colour: patches, brightest at a slant (exaggerated over its few per cent of
    // the sky, as a slick on a puddle shows its bands from any angle)
    let spot = smoothstep(0.35, 0.75, wnoise(i.grid.xy * 0.22 - vec2f(0.011, 0.007) * t + 31.0));
    // (none on methane, side bit 128)
    let sheen = select(mix(0.08, 0.25, smoothstep(0.2, 0.9, 1.0 - cosv)) * spot * calm, 0.0, (i.side & 128u) != 0u);
    let sky = sky_colour(r) + luna_in(i.rel, r, i.body);
    // (the film takes its share of what the Fresnel term leaves, so the sky's weight stays at or under 1)
    var col = i.flow.xyz * (l.l + ambient(l.day)) * (1.0 - fres) + sky * (fres + film * sheen * (1.0 - fres));
    // the glint: sharp on near swells, a dimmer wide sheen far off, as the water's
    col += g.sun_col.rgb * l.sun * pow(max(dot(r, normalize(g.sun_pos.xyz - i.rel)), 0.0), mix(80.0, 400.0, calm)) * mix(0.6, 2.0, calm);
    return water_out(col, 1.0);
}

// the water before ADR 0071: the settings' Water off
fn water_old_n(i: WOut) -> vec3f {
    let v = normalize(-i.rel);
    var n = normalize(i.normal);
    if (dot(n, v) < 0.0) { n = -n; } // seen from under the surface
    let speed = length(i.flow.xyz);
    if (speed > 0.0) {
        // a river: ripples across it, running downstream at its speed
        let ph = i.flow.w - g.sun.w * speed;
        let a = sin(ph * 3.1) + 0.6 * sin(ph * 7.7 + 1.3) + 0.3 * sin(ph * 17.0 + 4.0);
        n = normalize(n + i.flow.xyz / speed * a * 0.07);
    }
    return n;
}
fn water_old(i: WOut, n: vec3f, l: Light, open: f32) -> vec4f {
    let v = normalize(-i.rel);
    let speed = length(i.flow.xyz);
    let facing = clamp(dot(n, v), 0.0, 1.0); // (past 1 by rounding, a power of what is left is no number)
    let fres = 0.08 + 0.92 * pow(1.0 - facing, 5.0);
    var col = vec3f(0.06, 0.24, 0.36) * (l.l + ambient(l.day) + 0.1 * l.day);
    // the sky in it, and the sun's glint where the sun reaches
    col = mix(col, g.sky.rgb * open + vec3f(0.17, 0.13, 0.01) * l.day, fres * 0.7);
    col += g.sun_col.rgb * 1.5 * l.sun * pow(max(dot(reflect(-g.sun.xyz, n), v), 0.0), 120.0);
    var a = clamp(0.62 + 0.35 * fres, 0.0, 0.96);
    // rapids churn white
    col = mix(col, vec3f(0.85, 0.92, 1.0), 0.3 * smoothstep(1.5, 3.0, speed));
    if ((i.side & 1u) == 1u) {
        // a front or a fall: churned, lighter
        col = mix(col, vec3f(0.85, 0.92, 1.0), 0.25);
        a = max(a, 0.8);
    }
    var lit = shoulder(col);
    if (g.opt.y != 1000u) { lit = pow(lit, vec3f(1000.0 / f32(g.opt.y))); }
    return vec4f(lit, a);
}

