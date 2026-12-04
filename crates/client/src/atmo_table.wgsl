
// The air's table (atmo.wgsl `atmo_look`; gpu.rs `AirTable`), built once a frame before the G-buffer: for each
// direction from the eye the march of `atmo_ray`, its light (times ATMO_GAIN) and optical depth after each step.
struct AirU { o: vec4f, s: vec4f };
// o the eye from the planet's centre and the sea radius, s towards the sun
@group(0) @binding(0) var<uniform> au: AirU;
@group(0) @binding(1) var air_lw: texture_storage_3d<rgba16float, write>;
@group(0) @binding(2) var air_ow: texture_storage_3d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn air_table(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= ATMO_TW || id.y >= ATMO_TH) { return; }
    let o = au.o.xyz;
    let rg = au.o.w;
    let s = normalize(au.s.xyz);
    let d = atmo_dir(atmo_frame(o, s, rg), vec2f(f32(id.x) / f32(ATMO_TW - 1u), f32(id.y) / f32(ATMO_TH - 1u)));
    let sp = atmo_span(o, d, 1e9, rg);
    let dt = (sp.t1 - sp.t0) / f32(ATMO_STEPS);
    let ph = atmo_phase(dot(d, s));
    let eye_up = normalize(o);
    let k = atmo_k(o, rg);
    var od = vec3f(0.0);
    var l = vec3f(0.0);
    textureStore(air_lw, vec3u(id.xy, 0u), vec4f(0.0));
    textureStore(air_ow, vec3u(id.xy, 0u), vec4f(0.0));
    for (var i = 0u; i < ATMO_STEPS; i++) {
        // (a ray with no air keeps none: `atmo_look` never reads it)
        if (sp.t1 > sp.t0) {
            let a = atmo_step(o, d, sp.t0 + (f32(i) + 0.5) * dt, dt, s, rg, eye_up, k, ph, od);
            l += a.add;
            od += a.step;
        }
        textureStore(air_lw, vec3u(id.xy, i + 1u), vec4f(l * ATMO_GAIN, 0.0));
        textureStore(air_ow, vec3u(id.xy, i + 1u), vec4f(od, 0.0));
    }
}
