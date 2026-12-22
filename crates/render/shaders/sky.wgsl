//!use sky
//!use noise
// The backdrop past the edge of the map, drawn where nothing else was.

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    let ndc = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    // Reverse-Z: 0 is infinitely far.
    return VertexOut(vec4<f32>(ndc, 0.0, 1.0), ndc);
}

// How thick the cloud is at `p` on its layer.
fn cloud(p: vec2<f32>, footprint: f32) -> f32 {
    let bend = vec2<f32>(fbm(p * 0.6 + 3.0, footprint * 0.6), fbm(p * 0.6 + 31.0, footprint * 0.6)) - 0.5;
    return smoothstep(0.42, 0.78, fbm(p + bend * 1.6, footprint));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let h = frame.inv_view_proj_relative * vec4<f32>(in.ndc, 0.5, 1.0);
    let d = normalize(h.xyz / h.w);
    // Below the horizon it is all haze, matching what far ground fades to.
    let haze = sky_radiance(normalize(vec3<f32>(d.x, max(d.y, 0.04), d.z))) * HAZE;
    // The layer bends down to the horizon, so it never runs off to infinity there.
    let p = d.xz / (max(d.y, 0.0) + 0.09) * 0.7 + frame.screen.w * 0.004;
    let footprint = max(length(dpdx(p)), length(dpdy(p)));
    let sun = frame.sun_dir.xyz;
    let thick = cloud(p, footprint);
    // Thin edges and the side towards the sun catch its light.
    let shaded = cloud(p + sun.xz * 0.35, footprint) * 0.65 + thick * 0.35;
    let glow = pow(max(dot(d, sun), 0.0), 5.0);
    let lit = SUN_COLOR * (0.95 + 2.2 * glow);
    let cloudy = mix(lit, vec3<f32>(0.24, 0.215, 0.20), smoothstep(0.0, 0.75, shaded));
    let shown = thick * smoothstep(0.005, 0.10, d.y) * 0.9;
    return vec4<f32>(mix(haze, cloudy * HAZE, shown), 1.0);
}
