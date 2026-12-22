//!use frame
// Full-screen passes: one triangle that covers the screen, and the images they read.

@group(0) @binding(3) var linear_clamp: sampler;

struct Push {
    params: vec4<f32>,
}

var<immediate> push: Push;

struct ScreenVertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> ScreenVertex {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return ScreenVertex(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}
