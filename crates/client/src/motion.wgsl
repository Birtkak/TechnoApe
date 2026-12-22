// How far what each scene pixel shows has moved over the screen since last frame, for FSR 3 (fsr.rs): after post.wgsl's
// head (its `Post`, `gload`, `point_at` and `moved`), by the same maths as rebuild.wgsl. In shares of the screen, x right
// and y down, from where it is to where it was, the jitter of both frames taken out.
// shortcut: water, glass, gas and swaying plants have no motion of their own here, as in rebuild.wgsl.
@vertex
fn vs_motion(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_motion(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let px = vec2i(pos.xy);
    let g = textureLoad(gbuf, px, 0).y;
    // (what is in hand goes along with the camera)
    if (u.was_move.w != 0.0 || (g & 1u) == 1u) { return vec4f(0.0); }
    let d = bitcast<f32>(g);
    var at = point_at(px, select(1e7, d, d > 0.0));
    for (var k = 0; k < 16 && u.movers[k][0].w > 0.0; k++) {
        let m = moved(at, u.movers[k]);
        if (m.w > 0.0) { at = m.xyz; break; }
    }
    let c = u.was_vp * vec4f(at + u.was_move.xyz, 1.0);
    if (c.w <= 0.0) { return vec4f(0.0); }
    let was = vec2f(c.x, -c.y) / c.w * 0.5 + 0.5 - u.jit.zw;
    let is = pos.xy / vec2f(textureDimensions(gbuf)) - u.jit.xy;
    return vec4f(was - is, 0.0, 0.0);
}
