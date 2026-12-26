// The shader, part 6 of 6 (gpu.rs joins them in order): models and still models (clutter).
// ---- models (ADR 0047, crates/client/src/models.rs) ----
// One draw per part of a model, one instance per piece: the part's quads (corner x | y << 6 | z << 12 | dir << 18
// in its voxels; w | h << 6; rgba8) placed by the piece's transform straight into the camera's frame. Lit by
// `light()` where they stand, as the terrain and the effects are; not in the traced scene, so they cast no
// shadow.
// ---- still models (ADR 0068, 0081, 0082: clutter) ----
// A painted box face put in a level-0 chunk's mesh as one quad (`clutter::quad`): the cell x6 y6 z6 and its place
// in the cell u4 v4 in lo, the face's index in `sfaces` and its turn in sixteenths in hi. Drawn into the G-buffer
// as the terrain is and lit the same; not traced (no shadow).
// flags: 1 a plant's plane (ADR 0091: both sides drawn, swayed, tinted, faded far away; clutter::PLANT)
// mean: face 0's (the meadow ground's) mean colour, RGBA8
struct SFace { o: vec3f, base: u32, eu: vec3f, pw: u32, ev: vec3f, xy: u32, wh: u32, flags: u32, mean: u32, _c: u32 };
const PLANT: u32 = 1u;
// and 2 a shrub's: wide, lopsided, seen twice as far (clutter::SHRUB)
const SHRUB: u32 = 2u;
// and 8 one with texels that give their own light (clutter::GLOW)
const GLOW: u32 = 8u;

// A glowing thing's painted texel in its world's own colour (engine bodies::tinted, line for line): as bright and as far from white
// as it is painted, in the hue `to`; as painted when that is 0
fn world_hue(c: vec3f, to: vec3f) -> vec3f {
    let v = max(c.r, max(c.g, c.b));
    if (v <= 0.0 || max(to.r, max(to.g, to.b)) <= 0.0) { return c; }
    let s = 1.0 - min(c.r, min(c.g, c.b)) / v;
    return v * (vec3f(1.0) - s * (vec3f(1.0) - to));
}

// What takes its ground's colour (clutter::ground_colour, from the quad's bits 20 and 21): grass on the savanna's straw (1), a
// stone in the sand (2). `c` the painted texel, a plant's green one tinted
fn grounded(c: vec3f, way: u32) -> vec3f {
    if (way == 1u) { return mix(c, c.g * vec3f(1.45, 1.1, 0.4), 0.9); }
    if (way == 2u) { return mix(c, dot(c, vec3f(0.3, 0.5, 0.2)) * vec3f(1.7, 1.45, 1.05), 0.85); }
    return c;
}

// The climate's tint of a green pixel (ADR 0091; engine clutter::tint, line for line): heat and wetness 0 to 1,
// the part of the year (0..8, `year_part`) and how much of a season the place has (0 for the grass block, whose
// paintings have theirs). Yellow-green where it is dry and warm, deep green where it is wet; a plant also fresh
// in spring, yellowing from late summer, dull in winter. Leaves can take it the same way.
fn climate_tint(heat: f32, wet: f32, part: u32, season: f32) -> vec3f {
    var shift = array<f32, 8>(-0.2, -0.1, 0.0, 0.15, 0.35, 0.5, 0.4, 0.3);
    let dry = clamp((1.0 - wet) * (0.35 + 0.65 * heat) + shift[part & 7u] * season, 0.0, 1.0);
    return mix(vec3f(0.62, 0.86, 0.56), vec3f(1.4, 0.86, 0.36), dry * dry) * (1.0 - select(0.0, 0.18 * season, part >= 6u));
}
// heat and wetness at `f` (0..1 across the chunk's footprint, x and y) from its corners' bytes: one field over
// every chunk, whose neighbours share their corners
fn chunk_climate(c: Chunk, f: vec2f) -> vec2f {
    let k = clamp(f, vec2f(0.0), vec2f(1.0));
    var v: array<vec2f, 4>;
    for (var n = 0u; n < 4u; n++) {
        let b = (c.clim >> (8u * n)) & 255u;
        v[n] = vec2f(f32(b & 15u), f32(b >> 4u)) / 15.0;
    }
    return mix(mix(v[0], v[1], k.x), mix(v[2], v[3], k.x), k.y);
}
// the part of the year (engine clutter::part): early or late half of `season`'s x
fn year_part(sn: vec3f) -> u32 {
    return u32(floor((fract(sn.x * 0.25) * 4.0 + 0.5) * 2.0)) & 7u;
}
// a painted pixel the tint takes: a green one (flowers, berries and seed heads keep their colour)
fn leafy(c: vec3f) -> bool { return c.g > c.r && c.g > c.b; }

// A plant's sway (ADR 0091): the wind `w` (camera frame, m/s) bends a point `hm` metres up by its square, in gusts
// that roll across the land with `place` (columns) and run on the sky's clock, so every client and every shot of
// the same time sees the same. Leaves can take it the same way. With `[sway]` (ADR 0157) the gusts
// are a Studio map's: its push along the wind and across it (a quarter turn about `up`, camera frame); else the
// two sines.
@group(0) @binding(19) var sway_t: texture_3d<f32>;
@group(0) @binding(21) var sway_s: sampler;
fn plant_sway(w: vec3f, hm: f32, place: vec2f, seed: f32, up: vec3f) -> vec3f {
    let speed = length(w);
    if (speed < 0.01) { return vec3f(0.0); }
    let t = g.water.x;
    let amp = min(speed * 0.025, 0.3) * min(hm * hm, 1.5);
    if (g.sway.z > 0.5) {
        // frame k's middle at k + 0.5 of the third axis, as engine `Field::at` has frame k at its loop's k-th step
        let at = vec3f(place * g.sway.x, fract(t * g.sway.y / 3600.0) + 0.5 / f32(textureDimensions(sway_t).z));
        let m = textureSampleLevel(sway_t, sway_s, at, 0.0).xy;
        // the wind along the ground only: a wind (near) along up has no across, and `normalize` of nothing is NaN
        let flat = w - up * dot(w, up);
        let fs = length(flat);
        if (fs < 0.01) { return vec3f(0.0); }
        let dir = flat / fs;
        return amp * (dir * (0.4 + 0.8 * m.x) + cross(up, dir) * 0.8 * m.y);
    }
    let ph = dot(place, vec2f(0.31, 0.23)) + seed * 1.5;
    // periods that divide the clock's hour, so it has no jump
    let gust = 0.4 + 0.6 * sin(t * 6.2831853 * 0.6 + ph) + 0.2 * sin(t * 6.2831853 * 1.5 + ph * 1.7);
    return w / speed * min(speed * 0.025, 0.3) * min(hm * hm, 1.5) * gust;
}
@group(0) @binding(16) var<storage, read> sfaces: array<SFace>;
@group(0) @binding(17) var<storage, read> spaint: array<u32>;

// a model direction (x, y up, z) turned by the quad's sixteenths about y, into the chunk's axes: model y is the
// chunk's z (up), model z its -y, a turn and not a mirror
fn still_dir(q: vec2u, d: vec3f) -> vec3f {
    let a = f32((q.y >> 16u) & 15u) * (6.2831853 / 16.0);
    let r = vec2f(d.x * cos(a) - d.z * sin(a), d.x * sin(a) + d.z * cos(a));
    return vec3f(r.x, -r.y, d.y);
}

// where a still quad's corner uv lies in its chunk's cells (ADR 0068, 0091): its face's model point, a plant
// sized by its column's hash and pressed into the ground by `fade` (1 whole), turned and set in its cell; a
// model's placing is repeated by hand in clutter.rs `thing_faces` (the aim at things on the ground): change both
fn still_local(q: vec2u, uv: vec2f, c: Chunk, fade: f32) -> vec3f {
    let f = sfaces[q.y & 65535u];
    let lo = q.x;
    let cell = vec3f(f32(lo & 63u), f32((lo >> 6u) & 63u), f32((lo >> 12u) & 63u));
    // its place in the cell: up to a quarter metre off the middle
    let off = (vec2f(f32((lo >> 18u) & 15u), f32((lo >> 22u) & 15u)) / 15.0 - 0.5) * 0.5;
    let c0 = vec3f(0.5, 0.0, 0.5);
    let t = plant_turn(f, c, cell);
    var m = turned(t, f.o + f.eu * uv.x + f.ev * uv.y - c0);
    var at = off;
    if ((f.flags & PLANT) != 0u) {
        m.y *= fade;
        at = t.at;
    }
    return cell + vec3f(0.5 + at.x, 0.5 + at.y, 0.0) + still_dir(q, m);
}

// a plant's turn and size (`still_local`): its height (h.x) and width (k.z) its own, turned to any angle (cos and
// sin in `cs`) and set up to a third of a block off the middle (`at`, k), so no row or grid shows from any side; a
// model's is none
struct Turn { cs: vec2f, sc: vec3f, at: vec2f };
fn plant_turn(f: SFace, c: Chunk, cell: vec3f) -> Turn {
    if ((f.flags & PLANT) == 0u) { return Turn(vec2f(1.0, 0.0), vec3f(1.0), vec2f(0.0)); }
    let col = c.base.xy + vec2i(cell.xy);
    let h = hash4(vec3i(col, i32(c.info & 7u)));
    let k = hash4(vec3i(col, i32(c.info & 7u) + 8));
    let a = k.w * 6.2831853;
    var sc = vec3f(0.85 + 0.3 * k.z, 0.8 + 0.4 * h.x, 0.85 + 0.3 * k.z);
    // a shrub: wider than tall and lopsided, one side fuller than the other
    if ((f.flags & SHRUB) != 0u) { sc = vec3f(1.1 + 0.4 * k.z, 0.7 + 0.25 * h.x, 0.85 + 0.4 * fract(k.x * 7.31)); }
    return Turn(vec2f(cos(a), sin(a)), sc, (k.xy - 0.5) * 0.66);
}
// a model direction turned about y and sized by t
fn turned(t: Turn, m: vec3f) -> vec3f {
    return vec3f(m.x * t.cs.x - m.z * t.cs.y, m.y, m.x * t.cs.y + m.z * t.cs.x) * t.sc;
}

// how far from the eye plants stand (`vs_still` fades them by then)
fn still_far() -> f32 { return g.plants.w; }

// how far one plant reaches, by its hash y: 55 to 100 % of the far distance, so the plants thin in a hashed
// order and no ring shows; a shrub twice as far, within the level-0 chunks it is meshed in (about 128 m)
fn plant_reach(flags: u32, hy: f32) -> f32 {
    // the cap first, then the hash, so shrubs too thin in a hashed order and do not all end on one ring
    let far = select(still_far(), min(still_far() * 2.0, 120.0), (flags & SHRUB) != 0u);
    return far * (0.55 + 0.45 * hy);
}

// how far from the eye still quad q of chunk-table entry ci casts a shadow: a plant until it starts to shrink
// (its own reach, as `vs_still`), a model as far as it is drawn
fn still_reach(ci: u32, q: vec2u) -> f32 {
    let fl = sfaces[q.y & 65535u].flags;
    if ((fl & PLANT) == 0u) { return 1e9; }
    let c = chunks[ci];
    let h = hash4(vec3i(c.base.xy + vec2i(i32(q.x & 63u), i32((q.x >> 6u) & 63u)), i32(c.info & 7u)));
    return plant_reach(fl, h.y) * 0.8;
}

// a shadow ray skips still quads this near its start: a few cm, or for a plant's own pixel (`fs_still`) the
// sway's reach, as its drawn blade sways off its still copy in the BLAS
var<private> still_skip: f32 = 0.04;

// the painting's texel of still quad q at a candidate hit's barycentrics bc on its triangle prim
fn still_texel(q: vec2u, prim: u32, bc: vec2f) -> vec4f {
    let f = sfaces[q.y & 65535u];
    // the corners' uv, (0,0) (1,0) (1,1) then (0,0) (1,1) (0,1), weighed by bc: written out, as an array indexed
    // at run time spills to slow memory, and this runs for every blade a shadow ray passes (ADR 0104)
    let uv = select(vec2f(bc.x, bc.x + bc.y), vec2f(bc.x + bc.y, bc.y), (prim & 1u) == 0u);
    let wh = vec2u(f.wh & 65535u, f.wh >> 16u);
    let px = min(vec2u(uv * vec2f(wh)), wh - 1u) + vec2u(f.xy & 65535u, f.xy >> 16u);
    return unpack4x8unorm(spaint[f.base + px.y * f.pw + px.x]);
}

@vertex
fn vs_still(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let q = quads[vi / 4u];
    let fi = q.y & 65535u;
    let f = sfaces[fi];
    var cu = array<f32, 6>(0., 1., 1., 0., 1., 0.);
    var cv = array<f32, 6>(0., 0., 1., 0., 1., 1.);
    let uv = vec2f(cu[corner_k(vi, false)], cv[corner_k(vi, false)]);
    let lo = q.x;
    let cell = vec3f(f32(lo & 63u), f32((lo >> 6u) & 63u), f32((lo >> 12u) & 63u));
    let c = chunks[ii];
    let b = g.bodies[(c.info >> 8u) & 255u];
    let plant = (f.flags & PLANT) != 0u;
    var bend = vec3f(0.0);
    var fade = 1.0;
    var h = vec4f(0.0);
    let col = c.base.xy + vec2i(cell.xy);
    if (plant) {
        // how far it reaches and its gusts' phase, from its column: the same on every client. It shrinks into
        // the ground over the last fifth of its own reach (55 to 100 % of the far one): the plants thin, none pops
        h = hash4(vec3i(col, i32(c.info & 7u)));
        let d = length(brot(b, (place(c, b, cell + vec3f(0.5, 0.5, 0.0), cell) - b.cam_hi) - b.cam_lo));
        let d0 = plant_reach(f.flags, h.y);
        fade = 1.0 - smoothstep(d0 * 0.8, d0, d);
        // past its reach it has shrunk into the ground: nothing more to place (ADR 0103)
        if (fade <= 0.0) {
            var o: VOut;
            o.clip = vec4f(0.0, 0.0, 0.0, 1.0);
            return o;
        }
    }
    let local = still_local(q, uv, c, fade);
    let gp = grid(c, local);
    let fr = frame_at(c.info & 7u, b, gp.x, gp.y);
    if (plant && ((c.info >> 8u) & 255u) == 0u) { bend = plant_sway(brot(b, g.plants.xyz), local.z - cell.z, vec2f(col), h.z, brot(b, fr.up)); }
    // a plant's plane turns, leans and stretches by its place's hash (`still_local`): its normal from its turned
    // edges (the placed corners' differences), so the sun side is the drawn plane's
    var n = still_dir(q, cross(f.ev, f.eu));
    if (plant) {
        let t = plant_turn(f, c, cell);
        n = cross(still_dir(q, turned(t, f.ev)), still_dir(q, turned(t, f.eu)));
    }
    // a plant's planes are lit as the ground under them is, from either side
    let normal = select(normalize(fr.si * n.x + fr.sj * n.y + fr.up * n.z), normalize(fr.up), plant);
    var o: VOut;
    let rel = brot(b, (place(c, b, local, cell) - b.cam_hi) - b.cam_lo) + bend;
    o.clip = g.view_proj * vec4f(rel, 1.0);
    o.rel = rel;
    // a plant's plane: how squarely it faces the sun (either side), for `fs_still`'s sun side; 1 for models
    let np = normalize(fr.si * n.x + fr.sj * n.y + fr.up * n.z);
    o.ao = select(1.0, abs(dot(brot(b, np), normalize(g.sun_pos.xyz - rel))), plant);
    // the painting's pixel, in `local.xy`; the face in `dir`; no block's look (0, air: no light of its own, no metal)
    // and in `local.z` its cell's x | y << 6, for a plant's climate
    o.local = vec3f(vec2f(f32(f.xy & 65535u), f32(f.xy >> 16u)) + uv * vec2f(f32(f.wh & 65535u), f32(f.wh >> 16u)), f32(lo & 4095u));
    o.mat = 0u;
    // (its ground's colour, in `dir`'s high bits: a face's number has sixteen)
    o.dir = fi | (((q.y >> 20u) & 3u) << 16u);
    o.ci = ii;
    o.normal = brot(b, normal);
    return o;
}

// a still quad's painted texel; clear where it is not drawn: a model's plane is two faces back to back, the one
// turned away goes (the pipeline culls nothing); a plant's is one face seen from both sides
fn still_paint(i: VOut) -> vec4f {
    let f = sfaces[i.dir & 65535u];
    if ((f.flags & PLANT) == 0u && dot(i.normal, i.rel) > 0.0) { return vec4f(0.0); }
    let x0 = vec2u(f.xy & 65535u, f.xy >> 16u);
    let px = clamp(vec2u(max(floor(i.local.xy), vec2f(0.0))), x0, x0 + vec2u(f.wh & 65535u, f.wh >> 16u) - 1u);
    return unpack4x8unorm(spaint[f.base + px.y * f.pw + px.x]);
}

// the still quads' depth pass (ADR 0103), as the cutout blocks' (`fs_cut_depth`): `fs_still` then shades where
// this left its depth (`Equal`), each pixel once, and the terrain under a plant is not shaded at all
@fragment
fn fs_still_depth(i: VOut) -> GOut {
    if (still_paint(i).a < 0.5) {
        discard;
    }
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}

// the kept sun shadow a plant's pixel asks for (`sk_ask_tag`): its plane, in the top 8 bits. Always loose: a plant
// sways, so any answer of the same plane within two pixels will do. 0: none (a model)
var<private> still_tag: u32 = 0u;
@fragment
@early_depth_test(force)
fn fs_still(i: VOut) -> GOut {
    let f = sfaces[i.dir & 65535u];
    let plant = (f.flags & PLANT) != 0u;
    // (the back-to-back faces of a model meet the depth pass's alike: the turned-away one still goes)
    let t = still_paint(i);
    if (t.a < 0.5) {
        discard;
    }
    // (one call of `terrain_lit` for plants and stones alike, at the end: each one is seventeen ray walks to compile, and two took
    // a cold start 95 s where one takes 30)
    var j = i;
    j.dir &= 65535u;
    var lit = grounded(t.rgb, select((i.dir >> 16u) & 2u, 0u, plant));
    if (plant) {
        // its ground's tint and season, and darker to the root, as grass is in its own shade
        var col = t.rgb;
        let c = chunks[i.ci];
        let cell = u32(i.local.z + 0.5);
        let cxy = vec2f(f32(cell & 63u), f32((cell >> 6u) & 63u));
        if (leafy(col)) {
            let cl = chunk_climate(c, (cxy + 0.5) / 32.0);
            let sn = season(g.bodies[(c.info >> 8u) & 255u], i.rel);
            col = grounded(col * climate_tint(cl.x, cl.y, year_part(sn), sn.y), (i.dir >> 16u) & 1u);
            // each plant a little off its neighbours: warmer or cooler, lighter or darker (its column's hash)
            let h = hash4(vec3i(c.base.xy + vec2i(cxy), i32(c.info & 7u)));
            col *= mix(vec3f(0.94, 1.0, 1.06), vec3f(1.06, 1.0, 0.92), h.w) * (0.9 + 0.2 * h.z);
        }
        // depth: dark at the root, lit at the tips; the planes of a cross a shade apart by how they are turned
        let up = 1.0 - (i.local.y - f32(f.xy >> 16u)) / f32(f.wh >> 16u);
        let turn = abs(f.eu.x) / max(length(f.eu), 1e-4);
        still_skip = 0.35;
        // the planes facing the sun lighter, those edge-on to it darker, so a tuft has a sun side
        j.ao = 1.0;
        // (`tl_hash`'s lowest bit is always set)
        still_tag = ((tl_hash(vec4u(bitcast<vec3u>(c.base), cell | ((c.info & 7u) << 12u) | (j.dir << 15u))) >> 1u) << 24u) | 1u;
        sk_late = true;
        lit = col * mix(0.42, 1.0, clamp(up * 1.3, 0.0, 1.0)) * mix(0.82, 1.0, turn) * mix(0.8, 1.08, i.ao);
    }
    // a cave's fungus and glowing ice, and a hot world's embers: the bright green-blue or orange texels give their own light, as a block that gives light does (`terrain_lit`)
    let own_hue = select(vec3f(0.0), g.bodies[(chunks[i.ci].info >> 8u) & 255u].glow.rgb, (f.flags & GLOW) != 0u);
    lit = world_hue(lit, own_hue);
    if (!plant && (f.flags & GLOW) != 0u && ((t.g > 0.3 && t.g > 1.3 * t.r) || (t.r > 0.6 && t.r > 2.0 * t.b))) {
        // (its faces a shade apart, so a cap or a lump keeps its shape; an ember deep orange)
        let n = normalize(i.normal);
        let side = 0.55 + 0.45 * abs(dot(n, vec3f(0.36, 0.48, 0.8)));
        let own = world_hue(t.rgb, own_hue) * select(vec3f(1.0), vec3f(1.15, 0.6, 0.25), t.r > t.g) * side;
        return GOut(vec4f(own, 1.0), vec4f(0.0, 0.0, 0.0, gb_alpha((chunks[i.ci].info >> 8u) & 255u)), gb_pack(n, length(i.rel)));
    }
    let o = terrain_lit(j, lit, -1.0);
    if (plant) { sk_keep(i.clip, still_tag); }
    return o;
}

struct MPiece { x0: vec4f, x1: vec4f, x2: vec4f, q0: u32, body: u32, _a: u32, _b: u32 };
@group(0) @binding(12) var<storage, read> mquads: array<vec4u>;
@group(0) @binding(13) var<storage, read> mpieces: array<MPiece>;

@vertex
fn vs_model(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> FxOut {
    var m = mpieces[ii];
    let q = mquads[m.q0 + vi / 4u];
    // a painted box that is not its part's first: its own frame before the piece's (models.rs `lay`)
    if (q.w != 0u) {
        let f0 = bitcast<vec4f>(mquads[m.q0 + q.w]);
        let f1 = bitcast<vec4f>(mquads[m.q0 + q.w + 1u]);
        let f2 = bitcast<vec4f>(mquads[m.q0 + q.w + 2u]);
        m.x0 = m.x0.x * f0 + m.x0.y * f1 + m.x0.z * f2 + vec4f(0.0, 0.0, 0.0, m.x0.w);
        m.x1 = m.x1.x * f0 + m.x1.y * f1 + m.x1.z * f2 + vec4f(0.0, 0.0, 0.0, m.x1.w);
        m.x2 = m.x2.x * f0 + m.x2.y * f1 + m.x2.z * f2 + vec4f(0.0, 0.0, 0.0, m.x2.w);
    }
    let dir = (q.x >> 18u) & 7u;
    let a = dir / 2u;
    var ext = vec3f(1.0);
    ext[(a + 1u) % 3u] = f32(q.y & 63u);
    ext[(a + 2u) % 3u] = f32((q.y >> 6u) & 63u);
    let corner = vec3f(f32(q.x & 63u), f32((q.x >> 6u) & 63u), f32((q.x >> 12u) & 63u));
    let v = vec4f(corner + cube_corner(dir, select(vi % 4u, 5u, vi % 4u == 3u)) * ext, 1.0);
    let n = vec4f(axis(a) * select(1.0, -1.0, (dir & 1u) == 1u), 0.0);
    var o: FxOut;
    o.rel = vec3f(dot(m.x0, v), dot(m.x1, v), dot(m.x2, v));
    o.clip = g.view_proj * vec4f(o.rel, 1.0);
    // the first person's view model (models.rs `_p[1]`): its depth squeezed into the nearest tenth of the range
    // (reversed z, 0.9 to 1: nearer than 0.11 m), so a wall closer than the hand never cuts it (bug 2026-11-26_14-46-04)
    if ((m._b & 1u) == 1u) { o.clip.z = o.clip.w * 0.9 + o.clip.z * 0.1; }
    o.normal = vec3f(dot(m.x0, n), dot(m.x1, n), dot(m.x2, n));
    o.body = m.body;
    // (a body without a GPU slot, fx.rs `slot_word`, is not drawn)
    if (o.body == NO_BODY) { o.clip = vec4f(0.0, 0.0, -1.0, 1.0); }
    // hurt: its red flash over its colours, bits 8-15 of `_b` (models.rs `flash`, ADR 0349)
    var c = unpack4x8unorm(q.z);
    // a clear pipe's liquid other than water ([draft]): its colour, 3-3-2 bits in bits 24-31 of `_b` (models.rs `tint_of`), shaded as
    // the water's painting is (by its brightest channel)
    let tint = m._b >> 24u;
    if (tint != 0u) {
        let t = vec3f(f32((tint >> 5u) & 7u) / 7.0, f32((tint >> 2u) & 7u) / 7.0, f32(tint & 3u) / 3.0);
        c = vec4f(t * max(c.r, max(c.g, c.b)), c.a);
    }
    // a machine's fire while it burns (bit 1, models.rs `FIRE`): its painting by its own light, day or night (`fx_out`)
    o.info = ((m._b >> 1u) & 1u) * (32u << 24u);
    o.b = pack4x8unorm(vec4f(mix(c.rgb, vec3f(0.9, 0.06, 0.04), f32((m._b >> 8u) & 255u) / 255.0 * 0.6), c.a));
    // in hand (models.rs): the body it passes through, plus one (ADR 0119); the top bit, the first person's view model
    o.a = m._a | (m._b & 1u) << 31u;
    // a block being dug: how far (bits 16-23), and where on its part this is, in texels (`model_cracked`)
    o.k = f32((m._b >> 16u) & 255u) / 255.0;
    o.uvw = v.xyz * vec3f(length(vec3f(m.x0.x, m.x1.x, m.x2.x)), length(vec3f(m.x0.y, m.x1.y, m.x2.y)), length(vec3f(m.x0.z, m.x1.z, m.x2.z))) * 32.0;
    o.dir = dir;
    return o;
}

// a contact shadow under a thing lying in a pile (ADR 0114; piles::shade): a square flat on its cell's floor,
// `size` its half width in metres, the floor's first axis in `a`; a centimetre nearer in depth only, as a cell
// look, so it passes where the floor shows and fails behind grass blades, the thing itself and walls
@vertex
fn vs_shade(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> FxOut {
    let q = fxp[ii];
    let qp = fx_p(q);
    let bi = q.body;
    // (clamped: a culled one's NO_BODY is read before it returns)
    let b = g.bodies[min(bi, MAX_BODIES - 1u)];
    var cx = array<f32, 6>(-1., 1., 1., -1., 1., -1.);
    var cy = array<f32, 6>(-1., -1., 1., -1., 1., 1.);
    let k = vi % 6u;
    if (bi == NO_BODY) {
        var o: FxOut;
        o.clip = vec4f(0.0, 0.0, -1.0, 1.0);
        return o;
    }
    let up = normalize(qp);
    let s = normalize(vec3f(f32(q.a & 1023u), f32((q.a >> 10u) & 1023u), f32((q.a >> 20u) & 1023u)) / 511.5 - 1.0);
    let t = normalize(cross(up, s));
    let pb = qp + (s * cx[k] + t * cy[k]) * q.size;
    var o: FxOut;
    let rel = brot(b, (pb - b.cam_hi) - b.cam_lo);
    o.rel = rel;
    o.clip = g.view_proj * vec4f(rel, 1.0);
    let near = g.view_proj * vec4f(rel * max(1.0 - 0.01 / length(rel), 0.0), 1.0);
    o.clip.z = near.z / near.w * o.clip.w;
    o.normal = brot(b, up);
    o.uvw = vec3f(cx[k], cy[k], 0.0) * q.size;
    o.info = q.info;
    o.body = bi;
    o.k = q.size;
    return o;
}

// whether metres `at` (x the way walked, y to its left) from a footprint's middle is pressed in, foot 1 the right and 2 the left
// (ground.rs): texels of 1/64 m, a number a row from the toes to the heel, the foot's inside in the highest of its 9 bits
const PRINT = array<u32, 19>(0x180u, 0x1a8u, 0x1aau, 0x2u, 0xf8u, 0x1fcu, 0x1feu, 0x1feu, 0xfeu, 0x7eu, 0x3eu, 0x3eu, 0x3eu, 0x7cu, 0xfcu, 0xfcu, 0xfcu, 0xfcu, 0x78u);
fn in_print(at: vec2f, foot: u32) -> bool {
    let row = i32(floor(9.5 - at.x * 64.0));
    let col = i32(floor(4.5 + select(-at.y, at.y, foot == 2u) * 64.0));
    if (row < 0 || row > 18 || col < 0 || col > 8) { return false; }
    var rows = PRINT;
    return ((rows[row] >> u32(8 - col)) & 1u) == 1u;
}

// the shadow's darkness, multiplied into the albedo only (gpu.rs `shade_pipeline`; a print's into the direct light too), in rings of whole ground texels (32 a metre, as ADR 0108's shadows): half the light at its middle, none
// at its edge
@fragment
fn fs_shade(i: FxOut) -> GOut {
    var o: GOut;
    if (i.info != 0u) {
        if (!in_print(i.uvw.xy, i.info)) { discard; }
        // (the direct light holds its albedo already: both, or a print in the sun is an outline)
        o.albedo = vec4f(0.58, 0.58, 0.58, 1.0);
        o.direct = o.albedo;
        return o;
    }
    let l = (floor(i.uvw.xy * 32.0) + 0.5) / 32.0;
    let r = length(l) / i.k;
    if (r >= 1.0) { discard; }
    let d = 1.0 - 0.5 * (1.0 - smoothstep(0.25, 1.0, r));
    o.albedo = vec4f(d, d, d, 1.0);
    o.direct = vec4f(1.0);
    return o;
}

// the models' depth pass: nothing written but the depth, so `fs_model` lights only the face that is seen
@fragment
fn fs_model_depth(i: FxOut) -> GOut {
    return GOut(vec4f(0.0), vec4f(0.0), vec2u(0u));
}

// value noise over a part's texels, `cell` of them a step
fn crack_noise(p: vec3f, cell: f32) -> f32 {
    let q = p / cell;
    let b = vec3i(floor(q));
    let f = q - floor(q);
    var v = 0.0;
    for (var n = 0; n < 8; n++) {
        let c = vec3i(n & 1, (n >> 1) & 1, n >> 2);
        let w = mix(1.0 - f, f, vec3f(c));
        v += w.x * w.y * w.z * hash4(b + c).x;
    }
    return v;
}
// whether this texel of a model is cracked, a share k of the way through its dig: lines along where a noise crosses
// its middle, in patches that spread with k, on the model's own faces (a whole cell's are `cracked`)
fn model_cracked(i: FxOut) -> bool {
    if (i.k <= 0.0) { return false; }
    // (the texel's middle, half a texel in from its face, so a face on a whole number does not flicker)
    let p = floor(i.uvw - axis(i.dir / 2u) * select(0.5, -0.5, (i.dir & 1u) == 1u)) + 0.5;
    let stage = ceil(i.k * 10.0) / 10.0;
    return abs(crack_noise(p, 5.0) - 0.5) < 0.05 && crack_noise(p + 71.0, 9.0) < 0.25 + 0.6 * stage;
}

@fragment
fn fs_model(i: FxOut) -> GOut {
    let own = i.a & 0x7fffffffu;
    if (own > 0u) { skip_proxy = PROXY_INST + own - 1u; }
    let n = normalize(i.normal);
    let l = light(i.rel, n, i.body);
    // a warm fill on the side away from the sun, as the ground throws back (the developer, 2026-12-17: an ape's shaded
    // front was a cold flat blue); by day only, a fifth of the sun's at most
    let sd = normalize(g.sun_pos.xyz - i.rel);
    let away = 1.0 - max(dot(n, sd), 0.0);
    // only where the sun reaches the spot (one ray, the face turned to it): none in a cave, under a roof or behind a cliff
    var fill = vec3f(0.0);
    if (sun_open >= 0.0) {
        // (a face that looks to the sun: `light` has found how much of it comes here)
        fill = sun_on(i.body) * l.day * 0.2 * away * sun_open;
    } else if (l.day > 0.0 && away > 0.0) {
        // (one ray, not the soft shadow's two to four: a fill needs no soft edge)
        let soft = one_ray;
        one_ray = true;
        fill = sun_on(i.body) * l.day * 0.2 * away * sun_seen(i.rel, sd, sd, g.sun_pos.w / length(g.sun_pos.xyz - i.rel), i.body);
        one_ray = soft;
    }
    var o = fx_out(i, unpack4x8unorm(i.b).rgb * select(1.0, 0.3, model_cracked(i)), l.l + fill);
    o.gbuf.y |= i.a >> 31u;
    return o;
}

// ---- ghosts ([draft]: the blocks still to place of a multiblock's or a robots' plan) ----
// Drawn over the finished frame as glass is (`fs_glass`), seen through: their depth alone first, then each pixel's nearest
// face once, so what is inside or behind a ghost does not pile up in it.
const GHOST_A: f32 = 0.4;
const GHOST_SHEEN: vec3f = vec3f(0.06, 0.09, 0.14);
fn ghost_lit(i: FxOut, col: vec3f) -> vec4f {
    one_ray = true;
    let l = light(i.rel, normalize(i.normal), i.body);
    // (and light of its own, a lot of it at night, with a blue sheen: dark iron at 40 % over a dark ground is black without)
    let night = 1.0 - l.day;
    var lit = shoulder(col * (l.l + ambient(l.day) + 0.1 * l.day + mix(0.12, 0.9, night)) + GHOST_SHEEN * night);
    if (g.opt.y != 1000u) { lit = pow(lit, vec3f(1000.0 / f32(g.opt.y))); }
    return vec4f(lit, GHOST_A);
}
@fragment
fn fs_ghost_depth(i: FxOut) -> @location(0) vec4f { return vec4f(0.0); }
@fragment
fn fs_ghost_cube(i: FxOut) -> @location(0) vec4f { return ghost_lit(i, fx_colour(i)); }
@fragment
fn fs_ghost_model(i: FxOut) -> @location(0) vec4f { return ghost_lit(i, unpack4x8unorm(i.b).rgb); }
