//!use post
// One step down the bloom chain: a 13-tap filter that halves the size without
// flicker (Jimenez, "Next Generation Post Processing in Call of Duty", 2014).

@group(0) @binding(1) var source: texture_2d<f32>;

fn tap(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source, linear_clamp, uv, 0.0).rgb;
}

// Weighting by brightness stops one hot pixel from flashing a whole block.
fn block(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>) -> vec4<f32> {
    let mean = (a + b + c + d) * 0.25;
    let w = select(1.0, 1.0 / (1.0 + max(mean.r, max(mean.g, mean.b))), push.params.x > 0.0);
    return vec4<f32>(mean, 1.0) * w;
}

@fragment
fn fs_main(in: ScreenVertex) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(source));
    let uv = in.uv;
    let a = tap(uv + t * vec2<f32>(-2.0, -2.0));
    let b = tap(uv + t * vec2<f32>(0.0, -2.0));
    let c = tap(uv + t * vec2<f32>(2.0, -2.0));
    let d = tap(uv + t * vec2<f32>(-2.0, 0.0));
    let e = tap(uv);
    let f = tap(uv + t * vec2<f32>(2.0, 0.0));
    let g = tap(uv + t * vec2<f32>(-2.0, 2.0));
    let h = tap(uv + t * vec2<f32>(0.0, 2.0));
    let i = tap(uv + t * vec2<f32>(2.0, 2.0));
    let j = tap(uv + t * vec2<f32>(-1.0, -1.0));
    let k = tap(uv + t * vec2<f32>(1.0, -1.0));
    let l = tap(uv + t * vec2<f32>(-1.0, 1.0));
    let m = tap(uv + t * vec2<f32>(1.0, 1.0));
    let sum = block(j, k, l, m) * 0.5
        + (block(a, b, d, e) + block(b, c, e, f) + block(d, e, g, h) + block(e, f, h, i)) * 0.125;
    return vec4<f32>(sum.rgb / sum.w, 1.0);
}
