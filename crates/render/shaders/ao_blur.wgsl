//!use post
// Averages each 4 × 4 block of the noisy occlusion, without bleeding across edges.

@group(0) @binding(1) var occlusion: texture_2d<f32>;
@group(0) @binding(2) var depth: texture_depth_2d;

@fragment
fn fs_main(in: ScreenVertex) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.clip.xy);
    let last = vec2<i32>(frame.screen.xy) - 1;
    // Reverse-Z depth is proportional to 1 / distance, so ratios compare distances.
    let here = max(textureLoad(depth, pixel, 0), 1e-6);
    var sum = 0.0;
    var weights = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let p = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), last);
            let d = max(textureLoad(depth, p, 0), 1e-6);
            let w = max(1.0 - abs(d / here - 1.0) * 40.0, 0.001);
            sum += textureLoad(occlusion, p, 0).r * w;
            weights += w;
        }
    }
    return vec4<f32>(sum / weights);
}
