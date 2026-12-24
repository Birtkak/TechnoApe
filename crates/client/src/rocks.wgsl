// The rocks between the worlds (rocks.rs; engine `belts`): each one of a few shapes of cubes, drawn into the G-buffer with the
// terrain, lit by the sun alone. A pass of its own shader: it needs nothing of the world's.
struct Rocks { vp: mat4x4f, sun: vec4f, light: vec4f };
// at: its middle from the camera (the camera's frame), w the radius; turn: a quaternion; col: its colour, w over 0 for clean ice, which flashes in the sun: its own number
struct Rock { at: vec4f, turn: vec4f, col: vec4f };
@group(0) @binding(0) var<uniform> r: Rocks;
@group(0) @binding(1) var<storage, read> rocks: array<Rock>;
// a face of a cube (rocks.rs `face`): x its cell, 6 bits an axis, its way in bits 18-20, the shape's cells a side in 21-26;
// y how open its four corners stand, 2 bits each, its cell's own shade in bits 8-15, and which way the rock's
// skin faces there, folded onto an octahedron, in bits 16-31
@group(0) @binding(2) var<storage, read> faces: array<vec2u>;

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) rel: vec3f,
    @location(1) @interpolate(flat) normal: vec3f,
    @location(2) shade: f32,
    @location(3) @interpolate(flat) col: vec3f,
    @location(4) @interpolate(flat) skin: vec3f,
    @location(5) @interpolate(flat) flash: vec4f, // a face's own small tilt, and how much it flashes
};

fn turned(q: vec4f, v: vec3f) -> vec3f { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
fn axis(a: u32) -> vec3f { return vec3f(f32(a == 0u), f32(a == 1u), f32(a == 2u)); }

@vertex
fn vs_rock(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Out {
    let f = faces[vi / 6u];
    let k = rocks[ii];
    let dir = (f.x >> 18u) & 7u;
    let n = f32((f.x >> 21u) & 63u);
    // the corners round the face, from outside against the clock (as shader_sky_fx.wgsl `cube_corner`)
    var cu = array<u32, 6>(0u, 1u, 1u, 0u, 1u, 0u);
    var cv = array<u32, 6>(0u, 0u, 1u, 0u, 1u, 1u);
    var du = cu[vi % 6u];
    var dv = cv[vi % 6u];
    if ((dir & 1u) == 1u) { let t = du; du = dv; dv = t; }
    let a = dir / 2u;
    let side = f32((dir & 1u) == 0u);
    let cell = vec3f(f32(f.x & 63u), f32((f.x >> 6u) & 63u), f32((f.x >> 12u) & 63u));
    let p = (cell + axis(a) * side + axis((a + 1u) % 3u) * f32(du) + axis((a + 2u) % 3u) * f32(dv)) / n * 2.0 - 1.0;
    var o: Out;
    o.rel = k.at.xyz + turned(k.turn, p) * k.at.w;
    o.clip = r.vp * vec4f(o.rel, 1.0);
    o.normal = turned(k.turn, axis(a) * (side * 2.0 - 1.0));
    let e = vec2f(f32((f.y >> 16u) & 255u), f32(f.y >> 24u)) / 127.5 - 1.0;
    var m = vec3f(e, 1.0 - abs(e.x) - abs(e.y));
    let under = max(-m.z, 0.0);
    m -= vec3f(select(vec2f(-under), vec2f(under), m.xy >= vec2f(0.0)), 0.0);
    o.skin = turned(k.turn, normalize(m));
    let open = f32((f.y >> (2u * (du + 2u * dv))) & 3u) / 3.0;
    o.shade = mix(0.45, 1.0, open);
    let h = fract(vec3f(cell.xyz * vec3f(0.7548, 0.5698, 0.4312) + cell.yzx * vec3f(0.2847, 0.6180, 0.3247)) + k.col.w * 13.7) - 0.5;
    o.flash = vec4f(h, step(1e-6, k.col.w));
    o.col = k.col.rgb * (0.7 + 0.6 * f32((f.y >> 8u) & 255u) / 255.0);
    return o;
}

struct GOut { @location(0) direct: vec4f, @location(1) albedo: vec4f, @location(2) gbuf: vec2u };

@fragment
fn fs_rock(i: Out) -> GOut {
    let d = length(i.rel);
    // lit as a round rock whose cubes still show: its skin's own way for the most, each face's for the rest
    let lit = max(dot(i.skin, r.sun.xyz), 0.0) * 0.7 + max(dot(i.normal, r.sun.xyz), 0.0) * 0.3;
    var o: GOut;
    // (a ring's ice has light from all the ice round it, also on its dark side)
    // (the bounce light is left out, albedo 0: nothing stands near it; the stars' light keeps its dark side off black)
    o.direct = vec4f(i.col * i.shade * (r.light.rgb * (lit + 0.16 * step(1e-6, i.flash.w)) + r.light.w), 1.0);
    o.albedo = vec4f(0.0, 0.0, 0.0, 1.0);
    // clean ice: each cube's face a little mirror of its own tilt, white where it throws the sun at the eye
    if (i.flash.w > 0.0 && lit > 0.0) {
        let m = normalize(i.normal + i.skin * 0.6 + i.flash.xyz * 0.9);
        let s = max(dot(m, normalize(r.sun.xyz - i.rel / d + vec3f(1e-5))), 0.0);
        o.direct += vec4f(r.light.rgb * (pow(s, 160.0) * 1.6 + pow(s, 14.0) * 0.05) * i.flash.w * length(i.col), 0.0);
    }
    // the normal and the distance as shader.wgsl `gb_pack` has them
    let n = i.normal;
    var q = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    if (n.z < 0.0) { q = (1.0 - abs(q.yx)) * select(vec2f(-1.0), vec2f(1.0), q >= vec2f(0.0)); }
    o.gbuf = vec2u(pack2x16snorm(q), bitcast<u32>(d) & ~1u);
    return o;
}
