//!use post
// One step up the bloom chain: a 3 × 3 tent filter, added to the level above.

@group(0) @binding(1) var source: texture_2d<f32>;

@fragment
fn fs_main(in: ScreenVertex) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(source));
    var sum = vec3<f32>(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let w = f32((2 - abs(x)) * (2 - abs(y))) / 16.0;
            sum += textureSampleLevel(source, linear_clamp, in.uv + vec2<f32>(f32(x), f32(y)) * t, 0.0).rgb * w;
        }
    }
    return vec4<f32>(sum, 1.0);
}
