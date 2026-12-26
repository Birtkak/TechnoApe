// The shader, part 2 of 6 (gpu.rs joins them in order): light, the light's texels, the traced rays and the lamps.
// ---- light (ADR 0022) ----
// The sun is the one source. Direct light is what the bodies' spheres leave of its disc (eclipses, and the
// horizon of the body far away) times one ray through the terrain to a point of the disc (soft shadows).
// The moon reflects it by its phase; lamps add theirs. `light` is the direct light only: the light of the
// sky and of everything around, bounced, comes from the bounce pass (`gi_trace`, post.wgsl).
const PI: f32 = 3.14159265;
const DAY_AMB: vec3f = vec3f(0.33, 0.35, 0.40);
const NIGHT_AMB: vec3f = vec3f(0.018, 0.022, 0.035);
const SPACE_AMB: vec3f = vec3f(0.07, 0.08, 0.10);
// the stars' light on open ground without air once the sun is down, for an eye used to the dark: the night is dark, and the ground one walks on is seen
// (frame/airs.rs `STAR_AMB` is the same, for the flat fill)
const STAR_AMB: vec3f = vec3f(0.100, 0.112, 0.144);
// the night sky's own faint light (`sky_colour`)
const NIGHT_GLOW: vec3f = vec3f(0.02, 0.03, 0.07);

fn hash2(p: vec2u) -> f32 {
    var h = p.x * 73856093u ^ p.y * 19349663u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 65535u) / 65535.0;
}

// the share of a disc of angular radius rs that a disc of angular radius rb, d away, covers
fn cover(rs: f32, rb: f32, d: f32) -> f32 {
    if (d >= rs + rb) { return 0.0; }
    if (d <= rb - rs) { return 1.0; }
    if (d <= rs - rb) { return (rb / rs) * (rb / rs); }
    if (rb > 20.0 * rs) {
        // a horizon: the body's edge is a straight line across the disc, x radii from its centre
        let x = clamp((d - rb) / rs, -1.0, 1.0);
        return (acos(x) - x * sqrt(1.0 - x * x)) / PI;
    }
    // two discs in the small-angle plane: the lens they share
    let l1 = rs * rs * acos(clamp((d * d + rs * rs - rb * rb) / (2.0 * d * rs), -1.0, 1.0));
    let l2 = rb * rb * acos(clamp((d * d + rb * rb - rs * rs) / (2.0 * d * rb), -1.0, 1.0));
    let k = sqrt(max((-d + rs + rb) * (d + rs - rb) * (d - rs + rb) * (d + rs + rb), 0.0)) * 0.5;
    return clamp((l1 + l2 - k) / (PI * rs * rs), 0.0, 1.0);
}

// what body i's sphere leaves of a light disc at lp of radius lr, seen from p; a point inside the sphere
// (under its nominal surface) leaves it to the terrain's rays
fn left_by(i: u32, p: vec3f, lp: vec3f, lr: f32) -> f32 {
    let bc = g.bodies[i].ctr;
    let v = bc.xyz - p;
    let dist = length(v);
    let ld = lp - p;
    let ll = length(ld);
    if (bc.w <= 0.0 || dist <= bc.w || dist - bc.w > ll) { return 1.0; }
    // a body off the line to the light by more than its radius and the light's spread covers none of it (sin of a
    // sum under the sum of sines, so never one that would): most of them where there are many, before the asins
    let along = dot(ld, v);
    let off = length(cross(ld, v));
    if (along < -bc.w * ll || (along > 0.0 && off > (bc.w + dist * 1.1 * lr / ll) * ll)) { return 1.0; }
    let rs = asin(min(lr / ll, 1.0));
    let rb = asin(bc.w / dist);
    return 1.0 - cover(rs, rb, atan2(off, along));
}

// where a ray from surface point p facing n starts: off the surface, more so far from the camera
fn ray_origin(p: vec3f, n: vec3f) -> vec3f {
    return p + n * (0.02 + length(p) * 2e-5);
}

// a point from the camera into body b's frame, relative to its centre; a direction d turns as `d * mat3x3f(rot)`
fn to_body(b: Body, p: vec3f) -> vec3f {
    return b.cam_hi + (b.cam_lo + p * mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz));
}

// one ray through the terrain of body `body`: 1 if it gets out, or as far as tmax from `ray_origin`
fn ray(p: vec3f, n: vec3f, d: vec3f, body: u32, tmax: f32) -> f32 {
    let b = g.bodies[body];
    let o = to_body(b, ray_origin(p, n));
    let db = d * mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz);
    return select(1.0, 0.0, trace(o, db, body, tmax, RAY_FLAG_TERMINATE_ON_FIRST_HIT).kind != RAY_QUERY_INTERSECTION_NONE);
}

// A ray through the terrain (ADR 0069, light option 3): the opaque geometry commits its hits by itself; a cutout
// quad (a BLAS's second geometry, not flagged opaque) is a candidate, confirmed unless its texel at the hit is
// empty, so the sun, the lamps and the bounce pass through a crown's holes. Shadow, lamp and bounce rays all
// come here. `flags`: a shadow ray takes the first hit, a ray that looks takes the nearest.
// Glass (ADR 0081) is in the same geometry and never confirmed: each glass candidate multiplies `ray_tint` by what
// its texel lets through, so light through a green pane comes out green. (shortcut: candidates come unordered, so
// a ray that looks also takes the tint of glass beyond what it hits; exact only for shadow rays)
var<private> ray_tint: vec3f;
// set while `seen` lights what a ray hit: one shadow ray to the sun and to each lamp is enough there (ADR 0108)
var<private> one_ray: bool = false;
// the share of the sun's width its shadows keep: less where a pixel is as wide as a shadow's soft edge, and at 0 one ray
// is enough (`terrain_lit`)
var<private> sun_soft: f32 = 1.0;
// set while the water is lit (`fs_water`, ADR 0444): one shadow ray to each lamp, to its nearest point, as at a
// bounce's hit: a lamp's soft edge on rippled water does not show (`wl=0` the old 2 to 4 rays)
var<private> lamp_one: bool = false;
// added to a chunk's index for its stills' instance (rt.rs STILL_INST)
const STILL_INST: u32 = 8388608u;
// added to a player's place in the list for its body's instance (rt.rs PROXY_INST, ADR 0119): shadow and lamp
// rays only; `skip_proxy` the one they pass through (a lamp's holder, the camera's own for its hand), else NONE
const PROXY_INST: u32 = 4194304u;
var<private> skip_proxy: u32 = 0xffffffffu;
// set while a metal's mirror looks (`seen`): it alone sees the players' bodies
var<private> mirror: bool = false;
// whether what it saw last is one
var<private> met_player: bool = false;
fn trace(o: vec3f, db: vec3f, body: u32, tmax: f32, flags: u32) -> RayIntersection {
    var rq: ray_query;
    ray_tint = vec3f(1.0);
    var leaf_faces = 0u;
    // Ray tracing off (settings.rs, ADR 0273): every ray misses, so no shadow falls
    if ((g.opt.x & 64u) != 0u) { var none: RayIntersection; return none; }
    // the stills are instances of their own (rt.rs): only shadow and lamp rays, which they stop, ask for them
    // (by the body's lane, rt.rs `lanes`: four in the 8-bit mask, land and stills; with none nothing is met)
    let lane = i32(g.bodies[body].rot1.w);
    let mask = select(0u, select(1u << u32(lane), 17u << u32(lane), (flags & RAY_FLAG_TERMINATE_ON_FIRST_HIT) != 0u), lane >= 0);
    rayQueryInitialize(&rq, acc, RayDesc(flags, mask, 0.0, tmax, o, db));
    // the season where the ray starts: a bare crown lets it through between its twigs (ADR 0090)
    let sn = season_in(g.bodies[body], o);
    while (rayQueryProceed(&rq)) {
        let c = rayQueryGetCandidateIntersection(&rq);
        if (c.instance_custom_data >= PROXY_INST && c.instance_custom_data < STILL_INST) {
            // (they are in the land's lane too, for a mirror: a bounce ray passes through them)
            if (c.instance_custom_data != skip_proxy && ((flags & RAY_FLAG_TERMINATE_ON_FIRST_HIT) != 0u || mirror)) { rayQueryConfirmIntersection(&rq); }
            continue;
        }
        let q = hit_quad(c.instance_custom_data, c.geometry_index, c.primitive_index);
        if (((q.x >> 28u) & 7u) == 7u) {
            // a still model or plant (ADR 0091) shades shadow and lamp rays only: a plant only while it stands
            // whole (`still_reach`), by its painting, and past `still_skip` from the ray's start, so a swaying
            // blade does not shade itself
            let b = g.bodies[body];
            // (nearer than 0.44 of the far distance every plant reaches, `plant_reach` times 0.8, a shrub's too
            // while still_far() <= 120 (frame.rs PLANTS_FAR): its hash is not needed)
            let e = length((o + db * c.t - b.cam_hi) - b.cam_lo);
            if ((flags & RAY_FLAG_TERMINATE_ON_FIRST_HIT) != 0u && c.t > still_skip
                && (e < 0.44 * still_far() || e < still_reach(c.instance_custom_data & (STILL_INST - 1u), q))
                && still_texel(q, c.primitive_index, c.barycentrics).a >= 0.5) {
                rayQueryConfirmIntersection(&rq);
            }
        } else if (is_glass(quad_id(q.y))) {
            // far glass is drawn in its one colour, half clear: its shadow the same
            var t = vec4f(seen_colour(quad_id(q.y), vec3f(0.0)), 0.45);
            if (((chunks[c.instance_custom_data].info >> 3u) & 31u) == 0u) { t = hit_texel(c.instance_custom_data, q, c.primitive_index, c.barycentrics, sn); }
            ray_tint *= mix(vec3f(1.0), t.rgb, t.a);
        } else if (leaf_faces >= 2u && flags == RAY_FLAG_TERMINATE_ON_FIRST_HIT && ((chunks[c.instance_custom_data].info >> 18u) & 1u) == 1u && looks[quad_id(q.y)].through > 0.0) {
            // a shadow ray past two leaf faces: further fast leaves take nothing, no texel asked (a cutout that lets
            // none through, a torch, still stops it below)
            continue;
        } else if (!hit_empty(c.instance_custom_data, q, c.primitive_index, c.barycentrics, hit_season(c.instance_custom_data, q, sn))) {
            // a shadow ray through a face of fast leaves takes its share of the light (`fluff.light`, the block row)
            // and goes on: a soft green shade under a crown, not a whole block's (ADR 0090). Light trickles to the
            // floor under any canopy (the developer, 2026-12-01): the first face met takes its share and the green,
            // the second half its share (in log), the rest nothing, so an oak's 0.55 lets 0.41 through a whole
            // forest, as the gaps of a real canopy would; only leaves letting under about 0.08 through stop a ray.
            // shortcut: candidates come unordered, so under a mixed canopy which share counts whole is the
            // traversal's; take the two smallest if it shows
            if (flags == RAY_FLAG_TERMINATE_ON_FIRST_HIT && ((chunks[c.instance_custom_data].info >> 18u) & 1u) == 1u) {
                let k = looks[quad_id(q.y)].through;
                if (leaf_faces == 0u || k == 0.0) { ray_tint *= k * vec3f(0.9, 1.0, 0.75); } else if (leaf_faces == 1u) { ray_tint *= sqrt(k); }
                leaf_faces += 1u;
                if (max(ray_tint.r, max(ray_tint.g, ray_tint.b)) < 0.02) { rayQueryConfirmIntersection(&rq); }
            } else {
                rayQueryConfirmIntersection(&rq);
            }
        }
    }
    return rayQueryGetCommittedIntersection(&rq);
}

// the quad a ray hit: instance id (a chunk-table entry, plus STILL_INST for its stills' instance), geometry
// geo (0 the opaque quads, 1 the cutout ones), triangle prim
fn hit_quad(id: u32, geo: u32, prim: u32) -> vec2u {
    let c = chunks[id & (STILL_INST - 1u)];
    if (id >= STILL_INST) { return quads[c.off + c.sto + prim / 2u]; }
    return quads[c.off + select(0u, c.opq, geo == 1u) + prim / 2u];
}

// whether a candidate hit at barycentrics bc is on an empty texel of its cutout block (level 0 only meshes them
// so), in season sn. Fast leaves (the chunk's info bit 18, frame/lists.rs) are whole blocks to a ray (ADR 0069) unless
// bare: then the ray takes the twigs' painting, so light falls through a winter crown and its twigs are lit like
// the bark (ADR 0090); fancy ones take the season's texel
fn hit_empty(ci: u32, q: vec2u, prim: u32, bc: vec2f, sn: vec3f) -> bool {
    // flat colours draw a cutout block whole: the light takes it whole too
    if ((g.opt.x & 4u) != 0u) { return false; }
    if (((chunks[ci].info >> 18u) & 1u) == 1u && !is_bare(quad_id(q.y), sn)) { return false; }
    return hit_texel(ci, q, prim, bc, sn).a < 0.5;
}

// season sn at quad q of chunk-table entry ci of level 0: with its column's stagger, as `terrain_texel` draws it
// (a cutout quad never merges, so its corner names its cell)
fn hit_season(ci: u32, q: vec2u, sn: vec3f) -> vec3f {
    let c = chunks[ci];
    let a = ((q.x >> 28u) & 7u) / 2u;
    let sgn = select(1.0, -1.0, ((q.x >> 28u) & 1u) == 1u);
    let at = quad_corner(q, 0u, 0.0);
    return vec3f(sn.xy, stagger(vec2i(floor(at.xy - axis(a).xy * sgn * 0.5)) + c.base.xy, c.info & 7u));
}

// the texel of quad q of chunk-table entry ci at a candidate hit's barycentrics bc on its triangle prim
fn hit_texel(ci: u32, q: vec2u, prim: u32, bc: vec2f, sn: vec3f) -> vec4f {
    let c = chunks[ci];
    let tri = (prim & 1u) * 3u;
    // the BLAS holds the quads grown by GROW; the same barycentrics on the ungrown corners map a hit in the lip
    // onto the quad's edge texel, as `vs` keeps `local` ungrown (a grown lip's fract wraps to the far edge)
    var local = quad_corner(q, tri, 0.0) * (1.0 - bc.x - bc.y) + quad_corner(q, tri + 1u, 0.0) * bc.x + quad_corner(q, tri + 2u, 0.0) * bc.y;
    let dir = (q.x >> 28u) & 7u;
    // a slope's painting lies flat, as `vs` lays it (ADR 0101)
    if ((q.x >> 31u) == 1u && dir == 4u) { local.z = f32((q.x >> 12u) & 63u); }
    let a = dir / 2u;
    let sgn = select(1.0, -1.0, (dir & 1u) == 1u);
    let cell = vec3i(floor(local - axis(a) * sgn * 0.5)) + c.base + vec3i(i32(c.info & 7u) * 977);
    let f = fract(local);
    return texel_a(quad_mat(q), dir, cell, vec2f(f[(a + 1u) % 3u], f[(a + 2u) % 3u]), f.z, sn);
}

// what the terrain leaves to p of the sun's disc, angular radius ar around direction sd (ADR 0108): rays to two
// opposite points of the disc, and two across them where those two disagree, so a penumbra is flat steps of a
// quarter with no noise in it (it was one ray a pixel to a dithered point, bug 2026-11-14_01-59-35); one ray to
// its middle with sharp shadows, and at a bounce's hit (`one_ray`). `ray_tint` is left the mean tint of the rays
// that got out. The pairs lie on the disc's diagonals, in a frame of the sun's path over this place (across it and
// along it, from the local up), so no edge's way is favoured and nothing flips as the sun goes over.
// ---- the walls of a flying ship ----
// The walls of the flying ship nearest the eye, whose blocks are not in the traced scene (hullshade.rs): behind the lamp grid in `lamp_cells`,
// how a point from the camera is turned into its cells (three rows), its box, and two bits a cell: 1 stops the sun, 2 a wall
// that is no whole block and stops it only for what is inside, 3 air that is shut in.
const HULL_AT: u32 = 384001u;
const HULL_HEAD: u32 = 16u;
fn hull_row(k: u32) -> vec4f {
    let i = HULL_AT + k * 4u;
    return bitcast<vec4f>(vec4u(lamp_cells[i], lamp_cells[i + 1u], lamp_cells[i + 2u], lamp_cells[i + 3u]));
}
fn hull_cell(c: vec3i, dims: vec3i) -> u32 {
    if (any(c < vec3i(0)) || any(c >= dims)) { return 0u; }
    let i = u32((c.z * dims.y + c.y) * dims.x + c.x);
    return (lamp_cells[HULL_AT + HULL_HEAD + (i >> 4u)] >> ((i & 15u) * 2u)) & 3u;
}
// the light of a closed cabin at point p, its face to n: a flying body's own lamps are not among `lamps`, and without it the cabin is black
// once its walls stop the sun. Most of it from above.
const CABIN: vec3f = vec3f(0.36, 0.34, 0.31);
fn cabin_light(p: vec3f, n: vec3f) -> vec3f {
    let b = HULL_AT + 12u;
    let dims = vec3i(vec3u(lamp_cells[b], lamp_cells[b + 1u], lamp_cells[b + 2u]));
    if (dims.x == 0) { return vec3f(0.0); }
    let r0 = hull_row(0u);
    let r1 = hull_row(1u);
    let r2 = hull_row(2u);
    let up = vec3f(dot(r0.xyz, n), dot(r1.xyz, n), dot(r2.xyz, n));
    let at = vec3f(dot(r0.xyz, p) + r0.w, dot(r1.xyz, p) + r1.w, dot(r2.xyz, p) + r2.w) + up * 0.02;
    if (hull_cell(vec3i(floor(at)), dims) != 3u && hull_cell(vec3i(floor(at + up * 0.6)), dims) != 3u) { return vec3f(0.0); }
    return CABIN * (0.8 + 0.2 * up.z + 0.08 * abs(up.x));
}
// whether they stand between point p, its face to n, and the sun
fn hull_hides(p: vec3f, n: vec3f, sd: vec3f) -> bool {
    let b = HULL_AT + 12u;
    let dims = vec3i(vec3u(lamp_cells[b], lamp_cells[b + 1u], lamp_cells[b + 2u]));
    if (dims.x == 0) { return false; }
    let r0 = hull_row(0u);
    let r1 = hull_row(1u);
    let r2 = hull_row(2u);
    let up = vec3f(dot(r0.xyz, n), dot(r1.xyz, n), dot(r2.xyz, n));
    let at = vec3f(dot(r0.xyz, p) + r0.w, dot(r1.xyz, p) + r1.w, dot(r2.xyz, p) + r2.w) + up * 0.02;
    if (any(at < vec3f(0.0)) || any(at > vec3f(dims))) { return false; }
    let d = vec3f(dot(r0.xyz, sd), dot(r1.xyz, sd), dot(r2.xyz, sd));
    var c = vec3i(floor(at));
    // (a door's or a slope's own cell is no air: the one its face looks into)
    let inside = hull_cell(c, dims) == 3u || hull_cell(vec3i(floor(at + up * 0.6)), dims) == 3u;
    let way = select(vec3i(-1), vec3i(1), d > vec3f(0.0));
    let each = 1.0 / max(abs(d), vec3f(1e-6));
    var next = select(at - floor(at), floor(at) + 1.0 - at, d > vec3f(0.0)) * each;
    // (the cell it is in itself hides nothing: a machine's model stands in its own)
    for (var k = 0; k < 256; k++) {
        if (next.x <= next.y && next.x <= next.z) {
            c.x += way.x;
            next.x += each.x;
        } else if (next.y <= next.z) {
            c.y += way.y;
            next.y += each.y;
        } else {
            c.z += way.z;
            next.z += each.z;
        }
        if (any(c < vec3i(0)) || any(c >= dims)) { return false; }
        let m = hull_cell(c, dims);
        if (m == 1u || (m == 2u && inside)) { return true; }
    }
    return false;
}

// ---- end of the walls of a flying ship ----

fn sun_seen(p: vec3f, n: vec3f, sd: vec3f, ar: f32, body: u32) -> f32 {
    if (hull_hides(p, n, sd)) {
        // (nothing to ask or to keep: a ship moves)
        sk_tag = 0u;
        sk_want = false;
        return 0.0;
    }
    let asks = sk_tag != 0u;
    if (asks) {
        let kept = sk_find(p, sd);
        sk_tag = 0u;
        if (kept != 0u) {
            sk_p = p;
            sk_n = n;
            sk_body = body;
            sk_word = (kept & 0xfffffffu) | (g.sk.z << 28u);
            ray_tint = unpack4x8unorm(kept).rgb;
            return f32((kept >> 24u) & 15u) * 0.125;
        }
    }
    // (one call for both: each is three ray walks to compile, in every pipeline that lights)
    let v = sun_rays(p, n, sd, ar, body);
    if (asks) {
        // (in eighths: Fine shadows' eight rays, kept as traced; soft's quarters and sharp's whole are eighths too)
        sk_word = sk_pack(v);
        // (traced here: nothing left to ask)
        sk_want = false;
    }
    return v;
}
fn sk_pack(v: f32) -> u32 {
    return (pack4x8unorm(vec4f(ray_tint, 0.0)) & 0xffffffu) | (u32(round(v * 8.0)) << 24u) | (g.sk.z << 28u);
}

// ---- the sun's shadows kept between frames ----
// The sun turns 0.2 degrees a second, so what a light texel saw of it last frame still holds: `sun_seen` takes it from
// last frame's picture, found where the texel was on that screen and used only if the same texel was there (its tag;
// farther than some 10 m, whatever was there), and one block of 8 x 8 pixels in `g.sk.x` is traced anew
// a frame. Whole blocks: the GPU shades 32 pixels together, and one that traces holds up the 31 that do not (2 % of the
// pixels missed one by one among swaying leaves cost all that was gained).
// What moves or was just built (a player, an edited chunk: `g.sk_balls`) has its shade traced every frame.
// A plant's pixel asks by its plane (`still_tag`), loose at any distance, as it sways.
// A loose pixel of an entry point that keeps (`sk_late`) never traces where last frame has anything near it: it takes that
// for this frame, its own answer of before or a neighbour's, and has its rays put on a list (`sk_asks`) that `sk_trace`
// goes through after the picture, for the next one. Those pixels lie strewn, one or two in most groups of 32, and each
// held up its whole group: most of what the plants' light cost. Among what moves it is half of them a frame.
// sk_buf: two halves, last frame's and this one's, a pixel each: the tag (`sk_hash`); then the tint (24 bits), the sun's
// share in eighths (4) and the frame's stamp (4). The half a frame writes is cleared first (frame.rs), so what it does
// not draw (the sky, models, water) holds no answer of an older frame
@group(0) @binding(32) var<storage, read_write> sk_buf: array<vec2u>;
// the light texel that asks (0: none, trace), the point to look for on last frame's screen, whether it is its turn;
// and the answer to keep (`sk_keep`), 0 none
var<private> sk_tag: u32 = 0u;
var<private> sk_at: vec3f;
var<private> sk_turn: bool = false;
var<private> sk_loose: bool = false;
var<private> sk_even: bool = false;
var<private> sk_word: u32 = 0u;
// set by the entry points that end in `sk_keep`; and whether this pixel's rays go on the list, from where
var<private> sk_late: bool = false;
var<private> sk_want: bool = false;
var<private> sk_p: vec3f;
var<private> sk_n: vec3f;
var<private> sk_body: u32;
// (px: where in sk_buf its answer goes; how: its body, `sun_soft` and `still_skip` in 255ths, a byte each)
struct SkAsk { p: vec3f, n: u32, px: u32, how: u32, _a: u32, _b: u32 };
// how many ask (more than the list holds, which half the screen and a turn's eighth of the rest do not fill, keep what they
// took), and the groups `sk_trace` is run in (gpu.rs `sk_asks`)
struct SkAsks { n: atomic<u32>, x: atomic<u32>, y: u32, z: u32, at: array<SkAsk> };
@group(0) @binding(33) var<storage, read_write> sk_asks: SkAsks;
fn sk_find(p: vec3f, sd: vec3f) -> u32 {
    let late = sk_late && sk_loose;
    if (sk_turn && !late || g.sk.x <= 1u) { return 0u; }
    sk_want = sk_turn;
    let c = g.sk_vp * vec4f(sk_at, 1.0);
    if (c.w <= 0.0) { return 0u; }
    let q = vec2i(floor(vec2f(c.x / c.w + 1.0, 1.0 - c.y / c.w) * 0.5 * vec2f(g.sk_size.zw)));
    if (any(q < vec2i(0)) || any(q >= vec2i(g.sk_size.zw))) { return 0u; }
    let at = g.sk_size.x + u32(q.y) * g.sk_size.z + u32(q.x);
    var e = sk_buf[at];
    // (loose: another texel of the same block face will do, never what stood in front of it or behind)
    var had = (e.y >> 28u) == g.sk.y && (e.x == sk_tag || sk_loose && (e.x >> 24u) == (sk_tag >> 24u));
    // (a leaf swayed over a face turned from the sun, or the sky, which keep none: the nearest that has one)
    if (!had && sk_loose) {
        let last = arrayLength(&sk_buf) - 1u;
        for (var k = 0u; k < 8u && !had; k++) {
            let w = array<u32, 4>(1u, 0xffffffffu, g.sk_size.z, 0u - g.sk_size.z)[k & 3u];
            e = sk_buf[min(at + w * (1u + k / 4u), last)];
            had = (e.y >> 28u) == g.sk.y && (e.x >> 24u) == (sk_tag >> 24u);
        }
    }
    // (none of its own: whatever the nearest that has one saw of the sun)
    for (var k = 0u; k < 9u && !had && late; k++) {
        let w = array<u32, 4>(1u, 0xffffffffu, g.sk_size.z, 0u - g.sk_size.z)[k & 3u];
        e = sk_buf[min(at + select(w * (1u + (k - 1u) / 4u), 0u, k == 0u), arrayLength(&sk_buf) - 1u)];
        had = (e.y >> 28u) == g.sk.y;
        sk_want = true;
    }
    if (!had) { return 0u; }
    for (var k = 0u; k < 8u && g.sk_balls[k].w > 0.0; k++) {
        let v = g.sk_balls[k].xyz - p;
        let t = max(dot(v, sd), 0.0);
        let o = v - sd * t;
        if (dot(o, o) < g.sk_balls[k].w * g.sk_balls[k].w) {
            if (!late) { return 0u; }
            sk_want = sk_want || sk_even;
        }
    }
    return e.y;
}
// a light texel asks: `gs` its middle on the grid, `f` its cube face and way, `at` the point to look for, `block` the
// pixels it is shaded with; `loose`: a pixel over 1 cm wide, some 10 m off, where a neighbour's will do. (The order moves on after each round, or a block could keep
// pace with something crossing the screen.)
fn sk_ask(gs: vec3f, f: u32, at: vec3f, block: u32, loose: bool) {
    sk_ask_tag(sk_hash(gs, f), at, block, loose);
}
fn sk_ask_tag(tag: u32, at: vec3f, block: u32, loose: bool) {
    if (g.sk.x == 0u) { return; }
    sk_tag = tag;
    sk_at = at;
    sk_loose = loose;
    sk_even = (block + g.sk.w) % 2u == 0u;
    let round = g.sk.w / g.sk.x;
    sk_turn = (block + round * 3u + g.sk.w) % g.sk.x == 0u;
}
// a light texel's tag: its block face in the top 8 bits, the texel in the 24 under them
fn sk_hash(gs: vec3f, f: u32) -> u32 {
    let t = vec3i(round(gs * 32.0));
    return (tl_hash(vec4u(vec3u(t >> vec3u(5u)), f)) << 24u) | (tl_hash(vec4u(vec3u(t), f)) & 0xffffffu);
}
// this pixel's answer kept for the next frame (only from entry points that test the depth first)
fn sk_keep(clip: vec4f, tag: u32) {
    if (g.sk.x == 0u || sk_word == 0u) { return; }
    let q = vec2u(clip.xy);
    let px = g.sk_size.y + q.y * g.sk_size.z + q.x;
    sk_buf[px] = vec2u(tag, sk_word);
    if (!sk_want) { return; }
    let k = atomicAdd(&sk_asks.n, 1u);
    if (k >= arrayLength(&sk_asks.at)) { return; }
    let how = vec2u(round(vec2f(sun_soft, still_skip) * 255.0));
    sk_asks.at[k] = SkAsk(sk_p, gb_pack(sk_n, 0.0).x, px, sk_body | (how.x << 8u) | (how.y << 16u), 0u, 0u);
    // (wgpu's most groups a side: at 4K a list may be longer)
    atomicMax(&sk_asks.x, min(k / 64u + 1u, 65535u));
}
// the listed rays, side by side
@compute @workgroup_size(64)
fn sk_trace(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= min(atomicLoad(&sk_asks.n), arrayLength(&sk_asks.at))) { return; }
    let a = sk_asks.at[id.x];
    sun_soft = f32((a.how >> 8u) & 255u) / 255.0;
    still_skip = f32((a.how >> 16u) & 255u) / 255.0;
    let to = g.sun_pos.xyz - a.p;
    let v = sun_rays(a.p, gb_normal(a.n), normalize(to), g.sun_pos.w / length(to), a.how & 255u);
    sk_buf[a.px].y = sk_pack(v);
}
// ---- end of the kept shadows ----

fn sun_rays(p: vec3f, n: vec3f, sd: vec3f, ar: f32, body: u32) -> f32 {
    if ((g.opt.x & 1u) != 0u || one_ray || sun_soft <= 0.0) { return ray(p, n, sd, body, 1e5); }
    let up = normalize(p - g.bodies[body].ctr.xyz);
    let across = cross(sd, up);
    // (the sun straight overhead: any way across)
    let t = normalize(select(across, cross(sd, select(vec3f(0., 1., 0.), vec3f(1., 0., 0.), abs(sd.y) > 0.9)), dot(across, across) < 1e-6));
    let bt = cross(sd, t);
    // (0.7 of the radius: about the middles of the disc's quarters by area)
    // fine: the diagonals on the middles of the disc's outer and inner halves by area, eight points
    let fine = (g.opt.x & 16384u) != 0u;
    let r = ar * select(0.7, 0.866, fine) * 0.70710678 * sun_soft;
    var v = 0.0;
    var k = 0.0;
    var tint = vec3f(0.0);
    for (var i = 0u; i < 4u; i++) {
        if (i == 2u && (v == 0.0 || v == 2.0)) { break; }
        let s = ray(p, n, normalize(sd + (t + bt * select(1.0, -1.0, i >= 2u)) * select(r, -r, (i & 1u) == 1u)), body, 1e5);
        v += s;
        k += 1.0;
        tint += ray_tint * s;
    }
    // (a loop of its own: one loop to 4 or 8 cost 0.4 ms of orbit's p99 with fine off)
    if (fine && k == 4.0) {
        let ri = r * 0.577;
        for (var i = 0u; i < 4u; i++) {
            let s = ray(p, n, normalize(sd + (t + bt * select(1.0, -1.0, i >= 2u)) * select(ri, -ri, (i & 1u) == 1u)), body, 1e5);
            v += s;
            k += 1.0;
            tint += ray_tint * s;
        }
    }
    ray_tint = select(vec3f(1.0), tint / v, v > 0.0);
    return v / k;
}

// ---- the light's texels (ADR 0108) ----
// A block face's light is worked out once a texel of its painting: shadow, lamp and bounce rays leave from the
// texel's middle and take their random numbers from the texel, so every pixel of one texel has one light, a
// shadow's edge runs along texel borders and no pixel's grain is left (bug 2026-11-14_01-59-35). Free of the
// globals: gi.rs's test runs this part alone on the GPU.

// a cube face's normal and in-face axes (frame_at's), by bits as clouds.wgsl's `cl_face`: s 1 2 2 0 0 1, t 2 1 0 2 1 0
fn tx_axis(a: u32) -> vec3f { return vec3f(f32(a == 0u), f32(a == 1u), f32(a == 2u)); }
fn tx_n(f: u32) -> vec3f { return tx_axis(f >> 1u) * select(1.0, -1.0, (f & 1u) == 1u); }
fn tx_s(f: u32) -> vec3f { return tx_axis((1065u >> (2u * f)) & 3u); }
fn tx_t(f: u32) -> vec3f { return tx_axis((390u >> (2u * f)) & 3u); }

// a body's grid: an angle a column, half the columns a face edge, layer 0's radius, the log of a layer's ratio, and
// the block grid's warp towards the conformal grid (ADR 0131; 0 the equi-angular grid of ADR 0003, to the bit)
struct TxGrid { theta: f32, half_n: f32, r0: f32, lnq: f32, warp: f32 };

// the warp's table (engine warp.rs, the same bytes): 193 x 193 texels of (da, db), x along b and y along a. Bilinear by
// hand (rg32float is not filterable), on |a| and |b| with the signs put back as the engine does, so the two faces of a
// seam find its points from the same texels. `ab` the face point in -1..1; the warped point and its derivatives
@group(0) @binding(18) var warp_t: texture_2d<f32>;
struct Warp { ab: vec2f, da: vec2f, db: vec2f };
fn warp_at(ab: vec2f, w: f32) -> Warp {
    let sg = select(vec2f(1.0), vec2f(-1.0), ab < vec2f(0.0));
    let x = (min(abs(ab), vec2f(1.0)) + 1.0) * 96.0;
    let i0 = min(vec2i(floor(x)), vec2i(191));
    let fr = x - vec2f(i0);
    let t00 = textureLoad(warp_t, vec2i(i0.y, i0.x), 0).xy;
    let t10 = textureLoad(warp_t, vec2i(i0.y, i0.x + 1), 0).xy;
    let t01 = textureLoad(warp_t, vec2i(i0.y + 1, i0.x), 0).xy;
    let t11 = textureLoad(warp_t, vec2i(i0.y + 1, i0.x + 1), 0).xy;
    let v = mix(mix(t00, t10, fr.x), mix(t01, t11, fr.x), fr.y);
    // (constant past the face's edge)
    let k = select(vec2f(96.0), vec2f(0.0), abs(ab) >= vec2f(1.0));
    let dva = mix(t10 - t00, t11 - t01, fr.y) * k.x;
    let dvb = mix(t01 - t00, t11 - t10, fr.x) * k.y;
    let s = sg.x * sg.y;
    return Warp(ab + w * sg * v, vec2f(1.0, 0.0) + w * vec2f(dva.x, s * dva.y), vec2f(0.0, 1.0) + w * vec2f(s * dvb.x, dvb.y));
}

// the two tangents of grid point g's direction on its cube face
fn tx_tan(g: vec2f, gr: TxGrid) -> vec2f {
    if (gr.warp == 0.0) { return tan((g - gr.half_n) * gr.theta); }
    return tan(warp_at((g - gr.half_n) / gr.half_n, gr.warp).ab * 0.78539816);
}

// the warp undone: the grid point whose direction the equi-angular grid has at `ij` (ADR 0131). One fixed-point step,
// then Newton on the bilinear cell: three steps leave under 0.005 of a column anywhere on the face, a twelfth of a
// light texel (engine warp.rs `the_shaders_three_newton_steps_suffice`; two leave 1.4 columns near a corner)
const WARP_STEPS: u32 = 3u;
fn tx_unwarp(ij: vec2f, gr: TxGrid) -> vec2f {
    let t = (ij - gr.half_n) / gr.half_n;
    var x = 2.0 * t - warp_at(t, gr.warp).ab;
    for (var k = 0u; k < WARP_STEPS; k++) {
        let wp = warp_at(x, gr.warp);
        let r = wp.ab - t;
        let det = wp.da.x * wp.db.y - wp.db.x * wp.da.y;
        x -= vec2f(wp.db.y * r.x - wp.db.x * r.y, wp.da.x * r.y - wp.da.y * r.x) / det;
    }
    return x * gr.half_n + gr.half_n;
}

// grid point g's direction, its columns' two sides' normals (each pointing on along its column index: a side is the
// surface through the centre along the grid's other line) and its tangents; with no warp the planes of ADR 0003
struct TxFrame { up: vec3f, si: vec3f, sj: vec3f, ta: f32, tb: f32 };
fn tx_frame(f: u32, g: vec2f, gr: TxGrid) -> TxFrame {
    let n = tx_n(f);
    let s = tx_s(f);
    let t = tx_t(f);
    if (gr.warp == 0.0) {
        let ta = tan((g - gr.half_n) * gr.theta);
        return TxFrame(normalize(n + s * ta.x + t * ta.y), normalize(s - n * ta.x), normalize(t - n * ta.y), ta.x, ta.y);
    }
    let wp = warp_at((g - gr.half_n) / gr.half_n, gr.warp);
    let ta = tan(wp.ab * 0.78539816);
    let p = n + s * ta.x + t * ta.y;
    // the cube plane's point moved a column along i and along j (common factors left out)
    let sec = 1.0 + ta * ta;
    let pi = s * (sec.x * wp.da.x) + t * (sec.y * wp.da.y);
    let pj = s * (sec.x * wp.db.x) + t * (sec.y * wp.db.y);
    let ni = normalize(cross(p, pj));
    let nj = normalize(cross(pi, p));
    return TxFrame(normalize(p), ni * select(-1.0, 1.0, dot(ni, pi) >= 0.0), nj * select(-1.0, 1.0, dot(nj, pj) >= 0.0), ta.x, ta.y);
}

// body-frame point q as face f's grid coordinates: column i, column j, layer (q need not be over face f)
fn tx_grid_on(q: vec3f, f: u32, gr: TxGrid) -> vec3f {
    let dn = dot(q, tx_n(f));
    var ij = atan(vec2f(dot(q, tx_s(f)), dot(q, tx_t(f))) / dn) / gr.theta + gr.half_n;
    if (gr.warp != 0.0) { ij = tx_unwarp(ij, gr); }
    return vec3f(ij, log(length(q) / gr.r0) / gr.lnq);
}

// body-frame point q (from the body's centre) as its face and grid coordinates: column i, column j, layer
struct TxAt { face: u32, g: vec3f };
fn tx_grid_of(q: vec3f, gr: TxGrid) -> TxAt {
    let a = abs(q);
    var f = 4u + select(0u, 1u, q.z < 0.0);
    if (a.x >= a.y && a.x >= a.z) { f = select(0u, 1u, q.x < 0.0); } else if (a.y >= a.z) { f = 2u + select(0u, 1u, q.y < 0.0); }
    return TxAt(f, tx_grid_on(q, f, gr));
}

// grid point g of face f in the body's frame (the cube-sphere's own, as `frame_at` and `place` lay it)
fn tx_point(f: u32, g: vec3f, gr: TxGrid) -> vec3f {
    let ta = tx_tan(g.xy, gr);
    return normalize(tx_n(f) + tx_s(f) * ta.x + tx_t(f) * ta.y) * (gr.r0 * exp(g.z * gr.lnq));
}

// grid point g moved to the middle of its texel, k texels a grid unit, along the two axes other than `axis` (the
// face's normal: 0 column i, 1 column j, 2 the layer), which stays as it is; k 0 leaves the point
fn tx_snap(g: vec3f, axis: u32, k: f32) -> vec3f {
    if (k <= 0.0) { return g; }
    return select((floor(g * k) + 0.5) / k, g, vec3<bool>(axis == 0u, axis == 1u, axis == 2u));
}

// the random numbers' seed of the texel whose middle is gs: its place, its cube face and its normal's axis
fn tx_seed(f: u32, gs: vec3f, axis: u32, k: f32) -> vec2u {
    var c = vec3i(floor(gs * k));
    // (the normal's axis: the face's plane. The two faces of one plane, looking either way, share a seed: only one
    // of them is ever drawn, since a face is there only between a block and an open cell)
    c[axis] = i32(round(gs[axis])) * 8 + i32(axis) + 3 * i32(k);
    var v = vec3u(c) * 1664525u + vec3u(1013904223u + f * 977u);
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> vec3u(16u);
    v.x += v.y * v.z; v.y += v.z * v.x;
    return v.xy;
}

// the texels a grid unit of the light at a place whose painting has `k0` a grid unit and where one screen pixel
// spans `px` grid units of the surface: the painting's while a texel spans a pixel or more; past that, halved
// until one does again, so far away the light is still one a texel of a coarser grid of whole texels and never
// finer than the pixels, which would only alias and shimmer as the camera moves. Never larger than a block (nor a
// coarse level's painted texel): a light texel of many blocks would put its point in a terrace step or the air,
// so past that it is 0, the pixel's own point (`tx_snap` leaves it)
fn tx_k(k0: f32, px: f32) -> f32 {
    let e = max(ceil(log2(max(px * k0, 1e-6))), 0.0);
    return select(k0 / exp2(e), 0.0, e > max(log2(k0), 0.0));
}
// ---- end of the light's texels ----

struct Light { l: vec3f, sun: f32, day: f32 };

// the texel's own tilt (`terrain_lit`'s bump, the look pass): the sun's, the moon's and the lamps' N.L take it where
// the face itself faces the light; the rays keep the face's normal, so nothing lights a face turned away. 0: none
var<private> bump_n: vec3f = vec3f(0.0);
fn shade_dot(n: vec3f, d: vec3f) -> f32 {
    let g = dot(n, d);
    return select(g, max(dot(bump_n, d), 0.0), g > 0.0 && dot(bump_n, bump_n) > 0.0);
}

// the sky's light over point p of body `body`, for bounce rays that leave: blue by day where the body has
// air (a sea), fading through twilight; no sun's disc
const DAY_SKY: vec3f = vec3f(0.32, 0.46, 0.66);
fn sky_light(p: vec3f, body: u32) -> vec3f {
    let b = g.bodies[body];
    let day = smoothstep(-0.2, 0.15, dot(normalize(p - b.ctr.xyz), normalize(g.sun_pos.xyz - p)));
    // (far from any body only a ship is lit: the shaded side of one is meant to be seen against the stars)
    let out_there = smoothstep(3.0, 10.0, length(p - b.ctr.xyz) / b.ctr.w);
    // (air over no sea, Mars's and Venus's: the sky as drawn over the eye, its day in it already; under Venus's cloud it is all the light there is)
    let dry = select(vec3f(0.0), g.sky.rgb * g.stars[0].w, b.sea < 0.0 && body == u32(g.sun_col.w));
    return DAY_SKY * day * select(0.0, 1.0, b.sea >= 0.0) + dry + NIGHT_AMB + STAR_AMB * b.glow.w * (1.0 - day) + SPACE_AMB * out_there;
}

// the share of the sun's direct light the air lets through near the horizon, where the body has air (a sea):
// it fades over the last few degrees, so the line where the sun sets behind the body's sphere is a gradient
// seen from far away, not a hard edge (ADR 0038 C); 1 on a body without air
fn sunset(up: vec3f, sd: vec3f, body: u32) -> f32 {
    return sunset_at(up, sd, body, 0.0);
}
// the same with the band lowered by `dip`, the sine of the angle the horizon lies under the level (light()): a point
// high in the air or in orbit keeps the sun round the limb, smoothly with height; 0 on the ground, the fade as it was
fn sunset_at(up: vec3f, sd: vec3f, body: u32, dip: f32) -> f32 {
    return select(1.0, smoothstep(-0.03 - dip, 0.12 - dip, dot(up, sd)), g.bodies[body].sea >= 0.0);
}

// a flat stand-in for the light from around, where no bounce ray is traced: water, and what rays hit
fn ambient(day: f32) -> vec3f {
    return mix(NIGHT_AMB, DAY_AMB, day);
}

// the light on a surface of body `body` at p (from the camera) with normal n
const LAMP_R: f32 = 24.0;
const LAMP_RAYS: u32 = 3u;
// the share of a point's direct light under which lamps, all together, get no shadow rays: in a base by day, most of them
const LAMP_FAINT: f32 = 0.04;
// a shadow ray goes to the lamp's block, not its middle (`lamp_target`), and stops this far short of it, so
// the lamp never shadows itself
const LAMP_STOP: f32 = 0.01;
const NONE: u32 = 0xffffffffu;

// a lamp's light d2 square metres away: falling off with the square of the distance from 2 m, to nothing at
// LAMP_R. It was 1.5 / (1 + d2) to 8 m, a seventh at 3 m and nothing past 6; the developer asked for "much more
// light" (bug 2026-11-11_17-43-39, ADR 0041): now 7 times that at 3 m, 20 at 6, a glow to 10. Then twice the
// reach (ADR 0072): about as bright within 3 m (stretching the whole curve washed a lamp's neighbours out by
// day), twice as bright at 6 m, a tenth at 10 m and a glow to 20, so one lamp lights a 15 to 20 m room
fn lamp_light(lp: Lamp, d2: f32) -> vec3f {
    let x = 1.0 - d2 / (LAMP_R * LAMP_R);
    return lp.col.rgb * x * x * 2.0 / (1.0 + 0.1 * d2);
}

// what of its light a lamp sends to a point (`v`: from there to the lamp): all, or of a fire outside a hull (gpu.rs `lamp_way`: the way
// it shines and how wide the hull is, folded into a number under 0) nothing to the hull behind it and what is in there
fn lamp_side(lp: Lamp, v: vec3f) -> f32 {
    if (lp.col.w >= 0.0) { return 1.0; }
    let q = u32(-lp.col.w) - 1u;
    let e = vec2f(f32(q & 511u), f32((q >> 9u) & 511u)) / 511.0 * 2.0 - 1.0;
    let z = 1.0 - abs(e.x) - abs(e.y);
    let t = max(-z, 0.0);
    let d = normalize(vec3f(e + select(vec2f(t), vec2f(-t), e >= vec2f(0.0)), z));
    let far = -dot(v, d);
    let wide = f32(q >> 18u);
    return max(smoothstep(-0.8, -0.2, far), smoothstep(wide, wide + 1.0, length(v + d * far)));
}

// the lamps' light added up, held under LAMP_TOP by a soft knee from LAMP_KNEE on its brightest channel, the colour
// kept: a burning tree's hundred `fire` cells added up washed the whole screen out yellow-white (each channel
// clipped in turn by the post pass). A lamp or a campfire passes the knee only within about a metre (3.9 on a face
// touching a lamp, kept to 2.85: a softer hot spot, the post pass's shoulder had clipped it already), a lone
// `fire` cell within 1.4 m; past that they are as they were. A knee of 4 would leave those alone but let the tree
// wash out again
const LAMP_KNEE: f32 = 2.0;
const LAMP_TOP: f32 = 3.0;
fn lamp_knee(l: vec3f) -> vec3f {
    let m = max(l.r, max(l.g, l.b));
    if (m <= LAMP_KNEE) { return l; }
    let r = LAMP_TOP - LAMP_KNEE;
    return l * ((LAMP_KNEE + r * (1.0 - exp(-(m - LAMP_KNEE) / r))) / m);
}

// the sunlight on body `body`: through the air as the camera sees the sun on its own body; white on
// another, which has its own sky (bug 2026-11-11_13-17-26: the moon took the camera's sunset red every night)
fn sun_on(body: u32) -> vec3f {
    // (a ship far out is by the camera, whose light is its: rigid.rs `EYE_SLOT`)
    let by = g.bodies[body].year < -1.5 && u32(g.sun_col.w) < MAX_BODIES;
    return select(vec3f(0.65), g.sun_col.rgb, by || body == u32(g.sun_col.w));
}
// the sunlight left in a planet's full shadow, bent round it through its air: dim copper, even over the moon
const COPPER: vec3f = vec3f(0.65, 0.2, 0.06) * 0.35;
// how much brighter the moon is drawn in the night sky of a body with air (ADR 0070, the developer's to tune):
// the eye adapts to the night, and the moon, lit by the full sun, is far the brightest thing in it; drawn at
// the ground's exposure it read grey. 1 draws it as it is. 2.6 until 2026-11-25, when a crescent was still
// hard to find (bug 2026-11-25_20-06-42); MOON_DAY_GAIN the same by day, where it was 1
const MOON_NIGHT_GAIN: f32 = 4.5;
const MOON_DAY_GAIN: f32 = 1.6;
// the gain on the sunlight on `body` as the camera sees it: MOON_NIGHT_GAIN on the moon from inside another
// body's air at night, MOON_DAY_GAIN by day, faded between with the dusk; 1 from space and standing on the moon.
// Through a telescope (zoomed 3.5 to 8 times, past C's 3x, faded) the day's at night too: the eye looks
// at her alone, her disc fills the view, and the gain that finds a small moon in the night sky washed her regolith out white
// ([draft] the star telescope). The fade is the client's, from its zoom (`g.sway.w`, frame.rs): read from the
// projection here, the sun's shadows went from the land (the gate's corner view, 2026-12-17).
fn moon_gain(body: u32) -> f32 {
    if (body != u32(g.moon_col.w) || body == u32(g.sun_col.w)) { return 1.0; }
    let night = 1.0 - smoothstep(-0.1, 0.05, g.stars[1].w);
    return mix(1.0, mix(mix(MOON_DAY_GAIN, MOON_NIGHT_GAIN, night), MOON_DAY_GAIN, g.sway.w), g.stars[0].w);
}

// where a shadow ray from o aims at lamp lp: the point of its block nearest o, 2 cm out from the faces o is
// beyond (out along the others too, or in, would put a flat ray's end inside the blocks beside it). Aimed at
// the middle, the ray to a lamp set in a floor or wall passed through the blocks beside it wherever it came
// in flatter than 30 degrees, and the lamp's light ended there in a hard cone over the walls; a lamp on the
// ground cast spikes from its own corners (bugs 2026-11-11_13-00-53, 2026-11-10_19-45-23; ADR 0037).
// Worked in the grid's own coordinates (the face's two angles and the log of the radius, its face the up's
// largest axis), where the block is a box: o clamped into the lamp's cell and turned back. Moved by j (-1 to 1 an
// axis, in parts of the box) before the clamp (ADR 0072), so the rays end on points spread over the sides o sees:
// the lamp is a 1 m light, not a point, and the shadows it casts are soft (`lamp_seen`, ADR 0108).
fn lamp_target(lp: Lamp, o: vec3f, j: vec3f) -> vec3f {
    let b = g.bodies[u32(lp.pos.w)];
    let m = mat3x3f(b.rot0.xyz, b.rot1.xyz, b.rot2.xyz);
    let up = normalize(lp.pos.xyz - b.ctr.xyz);
    let ub = up * m;
    let a = abs(ub);
    var axis = 2u;
    if (a.x >= a.y && a.x >= a.z) { axis = 0u; } else if (a.y >= a.z) { axis = 1u; }
    let f = frame_at(axis * 2u + select(0u, 1u, ub[axis] < 0.0), b, 0.0, 0.0);
    let r = length(lp.pos.xyz - b.ctr.xyz);
    if (b.rot0.w != 0.0) {
        // the warped grid (ADR 0131): its angles are not the block's box, its own coordinates are
        let fc = axis * 2u + select(0u, 1u, ub[axis] < 0.0);
        let gr = body_grid(b);
        let ga = tx_grid_on(ub * r, fc, gr);
        let gq = tx_grid_on((o - b.ctr.xyz) * m, fc, gr);
        // half a cell each way and 2 cm (at a column's mean width: near a cube corner, where they are a third of
        // that, rather less)
        let gh = vec3f(0.5 + 0.02 / (r * b.theta), 0.5 + 0.02 / (r * b.theta), 0.5 + 0.02 / (r * b.lnq));
        let gin = vec3f(0.45);
        let gc = select(clamp(gq, ga - gh, ga + gh), clamp(gq + j * gin, ga - gin, ga + gin), abs(gq - ga) < gin);
        return m * tx_point(fc, gc, gr) + b.ctr.xyz;
    }
    let at = vec3f(atan(dot(ub, f.s) / dot(ub, f.n)), atan(dot(ub, f.t) / dot(ub, f.n)), log(r));
    let ob = (o - b.ctr.xyz) * m;
    let ro = length(ob);
    let q = vec3f(atan(dot(ob, f.s) / dot(ob, f.n)), atan(dot(ob, f.t) / dot(ob, f.n)), log(ro));
    // half a cell each way (an angle's metres are about the radius times it), and 2 cm
    let half = vec3f(0.5 * b.theta, 0.5 * b.theta, 0.5 * b.lnq) + 0.02 / r;
    // the jitter only along the axes o lies within the box on, inset 5 cm: along the others the end stays 2 cm out
    // from the face o sees, and a ray from the floor beside a lamp never ends under that floor
    let inner = vec3f(0.45 * b.theta, 0.45 * b.theta, 0.45 * b.lnq);
    let c = select(clamp(q, at - half, at + half), clamp(q + j * inner, at - inner, at + inner), abs(q - at) < inner);
    let tb = normalize(f.n + f.s * tan(c.x) + f.t * tan(c.y)) * exp(c.z);
    return m * tb + b.ctr.xyz;
}

// what the terrain leaves to p of lamp lp, 0 to 1, as `sun_seen` the sun: rays to two opposite points of the
// sides p sees, two more across them where those disagree; flat steps of a quarter, no noise (ADR 0108; it was one
// ray a pixel to a random point). `ray_tint` is left the mean tint of the rays that got out. The jitter moves the
// end only along the axes p lies within the lamp's box on, so ends can fall together: a point already cast takes
// that ray's answer, not a ray of its own. At a bounce's hit (`one_ray`) one ray, to the nearest point.
fn lamp_seen(p: vec3f, n: vec3f, lp: Lamp, body: u32) -> f32 {
    let ro = ray_origin(p, n);
    var js = array<vec3f, 4>(vec3f(0.6), vec3f(-0.6), vec3f(0.6, -0.6, 0.0), vec3f(-0.6, 0.6, 0.0));
    if (one_ray || lamp_one) { js[0] = vec3f(0.0); }
    var ends = array<vec3f, 4>(vec3f(0.0), vec3f(0.0), vec3f(0.0), vec3f(0.0));
    var got = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var tints = array<vec3f, 4>(vec3f(0.0), vec3f(0.0), vec3f(0.0), vec3f(0.0));
    var v = 0.0;
    var k = 0.0;
    var tint = vec3f(0.0);
    for (var i = 0u; i < 4u; i++) {
        if ((i == 1u && (one_ray || lamp_one)) || (i == 2u && (v == 0.0 || v == 2.0))) { break; }
        // aimed from where the ray starts: from p, the 2 cm offset carried its end into the lamp by its corners
        // (bug 2026-11-10_19-45-23)
        ends[i] = lamp_target(lp, ro, js[i]);
        var s = 1.0;
        ray_tint = vec3f(1.0);
        var fresh = true;
        for (var m = 0u; m < i; m++) {
            if (fresh && all(ends[m] == ends[i])) { s = got[m]; ray_tint = tints[m]; fresh = false; }
        }
        let w = ends[i] - ro;
        let d = length(w);
        if (fresh && d >= LAMP_STOP) { s = ray(p, n, w / d, body, d - LAMP_STOP); }
        got[i] = s;
        tints[i] = ray_tint;
        v += s;
        k += 1.0;
        tint += ray_tint * s;
    }
    ray_tint = select(vec3f(1.0), tint / v, v > 0.0);
    return v / k;
}

// the eclipse masks per receiving slot (gpu.rs `ecl_buf`): the sun's eight words in rows 0-1, the moon's in 2-3
@group(0) @binding(24) var<storage, read> ecl_rx: array<array<vec4u, 4>>;
// how far over its body's radius a row holds (gpu.rs `ECL_REACH`: AMP and a margin); a point farther out (a player
// or a model in orbit) tests every body instead
const ECL_REACH: f32 = 500.0;

// the slots in use in mask word w (gas2.y, as the sky's loops): the far-off test loops no empty slot. The own body's
// sphere is not in the sun's loop: `occ` below is its shadow, for a point anywhere outside it (a player in orbit on
// the night side); the moon's loop keeps it, its sphere over the moon where the terrain's ray does not reach
fn used_bits(w: u32) -> u32 {
    let n = u32(g.gas2.y);
    if (n >= 32u * (w + 1u)) { return ~0u; }
    if (n <= 32u * w) { return 0u; }
    return (1u << (n - 32u * w)) - 1u;
}

fn light(p: vec3f, n: vec3f, body: u32) -> Light { return light_by(p, n, n, body); }
// the same, the sun's light by a normal of its own, sn (gas, which the sun shines through)
// how much of the sun `light_by`'s last point sees past what stands before it, no cloud, sunset or eclipse in it; -1 not asked
var<private> sun_open: f32 = -1.0;
fn light_by(p: vec3f, n: vec3f, sn: vec3f, body: u32) -> Light {
    sun_open = -1.0;
    let up = normalize(p - g.bodies[body].ctr.xyz);
    let sd = normalize(g.sun_pos.xyz - p);
    // eclipses: every other body's sphere over the sun's disc; what a body with air hides of it comes round
    // its rim bent and reddened (a lunar eclipse: the whole moon copper, ADR 0037)
    var ecl = 1.0;
    var copper = 0.0;
    // (the bits of this body's own row one by one, gpu.rs `eclipse_masks_by_receiver`: only the bodies that can
    // shade it, never itself)
    let far_off = length(p - g.bodies[body].ctr.xyz) > g.bodies[body].ctr.w + ECL_REACH;
    // (a row with no body in it, as most are: two loads say so, and its eight words are not walked)
    let hid = far_off || any((ecl_rx[body][0] | ecl_rx[body][1]) != vec4u(0u));
    for (var w = select(8u, 0u, hid); w < 8u; w++) {
        var em = select(ecl_rx[body][w / 4u][w % 4u], used_bits(w) & ~select(0u, 1u << (body % 32u), body / 32u == w), far_off);
        while (em != 0u) {
            let i = w * 32u + firstTrailingBit(em);
            em &= em - 1u;
            let l = left_by(i, p, g.sun_pos.xyz, g.sun_pos.w);
            ecl *= l;
            if (g.bodies[i].sea >= 0.0) { copper = max(copper, 1.0 - l); }
        }
    }
    var o: Light;
    // (the horizon's dip over the terrain's reach, ECL_REACH: 0 for all ground, mountains too, so its look is as it
    // was; rising smoothly from 500 m up, to a player in orbit; the day's light and the sun's fade by it)
    let dip = sqrt(max(0.0, 1.0 - pow((g.bodies[body].ctr.w + ECL_REACH) / length(p - g.bodies[body].ctr.xyz), 2.0)));
    o.day = smoothstep(-0.2 - dip, 0.15 - dip, dot(up, sd)) * ecl;
    let mi = u32(g.moon_col.w);
    let moon = g.moon_col.rgb * select(1.0, 0.0, body == mi);
    o.l = cabin_light(p, n);
    let ndl = shade_dot(sn, sd);
    // (the sun's light fades as it nears the horizon on a body with air, ADR 0038 C)
    // (the sunset's fade lowered by the horizon's dip at this height; the own sphere's cover takes the rest)
    let occ = left_by(body, p, g.sun_pos.xyz, g.sun_pos.w) * sunset_at(up, sd, body, dip);
    if (ndl > 0.0 && occ > 0.0 && max(ecl, copper) > 0.0) {
        sun_open = sun_seen(p, sn, sd, g.sun_pos.w / length(g.sun_pos.xyz - p), body);
        var seen = occ * sun_open;
        // the planet's clouds (ADR 0076), where the sun is not already hidden
        if (body == 0u && seen > 0.0 && g.cloud.y > 0.0) {
            let b0 = g.bodies[0];
            let m0 = mat3x3f(b0.rot0.xyz, b0.rot1.xyz, b0.rot2.xyz);
            seen *= cl_shadow((p - b0.ctr.xyz) * m0, sd * m0, g.cloud.z, g.cloud);
        }
        // (the glint behind a pane takes its share of the tint)
        o.sun = ecl * seen * dot(ray_tint, vec3f(1.0 / 3.0));
        o.l += (sun_on(body) * ecl + COPPER * copper) * ndl * seen * moon_gain(body) * ray_tint;
    }
    // the moon's light where the sun's is weak, through the same terrain
    if (o.day < 0.5 && max(moon.r, moon.b) > 0.001) {
        let mc = g.bodies[mi].ctr;
        let md = normalize(mc.xyz - p);
        let ndm = shade_dot(n, md);
        if (ndm > 0.0) {
            var mv = 1.0;
            let mhid = far_off || any((ecl_rx[body][2] | ecl_rx[body][3]) != vec4u(0u));
            for (var w = select(8u, 0u, mhid); w < 8u; w++) {
                var mm = select(ecl_rx[body][2u + w / 4u][w % 4u], used_bits(w) & ~select(0u, 1u << (mi % 32u), mi / 32u == w), far_off);
                while (mm != 0u) {
                    let i = w * 32u + firstTrailingBit(mm);
                    mm &= mm - 1u;
                    mv *= left_by(i, p, mc.xyz, mc.w);
                }
            }
            // faded in as the sun's ambient fades out, not switched on at once (ADR 0038 C)
            mv *= 1.0 - smoothstep(0.3, 0.5, o.day);
            if (mv > 0.0) {
                let mr = ray(p, n, md, body, 1e5);
                o.l += moon * ndm * mv * mr * ray_tint;
            }
        }
    }
    // the lamps: shadow rays to the LAMP_RAYS strongest here; the others get their mean visibility
    var e0 = 0u;
    var e1 = 0u;
    let gc = vec3i(floor(p / LAMP_CELL)) + LAMP_G / 2;
    if (g.n_lamps.x > 0u && all(gc >= vec3i(0)) && all(gc < vec3i(LAMP_G))) {
        let ci = u32((gc.z * LAMP_G + gc.y) * LAMP_G + gc.x);
        e0 = lamp_cells[ci];
        e1 = lamp_cells[ci + 1u];
    }
    // no lamp in this point's cell, as in most of any view: done, before the short list is set up and walked
    if (e0 >= e1) { return o; }
    var top = array<u32, LAMP_RAYS>(NONE, NONE, NONE);
    var topw = array<f32, LAMP_RAYS>(0.0, 0.0, 0.0);
    var topl = array<vec3f, LAMP_RAYS>(vec3f(0.0), vec3f(0.0), vec3f(0.0));
    var rest = vec3f(0.0);
    for (var e = e0; e < e1; e++) {
        let i = lamp_cells[e];
        let lp = lamps[i];
        let v = lp.pos.xyz - p;
        let d2 = dot(v, v);
        if (u32(lp.pos.w) != body || d2 > LAMP_R * LAMP_R) { continue; }
        let ndv = shade_dot(n, v);
        if (ndv <= 0.0) { continue; }
        // its direct light here before its shadow, worked out once (ADR 0025, H)
        var lj = lamp_light(lp, d2) * (ndv * inverseSqrt(d2) * lamp_side(lp, v));
        var wj = dot(lj, vec3f(0.3, 0.5, 0.2));
        if (wj <= 0.0) { continue; }
        // weaker than the short list's weakest (it is sorted, strongest first): straight to `rest`
        if (wj <= topw[LAMP_RAYS - 1u]) {
            rest += lj;
            continue;
        }
        // keep the strongest: insert into the short list, the weakest falls to `rest`
        var j = i;
        for (var k = 0u; k < LAMP_RAYS; k++) {
            if (wj > topw[k]) {
                let tj = top[k];
                let tw = topw[k];
                let tl = topl[k];
                top[k] = j;
                topw[k] = wj;
                topl[k] = lj;
                j = tj;
                wj = tw;
                lj = tl;
            }
        }
        if (j != NONE) { rest += lj; }
    }
    var seen_n = 0.0;
    var seen_v = 0.0;
    var lamp = vec3f(0.0);
    // from the lamp on where all that is left gives next to none of the light found so far, no more rays: as those in `rest`
    let w = vec3f(0.3, 0.5, 0.2);
    var left = dot(rest, w) + topw[0] + topw[1] + topw[2];
    for (var k = 0u; k < LAMP_RAYS; k++) {
        if (top[k] == NONE) { continue; }
        if (left < LAMP_FAINT * dot(o.l + lamp, w)) {
            rest += topl[k];
            continue;
        }
        left -= topw[k];
        // a held lamp's rays pass through its holder's body (ADR 0119)
        let keep = skip_proxy;
        let lw = lamps[top[k]].col.w;
        if (lw > 0.0) { skip_proxy = PROXY_INST + u32(lw) - 1u; }
        let vis = lamp_seen(p, n, lamps[top[k]], body);
        skip_proxy = keep;
        lamp += topl[k] * vis * ray_tint;
        seen_n += 1.0;
        seen_v += vis;
    }
    // (by a sun that outshines them all: half, between lit and hidden)
    lamp += rest * select(0.5, seen_v / max(seen_n, 1.0), seen_n > 0.0);
    o.l += lamp_knee(lamp);
    return o;
}

// a player's body in a metal's mirror: which way the side that was met looks, in its body's frame, of its boxes (proxy.rs
// `triangles`: 12 triangles a part, two a side, the sides across x, y and z); and the ape's fur there, the head and
// every other limb a shade lighter
fn player_side(h: RayIntersection) -> vec3f {
    let side = (h.primitive_index / 2u) % 6u;
    var axes = h.object_to_world;
    return normalize(select(axes[side / 2u], -axes[side / 2u], (side & 1u) == 0u));
}
fn player_fur(h: RayIntersection) -> vec3f {
    return select(vec3f(0.47, 0.29, 0.18), vec3f(0.72, 0.45, 0.28), ((h.primitive_index / 12u) & 1u) == 1u);
}

// what a ray from p sees: the terrain it hits, lit, or the sky. A metal's reflection (bounce false) sees the
// sun's disc and lamps' faces; a bounce ray sees the sky's light only, and lamps' faces as nothing, since a
// lamp's light is already direct light
const HOT: f32 = 3.0;
fn seen(p: vec3f, d: vec3f, body: u32, px: vec2u, bounce: bool, tmax: f32) -> vec3f {
    let bb = g.bodies[body];
    let db = d * mat3x3f(bb.rot0.xyz, bb.rot1.xyz, bb.rot2.xyz);
    mirror = !bounce;
    met_player = false;
    let h = trace(to_body(bb, p), db, body, tmax, 0u);
    mirror = false;
    // what the glass on the way lets through, before `light` traces again
    let tint = ray_tint;
    if (h.kind == RAY_QUERY_INTERSECTION_NONE) { return select(sky_colour(d), sky_light(p, body), bounce) * tint; }
    met_player = h.instance_custom_data >= PROXY_INST;
    // (a player's body reads the first chunk's row, and leaves with its own colour below: `light` is called once, as every
    // call of it is a copy that the driver compiles, a minute and a half of a first start)
    let id = select(h.instance_custom_data, 0u, met_player);
    let c = chunks[id];
    let q = hit_quad(id, h.geometry_index, select(h.primitive_index, 0u, met_player));
    let dir = (q.x >> 28u) & 7u;
    let a = dir / 2u;
    let b = g.bodies[(c.info >> 8u) & 255u];
    let gp = grid(c, quad_corner(q, 0u, 0.0));
    let f = frame_at(c.info & 7u, b, gp.x, gp.y);
    var hn = f.up;
    if (a == 0u) { hn = f.si; }
    if (a == 1u) { hn = f.sj; }
    if ((dir & 1u) == 1u) { hn = -hn; }
    if ((q.x >> 31u) == 1u && dir == 4u) { hn = slope_normal(c, b, q, h.primitive_index & 1u); }
    let m = quad_id(q.y);
    // (hot ground, bit 16 of `side`: a melted world's magma is generated, thousands of cells and none of them a lamp, so what
    // is over it takes its light by the bounce, `HOT` times what the screen can show of it; the few that a small meteorite lays are
    // lamps too and count twice)
    let hot = ((looks[m].side >> 16u) & 1u) == 1u;
    if (!met_player && ((looks[m].info >> 24u) & 1u) == 1u) { return seen_colour(m, vec3f(0.0)) * f32((looks[m].info >> 30u) + 1u) * select(1.0, select(0.0, HOT, hot), bounce) * tint; }
    one_ray = true;
    // (lit as the hit chunk's body, whose eclipse row holds what shades it: not the ray's start body's)
    if (met_player) { hn = player_side(h); }
    let owner = select((c.info >> 8u) & 255u, body, met_player);
    let l = light(p + d * h.t, brot(g.bodies[owner], hn), owner);
    one_ray = false;
    if (met_player) { return player_fur(h) * (l.l + ambient(l.day)) * tint; }
    // the light from around at the hit: a flat share, the second bounce
    let sn = season(b, p + d * h.t);
    var hit = seen_colour(m, sn);
    // far colour's spike: a far cell under trees throws back its leaves' share too, as it is drawn (`canopy_mix`)
    let leaf = looks[q.y >> 24u].leaf;
    if (((c.info >> 3u) & 31u) > 0u && ((q.y >> 20u) & 15u) != 0u && leaf != 0u) { hit = mix(hit, seen_colour(leaf, sn), f32((q.y >> 20u) & 15u) / 15.0); }
    return hit * (l.l + ambient(l.day) * select(1.0, 0.35, bounce)) * tint;
}

