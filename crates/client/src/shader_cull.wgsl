// What of the sea lies whole behind the land is not drawn (sea_cull.rs): its quads are some 18 million vertices a frame
// in a forest that shows none of them. Tested against this frame's own finished depth, so nothing can pop in late.
@group(1) @binding(0) var cull_depth: texture_depth_2d;
// per tile of CULL_TILE pixels a side the farthest depth in it (reversed: the smallest; 0 where sky shows), its bits turned over
@group(1) @binding(1) var<storage, read_write> cull_tiles: array<atomic<u32>>;
// the sea's draws (gpu.rs `DrawIndexed`, five words each)
@group(1) @binding(2) var<storage, read_write> cull_draws: array<u32>;
// xy the layers its water lies between, z how many draws there are (the first alone)
@group(1) @binding(3) var<storage, read> cull_span: array<vec4f>;
const CULL_TILE: u32 = 16u;
// the highest `sea_wave` can be, m: Hs capped at 1.65, over 24 components in step
const CULL_WAVE: f32 = 3.0;
// the same on a world of slow giant waves and floods, m: engine `swell::MOST` and `floods::MOST` together
const CULL_SWELL: f32 = 10.0;

@compute @workgroup_size(8, 8)
fn cull_far(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(cull_depth);
    var far = 1.0;
    for (var k = 0u; k < 4u; k++) {
        let p = id.xy * 2u + vec2u(k & 1u, k >> 1u);
        if (all(p < size)) { far = min(far, textureLoad(cull_depth, p, 0)); }
    }
    let t = id.xy * 2u / CULL_TILE;
    let wide = (size.x + CULL_TILE - 1u) / CULL_TILE;
    if (all(id.xy * 2u < size)) { atomicMax(&cull_tiles[t.y * wide + t.x], ~bitcast<u32>(far)); }
}

@compute @workgroup_size(16)
fn cull_sea(@builtin(global_invocation_id) id: vec3u) {
    if (f32(id.x) >= cull_span[0].z) { return; }
    let c = chunks[cull_draws[id.x * 5u + 4u] / SEA_STRIDE];
    let bi = (c.info >> 8u) & 255u;
    let b = g.bodies[bi];
    let cells = 32.0 * f32(1u << ((c.info >> 3u) & 31u));
    let span = cull_span[id.x].xy;
    // a box of points round the water, 5 a side: a little past its chunk's edges, which may bow, and as far over and
    // under it as its waves reach and the ground curves between two points
    let r = b.r0 * exp(span.y * b.lnq);
    let step = cells / 4.0 * 1.1 * r * b.theta * 1.5;
    let more = (select(CULL_WAVE, CULL_SWELL, g.swell.z == f32(bi)) + step * step / (4.0 * r)) / (r * b.lnq);
    var lo = vec2f(1e9);
    var hi = vec2f(-1e9);
    var near = 1e9;
    for (var k = 0u; k < 50u; k++) {
        let at = vec2f(f32(k % 5u), f32(k / 5u % 5u)) / 4.0 * 1.1 - 0.05;
        let gp = vec2f(c.base.xy) + at * cells;
        let layer = select(span.x - more, span.y + more, k >= 25u);
        let f = frame_at(c.info & 7u, b, gp.x, gp.y);
        let q = g.view_proj * vec4f(brot(b, (f.up * (b.r0 * exp(layer * b.lnq)) - b.cam_hi) - b.cam_lo), 1.0);
        // round the eye or behind it: drawn
        if (q.w < 0.2) { return; }
        near = min(near, q.w);
        let s = vec2f(q.x / q.w + 1.0, 1.0 - q.y / q.w) * 0.5;
        lo = min(lo, s);
        hi = max(hi, s);
    }
    let size = textureDimensions(cull_depth);
    let wide = (size.x + CULL_TILE - 1u) / CULL_TILE;
    if (all(hi > vec2f(0.0)) && all(lo < vec2f(1.0))) {
        // (a pixel wider: the view is jittered)
        let a = vec2u(clamp(lo * vec2f(size) - 1.0, vec2f(0.0), vec2f(size - 1u))) / CULL_TILE;
        let z = vec2u(clamp(hi * vec2f(size) + 1.0, vec2f(0.0), vec2f(size - 1u))) / CULL_TILE;
        // (the projection's depth is the near plane over w, frame.rs; a hair nearer for the rounding)
        let d = bitcast<u32>(0.1 / near * 1.001);
        for (var y = a.y; y <= z.y; y++) {
            for (var x = a.x; x <= z.x; x++) {
                if (d >= ~atomicLoad(&cull_tiles[y * wide + x])) { return; }
            }
        }
    }
    cull_draws[id.x * 5u + 1u] = 0u;
}
