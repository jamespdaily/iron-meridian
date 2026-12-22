//!use frame
//!use noise
// Stamps scorches (red) and vehicle tracks (green) into the map of marks the
// ground reads. Each keeps the stronger of what is there and what is new.

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // x: strength; y: seed; z: 1 for a track.
    @location(1) @interpolate(flat) look: vec3<f32>,
}

@vertex
fn vs_main(
    @builtin(vertex_index) index: u32,
    @location(0) place: vec4<f32>,
    @location(1) look: vec4<f32>,
) -> VertexOut {
    let corner = vec2<f32>(
        select(-1.0, 1.0, index == 1u || index == 2u || index == 4u),
        select(-1.0, 1.0, index == 2u || index == 4u || index == 5u),
    );
    let along = vec2<f32>(sin(look.x), cos(look.x));
    let across = vec2<f32>(along.y, -along.x);
    let p = place.xy + across * corner.x * place.z + along * corner.y * place.w;
    let uv = p * frame.map.x;
    return VertexOut(vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), corner, look.yzw);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if in.look.z > 0.5 {
        let edge = smoothstep(1.0, 0.55, abs(in.uv.x));
        return vec4<f32>(0.0, in.look.x * edge, 0.0, 0.0);
    }
    // Rays thrown out from a burnt middle.
    let r = length(in.uv);
    let out = in.uv / max(r, 1e-3);
    let rays = noise(out * 5.0 + in.look.y * 71.0) * 0.6 + noise(in.uv * 6.0 + in.look.y * 33.0) * 0.4;
    return vec4<f32>(in.look.x * smoothstep(1.0, 0.15, r + (rays - 0.35) * 0.7), 0.0, 0.0, 0.0);
}
