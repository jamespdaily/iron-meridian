//!use lighting
// Placeholder units and buildings: instanced cubes, one colour each.

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
}

struct Push {
    cascade: vec4<u32>,
}

var<immediate> push: Push;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // xyz: centre; w: edge length.
    @location(2) centre_size: vec4<f32>,
    @location(3) color: vec4<f32>,
) -> VertexOut {
    let world = centre_size.xyz + position * centre_size.w;
    return VertexOut(frame.view_proj * vec4<f32>(world, 1.0), world, normal, color.rgb);
}

@vertex
fn vs_shadow(
    @location(0) position: vec3<f32>,
    @location(2) centre_size: vec4<f32>,
) -> @builtin(position) vec4<f32> {
    return frame.cascades[push.cascade.x] * vec4<f32>(centre_size.xyz + position * centre_size.w, 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let surface = Surface(in.color, n, 0.5, 0.0, vec3<f32>(0.0));
    return vec4<f32>(light(surface, in.world, n, in.clip), 1.0);
}
