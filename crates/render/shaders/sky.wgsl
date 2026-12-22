//!use sky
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

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let h = frame.inv_view_proj_relative * vec4<f32>(in.ndc, 0.5, 1.0);
    let d = normalize(h.xyz / h.w);
    // Below the horizon it is all haze, matching what far ground fades to.
    return vec4<f32>(sky_radiance(normalize(vec3<f32>(d.x, max(d.y, 0.04), d.z))) * HAZE, 1.0);
}
