// What every pass knows about the frame. Matches `FrameUniforms` in renderer.rs.

struct Frame {
    view_proj: mat4x4<f32>,
    // From clip space to metres relative to the camera, which keeps precision far from the origin.
    inv_view_proj_relative: mat4x4<f32>,
    // One per shadow cascade, nearest first.
    cascades: array<mat4x4<f32>, 4>,
    // The size of one shadow texel in each cascade, metres.
    cascade_texel: vec4<f32>,
    // xyz: unit vector towards the sun.
    sun_dir: vec4<f32>,
    // xyz: camera position; w: fog density per metre.
    camera_pos: vec4<f32>,
    // xy: size in pixels; z: pixels one metre covers at one metre away; w: seconds.
    screen: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
